//! The Node.js sites' dev servers, as Flock runs them: the project's dev
//! script on a loopback port its name hashes to, with Vite's allowed hosts and
//! Flock's CA in the environment, and Caddy reverse-proxying the site to it.
//!
//! They start with the web server and stop with it. Flock instead wakes one on
//! the first request and lets it sleep when idle, which needs its own Caddy
//! module (the wake handler) that a stock FrankenPHP build can't load.

use std::{
    collections::{BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use crate::{binaries::shims, sites};

/// The loopback ports dev servers get: the one the site's name hashes to
/// while it's free, from this range.
const FIRST_PORT: u16 = 22000;
const PORTS: u16 = 1000;

/// One dev server to run.
#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub site: String,
    pub dir: PathBuf,
    pub command: String,
    pub env: Vec<(String, String)>,
    pub log: PathBuf,
    pub port: u16,
}

/// The dev servers of the sites: started eagerly, or one at a time by the
/// `lair_wake` handler when the Caddy build has it.
pub struct Supervisor {
    specs: Vec<Spec>,
    children: Mutex<HashMap<String, tokio::process::Child>>,
    /// When each site's dev server was last asked for (see [`Self::sleep_idle`]).
    active: Mutex<HashMap<String, Instant>>,
}

impl Supervisor {
    pub fn new(specs: Vec<Spec>) -> Arc<Self> {
        Arc::new(Self {
            specs,
            children: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
        })
    }

    /// The port of a site's dev server, if it has one.
    pub fn port(&self, site: &str) -> Option<u16> {
        self.specs
            .iter()
            .find(|spec| spec.site == site)
            .map(|spec| spec.port)
    }

    /// The dev servers it was planned for, for comparing with a new plan.
    pub fn specs(&self) -> &[Spec] {
        &self.specs
    }

    /// The sites whose dev server runs (or starts).
    pub fn running_sites(&self) -> Vec<String> {
        let mut sites: Vec<String> = self.children.lock().unwrap().keys().cloned().collect();
        sites.sort();
        sites
    }

    /// Whether a site's dev server runs (or starts).
    pub fn running(&self, site: &str) -> bool {
        self.children.lock().unwrap().contains_key(site)
    }

    /// Starts every dev server: a stock Caddy can't wake them on request.
    pub fn start_all(&self) {
        for spec in &self.specs {
            self.start(&spec.site);
        }
    }

    /// Starts a site's dev server unless it runs (or starts) already, and
    /// marks it as wanted now.
    pub fn start(&self, site: &str) {
        self.active.lock().unwrap().insert(site.to_string(), Instant::now());

        let mut children = self.children.lock().unwrap();
        if children.contains_key(site) {
            return;
        }
        let Some(spec) = self.specs.iter().find(|spec| spec.site == site) else {
            return;
        };
        match spawn(spec) {
            Ok(child) => {
                children.insert(site.to_string(), child);
            }
            Err(error) => eprintln!("lair: {error}"),
        }
    }

    /// Stops the dev servers no request has used for `idle`: a tab's hot
    /// reload keeps one awake, closing it lets it sleep.
    pub fn sleep_idle(&self, idle: Duration) {
        let now = Instant::now();
        let mut active = self.active.lock().unwrap();
        let mut children = self.children.lock().unwrap();

        let sleepy: Vec<String> = children
            .keys()
            .filter(|site| {
                active
                    .get(*site)
                    .is_none_or(|last| now.duration_since(*last) > idle)
            })
            .cloned()
            .collect();

        for site in sleepy {
            if let Some(mut child) = children.remove(&site) {
                kill_tree(&mut child);
            }
            active.remove(&site);
        }
    }

    /// Whether a site's dev server accepts connections already.
    pub fn answers(&self, site: &str) -> bool {
        let Some(port) = self.port(site) else {
            return false;
        };
        std::net::TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port)),
            std::time::Duration::from_millis(150),
        )
        .is_ok()
    }

    /// Stops every dev server and the tree under it.
    pub fn stop_all(&self) {
        let children: Vec<_> = self
            .children
            .lock()
            .unwrap()
            .drain()
            .map(|(_, child)| child)
            .collect();

        for mut child in children {
            kill_tree(&mut child);
        }
    }

    /// Kills the children without waiting, for the app's exit.
    pub fn kill_now(&self) {
        for child in self.children.lock().unwrap().values_mut() {
            kill_tree(child);
        }
    }
}

/// Starts a dev server with its output in its log, in its own process group
/// so the whole tree (npm and the server it runs) stops with it.
fn spawn(spec: &Spec) -> Result<tokio::process::Child, String> {
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&spec.log)
        .map_err(|error| format!("dev server {}: {error}", spec.site))?;
    let stderr = log
        .try_clone()
        .map_err(|error| format!("dev server {}: {error}", spec.site))?;

    #[cfg(unix)]
    let mut command = {
        use std::os::unix::process::CommandExt;
        let mut command = std::process::Command::new("/bin/sh");
        command.arg("-c").arg(&spec.command);
        command.process_group(0);
        command
    };
    #[cfg(not(unix))]
    let mut command = {
        let mut command = std::process::Command::new("cmd");
        command.args(["/C", &spec.command]);
        command
    };

    command
        .current_dir(&spec.dir)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::from(log))
        .stderr(std::process::Stdio::from(stderr))
        .envs(spec.env.iter().map(|(key, value)| (key, value)));

    tokio::process::Command::from(command)
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("dev server {}: {error}", spec.site))
}

/// Stops a dev server and the tree under it: npm's child holds the port, and
/// the server spawns it in its own process group (see [`spawn`]).
fn kill_tree(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // Signal the child's process group directly. Spawning `kill -TERM
        // -PID` is not safe: procps before 4.0 parses the negative pid as an
        // option and can end up signaling the caller's own process group
        // (which in CI kills the runner).
        unsafe {
            let _ = libc::killpg(pid as libc::pid_t, libc::SIGTERM);
        }
    }

    let _ = child.start_kill();
}

/// How long a dev server may go unused before it sleeps, as Flock's do: no
/// request and no open connection (a tab's hot reload keeps it awake).
const DEV_IDLE: Duration = Duration::from_secs(30 * 60);

/// Serves the wake socket the `lair_wake` handler talks to: each request
/// starts the site's dev server and answers its port and state. Returns the
/// task and the switch that stops it.
#[cfg(unix)]
pub fn serve_wake(
    data_dir: &Path,
    devs: Arc<Supervisor>,
) -> Result<
    (
        tokio::task::JoinHandle<()>,
        tokio::sync::watch::Sender<bool>,
    ),
    String,
> {
    let run = data_dir.join("run");
    fs::create_dir_all(&run).map_err(|error| error.to_string())?;
    let path = run.join("wake.sock");
    let _ = fs::remove_file(&path);

    let listener = std::os::unix::net::UnixListener::bind(&path)
        .map_err(|error| format!("wake socket: {error}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    let listener =
        tokio::net::UnixListener::from_std(listener).map_err(|error| error.to_string())?;

    let (stop, mut stop_rx) = tokio::sync::watch::channel(false);

    let handle = tokio::spawn(async move {
        // Every minute, the dev servers nothing used go back to sleep.
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

        loop {
            tokio::select! {
                changed = stop_rx.changed() => {
                    if changed.is_err() || *stop_rx.borrow() {
                        break;
                    }
                }
                _ = tick.tick() => devs.sleep_idle(DEV_IDLE),
                accepted = listener.accept() => {
                    let Ok((mut stream, _)) = accepted else { continue };
                    let devs = devs.clone();

                    tokio::spawn(async move {
                        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

                        let mut line = String::new();
                        if BufReader::new(&mut stream).read_line(&mut line).await.is_err() {
                            return;
                        }
                        let Ok(message) = serde_json::from_str::<serde_json::Value>(&line) else {
                            return;
                        };
                        let Some(site) = message.get("site").and_then(|site| site.as_str()) else {
                            return;
                        };

                        devs.start(site);
                        let state = if devs.answers(site) { "running" } else { "starting" };
                        let reply = format!(
                            "{{\"port\":{},\"state\":\"{state}\"}}\n",
                            devs.port(site).unwrap_or(0)
                        );
                        let _ = stream.write_all(reply.as_bytes()).await;
                    });
                }
            }
        }
    });

    Ok((handle, stop))
}

/// The dev script of the project's package.json, "" when it has none.
pub fn dev_script(dir: &Path) -> String {
    let Ok(text) = fs::read_to_string(dir.join("package.json")) else {
        return String::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return String::new();
    };

    json.get("scripts")
        .and_then(|scripts| scripts.get("dev"))
        .and_then(|dev| dev.as_str())
        .unwrap_or_default()
        .to_string()
}

/// The port a site's name hashes to (FNV-1a, like Flock): the same site keeps
/// its port across restarts without storing it.
pub fn preferred_port(site: &str) -> u16 {
    let mut hash: u32 = 0x811c_9dc5;
    for byte in site.as_bytes() {
        hash ^= u32::from(*byte);
        hash = hash.wrapping_mul(0x0100_0193);
    }

    FIRST_PORT + (hash % u32::from(PORTS)) as u16
}

/// A free port for the site: its preferred one while free, else the first
/// free one from there. `taken` keeps the ports of the sites handled before.
pub fn port(site: &str, taken: &mut BTreeSet<u16>) -> u16 {
    let start = preferred_port(site);

    for offset in 0..PORTS {
        let candidate = FIRST_PORT + (start - FIRST_PORT + offset) % PORTS;
        if taken.contains(&candidate) {
            continue;
        }
        if std::net::TcpListener::bind(("127.0.0.1", candidate)).is_ok() {
            taken.insert(candidate);
            return candidate;
        }
    }

    taken.insert(start);
    start
}

/// Whether a dev script runs Next.js's dev server.
fn next_dev(script: &str) -> bool {
    let tokens: Vec<&str> = script
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '('))
        .filter(|token| !token.is_empty())
        .collect();

    tokens.windows(2).any(|pair| pair == ["next", "dev"])
}

/// The command: npm's dev script told the port; Next.js's dev server also
/// gets loopback, since it listens on every interface otherwise.
pub fn command(dir: &Path, port: u16) -> Option<String> {
    let script = dev_script(dir);
    if script.is_empty() {
        return None;
    }

    let mut shell = format!("npm run dev -- --port {port}");
    if next_dev(&script) {
        shell.push_str(" --hostname 127.0.0.1");
    }

    Some(shell)
}

/// The environment: the site's Node.js first on PATH (npm needs it), Vite's
/// allowed hosts for the site's domain, the port, and Flock's CA for HTTPS
/// requests the app makes to other sites.
pub fn env(data_dir: &Path, node_version: &str, domain: &str, port: u16) -> Vec<(String, String)> {
    let mut env = Vec::new();

    if let Some(node) = shims::runtime_binary(data_dir, "node", node_version, "node") {
        if let Some(dir) = node.parent() {
            let path = match std::env::var("PATH") {
                Ok(current) => format!("{}:{current}", dir.display()),
                Err(_) => dir.display().to_string(),
            };
            env.push(("PATH".to_string(), path));
        }
    }

    env.push((
        "__VITE_ADDITIONAL_SERVER_ALLOWED_HOSTS".to_string(),
        format!(".{domain}"),
    ));
    env.push(("PORT".to_string(), port.to_string()));

    let ca = data_dir.join("certs").join("ca.crt");
    if ca.exists() {
        env.push(("NODE_EXTRA_CA_CERTS".to_string(), ca.display().to_string()));
    }

    env
}

/// One spec per Node.js site with a dev script, in site order. The web server
/// proxies each site to its port.
pub fn specs(data_dir: &Path, sites: &[sites::Site]) -> Vec<Spec> {
    let node = shims::default_version(data_dir, "node").unwrap_or_default();
    let mut taken = BTreeSet::new();
    let mut specs = Vec::new();

    for site in sites {
        if site.kind != "node" {
            continue;
        }

        let dir = PathBuf::from(&site.path);
        if dev_script(&dir).is_empty() {
            continue;
        }

        let port = port(&site.name, &mut taken);
        let Some(command) = command(&dir, port) else {
            continue;
        };

        specs.push(Spec {
            site: site.name.clone(),
            dir,
            command,
            env: env(data_dir, &node, &site.address, port),
            log: data_dir.join("server").join(format!("dev-{}.log", site.name)),
            port,
        });
    }

    specs
}

/// The wake socket is only served on Unix (the app's server is Linux).
#[cfg(not(unix))]
pub fn serve_wake(
    _data_dir: &Path,
    _devs: Arc<Supervisor>,
) -> Result<
    (
        tokio::task::JoinHandle<()>,
        tokio::sync::watch::Sender<bool>,
    ),
    String,
> {
    Err("the wake socket is not supported on this platform".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("lair-devserver-test-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch");
        dir
    }

    #[test]
    fn reads_the_dev_script() {
        let dir = scratch("script");
        assert_eq!(dev_script(&dir), "", "no package.json");

        fs::write(
            dir.join("package.json"),
            r#"{"scripts": {"dev": "vite", "build": "vite build"}}"#,
        )
        .expect("package.json");
        assert_eq!(dev_script(&dir), "vite");

        fs::write(dir.join("package.json"), "{not json").expect("package.json");
        assert_eq!(dev_script(&dir), "", "malformed package.json");

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn the_command_gets_the_port_and_next_gets_loopback() {
        let dir = scratch("command");
        fs::write(dir.join("package.json"), r#"{"scripts": {"dev": "vite"}}"#).expect("json");
        assert_eq!(
            command(&dir, 22123).as_deref(),
            Some("npm run dev -- --port 22123")
        );

        fs::write(
            dir.join("package.json"),
            r#"{"scripts": {"dev": "next dev --turbopack"}}"#,
        )
        .expect("json");
        assert_eq!(
            command(&dir, 22123).as_deref(),
            Some("npm run dev -- --port 22123 --hostname 127.0.0.1")
        );

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn next_dev_is_found_only_as_a_command() {
        assert!(next_dev("next dev"));
        assert!(next_dev("next dev --turbopack"));
        assert!(next_dev("FOO=1 next   dev"));
        assert!(next_dev("vite && next dev"));
        assert!(!next_dev("next-dev-server"));
        assert!(!next_dev("my-next dev"));
    }

    #[test]
    fn the_preferred_port_is_stable_and_the_next_free_one_wins_ties() {
        let a = preferred_port("acme");
        assert_eq!(a, preferred_port("acme"), "stable across calls");
        assert!((FIRST_PORT..FIRST_PORT + PORTS).contains(&a));

        let mut taken = BTreeSet::new();
        let first = port("acme", &mut taken);
        let second = port("acme", &mut taken);
        assert_ne!(first, second, "a taken port moves the next site");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn an_idle_dev_server_sleeps() {
        let data = scratch("idle");
        let spec = Spec {
            site: "acme".to_string(),
            dir: data.clone(),
            command: "sleep 30".to_string(),
            env: Vec::new(),
            log: data.join("dev.log"),
            port: 0,
        };
        let devs = Supervisor::new(vec![spec]);

        devs.start("acme");
        assert!(devs.running("acme"));

        // Just used: it stays.
        devs.sleep_idle(Duration::from_secs(3600));
        assert!(devs.running("acme"));

        // Idle: it stops.
        devs.sleep_idle(Duration::ZERO);
        assert!(!devs.running("acme"));

        let _ = fs::remove_dir_all(data);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn the_wake_socket_starts_the_site_and_answers_its_state() {
        let data = scratch("wake");
        let spec = Spec {
            site: "acme".to_string(),
            dir: data.clone(),
            command: "sleep 30".to_string(),
            env: Vec::new(),
            log: data.join("dev.log"),
            port: 0,
        };
        let devs = Supervisor::new(vec![spec]);
        let (task, stop) = serve_wake(&data, devs.clone()).expect("wake socket");

        let mut client = tokio::net::UnixStream::connect(data.join("run").join("wake.sock"))
            .await
            .expect("connect");

        use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

        client
            .write_all(b"{\"site\":\"acme\"}\n")
            .await
            .expect("write");
        let mut line = String::new();
        BufReader::new(&mut client)
            .read_line(&mut line)
            .await
            .expect("read");

        let reply: serde_json::Value = serde_json::from_str(&line).expect("json");
        assert_eq!(reply["state"], "starting", "port 0 never answers");
        assert_eq!(reply["port"], 0);

        let _ = stop.send(true);
        task.abort();
        devs.stop_all();
        let _ = fs::remove_dir_all(data);
    }

    #[test]
    fn the_environment_carries_the_hosts_the_port_and_the_ca() {
        let data = scratch("env");
        fs::create_dir_all(data.join("certs")).expect("certs");
        fs::write(data.join("certs").join("ca.crt"), "").expect("ca");

        let env = env(&data, "26.15.0", "acme.test", 22123);
        let value = |key: &str| {
            env.iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        };

        assert_eq!(
            value("__VITE_ADDITIONAL_SERVER_ALLOWED_HOSTS").as_deref(),
            Some(".acme.test")
        );
        assert_eq!(value("PORT").as_deref(), Some("22123"));
        assert!(value("NODE_EXTRA_CA_CERTS").unwrap().ends_with("certs/ca.crt"));

        let _ = fs::remove_dir_all(data);
    }
}
