use std::{
    fs,
    io::{Error as IoError, ErrorKind},
    path::{Path, PathBuf},
};

use serde::Serialize;

use super::Error;

const DEFAULTS: [(&str, &str); 4] = [
    ("memory_limit", "512M"),
    ("max_execution_time", "60"),
    ("upload_max_filesize", "64M"),
    ("post_max_size", "64M"),
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IniSettings {
    pub path: String,
    pub directory: String,
    pub memory_limit: String,
    pub max_execution_time: String,
    pub upload_max_filesize: String,
    pub post_max_size: String,
}

fn invalid(message: String) -> Error {
    Error::Io(IoError::new(ErrorKind::InvalidInput, message))
}

fn valid_segment(value: &str) -> bool {
    !value.is_empty()
        && value != "."
        && value != ".."
        && !value.contains('/')
        && !value.contains('\\')
}

/// Folder that holds one runtime's ini: `<dataDir>/config/<kind>/<version>`.
/// It lives outside the runtime directory, so it survives reinstalls.
pub fn directory(data_dir: &Path, kind: &str, version: &str) -> Result<PathBuf, Error> {
    if !valid_segment(kind) || !valid_segment(version) {
        return Err(invalid(format!(
            "invalid runtime path segment: {kind:?} {version:?}"
        )));
    }

    Ok(data_dir.join("config").join(kind).join(version))
}

pub fn path(data_dir: &Path, kind: &str, version: &str) -> Result<PathBuf, Error> {
    Ok(directory(data_dir, kind, version)?.join("php.ini"))
}

/// Reads a runtime's ini, creating it with the global defaults when it does
/// not exist yet so the UI can always open it.
pub fn read(data_dir: &Path, kind: &str, version: &str) -> Result<IniSettings, Error> {
    let file = path(data_dir, kind, version)?;
    ensure(&file)?;
    let text = fs::read_to_string(&file)?;
    let value = |key: &str| value_of(&text, key).unwrap_or_else(|| default_of(key).to_string());

    Ok(IniSettings {
        directory: file
            .parent()
            .map(|parent| parent.display().to_string())
            .unwrap_or_default(),
        path: file.display().to_string(),
        memory_limit: value("memory_limit"),
        max_execution_time: value("max_execution_time"),
        upload_max_filesize: value("upload_max_filesize"),
        post_max_size: value("post_max_size"),
    })
}

/// Writes the global limits, raising `post_max_size` when it would be smaller
/// than the upload size (PHP would drop uploads).
pub fn write(
    data_dir: &Path,
    kind: &str,
    version: &str,
    memory_limit: &str,
    max_execution_time: &str,
    upload_max_filesize: &str,
    post_max_size: &str,
) -> Result<IniSettings, Error> {
    validate_size(memory_limit)?;
    validate_seconds(max_execution_time)?;
    validate_size(upload_max_filesize)?;
    validate_size(post_max_size)?;

    let file = path(data_dir, kind, version)?;
    ensure(&file)?;
    let mut text = fs::read_to_string(&file)?;

    let upload = upload_max_filesize.trim().to_string();
    let requested_post = post_max_size.trim().to_string();
    let post = if bytes(&requested_post) >= bytes(&upload) {
        requested_post
    } else {
        upload.clone()
    };

    text = set_value(&text, "memory_limit", memory_limit.trim());
    text = set_value(&text, "max_execution_time", max_execution_time.trim());
    text = set_value(&text, "upload_max_filesize", &upload);
    text = set_value(&text, "post_max_size", &post);
    fs::write(&file, text)?;

    read(data_dir, kind, version)
}

fn ensure(file: &Path) -> Result<(), Error> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }

    if file.exists() {
        return Ok(());
    }

    let mut text = String::from("; created by lair\n");
    for (key, value) in DEFAULTS {
        text.push_str(&format!("{key} = {value}\n"));
    }

    fs::write(file, text)?;
    Ok(())
}

fn default_of(key: &str) -> &'static str {
    DEFAULTS
        .iter()
        .find(|(name, _)| *name == key)
        .map(|(_, value)| *value)
        .unwrap_or("")
}

fn key_of(line: &str) -> Option<&str> {
    let line = line.trim();

    if line.is_empty() || line.starts_with(';') || line.starts_with('[') {
        return None;
    }

    let (key, _) = line.split_once('=')?;
    Some(key.trim())
}

fn value_of(text: &str, key: &str) -> Option<String> {
    text.lines()
        .filter(|line| key_of(line) == Some(key))
        .last()
        .and_then(|line| line.split_once('='))
        .map(|(_, value)| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

/// Rewrites the last occurrence of `key` (PHP keeps the last one) or appends
/// it, leaving comments and every other line untouched.
fn set_value(text: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let index = lines.iter().rposition(|line| key_of(line) == Some(key));

    match index {
        Some(index) => lines[index] = format!("{key} = {value}"),
        None => lines.push(format!("{key} = {value}")),
    }

    let mut out = lines.join("\n");
    out.push('\n');
    out
}

fn validate_size(value: &str) -> Result<(), Error> {
    let value = value.trim();
    let (number, unit) = match value.as_bytes().last() {
        Some(b'k' | b'K' | b'm' | b'M' | b'g' | b'G') => {
            (&value[..value.len() - 1], &value[value.len() - 1..])
        }
        _ => (value, ""),
    };

    let valid = !value.is_empty()
        && !value.contains(['\n', '\r', ';'])
        && number.parse::<i64>().map(|n| n >= -1).unwrap_or(false)
        && unit.len() <= 1;

    if valid {
        Ok(())
    } else {
        Err(invalid(format!("invalid php.ini size: {value:?}")))
    }
}

fn validate_seconds(value: &str) -> Result<(), Error> {
    let value = value.trim();
    let valid =
        !value.is_empty() && !value.contains(['\n', '\r', ';']) && value.parse::<u32>().is_ok();

    if valid {
        Ok(())
    } else {
        Err(invalid(format!(
            "invalid max_execution_time (whole seconds): {value:?}"
        )))
    }
}

fn bytes(value: &str) -> u64 {
    let value = value.trim();
    let (number, multiplier) = match value.as_bytes().last() {
        Some(b'k' | b'K') => (&value[..value.len() - 1], 1024),
        Some(b'm' | b'M') => (&value[..value.len() - 1], 1024 * 1024),
        Some(b'g' | b'G') => (&value[..value.len() - 1], 1024 * 1024 * 1024),
        _ => (value, 1),
    };

    number.parse::<i64>().unwrap_or(0).max(0) as u64 * multiplier
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lair-ini-test-{name}"));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn rewrites_the_last_occurrence_and_keeps_comments() {
        let text = "; my ini\nmemory_limit = 64M\nfoo = bar\nmemory_limit = 128M\n";
        let out = set_value(text, "memory_limit", "512M");
        assert_eq!(
            out,
            "; my ini\nmemory_limit = 64M\nfoo = bar\nmemory_limit = 512M\n"
        );
    }

    #[test]
    fn appends_a_missing_key() {
        let out = set_value("foo = bar\n", "memory_limit", "256M");
        assert_eq!(out, "foo = bar\nmemory_limit = 256M\n");
    }

    #[test]
    fn read_creates_defaults_and_write_round_trips() {
        let data = scratch("roundtrip");
        let first = read(&data, "php", "8.5.13").expect("read");
        assert_eq!(first.memory_limit, "512M");
        assert_eq!(first.max_execution_time, "60");
        assert_eq!(first.upload_max_filesize, "64M");
        assert_eq!(first.post_max_size, "64M");

        let written = write(&data, "php", "8.5.13", "1G", "120", "128M", "16M").expect("write");
        assert_eq!(written.memory_limit, "1G");
        assert_eq!(written.max_execution_time, "120");
        assert_eq!(written.upload_max_filesize, "128M");
        assert_eq!(
            written.post_max_size, "128M",
            "post_max_size raised to the upload size"
        );

        let again = read(&data, "php", "8.5.13").expect("read again");
        assert_eq!(again.memory_limit, "1G");

        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn raises_post_max_size_to_the_upload_size() {
        let data = scratch("post");
        let raised = write(&data, "php", "8.4.28", "512M", "60", "8M", "2M").expect("write");
        assert_eq!(raised.post_max_size, "8M", "raised to the upload size");

        let explicit = write(&data, "php", "8.4.28", "512M", "60", "2M", "256M").expect("write");
        assert_eq!(
            explicit.post_max_size, "256M",
            "an explicit larger value is kept"
        );
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn rejects_ini_injection_and_garbage() {
        let data = scratch("invalid");
        assert!(write(&data, "php", "8.5.13", "128M\nfoo = bar", "60", "2M", "8M").is_err());
        assert!(write(&data, "php", "8.5.13", "lots", "60", "2M", "8M").is_err());
        assert!(write(&data, "php", "8.5.13", "128M", "60s", "2M", "8M").is_err());
        assert!(write(&data, "php", "8.5.13", "128M", "-5", "2M", "8M").is_err());
        assert!(write(&data, "php", "../8.5", "128M", "60", "2M", "8M").is_err());
        assert!(write(&data, "php", "8.5.13", "128M", "60", "2M", "8M;rm").is_err());
        let _ = fs::remove_dir_all(&data);
    }
}
