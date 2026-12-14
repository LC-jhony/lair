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
    pub root: PathBuf,
    pub php_version: String,
    pub cert: PathBuf,
    pub key: PathBuf,
    /// Serve this site over HTTPS and/or HTTP.
    pub https: bool,
    pub http: bool,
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

/// The Caddyfile for the running sites: HTTPS with the site's own certificate,
/// and HTTP redirecting to it.
pub fn caddyfile(data_dir: &Path, routes: &[Route], ports: Ports) -> String {
    let mut out = format!(
        "{{\n\tadmin off\n\tpersist_config off\n\tauto_https disable_certs\n\tskip_install_trust\n\thttp_port {}\n\thttps_port {}\n\tstorage file_system {}\n\tlog {{\n\t\toutput file {}\n\t\tlevel WARN\n\t}}\n}}\n",
        ports.http,
        ports.https,
        quote(data_dir.join("server").join("caddy").display().to_string()),
        quote(data_dir.join("server").join("caddy.log").display().to_string()),
    );

    for route in routes {
        let socket = socket(data_dir, &route.php_version);
        let root = quote(route.root.display().to_string());
        let address = &route.address;

        if route.https {
            out.push_str(&format!(
                "\nhttps://{address}, https://*.{address} {{\n\troot * {root}\n\tphp_fastcgi unix/{socket}\n\tfile_server\n\ttls {cert} {key}\n}}\n",
                socket = socket.display(),
                cert = quote(route.cert.display().to_string()),
                key = quote(route.key.display().to_string()),
            ));
        }

        if route.http {
            if route.https {
                // HTTP only redirects when the site also answers HTTPS.
                out.push_str(&format!(
                    "\nhttp://{address}, http://*.{address} {{\n\tredir https://{{host}}{{uri}} 308\n}}\n"
                ));
            } else {
                out.push_str(&format!(
                    "\nhttp://{address}, http://*.{address} {{\n\troot * {root}\n\tphp_fastcgi unix/{socket}\n\tfile_server\n}}\n",
                    socket = socket.display(),
                ));
            }
        }
    }

    out
}

/// The PHP-FPM configuration of one PHP version: a single pool for every site
/// (Caddy sets the script name per site).
pub fn fpm_config(data_dir: &Path, version: &str) -> String {
    let run = data_dir.join("run");
    let server = data_dir.join("server");
    // Captures dump()/dd() from every request into the Dumps panel.
    let prepend = server.join("dump.php");

    format!(
        "[global]\npid = {pid}\nerror_log = {log}\ndaemonize = no\n\n[lair]\nlisten = {socket}\nlisten.mode = 0660\npm = dynamic\npm.max_children = 8\npm.start_servers = 2\npm.min_spare_servers = 1\npm.max_spare_servers = 4\ncatch_workers_output = yes\nphp_admin_value[auto_prepend_file] = {prepend}\n",
        pid = run.join(format!("fpm-{version}.pid")).display(),
        log = server.join(format!("fpm-{version}.log")).display(),
        socket = socket(data_dir, version).display(),
        prepend = prepend.display(),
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

    let script = "setcap cap_net_bind_service=+ep \"$1\" && install -D -m 644 \"$2\" /etc/systemd/resolved.conf.d/lair.conf && systemctl restart systemd-resolved";
    let status = std::process::Command::new("timeout")
        .args([
            "180",
            "pkexec",
            "sh",
            "-c",
            script,
            "sh",
            &binary,
            &resolved.to_string_lossy(),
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

/// The started processes: PHP-FPM masters, Caddy and the DNS task.
pub struct Running {
    pub ports: Ports,
    pub sites: usize,
    pub dns_port: u16,
    dns: tokio::task::JoinHandle<()>,
    dns_stop: tokio::sync::watch::Sender<bool>,
    fpm: Vec<(String, tokio::process::Child)>,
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

        for (_, child) in &mut self.fpm {
            let _ = child.start_kill();
        }
    }

    pub async fn stop(mut self) {
        let _ = self.dns_stop.send(true);
        let _ = self.caddy.kill().await;

        for (_, mut child) in self.fpm {
            let _ = child.kill().await;
        }
    }
}

pub struct Start<'a> {
    pub data_dir: &'a Path,
    pub routes: &'a [Route],
    pub frankenphp: &'a Path,
    /// PHP version → its php-fpm binary.
    pub fpm: &'a BTreeMap<String, PathBuf>,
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

            // The runtime's managed php.ini carries the limits and Xdebug.
            if let Ok(ini) = crate::binaries::config::path(data_dir, "php", version) {
                if ini.exists() {
                    command.args(["-c", &ini.to_string_lossy()]);
                }
            }

            command
                .spawn()
                .map_err(|error| format!("php-fpm {version}: {error}"))?
        };

        fpm.push((version.clone(), child));
    }

    // FPM creates the socket when the pool is ready.
    for version in options.fpm.keys() {
        let sock = socket(data_dir, version);
        let mut waited = 0;

        while !sock.exists() {
            tokio::time::sleep(Duration::from_millis(100)).await;
            waited += 100;

            if waited > 5000 {
                return Err(format!("PHP-FPM {version} did not start"));
            }
        }
    }

    let caddyfile = caddyfile(data_dir, options.routes, options.ports);
    let caddyfile_path = server_dir.join("Caddyfile");
    fs::write(&caddyfile_path, caddyfile).map_err(|error| error.to_string())?;

    let mut caddy = tokio::process::Command::new(options.frankenphp)
        .args(["run", "--config", &caddyfile_path.to_string_lossy()])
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
        caddy,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(address: &str) -> Route {
        Route {
            address: address.to_string(),
            root: PathBuf::from("/home/me/Lair/acme/public"),
            php_version: "8.5.13".to_string(),
            cert: PathBuf::from("/data/certs/sites/acme.test.crt"),
            key: PathBuf::from("/data/certs/sites/acme.test.key"),
            https: true,
            http: true,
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
        let text = caddyfile(Path::new("/data"), &[route("acme.test")], ports);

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
        let text = caddyfile(Path::new("/data"), &[http_only], ports);
        assert!(!text.contains("https://acme.test"), "{text}");
        assert!(text.contains("http://acme.test"));
        assert!(!text.contains("redir"), "no redirect when HTTPS is off");

        let mut off = route("acme.test");
        off.http = false;
        off.https = false;
        let text = caddyfile(Path::new("/data"), &[off], ports);
        assert!(!text.contains("http://acme.test"));
        assert!(!text.contains("https://acme.test"));
    }

    #[test]
    fn fpm_config_has_a_pool_on_the_version_socket() {
        let text = fpm_config(Path::new("/data"), "8.4.7");
        assert!(text.contains("[lair]"));
        assert!(text.contains("listen = /data/run/fpm-8.4.7.sock"));
        assert!(text.contains("daemonize = no"));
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
