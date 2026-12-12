//! Opening Lair at login, like Flock's Linux app: a desktop entry in
//! `$XDG_CONFIG_HOME/autostart` (XDG Autostart, which GNOME and KDE follow).
//! The switch in the welcome and in General calls [`set`].

use std::{
    fs, io,
    path::PathBuf,
};

pub const APP_ID: &str = "com.jhony.lair";

fn file() -> Option<PathBuf> {
    // Only the Linux app is implemented: macOS uses a LaunchAgent and Windows
    // the registry (see Flock's login item).
    if !cfg!(target_os = "linux") {
        return None;
    }

    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
        })?;

    Some(config.join("autostart").join(format!("{APP_ID}.desktop")))
}

/// Whether the entry exists and isn't turned off by the desktop's own
/// startup settings (which may set `Hidden` instead of deleting it).
pub fn enabled() -> bool {
    file()
        .and_then(|path| fs::read_to_string(path).ok())
        .map(|entry| {
            !entry.lines().any(|line| {
                matches!(
                    line.trim(),
                    "Hidden=true" | "X-GNOME-Autostart-enabled=false"
                )
            })
        })
        .unwrap_or(false)
}

/// Creates or removes the autostart entry.
pub fn set(on: bool) -> Result<(), String> {
    let Some(file) = file() else {
        return Err("could not resolve the config directory".to_string());
    };

    if !on {
        return match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                Err(error.to_string())
            }
            _ => Ok(()),
        };
    }

    let exe = std::env::current_exe().map_err(|error| error.to_string())?;

    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }

    fs::write(&file, entry(&exe.to_string_lossy())).map_err(|error| error.to_string())
}

/// Points an existing entry at this executable, which may have moved (a
/// development build, then the installed package).
pub fn refresh() {
    if enabled() {
        let _ = set(true);
    }
}

fn entry(exe: &str) -> String {
    format!(
        "[Desktop Entry]\nType=Application\nName=Lair\nComment=Starts Lair in the background\nComment[es]=Inicia Lair en segundo plano\nExec={}\nIcon={APP_ID}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n",
        quote(exe)
    )
}

/// Quotes a path for `Exec` as the Desktop Entry spec asks: in double quotes,
/// with ", `, $ and \ escaped, the escaping backslash doubled for the
/// string-value level.
fn quote(path: &str) -> String {
    if path
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c))
    {
        return path.to_owned();
    }

    let mut quoted = String::from("\"");

    for c in path.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push_str("\\\\");
        }
        quoted.push(c);
    }

    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_paths_stay_unquoted() {
        assert!(entry("/home/a/Lair").contains("\nExec=/home/a/Lair\n"));
    }

    #[test]
    fn quotes_paths_with_spaces_and_reserved_characters() {
        assert_eq!(quote("/home/a b/lair"), "\"/home/a b/lair\"");
        assert_eq!(quote("/home/$x/lair"), "\"/home/\\\\$x/lair\"");
    }
}
