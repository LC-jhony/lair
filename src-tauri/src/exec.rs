//! `lair exec <tool> [args…]`: what the shell shims run.
//!
//! The tool resolves the way Flock's does: the PHP or Node version isolated
//! for the site the directory is in, else the one pinned in the project
//! (`.flockrc`'s `php=`/`node=`, and for Node `.nvmrc`/`.node-version`,
//! searched from the directory upwards), else the default. On Unix the
//! process is then handed over to the real binary.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use crate::{
    binaries::{composer, config, manifest::compare_versions, shims},
    debugger, sites,
};

/// Handles `lair exec …` when the shims call it: `None` when this isn't one,
/// so the app starts normally. The exit code is for platforms that can't
/// hand the process over.
pub fn from_args(args: &[String]) -> Option<i32> {
    if args.first().map(String::as_str) != Some("exec") {
        return None;
    }

    Some(match run(&args[1..]) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("lair: {error}");
            127
        }
    })
}

/// Resolves and runs the shim's tool for the current directory.
pub fn run(args: &[String]) -> Result<i32, String> {
    let (tool, rest) = args
        .split_first()
        .ok_or_else(|| format!("exec needs a tool: one of {}", shims::TOOLS.join(", ")))?;

    if !shims::TOOLS.contains(&tool.as_str()) {
        return Err(format!(
            "unknown tool {tool:?} (run one of {})",
            shims::TOOLS.join(", ")
        ));
    }

    let data_dir = data_dir()?;
    let cwd = env::current_dir().map_err(|error| error.to_string())?;
    let sites = sites::load(&data_dir);

    let (binary, argv, envs) = resolve(&data_dir, &sites, &cwd, tool, rest)?;

    let mut command = std::process::Command::new(&binary);
    command.args(&argv);
    for (key, value) in &envs {
        command.env(key, value);
    }

    hand_over(command, &binary)
}

/// The data directory, without Tauri: `LAIR_HOME` overrides it (tests and
/// isolated instances), else the platform's data directory plus `lair`.
pub(crate) fn data_dir() -> Result<PathBuf, String> {
    if let Some(dir) = env::var_os("LAIR_HOME") {
        let dir = PathBuf::from(dir);
        if dir.is_absolute() {
            return Ok(dir);
        }
    }

    if cfg!(target_os = "windows") {
        return env::var_os("APPDATA")
            .map(PathBuf::from)
            .map(|dir| dir.join("lair"))
            .ok_or_else(|| "could not resolve the data directory".to_string());
    }

    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or_else(|| "could not resolve the home directory".to_string())?;

    if cfg!(target_os = "macos") {
        return Ok(home.join("Library").join("Application Support").join("lair"));
    }

    Ok(env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .unwrap_or_else(|| home.join(".local").join("share"))
        .join("lair"))
}

/// The site `dir` is in, the most specific one when sites nest.
fn site_for_dir<'a>(sites: &'a [sites::Site], dir: &Path) -> Option<&'a sites::Site> {
    sites
        .iter()
        .filter(|site| !site.path.is_empty() && dir.starts_with(&site.path))
        .max_by_key(|site| site.path.len())
}

/// A value pinned in the project: `.flockrc`'s `key = value`, searched from
/// `dir` upwards, like Flock.
fn pin(dir: &Path, key: &str) -> Option<String> {
    for ancestor in dir.ancestors() {
        let Ok(text) = fs::read_to_string(ancestor.join(".flockrc")) else {
            continue;
        };

        for line in text.lines() {
            let line = line.trim();
            if line.starts_with('#') {
                continue;
            }
            if let Some((k, value)) = line.split_once('=') {
                if k.trim() == key {
                    let value = value.trim().trim_matches('"').to_string();
                    if !value.is_empty() {
                        return Some(value);
                    }
                }
            }
        }
    }

    None
}

/// The Node version pinned in the project: `.flockrc`'s `node=` wins over
/// `.nvmrc` / `.node-version`, as in Flock.
fn node_pin(dir: &Path) -> Option<String> {
    if let Some(version) = pin(dir, "node") {
        return Some(version);
    }

    for ancestor in dir.ancestors() {
        for file in [".nvmrc", ".node-version"] {
            let Ok(text) = fs::read_to_string(ancestor.join(file)) else {
                continue;
            };
            if let Some(line) = text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty() && !line.starts_with('#'))
            {
                return Some(line.to_string());
            }
        }
    }

    None
}

/// The PHP version for `dir`: the site's isolated one, else the project's
/// pin, else the default.
fn php_version(data_dir: &Path, site: Option<&sites::Site>, dir: &Path) -> Option<String> {
    site.map(|site| site.php_version.clone())
        .filter(|version| !version.is_empty())
        .or_else(|| pin(dir, "php"))
        .or_else(|| shims::default_version(data_dir, "php"))
}

/// The Node spec for `dir`, resolved to an installed version later.
fn node_spec(data_dir: &Path, site: Option<&sites::Site>, dir: &Path) -> Option<String> {
    site.map(|site| site.node_version.clone())
        .filter(|version| !version.is_empty())
        .or_else(|| node_pin(dir))
        .or_else(|| shims::default_version(data_dir, "node"))
}

/// The installed version a spec names: the exact one, else the newest of its
/// line (`22` finds `22.10.0` over `22.1.0`).
fn resolve_installed(data_dir: &Path, kind: &str, spec: &str) -> Option<(String, PathBuf)> {
    let base = data_dir.join("runtimes").join(kind);
    let mut versions: Vec<String> = fs::read_dir(&base)
        .ok()?
        .filter_map(|entry| {
            let entry = entry.ok()?;
            entry
                .file_type()
                .ok()?
                .is_dir()
                .then(|| entry.file_name().to_string_lossy().to_string())
        })
        .collect();

    versions.sort_by(|a, b| compare_versions(a, b));

    if versions.iter().any(|version| version == spec) {
        return Some((spec.to_string(), base.join(spec)));
    }

    let prefix = format!("{spec}.");
    versions
        .iter()
        .rev()
        .find(|version| version.starts_with(&prefix))
        .map(|version| (version.clone(), base.join(version)))
}

/// The installed version a spec names (see [`resolve_installed`]), falling
/// back to the default when the spec matches nothing installed.
fn resolve_version(data_dir: &Path, kind: &str, spec: &str) -> Option<String> {
    resolve_installed(data_dir, kind, spec)
        .or_else(|| {
            shims::default_version(data_dir, kind)
                .and_then(|default| resolve_installed(data_dir, kind, &default))
        })
        .map(|(version, _)| version)
}

/// The environment of the managed PHP: its php.ini and the managed ini layers
/// (the CLI one adds pcov, for coverage). The layers are rewritten first, so
/// they match the runtime they run.
fn php_env(data_dir: &Path, version: &str) -> Result<Vec<(String, String)>, String> {
    let runtime = data_dir.join("runtimes").join("php").join(version);
    let port = debugger::load(data_dir).port;

    config::write_layers(data_dir, "php", version, &runtime, port)
        .map_err(|error| error.to_string())?;

    let (php_ini, scan) = config::ini_env(data_dir, "php", version, &[config::CLI])
        .map_err(|error| error.to_string())?;

    Ok(vec![
        ("PHPRC".to_string(), php_ini),
        ("PHP_INI_SCAN_DIR".to_string(), scan),
    ])
}

/// The binary, its arguments and the extra environment for a tool.
type Resolved = (PathBuf, Vec<String>, Vec<(String, String)>);

fn resolve(
    data_dir: &Path,
    sites: &[sites::Site],
    cwd: &Path,
    tool: &str,
    args: &[String],
) -> Result<Resolved, String> {
    let site = site_for_dir(sites, cwd);

    match tool {
        "php" | "composer" => {
            let spec = php_version(data_dir, site, cwd)
                .ok_or("no PHP is installed - open Lair > Settings")?;
            let version = resolve_version(data_dir, "php", &spec)
                .ok_or_else(|| format!("PHP {spec} isn't installed - open Lair > Settings"))?;
            let binary = shims::runtime_binary(data_dir, "php", &version, "php")
                .ok_or_else(|| format!("PHP {version} has no php binary - open Lair > Settings"))?;

            let envs = php_env(data_dir, &version)?;

            if tool == "composer" {
                let phar = composer::phar(data_dir);
                if !phar.exists() {
                    return Err("Composer isn't installed - open Lair > Settings".to_string());
                }
                let argv = std::iter::once(phar.display().to_string())
                    .chain(args.iter().cloned())
                    .collect();
                return Ok((binary, argv, envs));
            }

            Ok((binary, args.to_vec(), envs))
        }

        "node" | "npm" | "npx" => {
            let spec = node_spec(data_dir, site, cwd)
                .ok_or("no Node.js is installed - open Lair > Settings")?;

            let version = resolve_version(data_dir, "node", &spec)
                .ok_or_else(|| format!("Node.js {spec} isn't installed - open Lair > Settings"))?;

            let binary = shims::runtime_binary(data_dir, "node", &version, tool)
                .ok_or_else(|| format!("Node.js {version} has no {tool}"))?;

            // npm and npx are scripts that start node themselves: it must be on PATH.
            let node_dir = binary
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| data_dir.join("runtimes").join("node").join(&version));

            let mut path = node_dir.display().to_string();
            if let Some(current) = env::var_os("PATH") {
                path.push(':');
                path.push_str(&current.to_string_lossy());
            }

            let mut envs = vec![("PATH".to_string(), path)];
            let ca = data_dir.join("certs").join("ca.crt");
            if ca.exists() {
                envs.push(("NODE_EXTRA_CA_CERTS".to_string(), ca.display().to_string()));
            }

            Ok((binary, args.to_vec(), envs))
        }

        "frankenphp" => {
            let version = shims::default_version(data_dir, "frankenphp")
                .ok_or("no FrankenPHP is installed - open Lair > Settings")?;
            let binary = shims::runtime_binary(data_dir, "frankenphp", &version, "frankenphp")
                .ok_or_else(|| format!("FrankenPHP {version} has no binary"))?;

            Ok((binary, args.to_vec(), Vec::new()))
        }

        "laravel" => {
            let spec = php_version(data_dir, site, cwd)
                .ok_or("no PHP is installed - open Lair > Settings")?;
            let version = resolve_version(data_dir, "php", &spec)
                .ok_or_else(|| format!("PHP {spec} isn't installed - open Lair > Settings"))?;
            let binary = shims::runtime_binary(data_dir, "php", &version, "php")
                .ok_or_else(|| format!("PHP {version} has no php binary - open Lair > Settings"))?;

            let laravel = composer::home(data_dir)
                .join("vendor")
                .join("bin")
                .join("laravel");
            if !laravel.exists() {
                return Err("the Laravel installer isn't installed - open Lair > Settings".to_string());
            }

            let envs = php_env(data_dir, &version)?;
            let argv = std::iter::once(laravel.display().to_string())
                .chain(args.iter().cloned())
                .collect();

            Ok((binary, argv, envs))
        }

        _ => Err(format!("unknown tool {tool:?}")),
    }
}

#[cfg(unix)]
fn hand_over(mut command: std::process::Command, binary: &Path) -> Result<i32, String> {
    use std::os::unix::process::CommandExt;

    let error = command.exec();
    Err(format!("{}: {error}", binary.display()))
}

#[cfg(not(unix))]
fn hand_over(mut command: std::process::Command, binary: &Path) -> Result<i32, String> {
    let status = command
        .status()
        .map_err(|error| format!("{}: {error}", binary.display()))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lair-exec-test-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    fn site(name: &str, path: &str, php: &str, node: &str) -> sites::Site {
        serde_json::from_value(serde_json::json!({
            "id": name,
            "name": name,
            "path": path,
            "address": format!("{name}.test"),
            "domains": [],
            "documentRoot": path,
            "phpVersion": php,
            "nodeVersion": node,
            "servedBy": "php-fpm",
            "status": "running",
        }))
        .expect("site")
    }

    #[test]
    fn the_most_specific_site_wins() {
        let sites = vec![
            site("lair", "/home/me/Lair", "8.4.7", "22.1.0"),
            site("acme", "/home/me/Lair/acme", "8.5.13", "24.0.0"),
        ];

        let found = site_for_dir(&sites, Path::new("/home/me/Lair/acme/public")).expect("site");
        assert_eq!(found.name, "acme");
        assert!(site_for_dir(&sites, Path::new("/elsewhere")).is_none());
    }

    #[test]
    fn pins_are_read_from_the_nearest_flockrc() {
        let dir = scratch("pins");
        let project = dir.join("project");
        let nested = project.join("src");
        fs::create_dir_all(&nested).expect("nested");
        fs::write(project.join(".flockrc"), "# comment\nphp = 8.3\n").expect("rc");

        assert_eq!(pin(&nested, "php"), Some("8.3".to_string()));
        assert_eq!(pin(&nested, "node"), None);

        fs::write(nested.join(".flockrc"), "php = \"8.4\"\n").expect("rc");
        assert_eq!(pin(&nested, "php"), Some("8.4".to_string()));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn flockrc_node_wins_over_nvmrc() {
        let dir = scratch("node-pin");
        let nested = dir.join("app");
        fs::create_dir_all(&nested).expect("nested");
        fs::write(dir.join(".nvmrc"), "20\n").expect("nvmrc");
        assert_eq!(node_pin(&nested), Some("20".to_string()));

        fs::write(dir.join(".flockrc"), "node = 22\n").expect("rc");
        assert_eq!(node_pin(&nested), Some("22".to_string()));

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_spec_resolves_to_the_newest_of_its_line() {
        let dir = scratch("resolve");
        for version in ["22.1.0", "22.10.0", "24.0.0"] {
            fs::create_dir_all(dir.join("runtimes").join("node").join(version)).expect("runtime");
        }

        assert_eq!(resolve_installed(&dir, "node", "22").unwrap().0, "22.10.0");
        assert_eq!(resolve_installed(&dir, "node", "24.0.0").unwrap().0, "24.0.0");
        assert!(resolve_installed(&dir, "node", "23").is_none());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn data_dir_prefers_lair_home() {
        // SAFETY: tests set one variable at a time; the value is absolute.
        unsafe { std::env::set_var("LAIR_HOME", "/tmp/lair-home-test") };
        assert_eq!(data_dir().unwrap(), PathBuf::from("/tmp/lair-home-test"));
        unsafe { std::env::remove_var("LAIR_HOME") };
    }
}
