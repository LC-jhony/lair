//! Serves the Lair sites: one PHP-FPM master per PHP version and a Caddy front
//! (from the FrankenPHP package) that routes each site's domain to its pool,
//! with a certificate from Lair's own authority.
//!
//! It also runs a tiny DNS server for the local TLD, so every `*.test` name
//! answers 127.0.0.1: systemd-resolved is pointed at it with a drop-in, the way
//! Flock does it.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::Serialize;

pub const DNS_PORT: u16 = 53535;

/// One site as the server needs it.
pub struct Route {
    pub address: String,
    /// The site's name, for the wake handler (empty for a proxy).
    pub site: String,
    pub root: PathBuf,
    pub php_version: String,
    pub cert: PathBuf,
    pub key: PathBuf,
    /// Serve this site over HTTPS and/or HTTP.
    pub https: bool,
    pub http: bool,
    /// The Xdebug pool's socket: requests that ask for Xdebug go to it when
    /// set, and to the normal pool otherwise.
    pub xdebug: Option<PathBuf>,
    /// The upstream of a site served by its own server (a dev server or a
    /// proxy) instead of PHP: Caddy reverse-proxies to it.
    pub upstream: Option<String>,
}

#[derive(Clone, Copy)]
pub struct Ports {
    pub http: u16,
    pub https: u16,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub running: bool,
    pub http_port: u16,
    pub https_port: u16,
    pub sites: usize,
}

fn quote(value: impl AsRef<str>) -> String {
    format!("\"{}\"", value.as_ref().replace('\\', "\\\\").replace('"', "\\\""))
}

/// The FastCGI socket of a PHP version's pool.
pub fn socket(data_dir: &Path, version: &str) -> PathBuf {
    data_dir.join("run").join(format!("fpm-{version}.sock"))
}

/// The FastCGI socket of a PHP version's Xdebug pool.
pub fn xdebug_socket(data_dir: &Path, version: &str) -> PathBuf {
    data_dir.join("run").join(format!("fpm-xdebug-{version}.sock"))
}

/// The modules Lair's own Caddy build adds (`lair/caddy`): stock FrankenPHP
/// has none of them, and the configuration falls back to plain Caddy.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Modules {
    /// `tls.get_certificate.lair`: certificates issued on demand from Lair's CA.
    pub certs: bool,
    /// `http.handlers.lair_wake`: dev servers started on the first request.
    pub wake: bool,
}

impl Modules {
    /// Reads the modules of a Caddy-compatible binary (`list-modules`).
    pub fn detect(binary: &Path) -> Self {
        let Ok(output) = std::process::Command::new(binary)
            .arg("list-modules")
            .output()
        else {
            return Self::default();
        };

        let text = String::from_utf8_lossy(&output.stdout);
        let has = |name: &str| text.lines().any(|line| line.trim() == name);

        Self {
            certs: has("tls.get_certificate.lair"),
            wake: has("http.handlers.lair_wake"),
        }
    }
}

/// Requests that ask for Xdebug: the cookie the browser extensions set (and
/// Xdebug itself, after ?XDEBUG_SESSION_START) or a trigger in the query.
fn xdebug_expression() -> &'static str {
    r#"{cookie.XDEBUG_SESSION} != "" || {cookie.XDEBUG_TRIGGER} != "" || {query.XDEBUG_SESSION} != "" || {query.XDEBUG_SESSION_START} != "" || {query.XDEBUG_TRIGGER} != """#
}

/// How many subdomain levels below a site's domain (and its aliases) are
/// served, as Flock does: Caddy's `*.name` matches exactly one level, so every
/// level up to this one is listed.
const MAX_DEPTH: usize = 4;

/// The names a site answers to: its own and one wildcard per served level.
fn hosts(name: &str) -> Vec<String> {
    let mut hosts = Vec::with_capacity(MAX_DEPTH + 1);
    let mut prefix = String::new();

    for _ in 0..=MAX_DEPTH {
        hosts.push(format!("{prefix}{name}"));
        prefix.push_str("*.");
    }

    hosts
}

/// The Caddy addresses for one scheme: `https://name, https://*.name, …`.
fn addresses(scheme: &str, hosts: &[String]) -> String {
    hosts
        .iter()
        .map(|host| format!("{scheme}://{host}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The Caddyfile for the running sites: HTTPS with the site's own certificate
/// (or one issued on demand when the Caddy build has Lair's module), and HTTP
/// redirecting to it.
pub fn caddyfile(data_dir: &Path, routes: &[Route], ports: Ports, modules: Modules) -> String {
    let mut out = format!(
        "{{\n\tadmin off\n\tpersist_config off\n\tauto_https disable_certs\n\tskip_install_trust\n\torder abort first\n\thttp_port {}\n\thttps_port {}\n\tstorage file_system {}\n\tlog {{\n\t\toutput file {}\n\t\tlevel WARN\n\t}}\n}}\n\n(lair_site) {{\n\t@remote not client_ip 127.0.0.0/8 ::1\n\tabort @remote\n}}\n",
        ports.http,
        ports.https,
        quote(data_dir.join("server").join("caddy").display().to_string()),
        quote(data_dir.join("server").join("caddy.log").display().to_string()),
    );

    for route in routes {
        let socket = socket(data_dir, &route.php_version);
        let root = quote(route.root.display().to_string());
        let names = hosts(&route.address);
        let serve = serve_block(route, &socket, &root, modules);

        if route.https {
            let tls = if modules.certs {
                "\ttls {\n\t\tget_certificate lair\n\t}\n".to_string()
            } else {
                format!(
                    "\ttls {} {}\n",
                    quote(route.cert.display().to_string()),
                    quote(route.key.display().to_string())
                )
            };

            out.push_str(&format!(
                "\n{} {{\n\timport lair_site\n{serve}{tls}}}\n",
                addresses("https", &names),
            ));
        }

        if route.http {
            if route.https {
                // HTTP only redirects when the site also answers HTTPS.
                out.push_str(&format!(
                    "\n{} {{\n\timport lair_site\n\tredir https://{{host}}{{uri}} 308\n}}\n",
                    addresses("http", &names)
                ));
            } else {
                out.push_str(&format!(
                    "\n{} {{\n\timport lair_site\n{serve}}}\n",
                    addresses("http", &names),
                ));
            }
        }
    }

    out
}

/// What serves a site: its root and PHP, with the Xdebug pool for the
/// requests that ask for Xdebug, or a reverse proxy to the site's own server
/// (woken on request when the Caddy build has the handler).
fn serve_block(route: &Route, socket: &Path, root: &str, modules: Modules) -> String {
    if let Some(upstream) = &route.upstream {
        let mut block = String::new();

        if modules.wake && !route.site.is_empty() {
            block.push_str(&format!("\tlair_wake {}\n", quote(&route.site)));
        }
        // WebSocket upgrades (a dev server's hot reload) pass through.
        block.push_str(&format!("\treverse_proxy {}\n", quote(upstream)));
        return block;
    }

    let mut block = format!("\troot * {root}\n");

    match &route.xdebug {
        Some(xdebug) => block.push_str(&format!(
            "\t@xdebug expression `{}`\n\thandle @xdebug {{\n\t\tphp_fastcgi unix/{}\n\t}}\n\thandle {{\n\t\tphp_fastcgi unix/{}\n\t}}\n",
            xdebug_expression(),
            xdebug.display(),
            socket.display()
        )),
        None => block.push_str(&format!("\tphp_fastcgi unix/{}\n", socket.display())),
    }

    block.push_str("\tfile_server\n");
    block
}

/// The PHP-FPM configuration of one PHP version: a single pool for every site
/// (Caddy sets the script name per site).
pub fn fpm_config(data_dir: &Path, version: &str) -> String {
    let run = data_dir.join("run");
    let server = data_dir.join("server");
    // Captures dump()/dd() from every request into the Dumps panel.
    let prepend = server.join("dump.php");

    format!(
        "[global]\npid = {pid}\nerror_log = {log}\ndaemonize = no\n\n[lair]\nlisten = {socket}\nlisten.mode = 0600\npm = dynamic\npm.max_children = 8\npm.start_servers = 2\npm.min_spare_servers = 1\npm.max_spare_servers = 4\ncatch_workers_output = yes\nphp_admin_value[auto_prepend_file] = {prepend}\n",
        pid = run.join(format!("fpm-{version}.pid")).display(),
        log = server.join(format!("fpm-{version}.log")).display(),
        socket = socket(data_dir, version).display(),
        prepend = prepend.display(),
    )
}

/// The Xdebug pool of one PHP version: on demand, so it costs nothing until a
/// request asks for Xdebug (the Caddyfile sends those to its socket). Its ini
/// scan dir loads Xdebug; the normal pool doesn't.
pub fn fpm_xdebug_config(data_dir: &Path, version: &str) -> String {
    let run = data_dir.join("run");
    let server = data_dir.join("server");

    format!(
        "[global]\npid = {pid}\nerror_log = {log}\ndaemonize = no\n\n[lair-xdebug]\nlisten = {socket}\nlisten.mode = 0600\npm = ondemand\npm.max_children = 8\npm.process_idle_timeout = 60s\npm.max_requests = 500\ncatch_workers_output = yes\n",
        pid = run.join(format!("fpm-xdebug-{version}.pid")).display(),
        log = server.join(format!("fpm-xdebug-{version}.log")).display(),
        socket = xdebug_socket(data_dir, version).display(),
    )
}

/// The prepended PHP script: it defines dump()/dd() before Laravel's helpers
/// load, so their output is appended to the Dumps store as one JSON line per
/// request instead of being printed into the response.
fn dump_script(data_dir: &Path) -> String {
    let capture = crate::dumps::captured_file(data_dir);

    format!(
        r#"<?php
// Managed by Lair: captures dump()/dd() from web requests for the Dumps panel.
if (!function_exists('dump')) {{
    function dump(...$vars) {{
        $render = static function ($value) {{
            if (class_exists(\Symfony\Component\VarDumper\VarDumper::class)) {{
                $cloner = new \Symfony\Component\VarDumper\Cloner\VarCloner();
                $dumper = new \Symfony\Component\VarDumper\Dumper\CliDumper(null, null, ['colors' => false]);
                ob_start();
                $dumper->dump($cloner->cloneVar($value));
                return ob_get_clean();
            }}
            return var_export($value, true);
        }};
        $text = '';
        foreach ($vars as $var) {{
            $text .= $render($var) . "\n";
        }}
        $entry = json_encode([
            'id' => bin2hex(random_bytes(6)),
            'time' => gmdate('Y-m-d\TH:i:s\Z'),
            'site' => $_SERVER['HTTP_HOST'] ?? '',
            'group' => ($_SERVER['REQUEST_METHOD'] ?? 'CLI') . ' ' . ($_SERVER['REQUEST_URI'] ?? ''),
            'method' => $_SERVER['REQUEST_METHOD'] ?? '',
            'uri' => $_SERVER['REQUEST_URI'] ?? '',
            'text' => $text,
        ], JSON_UNESCAPED_SLASHES | JSON_INVALID_UTF8_SUBSTITUTE);
        $file = {capture:?};
        if (@filesize($file) > 5242880) {{
            @file_put_contents($file, '');
        }}
        @file_put_contents($file, $entry . "\n", FILE_APPEND | LOCK_EX);
        if (PHP_SAPI === 'cli') {{
            echo $text;
        }}
        return $vars[0] ?? null;
    }}
}}
if (!function_exists('dd')) {{
    function dd(...$vars) {{
        foreach ($vars as $var) {{
            dump($var);
        }}
        exit(1);
    }}
}}
"#,
        capture = capture.to_string_lossy(),
    )
}

/// Answers one DNS query: A records for names under `tld` (127.0.0.1), no
/// records for other types under it, and REFUSED for names that aren't ours.
/// `None` for something that isn't a single-question query.
pub fn answer(query: &[u8], tld: &str) -> Option<Vec<u8>> {
    if query.len() < 12 {
        return None;
    }

    let flags = u16::from_be_bytes([query[2], query[3]]);

    if flags & 0x8000 != 0 {
        return None; // already a response
    }

    if u16::from_be_bytes([query[4], query[5]]) != 1 {
        return None;
    }

    let mut index = 12;
    let mut name = String::new();

    loop {
        let length = *query.get(index)? as usize;
        index += 1;

        if length == 0 {
            break;
        }

        if length & 0xc0 != 0 {
            return None; // compression isn't valid in a question
        }

        let label = std::str::from_utf8(query.get(index..index + length)?).ok()?;
        name.push_str(&label.to_lowercase());
        name.push('.');
        index += length;
    }

    let qtype = u16::from_be_bytes([*query.get(index)?, *query.get(index + 1)?]);
    let qclass = u16::from_be_bytes([*query.get(index + 2)?, *query.get(index + 3)?]);
    let question_end = index + 4;
    let name = name.trim_end_matches('.').to_string();
    let ours = name == tld || name.ends_with(&format!(".{tld}"));
    let answers: u16 = if ours && qtype == 1 && qclass == 1 { 1 } else { 0 };

    let mut response = Vec::with_capacity(question_end + 16);
    response.extend_from_slice(&query[0..2]); // the query id

    // QR=1, AA=1, RD copied, RA=1, and REFUSED for names we don't own.
    let rd = flags & 0x0100;
    let rcode = if ours { 0u16 } else { 5 };
    response.extend_from_slice(&(0x8000u16 | 0x0400 | rd | 0x0080 | rcode).to_be_bytes());
    response.extend_from_slice(&1u16.to_be_bytes()); // questions
    response.extend_from_slice(&answers.to_be_bytes());
    response.extend_from_slice(&0u16.to_be_bytes()); // authority
    response.extend_from_slice(&0u16.to_be_bytes()); // additional
    response.extend_from_slice(&query[12..question_end]);

    if answers == 1 {
        response.extend_from_slice(&[
            0xc0, 0x0c, // the question's name
            0x00, 0x01, // A
            0x00, 0x01, // IN
            0x00, 0x00, 0x00, 0x3c, // 60 s
            0x00, 0x04, 127, 0, 0, 1,
        ]);
    }

    Some(response)
}

async fn serve_dns(
    socket: tokio::net::UdpSocket,
    tld: String,
    stop: tokio::sync::watch::Receiver<bool>,
) {
    let mut buffer = [0u8; 512];

    loop {
        if *stop.borrow() {
            break;
        }

        // A short timeout, so the task notices the stop flag without a select.
        match tokio::time::timeout(
            Duration::from_millis(500),
            socket.recv_from(&mut buffer),
        )
        .await
        {
            Err(_) => continue,
            Ok(Err(_)) => break,
            Ok(Ok((length, peer))) => {
                if let Some(response) = answer(&buffer[..length], &tld) {
                    let _ = socket.send_to(&response, peer).await;
                }
            }
        }
    }
}

/// The DNS port systemd-resolved already points at, from Lair's drop-in.
fn dns_port_from_conf(text: &str) -> Option<u16> {
    text.lines().find_map(|line| {
        line.trim()
            .strip_prefix("DNS=127.0.0.1:")
            .and_then(|port| port.trim().parse().ok())
    })
}

/// Binds the DNS server: the usual port, or the one systemd-resolved already
/// points at when something else holds 53. Keeping that port matters: a new
/// random one would make the administrator step ask for the password again.
async fn bind_dns() -> Result<tokio::net::UdpSocket, String> {
    let configured = std::fs::read_to_string("/etc/systemd/resolved.conf.d/lair.conf")
        .ok()
        .and_then(|text| dns_port_from_conf(&text));

    if let Some(port) = configured {
        if let Ok(socket) = tokio::net::UdpSocket::bind(("127.0.0.1", port)).await {
            return Ok(socket);
        }
    }

    match tokio::net::UdpSocket::bind(("127.0.0.1", DNS_PORT)).await {
        Ok(socket) => Ok(socket),
        Err(_) => tokio::net::UdpSocket::bind(("127.0.0.1", 0))
            .await
            .map_err(|error| error.to_string()),
    }
}

/// What systemd-resolved must read to send the local TLD to Lair's DNS server.
pub fn resolved_content(tld: &str, dns_port: u16) -> String {
    format!("# Managed by Lair\n[Resolve]\nDNS=127.0.0.1:{dns_port}\nDomains=~{tld}\n")
}

/// Whether SELinux is on (enforcing or permissive), as on Fedora: its policy
/// only lets systemd-resolved query DNS-labelled ports, and Lair's isn't one
/// until it is labelled.
fn selinux() -> bool {
    Path::new("/sys/fs/selinux/enforce").exists()
}

fn has_command(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|paths| {
        std::env::split_paths(&paths).any(|dir| dir.join(name).is_file())
    })
}

/// The administrator step: bind 80/443 for the web server, point the local
/// TLD at Lair's DNS server, and under SELinux label that port (dns_port_t)
/// so systemd-resolved may query it. `$1` is FrankenPHP, `$2` the resolved
/// drop-in and `$3` the DNS port.
fn privileged_script(selinux: bool) -> String {
    let mut script = String::from(
        "setcap cap_net_bind_service=+ep \"$1\" && install -D -m 644 \"$2\" /etc/systemd/resolved.conf.d/lair.conf && systemctl restart systemd-resolved",
    );

    if selinux {
        for proto in ["tcp", "udp"] {
            // -a fails when the port is labelled already (an earlier setup): -m relabels it.
            script.push_str(&format!(
                " && {{ semanage port -a -t dns_port_t -p {proto} \"$3\" 2>/dev/null || semanage port -m -t dns_port_t -p {proto} \"$3\"; }}"
            ));
        }
    }

    script
}

/// Gives the web server permission to bind 80/443 and points the local TLD at
/// Lair's DNS server, asking for the administrator password once through
/// polkit. Skips the prompt when both are already in place.
pub fn privileged(
    data_dir: &Path,
    frankenphp: &Path,
    tld: &str,
    dns_port: u16,
) -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err("the privileged setup is only implemented on Linux".to_string());
    }

    let resolved = data_dir.join("server").join("resolved.conf");
    let content = resolved_content(tld, dns_port);
    fs::create_dir_all(resolved.parent().unwrap_or(data_dir))
        .map_err(|error| error.to_string())?;
    fs::write(&resolved, &content).map_err(|error| error.to_string())?;

    let binary = frankenphp.to_string_lossy().to_string();
    let has_cap = std::process::Command::new("getcap")
        .arg(&binary)
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout).contains("cap_net_bind_service")
        })
        .unwrap_or(false);
    let resolved_ok = fs::read_to_string("/etc/systemd/resolved.conf.d/lair.conf")
        .map(|current| current == content)
        .unwrap_or(false);

    if has_cap && resolved_ok {
        return Ok(());
    }

    let selinux = selinux();
    if selinux && !has_command("semanage") {
        return Err(
            "SELinux is on, and labelling Lair's DNS port needs semanage: install policycoreutils-python-utils"
                .to_string(),
        );
    }

    let script = privileged_script(selinux);
    let status = std::process::Command::new("timeout")
        .args([
            "180",
            "pkexec",
            "sh",
            "-c",
            &script,
            "sh",
            &binary,
            &resolved.to_string_lossy(),
            &dns_port.to_string(),
        ])
        .stdin(Stdio::null())
        .status()
        .map_err(|error| format!("pkexec: {error}"))?;

    if !status.success() {
        return Err(
            "the administrator step was cancelled: ports 80/443 and the .test domain need it"
                .to_string(),
        );
    }

    Ok(())
}

/// Removes Lair's DNS drop-in and its SELinux port label, when present: the
/// uninstall's system change, alongside the certificate's.
pub fn remove_resolved() -> Result<(), String> {
    let file = "/etc/systemd/resolved.conf.d/lair.conf";
    let Ok(text) = fs::read_to_string(file) else {
        return Ok(());
    };

    let port = dns_port_from_conf(&text).unwrap_or(DNS_PORT);
    let mut script = format!("rm -f {file} && systemctl restart systemd-resolved");

    if selinux() && has_command("semanage") {
        for proto in ["tcp", "udp"] {
            script.push_str(&format!(
                "; semanage port -d -p {proto} {port} 2>/dev/null || true"
            ));
        }
    }

    let status = std::process::Command::new("timeout")
        .args(["180", "pkexec", "sh", "-c", &script])
        .stdin(Stdio::null())
        .status()
        .map_err(|error| format!("pkexec: {error}"))?;

    if !status.success() {
        return Err("the administrator step was cancelled: the DNS setup stays".to_string());
    }

    Ok(())
}

/// Waits for an FPM pool's socket, which it creates when ready.
async fn wait_socket(path: PathBuf, label: &str) -> Result<(), String> {
    let mut waited = 0;

    while !path.exists() {
        tokio::time::sleep(Duration::from_millis(100)).await;
        waited += 100;

        if waited > 5000 {
            return Err(format!("{label} did not start"));
        }
    }

    Ok(())
}

/// The started processes: PHP-FPM masters, dev servers, Caddy and the DNS task.
pub struct Running {
    pub ports: Ports,
    pub sites: usize,
    pub dns_port: u16,
    dns: tokio::task::JoinHandle<()>,
    dns_stop: tokio::sync::watch::Sender<bool>,
    fpm: Vec<(String, tokio::process::Child)>,
    /// The sites' dev servers: started eagerly, or woken on request.
    pub devs: std::sync::Arc<crate::devserver::Supervisor>,
    wake: Option<(
        tokio::task::JoinHandle<()>,
        tokio::sync::watch::Sender<bool>,
    )>,
    caddy: tokio::process::Child,
}

impl Running {
    /// Whether the Caddy front is still alive.
    pub fn alive(&mut self) -> bool {
        self.caddy.try_wait().ok().flatten().is_none()
    }

    /// Kills the children without waiting, for the app's exit.
    pub fn kill_now(&mut self) {
        let _ = self.dns_stop.send(true);
        self.dns.abort();
        let _ = self.caddy.start_kill();

        for (_, child) in self.fpm.iter_mut() {
            let _ = child.start_kill();
        }
        self.devs.kill_now();
        if let Some((task, stop)) = &self.wake {
            let _ = stop.send(true);
            task.abort();
        }
    }

    pub async fn stop(mut self) {
        let _ = self.dns_stop.send(true);
        let _ = self.caddy.kill().await;

        for (_, mut child) in self.fpm {
            let _ = child.kill().await;
        }
        if let Some((task, stop)) = self.wake {
            let _ = stop.send(true);
            task.abort();
        }
        self.devs.stop_all();
    }
}

/// Everything the server needs for a configuration, built without Tauri so
/// the app and the background daemon share it.
pub struct Plan {
    pub routes: Vec<Route>,
    pub fpm: BTreeMap<String, PathBuf>,
    pub xdebug_fpm: BTreeMap<String, PathBuf>,
    pub xdebug_port: u16,
    pub dev: Vec<crate::devserver::Spec>,
}

/// Plans the server for the sites: a route per site and proxy, the FPM
/// binaries (and the Xdebug pool's), and the Node.js dev servers.
pub fn plan(
    data_dir: &Path,
    sites: &[crate::sites::Site],
    domain: &str,
    debug: &crate::debugger::DebuggerState,
) -> Result<Plan, String> {
    let tld = domain.trim_start_matches('.').to_string();
    let default_php =
        crate::binaries::shims::default_version(data_dir, "php").unwrap_or_default();

    // Only versions that ship Xdebug get a debug pool, and only while the
    // debugger is on: the pool loads Xdebug, the normal one doesn't.
    let xdebug_versions = if debug.enabled {
        crate::debugger::xdebug_versions(data_dir)
    } else {
        Vec::new()
    };

    let dev = crate::devserver::specs(data_dir, sites);
    let mut routes = Vec::new();
    let mut fpm = BTreeMap::new();
    let mut xdebug_fpm = BTreeMap::new();

    for site in sites {
        // A Node.js site with a dev script is served by it, not by PHP.
        let upstream = dev
            .iter()
            .find(|spec| spec.site == site.name)
            .map(|spec| format!("http://127.0.0.1:{}", spec.port));

        let version = if !site.php_version.is_empty()
            && data_dir
                .join("runtimes")
                .join("php")
                .join(&site.php_version)
                .exists()
        {
            site.php_version.clone()
        } else {
            default_php.clone()
        };

        if upstream.is_none() && version.is_empty() {
            return Err("PHP is not installed: configure it first".to_string());
        }

        let mut xdebug = None;

        if upstream.is_none() {
            let fpm_binary = crate::binaries::shims::runtime_binary(data_dir, "php", &version, "php-fpm")
                .ok_or_else(|| format!("php-fpm {version} was not found"))?;

            if xdebug_versions.contains(&version) {
                xdebug_fpm.insert(version.clone(), fpm_binary.clone());
                xdebug = Some(xdebug_socket(data_dir, &version));
            }

            fpm.insert(version.clone(), fpm_binary);
        }

        let root = if site.document_root == "." || site.document_root.is_empty() {
            PathBuf::from(&site.path)
        } else {
            Path::new(&site.path).join(&site.document_root)
        };
        let (cert, key) = crate::certs::site_cert(data_dir, &site.address)?;

        routes.push(Route {
            address: site.address.clone(),
            site: site.name.clone(),
            root,
            php_version: version,
            cert,
            key,
            https: site.https,
            http: site.http,
            xdebug,
            upstream,
        });

        // Proxies are names of their own, served from a server of their own.
        for proxy in &site.proxies {
            let address = if proxy.name.ends_with(&format!(".{tld}")) {
                proxy.name.clone()
            } else {
                format!("{}.{}", proxy.name, tld)
            };
            let (cert, key) = crate::certs::site_cert(data_dir, &address)?;

            routes.push(Route {
                address,
                site: String::new(),
                root: PathBuf::new(),
                php_version: String::new(),
                cert,
                key,
                https: site.https,
                http: site.http,
                xdebug: None,
                upstream: Some(proxy.target.clone()),
            });
        }
    }

    Ok(Plan {
        routes,
        fpm,
        xdebug_fpm,
        xdebug_port: debug.port,
        dev,
    })
}

pub struct Start<'a> {
    pub data_dir: &'a Path,
    pub routes: &'a [Route],
    pub frankenphp: &'a Path,
    /// PHP version → its php-fpm binary.
    pub fpm: &'a BTreeMap<String, PathBuf>,
    /// PHP version → its php-fpm binary, for the Xdebug pool (only versions
    /// that ship Xdebug).
    pub xdebug_fpm: &'a BTreeMap<String, PathBuf>,
    /// The DBGp port Xdebug connects to.
    pub xdebug_port: u16,
    /// The Node.js sites' dev servers, started with the server and stopped
    /// with it.
    pub dev: &'a [crate::devserver::Spec],
    /// The extra Caddy modules the web server binary has (see [`Modules`]).
    pub modules: Modules,
    pub tld: &'a str,
    pub ports: Ports,
    /// Whether to run the administrator step (setcap + DNS drop-in). Tests
    /// on high ports don't need it.
    pub privileged: bool,
}

/// Starts DNS, one PHP-FPM per version and Caddy, after the privileged step.
pub async fn start(options: Start<'_>) -> Result<Running, String> {
    let data_dir = options.data_dir;
    let server_dir = data_dir.join("server");
    fs::create_dir_all(&server_dir).map_err(|error| error.to_string())?;
    fs::create_dir_all(data_dir.join("run")).map_err(|error| error.to_string())?;

    // The dump()/dd() capture every request prepends.
    fs::write(server_dir.join("dump.php"), dump_script(data_dir))
        .map_err(|error| error.to_string())?;

    let dns_socket = bind_dns().await?;
    let dns_port = dns_socket
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();

    // One administrator prompt the first time: 80/443 for the web server and
    // the local TLD pointed at this DNS server.
    if options.privileged {
        let data_dir = data_dir.to_path_buf();
        let frankenphp = options.frankenphp.to_path_buf();
        let tld = options.tld.to_string();

        tokio::task::spawn_blocking(move || {
            privileged(&data_dir, &frankenphp, &tld, dns_port)
        })
        .await
        .map_err(|error| error.to_string())??;
    }

    let (dns_stop, dns_stop_rx) = tokio::sync::watch::channel(false);
    let dns = tokio::spawn(serve_dns(dns_socket, options.tld.to_string(), dns_stop_rx));

    // The managed ini layers (base extensions, CLI's pcov, the debug pool's
    // Xdebug) come from what each runtime ships.
    let mut versions: Vec<&String> = options.fpm.keys().chain(options.xdebug_fpm.keys()).collect();
    versions.sort();
    versions.dedup();
    for version in &versions {
        crate::binaries::config::write_layers(
            data_dir,
            "php",
            version,
            &data_dir.join("runtimes").join("php").join(version),
            options.xdebug_port,
        )
        .map_err(|error| error.to_string())?;
    }

    let mut fpm = Vec::new();

    for (version, binary) in options.fpm {
        let config = fpm_config(data_dir, version);
        let config_path = server_dir.join(format!("fpm-{version}.conf"));
        fs::write(&config_path, config).map_err(|error| error.to_string())?;
        let _ = fs::remove_file(socket(data_dir, version));

        let child = {
            let mut command = tokio::process::Command::new(binary);
            command
                .args(["-F", "-y", &config_path.to_string_lossy()])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true);

            // The runtime's managed php.ini carries the limits; the scan dir
            // loads the base extensions.
            if let Ok(ini) = crate::binaries::config::path(data_dir, "php", version) {
                if ini.exists() {
                    command.args(["-c", &ini.to_string_lossy()]);
                }
            }
            if let Ok((_, scan)) = crate::binaries::config::ini_env(data_dir, "php", version, &[]) {
                command.env("PHP_INI_SCAN_DIR", scan);
            }

            command
                .spawn()
                .map_err(|error| format!("php-fpm {version}: {error}"))?
        };

        fpm.push((version.clone(), child));
    }

    for (version, binary) in options.xdebug_fpm {
        let config = fpm_xdebug_config(data_dir, version);
        let config_path = server_dir.join(format!("fpm-xdebug-{version}.conf"));
        fs::write(&config_path, config).map_err(|error| error.to_string())?;
        let _ = fs::remove_file(xdebug_socket(data_dir, version));

        let mut command = tokio::process::Command::new(binary);
        command
            .args(["-F", "-y", &config_path.to_string_lossy()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true);

        if let Ok(ini) = crate::binaries::config::path(data_dir, "php", version) {
            if ini.exists() {
                command.args(["-c", &ini.to_string_lossy()]);
            }
        }
        if let Ok((_, scan)) =
            crate::binaries::config::ini_env(data_dir, "php", version, &[crate::binaries::config::XDEBUG])
        {
            command.env("PHP_INI_SCAN_DIR", scan);
        }

        let child = command
            .spawn()
            .map_err(|error| format!("php-fpm {version} (xdebug): {error}"))?;

        fpm.push((format!("{version} (xdebug)"), child));
    }

    // FPM creates each socket when its pool is ready.
    for version in options.fpm.keys() {
        wait_socket(socket(data_dir, version), &format!("PHP-FPM {version}")).await?;
    }
    for version in options.xdebug_fpm.keys() {
        wait_socket(
            xdebug_socket(data_dir, version),
            &format!("PHP-FPM {version} (xdebug)"),
        )
        .await?;
    }

    // The Node.js sites' dev servers: with the wake handler they start on the
    // first request; a stock Caddy can't wake them, so they start now.
    let devs = crate::devserver::Supervisor::new(options.dev.to_vec());
    let mut wake = None;
    if options.modules.wake {
        wake = Some(crate::devserver::serve_wake(data_dir, devs.clone())?);
    } else {
        devs.start_all();
    }

    let caddyfile = caddyfile(data_dir, options.routes, options.ports, options.modules);
    let caddyfile_path = server_dir.join("Caddyfile");
    fs::write(&caddyfile_path, caddyfile).map_err(|error| error.to_string())?;

    let mut caddy = tokio::process::Command::new(options.frankenphp)
        .args(["run", "--config", &caddyfile_path.to_string_lossy()])
        // The Caddy modules read these: Lair's files and the local TLD.
        .env("LAIR_HOME", data_dir)
        .env("LAIR_TLD", options.tld)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("frankenphp: {error}"))?;

    // A bind failure exits in a moment; the Caddy log has the reason.
    tokio::time::sleep(Duration::from_millis(800)).await;

    if let Some(status) = caddy.try_wait().map_err(|error| error.to_string())? {
        let log = fs::read_to_string(server_dir.join("caddy.log")).unwrap_or_default();
        let tail: Vec<&str> = log.trim().lines().rev().take(3).collect();
        let tail = tail.into_iter().rev().collect::<Vec<_>>().join("\n");

        return Err(format!("the web server exited ({status}): {tail}"));
    }

    Ok(Running {
        ports: options.ports,
        sites: options.routes.len(),
        dns_port,
        dns,
        dns_stop,
        fpm,
        devs,
        wake,
        caddy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(address: &str) -> Route {
        Route {
            address: address.to_string(),
            site: "acme".to_string(),
            root: PathBuf::from("/home/me/Lair/acme/public"),
            php_version: "8.5.13".to_string(),
            cert: PathBuf::from("/data/certs/sites/acme.test.crt"),
            key: PathBuf::from("/data/certs/sites/acme.test.key"),
            https: true,
            http: true,
            xdebug: None,
            upstream: None,
        }
    }

    fn query(name: &str, qtype: u16) -> Vec<u8> {
        let mut query = vec![0x12, 0x34, 0x01, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00];

        for label in name.split('.') {
            query.push(label.len() as u8);
            query.extend_from_slice(label.as_bytes());
        }

        query.push(0);
        query.extend_from_slice(&qtype.to_be_bytes());
        query.extend_from_slice(&1u16.to_be_bytes());
        query
    }

    #[test]
    fn dns_answers_the_local_tld_with_loopback() {
        let reply = answer(&query("acme.test", 1), "test").expect("answered");
        assert_eq!(&reply[reply.len() - 4..], &[127, 0, 0, 1]);
        assert_eq!(u16::from_be_bytes([reply[6], reply[7]]), 1, "one answer");

        let sub = answer(&query("api.acme.test", 1), "test").expect("answered");
        assert_eq!(&sub[sub.len() - 4..], &[127, 0, 0, 1]);

        // AAAA and other types get no records, so clients fall back to A.
        let aaaa = answer(&query("acme.test", 28), "test").expect("answered");
        assert_eq!(u16::from_be_bytes([aaaa[6], aaaa[7]]), 0);

        // Not our TLD: REFUSED.
        let other = answer(&query("example.com", 1), "test").expect("answered");
        assert_eq!(other[3] & 0x0f, 5);

        // Garbage and responses are ignored.
        assert!(answer(&[0, 1, 2], "test").is_none());
        let mut response = query("acme.test", 1);
        response[2] |= 0x80;
        assert!(answer(&response, "test").is_none());
    }

    #[test]
    fn caddyfile_routes_each_site_to_its_pool_over_https() {
        let ports = Ports {
            http: 80,
            https: 443,
        };
        let text = caddyfile(Path::new("/data"), &[route("acme.test")], ports, Modules::default());

        assert!(text.contains("http_port 80"));
        assert!(text.contains("https_port 443"));
        assert!(text.contains("https://acme.test, https://*.acme.test"));
        assert!(text.contains("root * \"/home/me/Lair/acme/public\""));
        assert!(text.contains("php_fastcgi unix//data/run/fpm-8.5.13.sock"));
        assert!(text.contains("tls \"/data/certs/sites/acme.test.crt\""));
        assert!(text.contains("redir https://{host}{uri} 308"));
    }

    #[test]
    fn caddyfile_honours_the_http_and_https_switches() {
        let ports = Ports {
            http: 80,
            https: 443,
        };

        let mut http_only = route("acme.test");
        http_only.https = false;
        let text = caddyfile(Path::new("/data"), &[http_only], ports, Modules::default());
        assert!(!text.contains("https://acme.test"), "{text}");
        assert!(text.contains("http://acme.test"));
        assert!(!text.contains("redir"), "no redirect when HTTPS is off");

        let mut off = route("acme.test");
        off.http = false;
        off.https = false;
        let text = caddyfile(Path::new("/data"), &[off], ports, Modules::default());
        assert!(!text.contains("http://acme.test"));
        assert!(!text.contains("https://acme.test"));
    }

    #[test]
    fn caddyfile_serves_every_subdomain_level_and_only_loopback_clients() {
        let ports = Ports {
            http: 80,
            https: 443,
        };
        let text = caddyfile(Path::new("/data"), &[route("acme.test")], ports, Modules::default());

        // Up to MAX_DEPTH wildcard levels, like Flock.
        for prefix in ["", "*.", "*.*.", "*.*.*.", "*.*.*.*."] {
            assert!(
                text.contains(&format!("https://{prefix}acme.test")),
                "missing {prefix}: {text}"
            );
        }
        assert!(!text.contains("https://*.*.*.*.*.acme.test"));

        // Requests from outside the machine are aborted, in every site block.
        assert!(text.contains("order abort first"));
        assert!(text.contains("@remote not client_ip 127.0.0.0/8 ::1"));
        assert!(text.contains("abort @remote"));
        assert_eq!(text.matches("import lair_site").count(), 2, "{text}");
    }

    #[test]
    fn caddyfile_reverse_proxies_a_site_served_by_its_own_server() {
        let ports = Ports {
            http: 80,
            https: 443,
        };
        let mut proxied = route("acme.test");
        proxied.upstream = Some("http://127.0.0.1:22123".to_string());

        let text = caddyfile(Path::new("/data"), &[proxied], ports, Modules::default());
        assert!(text.contains("reverse_proxy \"http://127.0.0.1:22123\""), "{text}");
        assert!(!text.contains("php_fastcgi"), "{text}");
        assert!(!text.contains("file_server"), "{text}");
    }

    #[test]
    fn caddyfile_uses_lairs_modules_when_the_build_has_them() {
        let ports = Ports {
            http: 80,
            https: 443,
        };
        let modules = Modules {
            certs: true,
            wake: true,
        };
        let mut proxied = route("acme.test");
        proxied.upstream = Some("http://127.0.0.1:22123".to_string());

        let text = caddyfile(Path::new("/data"), &[proxied], ports, modules);
        assert!(
            text.contains("tls {\n\t\tget_certificate lair\n\t}"),
            "{text}"
        );
        assert!(text.contains("lair_wake \"acme\""), "{text}");
        assert!(
            !text.contains("tls \"/data/certs"),
            "no static certificate with the module: {text}"
        );
    }

    #[test]
    fn fpm_config_has_a_pool_on_the_version_socket() {
        let text = fpm_config(Path::new("/data"), "8.4.7");
        assert!(text.contains("[lair]"));
        assert!(text.contains("listen = /data/run/fpm-8.4.7.sock"));
        assert!(text.contains("daemonize = no"));
        assert!(text.contains("listen.mode = 0600"), "only the user connects");
    }

    #[test]
    fn the_xdebug_pool_is_on_demand_and_on_its_own_socket() {
        let text = fpm_xdebug_config(Path::new("/data"), "8.4.7");
        assert!(text.contains("[lair-xdebug]"));
        assert!(text.contains("listen = /data/run/fpm-xdebug-8.4.7.sock"));
        assert!(text.contains("pm = ondemand"));
        assert!(text.contains("pm.process_idle_timeout = 60s"));

        // Without Xdebug requests the pool waits: no workers until asked.
        assert!(!text.contains("pm.start_servers"));
    }

    #[test]
    fn caddyfile_routes_xdebug_requests_to_the_debug_pool() {
        let ports = Ports {
            http: 80,
            https: 443,
        };
        let mut with_xdebug = route("acme.test");
        with_xdebug.xdebug = Some(PathBuf::from("/data/run/fpm-xdebug-8.5.13.sock"));

        let text = caddyfile(Path::new("/data"), &[with_xdebug], ports, Modules::default());
        assert!(text.contains("@xdebug expression `"), "{text}");
        assert!(text.contains("{cookie.XDEBUG_SESSION} != \"\""));
        assert!(text.contains("handle @xdebug {"), "{text}");
        assert!(
            text.contains("php_fastcgi unix//data/run/fpm-xdebug-8.5.13.sock"),
            "{text}"
        );
        assert!(text.contains("php_fastcgi unix//data/run/fpm-8.5.13.sock"));
        assert_eq!(text.matches("file_server").count(), 1);
    }

    #[test]
    fn the_privileged_step_labels_the_dns_port_only_under_selinux() {
        let plain = privileged_script(false);
        assert!(plain.contains("setcap cap_net_bind_service"));
        assert!(plain.contains("resolved.conf.d/lair.conf"));
        assert!(!plain.contains("semanage"), "{plain}");

        let labeled = privileged_script(true);
        assert!(labeled.contains("semanage port -a -t dns_port_t -p tcp \"$3\""));
        assert!(labeled.contains("semanage port -a -t dns_port_t -p udp \"$3\""));
        assert!(labeled.contains("semanage port -m -t dns_port_t -p tcp \"$3\""));
    }

    #[test]
    fn reads_the_dns_port_resolved_points_at() {
        let conf = "# Managed by Lair\n[Resolve]\nDNS=127.0.0.1:39027\nDomains=~test\n";
        assert_eq!(dns_port_from_conf(conf), Some(39027));
        assert_eq!(dns_port_from_conf("DNS=127.0.0.1:53\n"), Some(53));
        assert_eq!(dns_port_from_conf("[Resolve]\nDomains=~test\n"), None);
        assert_eq!(dns_port_from_conf("DNS=8.8.8.8\n"), None);
    }
}
