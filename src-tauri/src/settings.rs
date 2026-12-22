use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// The app's global settings, kept in `<dataDir>/settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub domain: String,
    /// The web server's ports. 80/443 need privileges (setcap or root), so
    /// the defaults are unprivileged ones.
    pub http_port: u16,
    pub https_port: u16,
    pub open_at_login: bool,
    pub language: String,
    pub update_channel: String,
    pub project_folders: Vec<String>,
    /// Capture dumps and queries sent by the PHP agent; the top bar switch.
    pub capture_dumps: bool,
    /// Set once the welcome screen has been completed.
    pub setup_completed: bool,
    /// Filled by the command; never persisted.
    #[serde(skip)]
    pub data_dir: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            domain: ".test".to_string(),
            http_port: 8080,
            https_port: 8443,
            open_at_login: true,
            language: "en".to_string(),
            update_channel: "experimental".to_string(),
            project_folders: Vec::new(),
            // Capturing has always been on until the switch exists, so upgrading keeps it.
            capture_dumps: true,
            setup_completed: false,
            data_dir: String::new(),
        }
    }
}

pub fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("settings.json")
}

pub fn load(data_dir: &Path) -> Settings {
    fs::read_to_string(file(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, settings: &Settings) -> Result<(), String> {
    validate(settings)?;
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let json = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    let tmp = file(data_dir).with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|error| error.to_string())?;
    fs::rename(&tmp, file(data_dir)).map_err(|error| error.to_string())
}

pub fn validate(settings: &Settings) -> Result<(), String> {
    let domain = settings.domain.trim();

    if !domain.starts_with('.')
        || domain.len() > 32
        || !domain
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
    {
        return Err(format!(
            "invalid domain {domain:?}: it must start with a dot, like .test"
        ));
    }

    if settings.http_port == 0 || settings.https_port == 0 {
        return Err("invalid port 0".to_string());
    }

    if settings.http_port == settings.https_port {
        return Err("HTTP and HTTPS cannot share a port".to_string());
    }

    if !["stable", "beta", "experimental"].contains(&settings.update_channel.as_str()) {
        return Err(format!(
            "unknown update channel {:?} (stable, beta or experimental)",
            settings.update_channel
        ));
    }

    if settings.language.trim().is_empty() || settings.language.len() > 8 {
        return Err("invalid language".to_string());
    }

    if settings.project_folders.len() > 50 {
        return Err("too many project folders (50 at most)".to_string());
    }

    for folder in &settings.project_folders {
        if folder.trim().is_empty() {
            return Err("empty project folder".to_string());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid() {
        assert!(validate(&Settings::default()).is_ok());
    }

    #[test]
    fn round_trips_without_the_data_dir() {
        let data = std::env::temp_dir().join("lair-settings-test");
        let _ = fs::remove_dir_all(&data);

        let settings = Settings {
            domain: ".localhost".into(),
            language: "es".into(),
            update_channel: "beta".into(),
            project_folders: vec!["~/Code".into()],
            data_dir: "/should/not/persist".into(),
            ..Settings::default()
        };

        save(&data, &settings).expect("save");
        let loaded = load(&data);
        assert_eq!(loaded.domain, ".localhost");
        assert_eq!(loaded.data_dir, "", "the data dir is never persisted");
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn rejects_bad_values() {
        let bad = |patch: fn(&mut Settings)| {
            let mut settings = Settings::default();
            patch(&mut settings);
            assert!(validate(&settings).is_err());
        };

        bad(|s| s.domain = "test".into());
        bad(|s| s.http_port = 0);
        bad(|s| s.https_port = s.http_port);
        bad(|s| s.update_channel = "nightly".into());
        bad(|s| s.language = "".into());
        bad(|s| s.project_folders = vec![" ".into()]);
    }
}
