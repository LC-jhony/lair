use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

use serde::{Deserialize, Serialize};

pub const MAX_ENTRIES: usize = 500;

/// One captured dump, as the dump server or an agent appends it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Entry {
    pub id: String,
    pub time: String,
    pub label: Option<String>,
    pub site: String,
    pub group: String,
    pub method: String,
    pub uri: String,
    pub text: String,
    pub html: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DumpView {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub content: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DumpRequest {
    pub id: String,
    pub method: String,
    pub path: String,
    pub at: String,
    pub duration_ms: u64,
    pub entries: Vec<DumpView>,
}

pub fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("dumps").join("dumps.jsonl")
}

/// Dumps captured from the served sites by the prepended PHP script.
pub fn captured_file(data_dir: &Path) -> PathBuf {
    data_dir.join("dumps").join("captured.jsonl")
}

static SEQ: AtomicU64 = AtomicU64::new(0);

/// Appends one dump, capped at `MAX_ENTRIES` (the oldest are dropped).
pub fn append(data_dir: &Path, mut entry: Entry) -> Result<Entry, String> {
    if entry.time.is_empty() {
        entry.time = chrono::Utc::now().to_rfc3339();
    }

    if entry.id.is_empty() {
        entry.id = format!(
            "{}-a{:05}",
            chrono::Utc::now().timestamp_micros(),
            SEQ.fetch_add(1, Ordering::Relaxed) % 100_000
        );
    }

    let path = file(data_dir);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    let mut text = fs::read_to_string(&path).unwrap_or_default();
    let line = serde_json::to_string(&entry).map_err(|error| error.to_string())?;
    text.push_str(&line);
    text.push('\n');

    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    let kept = if lines.len() > MAX_ENTRIES {
        lines[lines.len() - MAX_ENTRIES..].join("\n") + "\n"
    } else {
        text
    };

    fs::write(&path, kept).map_err(|error| error.to_string())?;
    Ok(entry)
}

/// Stored dumps, newest first.
pub fn list(data_dir: &Path) -> Vec<Entry> {
    let mut entries: Vec<Entry> = [file(data_dir), captured_file(data_dir)]
        .iter()
        .filter_map(|path| fs::read_to_string(path).ok())
        .flat_map(|text| {
            text.lines()
                .filter(|line| !line.trim().is_empty())
                .filter_map(|line| serde_json::from_str::<Entry>(line).ok())
                .collect::<Vec<_>>()
        })
        .collect();

    // Newest first, across both stores.
    entries.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| b.id.cmp(&a.id)));
    entries.truncate(MAX_ENTRIES);
    entries
}

/// Groups the dumps by request (or CLI run) for the UI timeline.
pub fn requests(data_dir: &Path) -> Vec<DumpRequest> {
    let mut requests: Vec<DumpRequest> = Vec::new();

    for entry in list(data_dir) {
        let group = if entry.group.is_empty() {
            entry.id.clone()
        } else {
            entry.group.clone()
        };

        let view = DumpView {
            id: entry.id.clone(),
            kind: "dump".to_string(),
            label: entry
                .label
                .clone()
                .filter(|label| !label.is_empty())
                .unwrap_or_else(|| {
                    if entry.site.is_empty() {
                        "dump".to_string()
                    } else {
                        entry.site.clone()
                    }
                }),
            content: entry.text.clone(),
        };

        match requests.iter_mut().find(|request| request.id == group) {
            Some(request) => request.entries.push(view),
            None => requests.push(DumpRequest {
                id: group,
                method: if entry.method.is_empty() {
                    "CLI".to_string()
                } else {
                    entry.method.clone()
                },
                path: entry.uri.clone(),
                at: entry.time.clone(),
                duration_ms: 0,
                entries: vec![view],
            }),
        }
    }

    requests
}

pub fn clear(data_dir: &Path) -> Result<(), String> {
    for path in [file(data_dir), captured_file(data_dir)] {
        match fs::remove_file(path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appends_lists_and_groups() {
        let data = std::env::temp_dir().join("lair-dumps-test");
        let _ = fs::remove_dir_all(&data);

        let entry = |id: &str, group: &str, text: &str| Entry {
            id: id.into(),
            group: group.into(),
            method: "GET".into(),
            uri: "/users".into(),
            text: text.into(),
            ..Default::default()
        };

        append(&data, entry("1", "req-1", "first")).expect("append");
        append(&data, entry("2", "req-1", "second")).expect("append");
        append(&data, entry("3", "req-2", "third")).expect("append");

        let listed = list(&data);
        assert_eq!(listed.len(), 3);
        assert_eq!(listed[0].id, "3", "newest first");

        let requests = requests(&data);
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[1].id, "req-1");
        assert_eq!(requests[1].entries.len(), 2);

        clear(&data).expect("clear");
        assert!(list(&data).is_empty());
        let _ = fs::remove_dir_all(&data);
    }
}
