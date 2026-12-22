use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// Conventional document roots, in the order Flock tries them. Each counts
/// only when it holds an index.php.
pub const ROOT_DIRS: [&str; 4] = ["public", "www", "web", "webroot"];

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Worktree {
    pub id: String,
    pub branch: String,
    pub path: String,
    pub database: String,
    pub status: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Proxy {
    pub id: String,
    pub name: String,
    pub target: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Site {
    pub id: String,
    pub name: String,
    pub path: String,
    pub address: String,
    pub domains: Vec<String>,
    pub document_root: String,
    pub php_version: String,
    pub node_version: String,
    pub served_by: String,
    pub status: String,
    #[serde(default)]
    pub framework: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub reverb: bool,
    /// The loopback port of the site's Reverb server, kept while it is off.
    #[serde(default)]
    pub reverb_port: u16,
    #[serde(default)]
    pub share: bool,
    #[serde(default)]
    pub share_url: Option<String>,
    #[serde(default)]
    pub laravel_boost: bool,
    #[serde(default)]
    pub worktrees: Vec<Worktree>,
    #[serde(default)]
    pub proxies: Vec<Proxy>,
    /// Caddy directives included in the site's route, before Lair's own
    /// dispatch (checked with `caddy adapt` before they are saved).
    #[serde(default)]
    pub handlers: String,
    /// Whether the server answers over HTTPS and HTTP for this site.
    #[serde(default = "yes")]
    pub https: bool,
    #[serde(default = "yes")]
    pub http: bool,
}

fn yes() -> bool {
    true
}

impl Site {
    /// Whether the project runs Laravel Reverb: the artisan command and the
    /// package that boots it.
    pub fn has_reverb(&self) -> bool {
        let path = Path::new(&self.path);

        path.join("artisan").exists()
            && path
                .join("vendor")
                .join("laravel")
                .join("reverb")
                .join("composer.json")
                .exists()
    }

    /// Whether replacing this configuration with `next` changes what the web
    /// server must serve. Metadata such as sharing or Laravel Boost does not,
    /// so it must not restart the server (and ask for the administrator
    /// password).
    pub fn needs_server_reload(&self, next: &Self) -> bool {
        self.address != next.address
            || self.path != next.path
            || self.document_root != next.document_root
            || self.php_version != next.php_version
            || self.https != next.https
            || self.http != next.http
            || self.handlers != next.handlers
            || self.reverb != next.reverb
            || self.reverb_port != next.reverb_port
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detected {
    pub framework: String,
    pub document_root: String,
    pub kind: String,
    /// `root=` in the project's .flockrc, which wins over detection.
    pub pinned: Option<String>,
}

pub fn new_id(prefix: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_nanos())
        .unwrap_or(0);

    format!("{prefix}-{nanos:x}")
}

fn marker(path: &Path, rel: &str) -> bool {
    path.join(rel).exists()
}

fn composer(path: &Path) -> String {
    fs::read_to_string(path.join("composer.json"))
        .unwrap_or_default()
        .to_lowercase()
}

fn package(path: &Path) -> String {
    fs::read_to_string(path.join("package.json"))
        .unwrap_or_default()
        .to_lowercase()
}

/// `root=` in the project's .flockrc, as Flock reads it: only the site's own
/// folder (a parked parent folder must not move every project's root).
pub fn pinned_root(path: &Path) -> Option<String> {
    let text = fs::read_to_string(path.join(".flockrc")).ok()?;

    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        if let Some((key, value)) = line.split_once('=') {
            if key.trim() == "root" {
                let value = value.trim().trim_matches('"').to_string();
                return (!value.is_empty()).then_some(value);
            }
        }
    }

    None
}

/// Decides framework, document root and runtime kind from the files a
/// project has. The order goes from the most specific marker to the
/// generic ones; a Composer project is only PHP if one of its roots has an
/// index.php, like Flock's RootFor.
pub fn detect(path: &Path) -> Detected {
    let composer = composer(path);
    let package = package(path);
    let pinned = pinned_root(path);

    let has_php = |dir: &str| marker(path, &format!("{dir}/index.php"));

    let (framework, root, kind): (&str, String, &str) = if marker(path, "web/wp-config.php")
        || marker(path, "web/wp-load.php")
        || (marker(path, "config/application.php") && marker(path, "web/index.php"))
    {
        ("Bedrock", "web".into(), "php")
    } else if marker(path, "wp-config.php")
        || marker(path, "wp-includes/version.php")
        || marker(path, "wp-load.php")
    {
        ("WordPress", ".".into(), "php")
    } else if marker(path, "craft") || composer.contains("craftcms/cms") {
        (
            "Craft",
            if has_php("web") { "web" } else { "." }.into(),
            "php",
        )
    } else if composer.contains("statamic/cms") {
        (
            "Statamic",
            if has_php("public") { "public" } else { "." }.into(),
            "php",
        )
    } else if marker(path, "artisan") && composer.contains("laravel/framework") {
        (
            "Laravel",
            if has_php("public") { "public" } else { "." }.into(),
            "php",
        )
    } else if marker(path, "artisan") && composer.contains("laravel/lumen-framework") {
        (
            "Lumen",
            if has_php("public") { "public" } else { "." }.into(),
            "php",
        )
    } else if marker(path, "bin/console") || composer.contains("symfony/framework-bundle") {
        (
            "Symfony",
            if has_php("public") { "public" } else { "." }.into(),
            "php",
        )
    } else if marker(path, "bin/cake") || composer.contains("cakephp/cakephp") {
        (
            "CakePHP",
            if has_php("webroot") { "webroot" } else { "." }.into(),
            "php",
        )
    } else if composer.contains("laminas/") || composer.contains("zendframework/") {
        (
            "Zend",
            if has_php("public") { "public" } else { "." }.into(),
            "php",
        )
    } else if composer.contains("tightenco/jigsaw") || composer.contains("tighten/jigsaw") {
        (
            "Jigsaw",
            if marker(path, "build_/index.html") {
                "build_"
            } else {
                "."
            }
            .into(),
            "static",
        )
    } else if let Some(dir) = ROOT_DIRS.iter().find(|dir| has_php(dir)) {
        ("PHP", dir.to_string(), "php")
    } else if marker(path, "index.php") {
        ("PHP", ".".into(), "php")
    } else if package.contains("\"dev\"")
        || package.contains("\"start\"")
        || package.contains("\"serve\"")
    {
        ("Node.js", ".".into(), "node")
    } else if marker(path, "index.html") {
        ("Static HTML", ".".into(), "static")
    } else {
        ("Unknown", ".".into(), "static")
    };

    let document_root = pinned.clone().unwrap_or(root);

    Detected {
        framework: framework.to_string(),
        document_root,
        kind: kind.to_string(),
        pinned,
    }
}

pub fn sites_file(data_dir: &Path) -> PathBuf {
    data_dir.join("sites.json")
}

/// The folder every project lives in: `~/Lair`, created by the setup.
pub fn projects_dir() -> Result<PathBuf, String> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|home| home.is_absolute())
        .ok_or_else(|| "could not resolve the home directory".to_string())
        .map(|home| home.join("Lair"))
}

/// One project found under the projects folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Discovered {
    pub path: PathBuf,
    pub detected: Detected,
}

/// Folders that are never a project of their own, even under ~/Lair.
fn ignored(name: &str) -> bool {
    name.starts_with('.') || matches!(name, "node_modules" | "vendor")
}

/// Whether a folder looks like a project: the detector knows it, or it has
/// one of the usual project markers (a Composer project without an index is
/// still a project).
fn is_project(path: &Path, detected: &Detected) -> bool {
    detected.framework != "Unknown"
        || [
            "composer.json",
            "package.json",
            "artisan",
            "index.php",
            "index.html",
            "Cargo.toml",
            "go.mod",
        ]
        .iter()
        .any(|marker| path.join(marker).exists())
}

/// The projects directly under `root` (~/Lair), sorted by path. A missing
/// folder has no projects instead of being an error.
pub fn discover(root: &Path) -> Vec<Discovered> {
    let Ok(entries) = fs::read_dir(root) else {
        return Vec::new();
    };

    let mut found: Vec<Discovered> = entries
        .flatten()
        .filter(|entry| {
            entry
                .file_type()
                .map(|kind| kind.is_dir())
                .unwrap_or(false)
                && !ignored(&entry.file_name().to_string_lossy())
        })
        .filter_map(|entry| {
            let path = entry.path();
            let detected = detect(&path);
            is_project(&path, &detected).then_some(Discovered { path, detected })
        })
        .collect();

    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// Lowercase letters and digits, with every other run of characters as one
/// dash: "My App!" becomes "my-app".
pub fn slug(value: &str) -> String {
    value
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Registers every project under `root` that isn't a site yet, matching
/// existing sites by path, and returns the ones added. A folder is never
/// removed from the registry when it disappears: that would lose the site's
/// own configuration.
pub fn sync(
    data_dir: &Path,
    sites: &mut Vec<Site>,
    root: &Path,
    php: &str,
    node: &str,
) -> Vec<Site> {
    let mut taken: Vec<String> = sites.iter().map(|site| site.address.clone()).collect();
    let mut added = Vec::new();

    for project in discover(root) {
        let path = project.path.display().to_string();

        if sites.iter().any(|site| site.path == path) {
            continue;
        }

        let name = slug(
            project
                .path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("site"),
        );
        let name = if name.is_empty() { "site".to_string() } else { name };
        let mut address = format!("{name}.test");
        let mut suffix = 2;

        while taken.contains(&address) {
            address = format!("{name}-{suffix}.test");
            suffix += 1;
        }

        taken.push(address.clone());
        let site = Site {
            id: new_id("site"),
            name,
            path,
            address: address.clone(),
            domains: vec![address],
            document_root: project.detected.document_root,
            php_version: php.to_string(),
            node_version: node.to_string(),
            served_by: "PHP-FPM".to_string(),
            status: "stopped".to_string(),
            framework: project.detected.framework,
            kind: project.detected.kind,
            reverb: false,
            reverb_port: 0,
            share: false,
            share_url: None,
            laravel_boost: false,
            worktrees: Vec::new(),
            proxies: Vec::new(),
            handlers: String::new(),
            https: true,
            http: true,
        };

        sites.push(site.clone());
        added.push(site);
    }

    if !added.is_empty() {
        let _ = save(data_dir, sites);
    }

    added
}

pub fn load(data_dir: &Path) -> Vec<Site> {
    fs::read_to_string(sites_file(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, sites: &[Site]) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let json = serde_json::to_vec_pretty(sites).map_err(|error| error.to_string())?;
    let tmp = sites_file(data_dir).with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|error| error.to_string())?;
    fs::rename(&tmp, sites_file(data_dir)).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lair-detect-{name}"));
        let _ = fs::remove_dir_all(&dir);
        for (rel, content) in files {
            let file = dir.join(rel);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, content).unwrap();
        }
        dir
    }

    fn sample_site() -> Site {
        Site {
            id: new_id("site"),
            name: "acme".into(),
            path: "/tmp/acme".into(),
            address: "acme.test".into(),
            domains: vec!["acme.test".into()],
            document_root: "public".into(),
            php_version: "8.5.13".into(),
            node_version: "26.15.0".into(),
            served_by: "PHP-FPM".into(),
            status: "stopped".into(),
            framework: "Laravel".into(),
            kind: "php".into(),
            reverb: false,
            reverb_port: 0,
            share: false,
            share_url: None,
            laravel_boost: false,
            worktrees: vec![],
            proxies: vec![],
            handlers: String::new(),
            https: true,
            http: true,
        }
    }

    #[test]
    fn detects_the_frameworks_by_their_markers() {
        let cases: Vec<(&str, Vec<(&str, &str)>, &str, &str, &str)> = vec![
            (
                "bedrock",
                vec![
                    ("web/index.php", "<?php"),
                    ("web/wp-config.php", "<?php"),
                    ("config/application.php", "<?php"),
                ],
                "Bedrock",
                "web",
                "php",
            ),
            (
                "wordpress",
                vec![("wp-config.php", "<?php"), ("index.php", "<?php")],
                "WordPress",
                ".",
                "php",
            ),
            (
                "craft",
                vec![("craft", ""), ("web/index.php", "<?php")],
                "Craft",
                "web",
                "php",
            ),
            (
                "statamic",
                vec![
                    ("composer.json", "{\"require\":{\"statamic/cms\":\"^5\"}}"),
                    ("public/index.php", "<?php"),
                ],
                "Statamic",
                "public",
                "php",
            ),
            (
                "laravel",
                vec![
                    ("artisan", ""),
                    (
                        "composer.json",
                        "{\"require\":{\"laravel/framework\":\"^12\"}}",
                    ),
                    ("public/index.php", "<?php"),
                ],
                "Laravel",
                "public",
                "php",
            ),
            (
                "lumen",
                vec![
                    ("artisan", ""),
                    (
                        "composer.json",
                        "{\"require\":{\"laravel/lumen-framework\":\"^11\"}}",
                    ),
                    ("public/index.php", "<?php"),
                ],
                "Lumen",
                "public",
                "php",
            ),
            (
                "symfony",
                vec![("bin/console", ""), ("public/index.php", "<?php")],
                "Symfony",
                "public",
                "php",
            ),
            (
                "cakephp",
                vec![("bin/cake", ""), ("webroot/index.php", "<?php")],
                "CakePHP",
                "webroot",
                "php",
            ),
            (
                "zend",
                vec![
                    (
                        "composer.json",
                        "{\"require\":{\"laminas/laminas-mvc\":\"^3\"}}",
                    ),
                    ("public/index.php", "<?php"),
                ],
                "Zend",
                "public",
                "php",
            ),
            (
                "jigsaw",
                vec![
                    (
                        "composer.json",
                        "{\"require\":{\"tightenco/jigsaw\":\"^1\"}}",
                    ),
                    ("build_/index.html", "<html>"),
                ],
                "Jigsaw",
                "build_",
                "static",
            ),
            (
                "node",
                vec![
                    ("package.json", "{\"scripts\":{\"dev\":\"vite\"}}"),
                    ("index.html", "<html>"),
                ],
                "Node.js",
                ".",
                "node",
            ),
            (
                "static",
                vec![("index.html", "<html>")],
                "Static HTML",
                ".",
                "static",
            ),
            ("php", vec![("index.php", "<?php")], "PHP", ".", "php"),
        ];

        for (name, files, framework, root, kind) in cases {
            let dir = project(name, &files);
            let detected = detect(&dir);
            assert_eq!(detected.framework, framework, "{name}: framework");
            assert_eq!(detected.document_root, root, "{name}: root");
            assert_eq!(detected.kind, kind, "{name}: kind");
            let _ = fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn prefers_public_over_other_conventional_roots() {
        let dir = project(
            "roots",
            &[("public/index.php", "<?php"), ("web/index.php", "<?php")],
        );
        assert_eq!(detect(&dir).document_root, "public");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_flockrc_root_wins_over_detection() {
        let dir = project(
            "pinned",
            &[
                ("public/index.php", "<?php"),
                (".flockrc", "root = src/www\n"),
            ],
        );
        let detected = detect(&dir);
        assert_eq!(detected.pinned.as_deref(), Some("src/www"));
        assert_eq!(detected.document_root, "src/www");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_composer_project_without_index_is_still_detected() {
        let dir = project(
            "composer",
            &[
                (
                    "composer.json",
                    "{\"require\":{\"laravel/framework\":\"^12\"}}",
                ),
                ("artisan", ""),
            ],
        );
        let detected = detect(&dir);
        assert_eq!(detected.framework, "Laravel");
        assert_eq!(detected.document_root, ".");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn store_round_trips() {
        let data = std::env::temp_dir().join("lair-sites-store-test");
        let _ = fs::remove_dir_all(&data);

        let site = sample_site();

        save(&data, &[site.clone()]).expect("save");
        assert_eq!(load(&data), vec![site]);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn metadata_changes_do_not_require_a_server_reload() {
        let site = sample_site();

        let mut metadata = site.clone();
        metadata.share = true;
        metadata.share_url = Some("https://acme-lair.trycloudflare.com".into());
        metadata.laravel_boost = true;
        metadata.domains.push("www.acme.test".into());
        metadata.node_version = "24.0.0".into();

        assert!(!site.needs_server_reload(&metadata));
    }

    #[test]
    fn reverb_requires_a_server_reload() {
        // It runs a process of its own, proxied by the web server.
        let site = sample_site();

        let mut reverb = site.clone();
        reverb.reverb = true;
        assert!(site.needs_server_reload(&reverb));

        let mut port = site.clone();
        port.reverb_port = 23000;
        assert!(site.needs_server_reload(&port));
    }

    #[test]
    fn serving_changes_require_a_server_reload() {
        let site = sample_site();

        let mut address = site.clone();
        address.address = "other.test".into();
        assert!(site.needs_server_reload(&address));

        let mut root = site.clone();
        root.document_root = "www".into();
        assert!(site.needs_server_reload(&root));

        let mut php = site.clone();
        php.php_version = "8.4.0".into();
        assert!(site.needs_server_reload(&php));

        let mut https = site.clone();
        https.https = false;
        assert!(site.needs_server_reload(&https));

        let mut http = site.clone();
        http.http = false;
        assert!(site.needs_server_reload(&http));
    }

    #[test]
    fn discovers_only_projects_under_the_folder() {
        let root = project("discover-root", &[]);
        fs::create_dir_all(root.join("acme/public")).expect("acme");
        fs::write(root.join("acme/artisan"), "").expect("artisan");
        fs::write(
            root.join("acme/composer.json"),
            "{\"require\":{\"laravel/framework\":\"^13\"}}",
        )
        .expect("composer");
        fs::write(root.join("acme/public/index.php"), "<?php").expect("index");

        fs::create_dir_all(root.join("web-app")).expect("web app");
        fs::write(root.join("web-app/package.json"), "{\"scripts\":{\"dev\":\"vite\"}}")
            .expect("package");

        fs::create_dir_all(root.join("empty")).expect("empty");
        fs::create_dir_all(root.join(".hidden")).expect("hidden");
        fs::create_dir_all(root.join("vendor/acme")).expect("vendor");

        let found = discover(&root);
        let names: Vec<String> = found
            .iter()
            .map(|entry| {
                entry
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            })
            .collect();

        assert_eq!(names, vec!["acme", "web-app"], "{names:?}");
        assert_eq!(found[0].detected.framework, "Laravel");
        assert_eq!(found[1].detected.kind, "node");

        let missing = discover(&root.join("does-not-exist"));
        assert!(missing.is_empty());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn sync_adds_once_and_resolves_address_collisions() {
        let root = project("sync-root", &[]);
        fs::create_dir_all(root.join("Acme")).expect("acme");
        fs::write(root.join("Acme/index.php"), "<?php").expect("index");
        fs::create_dir_all(root.join("acme")).expect("acme 2");
        fs::write(root.join("acme/index.php"), "<?php").expect("index");

        let data = std::env::temp_dir().join("lair-sites-sync-test");
        let _ = fs::remove_dir_all(&data);
        let mut sites = Vec::new();

        let added = sync(&data, &mut sites, &root, "8.5.13", "26.15.0");
        assert_eq!(added.len(), 2);
        assert_eq!(added[0].address, "acme.test");
        assert_eq!(added[1].address, "acme-2.test");
        assert_eq!(added[0].name, "acme");
        assert_eq!(added[0].php_version, "8.5.13");
        assert_eq!(added[0].status, "stopped");

        // A second run finds nothing new.
        let again = sync(&data, &mut sites, &root, "8.5.13", "26.15.0");
        assert!(again.is_empty());
        assert_eq!(sites.len(), 2);
        assert_eq!(load(&data).len(), 2);

        let _ = fs::remove_dir_all(&root);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn slugs_readable_names() {
        assert_eq!(slug("My App!"), "my-app");
        assert_eq!(slug("acme_2"), "acme-2");
        assert_eq!(slug("--"), "");
    }
}
