//! The background server as its own process: `lair serve` runs the web
//! server without the app's window, and `lair daemon …` manages its systemd
//! user unit, so sites keep being served with the app closed.
//!
//! The unit is a *user* one: the server listens on the HTTP/HTTPS ports from
//! the settings (unprivileged ones by default), so no system service is needed
//! for that.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use crate::{binaries::shims, debugger, exec, server, settings, sites};

/// The systemd user unit.
const UNIT: &str = "laird";

/// Handles `lair serve` and `lair daemon …` when called with them: `None`
/// when this isn't one, so the app starts normally.
pub fn from_args(args: &[String]) -> Option<i32> {
    match args.first().map(String::as_str) {
        Some("serve") => Some(match serve() {
            Ok(()) => 0,
            Err(error) => {
                eprintln!("lair: {error}");
                1
            }
        }),
        Some("daemon") => Some(daemon_command(args.get(1).map(String::as_str))),
        _ => None,
    }
}

/// Runs the web server until SIGINT/SIGTERM: what the systemd unit starts.
fn serve() -> Result<(), String> {
    let runtime = tokio::runtime::Runtime::new().map_err(|error| error.to_string())?;
    runtime.block_on(serve_until_stopped())
}

async fn serve_until_stopped() -> Result<(), String> {
    let data_dir = exec::data_dir()?;
    let settings = settings::load(&data_dir);
    let sites = sites::load(&data_dir);

    let debug = debugger::load(&data_dir);
    let domain = settings.domain.clone();
    let tld = domain.trim_start_matches('.').to_string();
    let plan = server::plan(&data_dir, &sites, &domain, &debug)?;
    let frankenphp = shims::default_version(&data_dir, "frankenphp")
        .and_then(|version| shims::runtime_binary(&data_dir, "frankenphp", &version, "frankenphp"))
        .ok_or_else(|| "FrankenPHP is not installed: open Lair once".to_string())?;
    let modules = server::Modules::detect(&frankenphp);

    let running = server::start(server::Start {
        data_dir: &data_dir,
        routes: &plan.routes,
        frankenphp: &frankenphp,
        fpm: &plan.fpm,
        xdebug_fpm: &plan.xdebug_fpm,
        xdebug_port: plan.xdebug_port,
        dev: &plan.dev,
        reverb: &plan.reverb,
        modules,
        tld: &tld,
        ports: server::Ports {
            http: settings.http_port,
            https: settings.https_port,
        },
        privileged: true,
    })
    .await?;

    println!(
        "lair: serving {} sites on *.{} (Ctrl+C stops)",
        plan.routes.len(),
        tld
    );

    #[cfg(unix)]
    {
        let status = ApiStatus {
            sites: plan.routes.len(),
            http: settings.http_port,
            https: settings.https_port,
            dns: running.dns_port,
        };

        let api = api_listener(&data_dir)?;

        loop {
            tokio::select! {
                _ = stop_signal() => break,
                accepted = api.accept() => {
                    let Ok((mut stream, _)) = accepted else { continue };
                    if handle_api(&mut stream, &status, &running.devs).await {
                        break;
                    }
                }
            }
        }
    }
    #[cfg(not(unix))]
    stop_signal().await;

    running.stop().await;
    Ok(())
}

/// What the API reports about the running server.
struct ApiStatus {
    sites: usize,
    http: u16,
    https: u16,
    dns: u16,
}

/// The daemon's socket: the app and other tools ask it for the state.
const SOCKET: &str = "laird.sock";

#[cfg(unix)]
fn api_listener(data_dir: &Path) -> Result<tokio::net::UnixListener, String> {
    let run = data_dir.join("run");
    fs::create_dir_all(&run).map_err(|error| error.to_string())?;
    let path = run.join(SOCKET);
    let _ = fs::remove_file(&path);

    let listener = std::os::unix::net::UnixListener::bind(&path)
        .map_err(|error| format!("daemon socket: {error}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    tokio::net::UnixListener::from_std(listener).map_err(|error| error.to_string())
}

/// Answers one connection: reads a command, writes the reply. Returns
/// whether the daemon was asked to stop.
#[cfg(unix)]
async fn handle_api(
    stream: &mut tokio::net::UnixStream,
    status: &ApiStatus,
    devs: &crate::devserver::Supervisor,
) -> bool {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let mut line = String::new();
    if BufReader::new(&mut *stream).read_line(&mut line).await.is_err() {
        return false;
    }
    let command: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
    let (reply, stop) = answer(&command, status, devs);
    let _ = stream.write_all(format!("{reply}\n").as_bytes()).await;
    stop
}

/// Answers one API command: the JSON reply and whether it asks to stop.
fn answer(
    command: &serde_json::Value,
    status: &ApiStatus,
    devs: &crate::devserver::Supervisor,
) -> (serde_json::Value, bool) {
    match command
        .get("command")
        .and_then(|command| command.as_str())
        .unwrap_or_default()
    {
        "status" => (
            serde_json::json!({
                "running": true,
                "sites": status.sites,
                "httpPort": status.http,
                "httpsPort": status.https,
                "dnsPort": status.dns,
                "devServers": devs.running_sites(),
            }),
            false,
        ),
        "stop" => (serde_json::json!({ "stopping": true }), true),
        other => (
            serde_json::json!({ "error": format!("unknown command {other:?}") }),
            false,
        ),
    }
}

/// Waits for Ctrl+C, or SIGTERM from systemd.
async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};

        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }

    let _ = tokio::signal::ctrl_c().await;
}

fn daemon_command(sub: Option<&str>) -> i32 {
    let result = match sub {
        Some("install") => install_unit(),
        Some("uninstall") => uninstall_unit(),
        Some("start") => systemctl(&["start", UNIT]),
        Some("stop") => systemctl(&["stop", UNIT]),
        Some("status") => status(),
        _ => {
            eprintln!("usage: lair daemon install|uninstall|start|stop|status");
            return 2;
        }
    };

    match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("lair: {error}");
            1
        }
    }
}

/// The unit file: Lair's server started at login, restarted when it fails.
fn unit_file(exe: &Path) -> String {
    let quoted = format!("\"{}\"", exe.display().to_string().replace('\\', "\\\\").replace('"', "\\\""));

    format!(
        "[Unit]\nDescription=Lair local development server\nAfter=network.target\n\n[Service]\nExecStart={quoted} serve\nRestart=always\nRestartSec=2\n\n[Install]\nWantedBy=default.target\n"
    )
}

fn unit_dir() -> Result<PathBuf, String> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config"))
        })
        .ok_or_else(|| "could not resolve the config directory".to_string())?;

    Ok(config.join("systemd").join("user"))
}

fn install_unit() -> Result<(), String> {
    let exe = shims::executable()?;
    let dir = unit_dir()?;
    fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    fs::write(dir.join(format!("{UNIT}.service")), unit_file(&exe))
        .map_err(|error| error.to_string())?;

    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--now", UNIT])?;
    println!("lair: the background daemon is installed and runs at login");
    Ok(())
}

fn uninstall_unit() -> Result<(), String> {
    let _ = systemctl(&["disable", "--now", UNIT]);

    let file = unit_dir()?.join(format!("{UNIT}.service"));
    match fs::remove_file(&file) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            return Err(error.to_string());
        }
        _ => {}
    }

    systemctl(&["daemon-reload"])?;
    println!("lair: the background daemon is removed");
    Ok(())
}

fn status() -> Result<(), String> {
    // The running daemon answers for itself when it can.
    if let Some(reply) = status_via_socket() {
        println!("{reply}");
        return Ok(());
    }

    let output = Command::new("systemctl")
        .args(["--user", "is-active", UNIT])
        .output()
        .map_err(|error| format!("systemctl: {error}"))?;
    let state = String::from_utf8_lossy(&output.stdout).trim().to_string();
    println!("lair daemon: {}", if state.is_empty() { "not installed" } else { &state });
    Ok(())
}

/// The running daemon's own answer, when its socket answers.
#[cfg(unix)]
pub(crate) fn status_via_socket() -> Option<String> {
    use std::io::{BufRead, BufReader, Write};

    let data_dir = exec::data_dir().ok()?;
    let mut stream =
        std::os::unix::net::UnixStream::connect(data_dir.join("run").join(SOCKET)).ok()?;
    stream.write_all(b"{\"command\":\"status\"}\n").ok()?;

    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).ok()?;
    (!line.trim().is_empty()).then(|| line.trim().to_string())
}

#[cfg(not(unix))]
pub(crate) fn status_via_socket() -> Option<String> {
    None
}

/// Whether the background daemon runs, so the app doesn't start a second server.
pub fn active() -> bool {
    Command::new("systemctl")
        .args(["--user", "is-active", "--quiet", UNIT])
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn systemctl(args: &[&str]) -> Result<(), String> {
    let output = Command::new("systemctl")
        .arg("--user")
        .args(args)
        .output()
        .map_err(|error| format!("systemctl: {error}"))?;

    if !output.status.success() {
        return Err(format!(
            "systemctl {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unit_runs_serve_and_restarts() {
        let unit = unit_file(Path::new("/opt/lair/lair"));
        assert!(unit.contains("ExecStart=\"/opt/lair/lair\" serve"));
        assert!(unit.contains("Restart=always"));
        assert!(unit.contains("WantedBy=default.target"));
    }

    #[test]
    fn a_path_with_spaces_is_quoted() {
        let unit = unit_file(Path::new("/home/me/my apps/lair"));
        assert!(unit.contains("ExecStart=\"/home/me/my apps/lair\" serve"));
    }

    #[test]
    fn api_answers_status_and_stop() {
        let status = ApiStatus {
            sites: 3,
            http: 8080,
            https: 8443,
            dns: 53535,
        };
        let devs = crate::devserver::Supervisor::new(Vec::new());

        let (reply, stop) = answer(&serde_json::json!({"command": "status"}), &status, &devs);
        assert_eq!(reply["running"], true);
        assert_eq!(reply["sites"], 3);
        assert_eq!(reply["httpPort"], 8080);
        assert_eq!(reply["httpsPort"], 8443);
        assert_eq!(reply["dnsPort"], 53535);
        assert_eq!(reply["devServers"], serde_json::json!([]));
        assert!(!stop);

        let (reply, stop) = answer(&serde_json::json!({"command": "stop"}), &status, &devs);
        assert_eq!(reply["stopping"], true);
        assert!(stop);

        let (reply, stop) = answer(&serde_json::json!({"command": "nope"}), &status, &devs);
        assert!(reply["error"].as_str().unwrap().contains("nope"));
        assert!(!stop);

        let (reply, _) = answer(&serde_json::json!({}), &status, &devs);
        assert!(reply["error"].is_string());
    }
}
