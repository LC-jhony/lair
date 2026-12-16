//! The shell shims and PATH integration, like Flock's `<root>/bin`:
//!
//! - one two-line shim per tool (`php`, `composer`, `node`, `npm`, `npx`,
//!   `frankenphp`, `laravel`) that hands over to `lair exec`, which resolves
//!   the version for the directory (see [`crate::exec`]);
//! - a marked line in the shell profiles that puts Lair's bin directory on
//!   PATH, only while the directory exists, so removing Lair leaves no
//!   broken PATH behind.
//!
//! The shims are rewritten whenever a runtime is installed or made default.

use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

use crate::services::find_binary;

/// The line Lair owns in a shell profile. Everything under it is Lair's.
pub const MARKER: &str = "# lair: runtimes";

/// The tools the shims stand for.
pub const TOOLS: &[&str] = &["php", "composer", "node", "npm", "npx", "frankenphp", "laravel"];

pub fn bin_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("bin")
}

/// The version marked default for a runtime, as `runtime_set_default` writes it.
pub fn default_version(data_dir: &Path, kind: &str) -> Option<String> {
    fs::read_to_string(data_dir.join("runtimes").join(kind).join("default"))
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Finds a tool inside an installed runtime, as the package layouts differ.
pub fn runtime_binary(
    data_dir: &Path,
    kind: &str,
    version: &str,
    name: &str,
) -> Option<PathBuf> {
    find_binary(&data_dir.join("runtimes").join(kind).join(version), name)
}

/// The shim for a tool: two lines that hand over to `lair exec`, which
/// resolves the version for the directory.
fn script(exe: &Path, tool: &str) -> String {
    format!(
        "#!/bin/sh\n# lair: {tool}\nexec \"{}\" exec {tool} \"$@\"\n",
        exe.display()
    )
}

/// The executable the shims call: inside an AppImage `current_exe` is the
/// per-run mount, so the AppImage file itself is used instead.
pub(crate) fn executable() -> Result<PathBuf, String> {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let path = PathBuf::from(appimage);
        if path.is_absolute() {
            return Ok(path);
        }
    }

    std::env::current_exe().map_err(|error| error.to_string())
}

/// Rewrites every shim and makes sure the PATH integration exists.
pub fn refresh(data_dir: &Path) -> Result<(), String> {
    let dir = bin_dir(data_dir);
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;

    let exe = executable()?;

    for tool in TOOLS {
        write_shim(&dir.join(tool), &script(&exe, tool))?;
    }

    ensure_path(data_dir)
}

/// Adds Lair's bin directory to the shell profiles, and to the environment of
/// programs started from the desktop.
pub fn ensure_path(data_dir: &Path) -> Result<(), String> {
    let bin = bin_dir(data_dir);
    let line = format!(
        "if [ -d \"{bin}\" ]; then export PATH=\"{bin}\":\"$PATH\"; fi",
        bin = bin.display()
    );
    let home = home_dir()?;

    let zshrc = std::env::var_os("ZDOTDIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(".zshrc"))
        .unwrap_or_else(|| home.join(".zshrc"));

    set_marked_line(&home.join(".bashrc"), &line)?;

    if zshrc.exists() || std::env::var_os("ZDOTDIR").is_some() {
        set_marked_line(&zshrc, &line)?;
    }

    let fish = home.join(".config").join("fish");

    if fish.is_dir() {
        let script = format!(
            "{MARKER}\nif test -d \"{bin}\"\n    set -gx PATH \"{bin}\" $PATH\nend\n",
            bin = bin.display()
        );
        write_file(&fish.join("conf.d").join("lair.fish"), &script)?;
    }

    // environment.d expands ${PATH} but takes no quotes; systemd's user
    // manager reads it at login, for programs the desktop starts.
    let env = format!("{MARKER}\nPATH={}:${{PATH}}\n", bin.display());
    write_file(&home.join(".config").join("environment.d").join("lair.conf"), &env)
}

fn home_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or_else(|| "could not resolve the home directory".to_string())
}

/// Puts `line` under [`MARKER`] in `path`: appended once, rewritten in place
/// when it changes, never touching the user's own lines.
fn set_marked_line(path: &Path, line: &str) -> Result<(), String> {
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();

    if let Some(index) = lines.iter().position(|existing| existing.trim() == MARKER) {
        match lines.get(index + 1) {
            Some(next) if next == line => return Ok(()),
            Some(next) if own_line(next) => lines[index + 1] = line.to_string(),
            _ => lines.insert(index + 1, line.to_string()),
        }

        return fs::write(path, lines.join("\n")).map_err(|error| error.to_string());
    }

    let mut text = text;

    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }

    text.push_str(&format!("\n{MARKER}\n{line}\n"));

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    fs::write(path, text).map_err(|error| error.to_string())
}

/// Whether a line after the marker is one Lair wrote (so it can be replaced).
fn own_line(line: &str) -> bool {
    line.starts_with("if [ -d ") && line.contains("export PATH=")
}

fn write_file(path: &Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    fs::write(path, content).map_err(|error| error.to_string())
}

/// Removes the shims and the PATH integration Lair added, leaving the user's
/// own lines untouched.
pub fn remove(data_dir: &Path) -> Result<(), String> {
    let dir = bin_dir(data_dir);

    if dir.exists() {
        fs::remove_dir_all(&dir).map_err(|error| error.to_string())?;
    }

    let home = home_dir()?;
    let zshrc = std::env::var_os("ZDOTDIR")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(".zshrc"))
        .unwrap_or_else(|| home.join(".zshrc"));

    remove_marked_line(&home.join(".bashrc"))?;

    if zshrc.exists() {
        remove_marked_line(&zshrc)?;
    }

    for own in [
        home.join(".config").join("fish").join("conf.d").join("lair.fish"),
        home.join(".config").join("environment.d").join("lair.conf"),
    ] {
        match fs::remove_file(&own) {
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return Err(error.to_string());
            }
            _ => {}
        }
    }

    Ok(())
}

/// Takes out the marker, the line under it (when Lair wrote it) and the blank
/// line before them.
fn remove_marked_line(path: &Path) -> Result<(), String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Ok(());
    };
    let mut lines: Vec<String> = text.split('\n').map(str::to_string).collect();
    let Some(index) = lines.iter().position(|line| line.trim() == MARKER) else {
        return Ok(());
    };
    let mut end = index + 1;

    if end < lines.len() && own_line(&lines[end]) {
        end += 1;
    }

    let mut start = index;

    if start > 0 && lines[start - 1].is_empty() {
        start -= 1;
    }

    lines.drain(start..end);
    fs::write(path, lines.join("\n")).map_err(|error| error.to_string())
}

#[cfg(unix)]
fn write_shim(path: &Path, script: &str) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;

    match fs::remove_file(path) {
        Err(error) if error.kind() != ErrorKind::NotFound => {
            return Err(error.to_string());
        }
        _ => {}
    }

    fs::write(path, script).map_err(|error| error.to_string())?;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
        .map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn write_shim(_path: &Path, _script: &str) -> Result<(), String> {
    Err("shell shims are not supported on this platform yet".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lair-shims-test-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn marked_line_is_appended_once_and_rewritten_in_place() {
        let dir = scratch("marked");
        let profile = dir.join(".bashrc");
        fs::write(&profile, "alias ll='ls -l'\n").expect("profile");

        let line_one = "if [ -d \"/one\" ]; then export PATH=\"/one\":\"$PATH\"; fi";
        let line_two = "if [ -d \"/two\" ]; then export PATH=\"/two\":\"$PATH\"; fi";

        set_marked_line(&profile, line_one).expect("first");
        set_marked_line(&profile, line_one).expect("again");
        set_marked_line(&profile, line_two).expect("changed");

        let text = fs::read_to_string(&profile).expect("read");
        assert_eq!(text.matches(MARKER).count(), 1, "{text}");
        assert!(text.contains(line_two));
        assert!(!text.contains("/one"), "{text}");
        assert!(text.contains("alias ll='ls -l'"), "user lines are kept");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn a_users_line_after_the_marker_is_not_overwritten() {
        let dir = scratch("user-line");
        let profile = dir.join(".bashrc");
        fs::write(&profile, format!("{MARKER}\nexport MY_OWN=1\n")).expect("profile");

        set_marked_line(&profile, "if [ -d \"/x\" ]; then export PATH=\"/x\":\"$PATH\"; fi")
            .expect("insert");

        let text = fs::read_to_string(&profile).expect("read");
        assert!(text.contains("export MY_OWN=1"));
        assert!(text.contains("export PATH=\"/x\""));
        let marker = text.find(MARKER).expect("marker");
        assert!(text[marker..].contains("MY_OWN"));
        assert!(text[marker..].find("export PATH").unwrap() < text[marker..].find("MY_OWN").unwrap());

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn remove_takes_out_the_marker_and_its_line_only() {
        let dir = scratch("remove");
        let profile = dir.join(".bashrc");
        let line = "if [ -d \"/x\" ]; then export PATH=\"/x\":\"$PATH\"; fi";
        fs::write(
            &profile,
            format!("alias ll='ls -l'\n\n{MARKER}\n{line}\nexport MINE=1\n"),
        )
        .expect("profile");

        remove_marked_line(&profile).expect("remove");

        let text = fs::read_to_string(&profile).expect("read");
        assert!(!text.contains(MARKER), "{text}");
        assert!(!text.contains("/x"), "{text}");
        assert!(text.contains("alias ll='ls -l'"), "{text}");
        assert!(text.contains("export MINE=1"), "{text}");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_shim_hands_over_to_exec() {
        let script = script(Path::new("/data/bin/lair"), "php");
        assert!(script.starts_with("#!/bin/sh\n"), "{script}");
        assert!(
            script.contains("exec \"/data/bin/lair\" exec php \"$@\""),
            "{script}"
        );
    }
}
