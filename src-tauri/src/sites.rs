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
}

#[derive(Debug, Clone, Serialize)]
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
        ("Laravel", if has_php("public") { "public" } else { "." }.into(), "php")
    } else if marker(path, "artisan") && composer.contains("laravel/lumen-framework") {
        ("Lumen", if has_php("public") { "public" } else { "." }.into(), "php")
    } else if marker(path, "bin/console") || composer.contains("symfony/framework-bundle") {
        ("Symfony", if has_php("public") { "public" } else { "." }.into(), "php")
    } else if marker(path, "bin/cake") || composer.contains("cakephp/cakephp") {
        (
            "CakePHP",
            if has_php("webroot") { "webroot" } else { "." }.into(),
            "php",
        )
    } else if composer.contains("laminas/") || composer.contains("zendframework/") {
        ("Zend", if has_php("public") { "public" } else { "." }.into(), "php")
    } else if composer.contains("tightenco/jigsaw") || composer.contains("tighten/jigsaw") {
        (
            "Jigsaw",
            if marker(path, "build_/index.html") { "build_" } else { "." }.into(),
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

    #[test]
    fn detects_the_frameworks_by_their_markers() {
        let cases: Vec<(&str, Vec<(&str, &str)>, &str, &str, &str)> = vec![
            ("bedrock", vec![("web/index.php", "<?php"), ("web/wp-config.php", "<?php"), ("config/application.php", "<?php")], "Bedrock", "web", "php"),
            ("wordpress", vec![("wp-config.php", "<?php"), ("index.php", "<?php")], "WordPress", ".", "php"),
            ("craft", vec![("craft", ""), ("web/index.php", "<?php")], "Craft", "web", "php"),
            ("statamic", vec![("composer.json", "{\"require\":{\"statamic/cms\":\"^5\"}}"), ("public/index.php", "<?php")], "Statamic", "public", "php"),
            ("laravel", vec![("artisan", ""), ("composer.json", "{\"require\":{\"laravel/framework\":\"^12\"}}"), ("public/index.php", "<?php")], "Laravel", "public", "php"),
            ("lumen", vec![("artisan", ""), ("composer.json", "{\"require\":{\"laravel/lumen-framework\":\"^11\"}}"), ("public/index.php", "<?php")], "Lumen", "public", "php"),
            ("symfony", vec![("bin/console", ""), ("public/index.php", "<?php")], "Symfony", "public", "php"),
            ("cakephp", vec![("bin/cake", ""), ("webroot/index.php", "<?php")], "CakePHP", "webroot", "php"),
            ("zend", vec![("composer.json", "{\"require\":{\"laminas/laminas-mvc\":\"^3\"}}"), ("public/index.php", "<?php")], "Zend", "public", "php"),
            ("jigsaw", vec![("composer.json", "{\"require\":{\"tightenco/jigsaw\":\"^1\"}}"), ("build_/index.html", "<html>")], "Jigsaw", "build_", "static"),
            ("node", vec![("package.json", "{\"scripts\":{\"dev\":\"vite\"}}"), ("index.html", "<html>")], "Node.js", ".", "node"),
            ("static", vec![("index.html", "<html>")], "Static HTML", ".", "static"),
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
            &[
                ("public/index.php", "<?php"),
                ("web/index.php", "<?php"),
            ],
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
            &[("composer.json", "{\"require\":{\"laravel/framework\":\"^12\"}}"), ("artisan", "")],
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

        let site = Site {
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
            share: false,
            share_url: None,
            laravel_boost: false,
            worktrees: vec![],
            proxies: vec![],
        };

        save(&data, &[site.clone()]).expect("save");
        assert_eq!(load(&data), vec![site]);
        let _ = fs::remove_dir_all(&data);
    }
}
