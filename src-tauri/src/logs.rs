use std::{
    fs,
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::LazyLock,
};

use regex::Regex;
use serde::Serialize;

use crate::sites::Site;

const MAX_READ: u64 = 2 << 20;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub time: String,
    pub env: String,
    pub level: String,
    pub message: String,
    pub details: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub label: String,
    pub path: String,
    pub kind: String,
    pub modified: Option<String>,
}

static HEADER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\[(\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?)\] ([\w-]+)\.(\w+): ?(.*)$",
    )
    .expect("valid header regex")
});

/// Splits a Laravel log into entries, in file order (port of Flock's laravellog.Parse).
pub fn parse(text: &str) -> Vec<Entry> {
    let mut entries: Vec<Entry> = Vec::new();
    let mut current: Option<Entry> = None;
    let mut details: Vec<String> = Vec::new();

    fn flush(current: &mut Option<Entry>, details: &mut Vec<String>, entries: &mut Vec<Entry>) {
        if let Some(mut entry) = current.take() {
            entry.details = details.join("\n").trim_end_matches('\n').to_string();
            entries.push(entry);
        }
        details.clear();
    }

    for line in text.split('\n') {
        let line = line.trim_end_matches('\r');

        match HEADER.captures(line) {
            None => {
                if current.is_some() {
                    details.push(line.to_string());
                }
            }
            Some(caps) => {
                flush(&mut current, &mut details, &mut entries);
                let message = caps[4].to_string();
                let mut entry = Entry {
                    time: caps[1].to_string(),
                    env: caps[2].to_string(),
                    level: caps[3].to_lowercase(),
                    message: message.clone(),
                    details: String::new(),
                };

                // Exception context is a long JSON blob on the first line; keep the message readable.
                if let Some(index) = message.find(" {\"") {
                    entry.message = message[..index].to_string();
                    details.push(message[index + 1..].to_string());
                }

                current = Some(entry);
            }
        }
    }

    flush(&mut current, &mut details, &mut entries);
    entries
}

fn tail(path: &Path, limit: u64) -> Result<String, String> {
    let mut file = fs::File::open(path).map_err(|error| error.to_string())?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();

    if size > limit {
        file.seek(SeekFrom::Start(size - limit))
            .map_err(|error| error.to_string())?;
    }

    let mut data = Vec::new();
    file.read_to_end(&mut data)
        .map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&data).to_string())
}

fn source(kind: &str, label: String, path: &Path) -> Source {
    let modified = fs::metadata(path)
        .and_then(|meta| meta.modified())
        .ok()
        .map(|time| chrono::DateTime::<chrono::Utc>::from(time).to_rfc3339());

    Source {
        id: format!("{kind}:{}", path.display()),
        label,
        path: path.display().to_string(),
        kind: kind.to_string(),
        modified,
    }
}

fn log_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .map(|extension| extension == "log")
                    .unwrap_or(false)
        })
        .collect()
}

/// The daemon's own logs plus every registered site's Laravel logs.
pub fn sources(log_dir: &Path, sites: &[Site]) -> Vec<Source> {
    let mut sources = Vec::new();

    for path in log_files(log_dir) {
        let label = format!(
            "Lair · {}",
            path.file_name().unwrap_or_default().to_string_lossy()
        );
        sources.push(source("lair", label, &path));
    }

    for site in sites {
        for path in log_files(&PathBuf::from(&site.path).join("storage").join("logs")) {
            let label = format!(
                "{} · {}",
                site.name,
                path.file_name().unwrap_or_default().to_string_lossy()
            );
            sources.push(source("laravel", label, &path));
        }
    }

    sources.sort_by(|a, b| b.modified.cmp(&a.modified));
    sources
}

/// Whether `path` is inside `root` once both are canonicalised.
fn inside(root: &Path, path: &Path) -> bool {
    match (root.canonicalize(), path.canonicalize()) {
        (Ok(root), Ok(path)) => path.starts_with(root),
        _ => false,
    }
}

/// Reads the tail of an allowed log file: Laravel entries for site logs, one entry per
/// line for the daemon's own.
pub fn read(
    log_dir: &Path,
    sites: &[Site],
    path: &str,
    limit: usize,
) -> Result<Vec<Entry>, String> {
    let file = PathBuf::from(path);
    let site_roots: Vec<PathBuf> = sites.iter().map(|site| PathBuf::from(&site.path)).collect();
    let is_site = site_roots.iter().any(|root| inside(root, &file));

    if !is_site && !inside(log_dir, &file) {
        return Err(format!("{path} is not a lair log"));
    }

    let text = tail(&file, MAX_READ)?;

    if is_site {
        let mut entries = parse(&text);
        entries.reverse();
        if limit > 0 && entries.len() > limit {
            entries.truncate(limit);
        }
        return Ok(entries);
    }

    let mut entries: Vec<Entry> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(raw_line)
        .collect();
    entries.reverse();
    if limit > 0 && entries.len() > limit {
        entries.truncate(limit);
    }
    Ok(entries)
}

/// Truncates an allowed log file.
pub fn clear(log_dir: &Path, sites: &[Site], path: &str) -> Result<(), String> {
    let file = PathBuf::from(path);
    let site_roots: Vec<PathBuf> = sites.iter().map(|site| PathBuf::from(&site.path)).collect();
    let is_site = site_roots.iter().any(|root| inside(root, &file));

    if !is_site && !inside(log_dir, &file) {
        return Err(format!("{path} is not a lair log"));
    }

    fs::write(&file, b"").map_err(|error| error.to_string())
}

fn raw_line(line: &str) -> Entry {
    let upper = line.to_uppercase();
    let level = ["ERROR", "WARN", "INFO", "DEBUG", "TRACE"]
        .iter()
        .find(|level| upper.contains(**level))
        .map(|level| level.to_lowercase())
        .unwrap_or_else(|| "info".to_string());
    let time = line.split_whitespace().next().unwrap_or("");

    Entry {
        time: if time.contains('T') || time.starts_with('[') {
            time.trim_matches('[').to_string()
        } else {
            String::new()
        },
        env: String::new(),
        level,
        message: line.to_string(),
        details: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_laravel_entries() {
        let text = "[2026-12-09 10:00:00] production.ERROR: Boom {\"exception\":\"x\"}\n  at line 2\n[2026-12-09 10:00:01] local.INFO: Hello\n";
        let entries = parse(text);

        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].level, "error");
        assert_eq!(entries[0].message, "Boom");
        assert!(entries[0].details.contains("exception"));
        assert!(entries[0].details.contains("at line 2"));
        assert_eq!(entries[1].env, "local");
        assert_eq!(entries[1].message, "Hello");
    }

    #[test]
    fn drops_lines_before_the_first_header() {
        let entries = parse("tail of an older entry\n[2026-12-09 10:00:00] local.INFO: ok\n");
        assert_eq!(entries.len(), 1);
    }

    #[test]
    fn only_reads_allowed_paths() {
        let root = std::env::temp_dir().join("lair-logs-test");
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("logs")).unwrap();
        fs::write(
            root.join("logs/lair.log"),
            "2026-12-09T10:00:00Z INFO started\n",
        )
        .unwrap();

        let log_dir = root.join("logs");
        let entries = read(
            &log_dir,
            &[],
            log_dir.join("lair.log").to_str().unwrap(),
            10,
        )
        .expect("read");
        assert_eq!(entries.len(), 1);
        assert!(read(&log_dir, &[], "/etc/hostname", 10).is_err());
        let _ = fs::remove_dir_all(&root);
    }
}
