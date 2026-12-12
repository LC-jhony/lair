use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicU32, Ordering},
    },
};

use regex::Regex;
use serde::{Deserialize, Serialize};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    sync::Mutex as AsyncMutex,
    task::AbortHandle,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Breakpoint {
    pub id: String,
    pub file: String,
    pub line: u32,
    pub enabled: bool,
}

impl Default for Breakpoint {
    fn default() -> Self {
        Self {
            id: String::new(),
            file: String::new(),
            line: 0,
            enabled: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DebuggerState {
    pub enabled: bool,
    pub ide: String,
    pub port: u16,
    pub breakpoints: Vec<Breakpoint>,
}

impl Default for DebuggerState {
    fn default() -> Self {
        Self {
            enabled: false,
            ide: "PhpStorm".to_string(),
            port: 9003,
            breakpoints: Vec::new(),
        }
    }
}

pub fn file(data_dir: &Path) -> PathBuf {
    data_dir.join("debugger.json")
}

pub fn load(data_dir: &Path) -> DebuggerState {
    fs::read_to_string(file(data_dir))
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save(data_dir: &Path, state: &DebuggerState) -> Result<(), String> {
    fs::create_dir_all(data_dir).map_err(|error| error.to_string())?;
    let json = serde_json::to_vec_pretty(state).map_err(|error| error.to_string())?;
    let tmp = file(data_dir).with_extension("json.tmp");
    fs::write(&tmp, json).map_err(|error| error.to_string())?;
    fs::rename(&tmp, file(data_dir)).map_err(|error| error.to_string())
}

fn has_xdebug(dir: &Path, depth: usize) -> bool {
    if depth == 0 {
        return false;
    }

    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };

    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.starts_with("xdebug."))
                .unwrap_or(false)
        {
            return true;
        }
        if path.is_dir() && has_xdebug(&path, depth - 1) {
            return true;
        }
    }

    false
}

/// Installed PHP versions whose package ships Xdebug.
pub fn xdebug_versions(data_dir: &Path) -> Vec<String> {
    let dir = data_dir.join("runtimes").join("php");
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut versions: Vec<String> = entries
        .flatten()
        .filter(|entry| entry.path().is_dir() && has_xdebug(&entry.path(), 4))
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .collect();
    versions.sort();
    versions
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionView {
    pub id: String,
    pub file: String,
    pub status: String,
    pub line: u32,
}

#[derive(Clone)]
pub struct SessionHandle {
    pub id: String,
    pub file: String,
    status: Arc<Mutex<String>>,
    line: Arc<Mutex<u32>>,
    writer: Arc<AsyncMutex<tokio::net::tcp::OwnedWriteHalf>>,
    transaction: Arc<AtomicU32>,
}

impl SessionHandle {
    pub fn view(&self) -> SessionView {
        SessionView {
            id: self.id.clone(),
            file: self.file.clone(),
            status: self.status.lock().map(|s| s.clone()).unwrap_or_default(),
            line: self.line.lock().map(|l| *l).unwrap_or(0),
        }
    }

    /// Sends one DBGp command (run, step_into, step_over, step_out, stop).
    pub async fn command(&self, name: &str) -> Result<(), String> {
        let id = self.transaction.fetch_add(1, Ordering::Relaxed) + 1;
        let mut writer = self.writer.lock().await;
        writer
            .write_all(format!("{name} -i {id}\u{0}").as_bytes())
            .await
            .map_err(|error| error.to_string())
    }
}

/// The Xdebug listener and the sessions attached to it.
#[derive(Default)]
pub struct DebugSpace {
    sessions: Mutex<Vec<SessionHandle>>,
    listener: Mutex<Option<(String, AbortHandle)>>,
}

impl DebugSpace {
    pub fn listening(&self) -> Option<String> {
        self.listener
            .lock()
            .ok()?
            .as_ref()
            .map(|(addr, _)| addr.clone())
    }

    pub fn stop_listening(&self) {
        if let Ok(mut slot) = self.listener.lock() {
            if let Some((_, abort)) = slot.take() {
                abort.abort();
            }
        }
    }

    pub fn sessions(&self) -> Vec<SessionView> {
        self.sessions
            .lock()
            .map(|sessions| sessions.iter().map(SessionHandle::view).collect())
            .unwrap_or_default()
    }

    pub fn find(&self, id: &str) -> Option<SessionHandle> {
        self.sessions
            .lock()
            .ok()?
            .iter()
            .find(|session| session.id == id)
            .cloned()
    }
}

static STATUS: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r#"status="([^"]+)""#).expect("status regex"));
static LINE: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r#"lineno="(\d+)""#).expect("line regex"));

/// Binds the DBGp port Xdebug connects to and applies the saved breakpoints
/// to every session.
pub async fn listen(
    space: &Arc<DebugSpace>,
    port: u16,
    breakpoints: Vec<Breakpoint>,
) -> Result<String, String> {
    if space.listening().is_some() {
        return Err("already listening".to_string());
    }

    let listener = TcpListener::bind(("127.0.0.1", port))
        .await
        .map_err(|error| format!("cannot listen on {port}: {error}"))?;
    let addr = listener
        .local_addr()
        .map_err(|error| error.to_string())?
        .to_string();
    let shared = space.clone();

    let task = tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let space = shared.clone();
            let breakpoints = breakpoints.clone();
            tokio::spawn(async move {
                let _ = attach(space, stream, breakpoints).await;
            });
        }
    });

    if let Ok(mut slot) = space.listener.lock() {
        *slot = Some((addr.clone(), task.abort_handle()));
    }

    Ok(addr)
}

async fn attach(
    space: Arc<DebugSpace>,
    stream: TcpStream,
    breakpoints: Vec<Breakpoint>,
) -> Result<(), String> {
    let (read, write) = stream.into_split();
    let mut reader = tokio::io::BufReader::new(read);

    // The init packet names the file Xdebug is debugging, null-terminated.
    let mut init = Vec::new();
    loop {
        let mut byte = [0u8; 1];
        if reader.read_exact(&mut byte).await.is_err() {
            return Ok(());
        }
        if byte[0] == 0 {
            break;
        }
        init.push(byte[0]);
        if init.len() > 8192 {
            break;
        }
    }

    let file = String::from_utf8_lossy(&init)
        .trim_start_matches("file://")
        .to_string();
    let session = SessionHandle {
        id: format!("session-{}", chrono::Utc::now().timestamp_millis()),
        file,
        status: Arc::new(Mutex::new("starting".to_string())),
        line: Arc::new(Mutex::new(0)),
        writer: Arc::new(AsyncMutex::new(write)),
        transaction: Arc::new(AtomicU32::new(0)),
    };

    if let Ok(mut sessions) = space.sessions.lock() {
        sessions.push(session.clone());
    }

    for breakpoint in breakpoints.iter().filter(|entry| entry.enabled) {
        let id = session.transaction.fetch_add(1, Ordering::Relaxed) + 1;
        let command = format!(
            "breakpoint_set -i {id} -t line -f file://{} -n {}\u{0}",
            breakpoint.file, breakpoint.line
        );

        if session
            .writer
            .lock()
            .await
            .write_all(command.as_bytes())
            .await
            .is_err()
        {
            break;
        }
    }

    loop {
        let mut packet = Vec::new();
        loop {
            let mut byte = [0u8; 1];
            if reader.read_exact(&mut byte).await.is_err() {
                break;
            }
            if byte[0] == 0 {
                break;
            }
            packet.push(byte[0]);
        }

        if packet.is_empty() {
            break;
        }

        let text = String::from_utf8_lossy(&packet);

        if let Some(caps) = STATUS.captures(&text) {
            if let Ok(mut status) = session.status.lock() {
                *status = caps[1].to_string();
            }
        }

        if let Some(caps) = LINE.captures(&text) {
            if let Ok(mut line) = session.line.lock() {
                *line = caps[1].parse().unwrap_or(0);
            }
        }
    }

    if let Ok(mut sessions) = space.sessions.lock() {
        sessions.retain(|entry| entry.id != session.id);
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_round_trips() {
        let data = std::env::temp_dir().join("lair-debugger-test");
        let _ = fs::remove_dir_all(&data);

        let state = DebuggerState {
            enabled: true,
            port: 9003,
            breakpoints: vec![Breakpoint {
                id: "bp-1".into(),
                file: "app/Models/User.php".into(),
                line: 42,
                enabled: true,
            }],
            ..DebuggerState::default()
        };

        save(&data, &state).expect("save");
        assert_eq!(load(&data), state);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn finds_xdebug_in_installed_php() {
        let data = std::env::temp_dir().join("lair-xdebug-test");
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(data.join("runtimes/php/8.5.13/ext")).unwrap();
        fs::create_dir_all(data.join("runtimes/php/8.4.28/bin")).unwrap();
        fs::write(data.join("runtimes/php/8.5.13/ext/xdebug.so"), "").unwrap();

        assert_eq!(xdebug_versions(&data), vec!["8.5.13".to_string()]);
        let _ = fs::remove_dir_all(&data);
    }

    #[test]
    fn accepts_a_dbgp_session_and_applies_breakpoints() {
        let runtime = tokio::runtime::Runtime::new().unwrap();

        runtime.block_on(async {
            let space = Arc::new(DebugSpace::default());
            let breakpoints = vec![Breakpoint {
                id: "bp-1".into(),
                file: "/app/x.php".into(),
                line: 10,
                enabled: true,
            }];
            let addr = listen(&space, 0, breakpoints).await.expect("listen");
            let mut client = TcpStream::connect(&addr).await.expect("connect");

            // Xdebug announces the file it debugs, null-terminated.
            client.write_all(b"file:///app/x.php\x00").await.unwrap();

            // Lair applies the saved breakpoint first.
            let mut buffer = [0u8; 1024];
            let read = client.read(&mut buffer).await.unwrap();
            let command = String::from_utf8_lossy(&buffer[..read]).to_string();
            assert!(command.starts_with("breakpoint_set"), "{command}");
            assert!(command.contains("file:///app/x.php"));
            assert!(command.contains("-n 10"));

            // Xdebug pauses at the breakpoint.
            client
                .write_all(
                    b"<?xml version=\"1.0\"?><response command=\"run\" status=\"break\" reason=\"ok\"><xdebug:message filename=\"file:///app/x.php\" lineno=\"12\"/></response>\x00",
                )
                .await
                .unwrap();
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;

            let sessions = space.sessions();
            assert_eq!(sessions.len(), 1);
            assert_eq!(sessions[0].file, "/app/x.php");
            assert_eq!(sessions[0].status, "break");
            assert_eq!(sessions[0].line, 12);

            // Resuming writes the DBGp command to the session.
            let handle = space.find(&sessions[0].id).expect("session");
            handle.command("run").await.expect("run");
            let read = client.read(&mut buffer).await.unwrap();
            let command = String::from_utf8_lossy(&buffer[..read]).to_string();
            assert!(command.starts_with("run -i "), "{command}");

            drop(client);
            tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            assert!(space.sessions().is_empty());
            space.stop_listening();
        });
    }
}
