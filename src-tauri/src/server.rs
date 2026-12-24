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
    /// Set when the site can't be served yet: Caddy answers with a page that
    /// explains it instead of a broken site (or an error for every site).
    pub problem: Option<Problem>,
    /// Caddy directives from the site's settings, included before Lair's
    /// dispatch (validated with `caddy adapt` when they are saved).
    pub handlers: String,
    /// The site's Reverb upstream: its WebSocket and broadcast requests are
    /// proxied there.
    pub reverb: Option<String>,
}

/// Why a site answers with a page instead of the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Problem {
    /// No PHP is installed, or the site's version isn't.
    MissingPhp,
    /// The document root doesn't exist.
    MissingRoot,
}

impl Problem {
    /// The page Caddy serves for it (see [`pages`]).
    fn page(self) -> &'static str {
        match self {
            Self::MissingPhp => PHP_MISSING_PAGE,
            Self::MissingRoot => ROOT_MISSING_PAGE,
        }
    }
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

/// Caddy's admin endpoint: a private unix socket, so the daemon can swap the
/// configuration in place: no port, nothing other users can reach.
pub fn admin_socket(data_dir: &Path) -> PathBuf {
    data_dir.join("run").join("caddy-admin.sock")
}

fn admin_address(data_dir: &Path) -> String {
    // "unix/" plus the path (which starts with "/").
    format!("unix/{}", admin_socket(data_dir).display())
}

/// The Caddyfile for the running sites: HTTPS with the site's own certificate
/// (or one issued on demand when the Caddy build has Lair's module), and HTTP
/// redirecting to it.
pub fn caddyfile(data_dir: &Path, routes: &[Route], ports: Ports, modules: Modules) -> String {
    let mut out = format!(
        "{{\n\tadmin {}\n\tpersist_config off\n\tauto_https disable_certs\n\tskip_install_trust\n\torder abort first\n\thttp_port {}\n\thttps_port {}\n\tstorage file_system {}\n\tlog {{\n\t\toutput file {}\n\t\tlevel WARN\n\t}}\n}}\n\n(lair_site) {{\n\t@remote not client_ip 127.0.0.0/8 ::1\n\tabort @remote\n\tencode zstd gzip\n}}\n",
        admin_address(data_dir),
        ports.http,
        ports.https,
        quote(data_dir.join("server").join("caddy").display().to_string()),
        quote(data_dir.join("server").join("caddy.log").display().to_string()),
    );

    for route in routes {
        let socket = socket(data_dir, &route.php_version);
        let root = quote(route.root.display().to_string());
        let names = hosts(&route.address);
        let serve = serve_block(data_dir, route, &socket, &root, modules);

        if route.https {
            out.push_str(&format!(
                "\n{} {{\n\timport lair_site\n{serve}{}}}\n",
                addresses("https", &names),
                tls_block(route, modules),
            ));
        } else if route.http {
            // HTTPS is off for the site, but the name still answers there with
            // a page that says so, instead of a failed handshake.
            out.push_str(&format!(
                "\n{} {{\n\timport lair_site\n{}{}}}\n",
                addresses("https", &names),
                page(data_dir, SECURE_PAGE, 200, "\t"),
                tls_block(route, modules),
            ));
        }

        if route.http {
            if route.https {
                // HTTP only redirects when the site also answers HTTPS, to the
                // HTTPS port when it isn't the default one.
                let port = if ports.https == 443 {
                    String::new()
                } else {
                    format!(":{}", ports.https)
                };
                out.push_str(&format!(
                    "\n{} {{\n\timport lair_site\n\tredir https://{{host}}{port}{{uri}} 308\n}}\n",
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

    // Any other name gets a page that says it isn't a site, instead of a
    // connection error. HTTPS needs a certificate for an arbitrary name, which
    // only Lair's own Caddy module issues.
    let page = not_found(data_dir);
    out.push_str(&format!(
        "\nhttp://:{} {{\n\timport lair_site\n{page}}}\n",
        ports.http
    ));

    if modules.certs {
        out.push_str(&format!(
            "\nhttps://:{} {{\n\timport lair_site\n\ttls {{\n\t\tget_certificate lair\n\t}}\n{page}}}\n",
            ports.https
        ));
    }

    out
}

/// The TLS of a site's HTTPS blocks: certificates issued on demand by Lair's
/// module when the Caddy build has it, the site's own files otherwise.
fn tls_block(route: &Route, modules: Modules) -> String {
    if modules.certs {
        "\ttls {\n\t\tget_certificate lair\n\t}\n".to_string()
    } else {
        format!(
            "\ttls {} {}\n",
            quote(route.cert.display().to_string()),
            quote(route.key.display().to_string())
        )
    }
}

/// The file Caddy serves for names or sites it can't serve.
const NOT_FOUND_PAGE: &str = "not-found.html";
const PHP_MISSING_PAGE: &str = "php-missing.html";
const ROOT_MISSING_PAGE: &str = "root-missing.html";
const UPSTREAM_DOWN_PAGE: &str = "upstream-down.html";
const SECURE_PAGE: &str = "https-off.html";

/// Where Caddy's own pages live.
fn pages_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("server").join("pages")
}

/// The body of a page Caddy serves itself, indented: the pages directory, the
/// file, and a file server that answers with `status`, never cached.
fn page(data_dir: &Path, file: &str, status: u16, indent: &str) -> String {
    format!(
        "{indent}root * {}\n{indent}rewrite * /{file}\n{indent}header Cache-Control no-store\n{indent}file_server {{\n{indent}\tstatus {status}\n{indent}}}\n",
        quote(pages_dir(data_dir).display().to_string())
    )
}

/// The page for names that aren't a site: a 404 that says so.
fn not_found(data_dir: &Path) -> String {
    page(data_dir, NOT_FOUND_PAGE, 404, "\t")
}

/// One of Caddy's own pages: Lair's mark, the title and the same line in
/// English and Spanish.
fn page_html(title: &str, english: &str, spanish: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en">
  <head>
    <meta charset="utf-8" />
    <meta name="viewport" content="width=device-width, initial-scale=1" />
    <title>{title}</title>
    <style>
      :root {{ color-scheme: light dark; }}
      body {{ margin: 0; min-height: 100vh; display: grid; place-items: center;
             font-family: system-ui, sans-serif; background: Canvas; color: CanvasText; }}
      main {{ max-width: 26rem; padding: 2rem; text-align: center; }}
      .logo {{ width: 3.25rem; height: 3.25rem; margin: 0 auto 1.25rem; border-radius: .85rem;
              background: #dc2626; color: #fff; font-size: 1.6rem; font-weight: 700;
              display: grid; place-items: center; }}
      h1 {{ font-size: 1.2rem; margin: 0 0 .6rem; }}
      p {{ margin: 0 0 .4rem; line-height: 1.6; opacity: .7; }}
    </style>
  </head>
  <body>
    <main>
      <div class="logo">L</div>
      <h1>{title}</h1>
      <p>{english}</p>
      <p lang="es">{spanish}</p>
    </main>
  </body>
</html>
"#
    )
}

/// Writes the pages Caddy serves itself, before the server (re)starts.
fn write_pages(server_dir: &Path) -> Result<(), String> {
    let pages = server_dir.join("pages");
    fs::create_dir_all(&pages).map_err(|error| error.to_string())?;

    let files = [
        (
            NOT_FOUND_PAGE,
            page_html(
                "No site at this address",
                "This name isn't registered in Lair. Add the project in Settings → Sites, or check the address.",
                "No hay ningún sitio en esta dirección. Añade el proyecto en Ajustes → Sitios, o revisa la dirección.",
            ),
        ),
        (
            PHP_MISSING_PAGE,
            page_html(
                "No PHP yet",
                "This site needs PHP, and none is installed. Install a PHP version in Settings → PHP.",
                "Este sitio necesita PHP y no hay ninguno instalado. Instala una versión de PHP en Ajustes → PHP.",
            ),
        ),
        (
            ROOT_MISSING_PAGE,
            page_html(
                "Nothing to serve",
                "This site's document root doesn't exist. Check the project and its root in Settings → Sites.",
                "La raíz del documento de este sitio no existe. Revisa el proyecto y su raíz en Ajustes → Sitios.",
            ),
        ),
        (
            UPSTREAM_DOWN_PAGE,
            page_html(
                "The site's server isn't answering",
                "Its development server didn't start. Check the logs in Settings → Logs.",
                "Su servidor de desarrollo no arrancó. Revisa los logs en Ajustes → Logs.",
            ),
        ),
        (
            SECURE_PAGE,
            page_html(
                "HTTPS is off for this site",
                "Turn it on in Settings → Sites to serve the app over HTTPS.",
                "Actívalo en Ajustes → Sitios para servir la app por HTTPS.",
            ),
        ),
    ];

    for (name, html) in files {
        fs::write(pages.join(name), html).map_err(|error| error.to_string())?;
    }

    Ok(())
}

/// What serves a site: its root and PHP, with the Xdebug pool for the
/// requests that ask for Xdebug, a reverse proxy to the site's own server
/// (woken on request when the Caddy build has the handler), or a page
/// explaining why it isn't served.
fn serve_block(
    data_dir: &Path,
    route: &Route,
    socket: &Path,
    root: &str,
    modules: Modules,
) -> String {
    if let Some(problem) = route.problem {
        return page(data_dir, problem.page(), 503, "\t");
    }

    let mut body = String::new();

    // Reverb owns the site's WebSockets and broadcasts, ahead of everything.
    if let Some(reverb) = &route.reverb {
        body.push_str(&reverb_block(reverb));
    }

    if let Some(upstream) = &route.upstream {
        if modules.wake && !route.site.is_empty() {
            body.push_str(&format!("\tlair_wake {}\n", quote(&route.site)));
        }
        // WebSocket upgrades (a dev server's hot reload) pass through.
        body.push_str(&format!("\treverse_proxy {}\n", quote(upstream)));
        // A dev server that didn't start: a page saying so, not a bare 502
        // (only Caddy's own 502, never the upstream's response).
        body.push_str(&format!(
            "\thandle_errors 502 {{\n{}\t}}\n",
            page(data_dir, UPSTREAM_DOWN_PAGE, 502, "\t\t")
        ));
    } else {
        body.push_str(&format!("\troot * {root}\n"));

        match &route.xdebug {
            Some(xdebug) => body.push_str(&format!(
                "\t@xdebug expression `{}`\n\thandle @xdebug {{\n\t\tphp_fastcgi unix/{}\n\t}}\n\thandle {{\n\t\tphp_fastcgi unix/{}\n\t}}\n",
                xdebug_expression(),
                xdebug.display(),
                socket.display()
            )),
            None => body.push_str(&format!("\tphp_fastcgi unix/{}\n", socket.display())),
        }

        body.push_str("\tfile_server\n");
    }

    let handlers = route.handlers.trim();

    if handlers.is_empty() {
        return body;
    }

    // A route keeps the written order: the site's handlers run before Lair's
    // dispatch (a bare block would sort them by Caddy's directive order).
    let mut inner = String::new();

    for line in handlers.lines() {
        inner.push_str(&format!("\t\t{line}\n"));
    }

    for line in body.lines() {
        inner.push_str(&format!("\t{line}\n"));
    }

    format!("\troute {{\n{inner}\t}}\n")
}

/// The requests a Reverb server owns: WebSocket connections and the signed
/// broadcast API on /app/* and /apps/*. Other requests there stay the app's.
fn reverb_request() -> &'static str {
    r#"{http.request.header.Upgrade}.matches("(?i)^websocket$") || ({query.protocol} != "" && {query.client} != "") || {query.auth_signature} != """#
}

/// The handle that sends the site's Reverb requests to its Reverb server.
fn reverb_block(upstream: &str) -> String {
    format!(
        "\t@reverb {{\n\t\tpath /app/* /apps/*\n\t\texpression `{}`\n\t}}\n\thandle @reverb {{\n\t\treverse_proxy {}\n\t}}\n",
        reverb_request(),
        quote(upstream)
    )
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

/// The lines that delimit Lair's block in /etc/hosts: everything between
/// them is Lair's, the rest of the file is the user's.
const HOSTS_START: &str = "# Managed by Lair";
const HOSTS_END: &str = "# End of Lair";

/// The block Lair keeps in /etc/hosts: every served name mapped to loopback.
///
/// systemd-resolved refuses DNS lookups while no network link is up, even for
/// the local TLD it routes to Lair's own DNS server, so the sites would not
/// resolve offline. /etc/hosts is consulted first and needs no network.
/// /etc/hosts has no wildcards: only the exact names are listed, so deeper
/// subdomains still depend on the DNS server.
pub fn hosts_content(routes: &[Route]) -> String {
    let mut names: Vec<&str> = routes.iter().map(|route| route.address.as_str()).collect();
    names.sort_unstable();
    names.dedup();

    let mut out = String::from(HOSTS_START);

    for name in names {
        out.push_str("\n127.0.0.1 ");
        out.push_str(name);
    }

    out.push('\n');
    out.push_str(HOSTS_END);
    out.push('\n');
    out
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

/// The administrator step: point the local TLD at Lair's DNS server, keep the
/// served names in /etc/hosts (they must resolve with no network link), and
/// under SELinux label that port (dns_port_t) so systemd-resolved may query
/// it. `$1` is the resolved drop-in, `$2` the DNS port and `$3` the /etc/hosts
/// block.
fn privileged_script(selinux: bool) -> String {
    let mut script = String::from(
        "install -D -m 644 \"$1\" /etc/systemd/resolved.conf.d/lair.conf && systemctl restart systemd-resolved && { { sed '/^# Managed by Lair$/,/^# End of Lair$/d' /etc/hosts 2>/dev/null; [ -z \"$(tail -c 1 /etc/hosts 2>/dev/null)\" ] || echo; cat \"$3\"; } > /etc/hosts.lair && cat /etc/hosts.lair > /etc/hosts && rm -f /etc/hosts.lair; }",
    );

    if selinux {
        for proto in ["tcp", "udp"] {
            // -a fails when the port is labelled already (an earlier setup): -m relabels it.
            script.push_str(&format!(
                " && {{ semanage port -a -t dns_port_t -p {proto} \"$2\" 2>/dev/null || semanage port -m -t dns_port_t -p {proto} \"$2\"; }}"
            ));
        }
    }

    script
}

/// Points the local TLD at Lair's DNS server and keeps the served names in
/// /etc/hosts, asking for the administrator password once through polkit.
/// Skips the prompt when all of it is already in place.
pub fn privileged(data_dir: &Path, hosts: &str, tld: &str, dns_port: u16) -> Result<(), String> {
    if !cfg!(target_os = "linux") {
        return Err("the privileged setup is only implemented on Linux".to_string());
    }

    let resolved = data_dir.join("server").join("resolved.conf");
    let content = resolved_content(tld, dns_port);
    fs::create_dir_all(resolved.parent().unwrap_or(data_dir))
        .map_err(|error| error.to_string())?;
    fs::write(&resolved, &content).map_err(|error| error.to_string())?;

    let hosts_file = data_dir.join("server").join("hosts");
    fs::write(&hosts_file, hosts).map_err(|error| error.to_string())?;

    let resolved_ok = fs::read_to_string("/etc/systemd/resolved.conf.d/lair.conf")
        .map(|current| current == content)
        .unwrap_or(false);
    let hosts_ok = fs::read_to_string("/etc/hosts")
        .map(|current| current.contains(hosts))
        .unwrap_or(false);

    if resolved_ok && hosts_ok {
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
            &resolved.to_string_lossy(),
            &dns_port.to_string(),
            &hosts_file.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .status()
        .map_err(|error| format!("pkexec: {error}"))?;

    if !status.success() {
        return Err(
            "the administrator step was cancelled: the local domain needs it".to_string(),
        );
    }

    Ok(())
}

/// Removes Lair's DNS drop-in, its SELinux port label and its /etc/hosts
/// block, when present: the uninstall's system changes, alongside the
/// certificate's.
pub fn remove_resolved() -> Result<(), String> {
    let file = "/etc/systemd/resolved.conf.d/lair.conf";
    let text = fs::read_to_string(file).ok();
    let hosts_block = fs::read_to_string("/etc/hosts")
        .map(|hosts| hosts.contains(HOSTS_START))
        .unwrap_or(false);

    if text.is_none() && !hosts_block {
        return Ok(());
    }

    let mut script = String::new();

    if let Some(text) = &text {
        let port = dns_port_from_conf(text).unwrap_or(DNS_PORT);
        script.push_str(&format!(
            "rm -f {file} && systemctl restart systemd-resolved"
        ));

        if selinux() && has_command("semanage") {
            for proto in ["tcp", "udp"] {
                script.push_str(&format!(
                    "; semanage port -d -p {proto} {port} 2>/dev/null || true"
                ));
            }
        }
    }

    if hosts_block {
        if !script.is_empty() {
            script.push_str("; ");
        }
        // Rewrite through the original file (cat >) so its inode, mode and
        // SELinux label survive, instead of sed -i's rename.
        script.push_str(
            "{ sed '/^# Managed by Lair$/,/^# End of Lair$/d' /etc/hosts; } > /etc/hosts.lair && cat /etc/hosts.lair > /etc/hosts && rm -f /etc/hosts.lair",
        );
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
    /// The local TLD the DNS server answers for.
    pub tld: String,
    /// The DBGp port the Xdebug pool's ini connects to.
    pub xdebug_port: u16,
    dns: tokio::task::JoinHandle<()>,
    dns_stop: tokio::sync::watch::Sender<bool>,
    fpm: Vec<(String, tokio::process::Child)>,
    /// The sites' Reverb servers: their process, to stop with the server.
    reverb: Vec<(Reverb, tokio::process::Child)>,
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

    /// The labels of the PHP pools it runs (`8.5.13`, `8.5.13 (xdebug)`).
    pub fn pools(&self) -> Vec<&str> {
        self.fpm
            .iter()
            .map(|(label, _)| label.as_str())
            .collect()
    }

    /// The Reverb servers it runs.
    pub fn reverbs(&self) -> Vec<&Reverb> {
        self.reverb.iter().map(|(spec, _)| spec).collect()
    }

    /// Kills the children without waiting, for the app's exit.
    pub fn kill_now(&mut self) {
        let _ = self.dns_stop.send(true);
        self.dns.abort();
        kill_child_tree(&mut self.caddy);

        for (_, child) in self.fpm.iter_mut() {
            kill_child_tree(child);
        }
        for (_, child) in self.reverb.iter_mut() {
            kill_child_tree(child);
        }
        self.devs.kill_now();
        if let Some((task, stop)) = &self.wake {
            let _ = stop.send(true);
            task.abort();
        }
    }

    pub async fn stop(mut self) {
        let _ = self.dns_stop.send(true);
        stop_child(&mut self.caddy).await;

        for (_, mut child) in self.fpm {
            stop_child(&mut child).await;
        }
        for (_, mut child) in self.reverb {
            stop_child(&mut child).await;
        }
        if let Some((task, stop)) = self.wake {
            let _ = stop.send(true);
            task.abort();
        }
        self.devs.stop_all();
    }
}

/// Spawns a child in its own process group on Unix, so stopping it also
/// reaches the workers it forks: PHP-FPM masters and Reverb's PHP process
/// would otherwise leave pool workers behind when killed.
fn own_group(command: &mut tokio::process::Command) {
    #[cfg(unix)]
    command.process_group(0);
}

/// Stops a child and the process group it leads, gracefully first.
async fn stop_child(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    {
        if let Some(pid) = child.id() {
            let group = pid as libc::pid_t;
            // A TERM lets PHP-FPM shut its workers down cleanly.
            unsafe {
                let _ = libc::killpg(group, libc::SIGTERM);
            }
            if tokio::time::timeout(Duration::from_secs(3), child.wait())
                .await
                .is_err()
            {
                unsafe {
                    let _ = libc::killpg(group, libc::SIGKILL);
                }
                let _ = child.wait().await;
            }
            return;
        }
    }

    let _ = child.kill().await;
}

/// Kills a child and its process group immediately (app exit).
fn kill_child_tree(child: &mut tokio::process::Child) {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        unsafe {
            let _ = libc::killpg(pid as libc::pid_t, libc::SIGKILL);
        }
    }
    let _ = child.start_kill();
}

/// Everything the server needs for a configuration, built without Tauri so
/// the app and the background daemon share it.
pub struct Plan {
    pub routes: Vec<Route>,
    pub fpm: BTreeMap<String, PathBuf>,
    pub xdebug_fpm: BTreeMap<String, PathBuf>,
    pub xdebug_port: u16,
    pub dev: Vec<crate::devserver::Spec>,
    pub reverb: Vec<Reverb>,
}

/// A site's Laravel Reverb server, started with the web server: the site's
/// WebSocket connections and broadcasts are proxied to it.
#[derive(Debug, Clone, PartialEq)]
pub struct Reverb {
    pub site: String,
    pub dir: PathBuf,
    pub php_version: String,
    pub port: u16,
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
    let mut reverb = Vec::new();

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

        let root = if site.document_root == "." || site.document_root.is_empty() {
            PathBuf::from(&site.path)
        } else {
            Path::new(&site.path).join(&site.document_root)
        };

        let mut problem = None;
        let mut xdebug = None;

        if upstream.is_none() {
            let fpm_binary = if version.is_empty() {
                None
            } else {
                crate::binaries::shims::runtime_binary(data_dir, "php", &version, "php-fpm")
            };

            match fpm_binary {
                Some(fpm_binary) => {
                    if xdebug_versions.contains(&version) {
                        xdebug_fpm.insert(version.clone(), fpm_binary.clone());
                        xdebug = Some(xdebug_socket(data_dir, &version));
                    }

                    fpm.insert(version.clone(), fpm_binary);
                }
                // A page saying so, instead of an error that stops every site.
                None => problem = Some(Problem::MissingPhp),
            }
        }

        // A removed project would answer with an empty 404: say what's missing.
        if problem.is_none() && !root.exists() {
            problem = Some(Problem::MissingRoot);
        }

        // Laravel Reverb: the site's own WebSocket server, proxied here.
        let reverb_upstream =
            if site.reverb && site.reverb_port != 0 && problem.is_none() && !version.is_empty() {
                reverb.push(Reverb {
                    site: site.name.clone(),
                    dir: PathBuf::from(&site.path),
                    php_version: version.clone(),
                    port: site.reverb_port,
                });
                Some(format!("http://127.0.0.1:{}", site.reverb_port))
            } else {
                None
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
            problem,
            handlers: site.handlers.clone(),
            reverb: reverb_upstream,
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
                problem: None,
                handlers: String::new(),
                reverb: None,
            });
        }
    }

    Ok(Plan {
        routes,
        fpm,
        xdebug_fpm,
        xdebug_port: debug.port,
        dev,
        reverb,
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
    /// The sites' Reverb servers, started with the server and stopped with it.
    pub reverb: &'a [Reverb],
    /// The extra Caddy modules the web server binary has (see [`Modules`]).
    pub modules: Modules,
    pub tld: &'a str,
    pub ports: Ports,
    /// Whether to run the administrator step (the DNS drop-in and the
    /// /etc/hosts block). Tests on high ports don't need it.
    pub privileged: bool,
}

/// Whether a process command line is one of Lair's server children (a
/// FrankenPHP front or a PHP-FPM master) of this data directory.
fn stale_server_process(cmdline: &str, marker: &str) -> bool {
    cmdline.contains(marker) && (cmdline.contains("frankenphp") || cmdline.contains("php-fpm"))
}

/// Stops the children of a previous Lair that was killed without shutting
/// down (a crash, a rebuilt dev app): they keep the ports and the FPM socket,
/// so the new server would serve stale configs or fail to bind.
#[cfg(target_os = "linux")]
async fn stop_stale(data_dir: &Path) {
    let marker = data_dir.join("server").display().to_string();
    let Ok(entries) = fs::read_dir("/proc") else {
        return;
    };
    let mut pids = Vec::new();

    for entry in entries.flatten() {
        let Some(pid) = entry
            .file_name()
            .to_str()
            .and_then(|name| name.parse::<u32>().ok())
        else {
            continue;
        };

        if pid == std::process::id() {
            continue;
        }

        let Ok(cmdline) = fs::read(entry.path().join("cmdline")) else {
            continue;
        };
        let cmdline = String::from_utf8_lossy(&cmdline).replace('\0', " ");

        if stale_server_process(&cmdline, &marker) {
            log::info!("stopping a leftover server process {pid}: {cmdline}");
            let _ = std::process::Command::new("kill")
                .args(["-TERM", &pid.to_string()])
                .status();
            pids.push(pid);
        }
    }

    // Give them a moment to release the ports and the socket.
    for _ in 0..20 {
        if pids
            .iter()
            .all(|pid| !Path::new(&format!("/proc/{pid}")).exists())
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[cfg(not(target_os = "linux"))]
async fn stop_stale(_data_dir: &Path) {}

/// Starts DNS, one PHP-FPM per version and Caddy, after the privileged step.
pub async fn start(options: Start<'_>) -> Result<Running, String> {
    let data_dir = options.data_dir;
    let server_dir = data_dir.join("server");
    fs::create_dir_all(&server_dir).map_err(|error| error.to_string())?;
    fs::create_dir_all(data_dir.join("run")).map_err(|error| error.to_string())?;
    write_pages(&server_dir)?;

    stop_stale(data_dir).await;

    // The dump()/dd() capture every request prepends, and the folder it
    // appends to (the prepended script cannot create it).
    fs::create_dir_all(data_dir.join("dumps")).map_err(|error| error.to_string())?;
    fs::write(server_dir.join("dump.php"), dump_script(data_dir))
        .map_err(|error| error.to_string())?;

    let dns_socket = bind_dns().await?;
    let dns_port = dns_socket
        .local_addr()
        .map_err(|error| error.to_string())?
        .port();

    // One administrator prompt the first time: the local TLD pointed at this
    // DNS server and the names in /etc/hosts.
    if options.privileged {
        let data_dir = data_dir.to_path_buf();
        let tld = options.tld.to_string();
        let hosts = hosts_content(options.routes);

        tokio::task::spawn_blocking(move || privileged(&data_dir, &hosts, &tld, dns_port))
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
            own_group(&mut command);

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
        own_group(&mut command);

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

    // The sites' Reverb servers: a failed one is logged, never fatal (the
    // sites keep being served).
    let mut reverb = Vec::new();

    for spec in options.reverb {
        match start_reverb(data_dir, &server_dir, spec) {
            Ok(child) => reverb.push((spec.clone(), child)),
            Err(error) => log::warn!("reverb: {error}"),
        }
    }

    let caddyfile = caddyfile(data_dir, options.routes, options.ports, options.modules);
    let caddyfile_path = server_dir.join("Caddyfile");
    fs::write(&caddyfile_path, caddyfile).map_err(|error| error.to_string())?;

    // A leftover admin socket from a killed instance would make Caddy fail to
    // bind (it refuses to listen on an existing file).
    let _ = fs::remove_file(admin_socket(data_dir));

    let mut caddy_command = tokio::process::Command::new(options.frankenphp);
    caddy_command
        .args(["run", "--config", &caddyfile_path.to_string_lossy()])
        // The Caddy modules read these: Lair's files and the local TLD.
        .env("LAIR_HOME", data_dir)
        .env("LAIR_TLD", options.tld)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    own_group(&mut caddy_command);
    let mut caddy = caddy_command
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
        tld: options.tld.to_string(),
        xdebug_port: options.xdebug_port,
        dns,
        dns_stop,
        fpm,
        reverb,
        devs,
        wake,
        caddy,
    })
}

/// Starts a site's Reverb server: `php artisan reverb:start`, in the project.
fn start_reverb(
    data_dir: &Path,
    server_dir: &Path,
    spec: &Reverb,
) -> Result<tokio::process::Child, String> {
    let php = crate::binaries::shims::runtime_binary(data_dir, "php", &spec.php_version, "php")
        .ok_or_else(|| format!("PHP {} was not found for {}", spec.php_version, spec.site))?;
    let (ini, scan) = crate::binaries::config::ini_env(data_dir, "php", &spec.php_version, &[])
        .map_err(|error| error.to_string())?;
    let log = fs::File::create(server_dir.join(format!("reverb-{}.log", spec.site)))
        .map_err(|error| error.to_string())?;
    let stderr = log.try_clone().map_err(|error| error.to_string())?;
    let port = format!("--port={}", spec.port);
    let mut command = tokio::process::Command::new(php);
    command
        .args([
            "artisan",
            "reverb:start",
            "--host=127.0.0.1",
            &port,
            "--hostname=127.0.0.1",
            "--no-interaction",
        ])
        .current_dir(&spec.dir)
        .env("PHPRC", ini)
        .env("PHP_INI_SCAN_DIR", scan)
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(stderr))
        .kill_on_drop(true);
    own_group(&mut command);
    command
        .spawn()
        .map_err(|error| format!("{}: {error}", spec.site))
}

/// Swaps Caddy's configuration in place through its admin socket, without
/// stopping FPM, DNS or the dev servers: the pages being served are not cut.
/// The caller falls back to a full restart when this fails.
pub async fn reload(options: Start<'_>) -> Result<(), String> {
    let data_dir = options.data_dir;
    let server_dir = data_dir.join("server");
    write_pages(&server_dir)?;

    let caddyfile = caddyfile(data_dir, options.routes, options.ports, options.modules);
    let caddyfile_path = server_dir.join("Caddyfile");
    fs::write(&caddyfile_path, caddyfile).map_err(|error| error.to_string())?;

    // The same CLI as `run`: it adapts the Caddyfile (validating it) and posts
    // the JSON to the admin endpoint the file declares.
    let output = tokio::process::Command::new(options.frankenphp)
        .args(["reload", "--config", &caddyfile_path.to_string_lossy()])
        .env("LAIR_HOME", data_dir)
        .env("LAIR_TLD", options.tld)
        .stdin(Stdio::null())
        .output()
        .await
        .map_err(|error| format!("frankenphp reload: {error}"))?;

    if !output.status.success() {
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return Err(format!(
            "the web server did not reload ({}): {}",
            output.status,
            text.trim()
        ));
    }

    Ok(())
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
            problem: None,
            handlers: String::new(),
            reverb: None,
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
    fn hosts_block_lists_every_served_name_once() {
        let block = hosts_content(&[
            route("acme.test"),
            route("api.acme.test"),
            route("acme.test"),
        ]);

        assert!(block.starts_with("# Managed by Lair\n"), "{block}");
        assert!(block.trim_end().ends_with("# End of Lair"), "{block}");
        assert_eq!(block.matches("127.0.0.1 acme.test").count(), 1, "{block}");
        assert!(block.contains("127.0.0.1 api.acme.test"), "{block}");
        // /etc/hosts has no wildcards, unlike the Caddyfile's names.
        assert!(!block.contains('*'), "{block}");
    }

    #[test]
    fn only_the_servers_own_children_are_stale() {
        let marker = "/home/me/.local/share/lair/server";

        assert!(stale_server_process(
            "/home/me/.local/share/lair/runtimes/frankenphp/8.5.14/bin/frankenphp run --config /home/me/.local/share/lair/server/Caddyfile",
            marker
        ));
        assert!(stale_server_process(
            "php-fpm: master process (/home/me/.local/share/lair/server/fpm-8.5.14.conf)",
            marker
        ));
        // Something else of the user's, or another data directory.
        assert!(!stale_server_process(
            "vim /home/me/.local/share/lair/server/Caddyfile",
            marker
        ));
        assert!(!stale_server_process(
            "frankenphp run --config /other/lair/server/Caddyfile",
            marker
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn stopping_a_child_stops_the_workers_it_forked() {
        use tokio::io::{AsyncBufReadExt, BufReader};

        let mut command = tokio::process::Command::new("sh");
        command
            .args(["-c", "sleep 30 & echo $!; wait"])
            .stdout(Stdio::piped());
        own_group(&mut command);
        let mut child = command.spawn().expect("spawn sh");
        let stdout = child.stdout.take().expect("stdout");
        let mut line = String::new();
        BufReader::new(stdout)
            .read_line(&mut line)
            .await
            .expect("read worker pid");
        let worker: i32 = line.trim().parse().expect("worker pid");
        assert_eq!(unsafe { libc::kill(worker, 0) }, 0, "worker starts alive");

        stop_child(&mut child).await;

        let mut gone = false;
        for _ in 0..30 {
            let stat = std::fs::read_to_string(format!("/proc/{worker}/stat")).unwrap_or_default();
            let zombie = stat
                .split(')')
                .nth(1)
                .is_some_and(|rest| rest.trim_start().starts_with('Z'));
            if unsafe { libc::kill(worker, 0) } != 0 || zombie {
                gone = true;
                break;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(gone, "worker {worker} survived stopping its parent");
    }

    #[test]
    fn caddyfile_gives_the_admin_api_a_private_socket() {
        let ports = Ports {
            http: 8080,
            https: 8443,
        };
        let text = caddyfile(
            Path::new("/data"),
            &[route("acme.test")],
            ports,
            Modules::default(),
        );

        assert!(
            text.contains("admin unix//data/run/caddy-admin.sock"),
            "{text}"
        );
        assert!(!text.contains("admin off"), "{text}");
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
    fn the_http_redirect_carries_the_https_port_when_it_is_not_443() {
        let ports = Ports {
            http: 8080,
            https: 8443,
        };
        let text = caddyfile(Path::new("/data"), &[route("acme.test")], ports, Modules::default());

        assert!(text.contains("redir https://{host}:8443{uri} 308"), "{text}");
        assert!(text.contains("http_port 8080"), "{text}");
        assert!(text.contains("https_port 8443"), "{text}");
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
        assert!(text.contains("http://acme.test"));
        assert!(!text.contains("redir"), "no redirect when HTTPS is off");
        // The name still answers over HTTPS, with a page saying it is off.
        assert!(text.contains("https://acme.test"), "{text}");
        assert!(text.contains("rewrite * /https-off.html"), "{text}");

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
        // The site over HTTPS, its HTTP redirect, and the HTTP catch-all.
        assert_eq!(text.matches("import lair_site").count(), 3, "{text}");
        assert!(text.contains("encode zstd gzip"), "{text}");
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
        // The site's own block, before the catch-all for unknown names.
        let site = text.split("\nhttp://:").next().unwrap_or(&text);
        assert!(site.contains("reverse_proxy \"http://127.0.0.1:22123\""), "{site}");
        assert!(!site.contains("php_fastcgi"), "{site}");
        // A dev server that didn't start answers with a page, not a bare 502.
        assert!(site.contains("handle_errors 502 {"), "{site}");
        assert!(site.contains("rewrite * /upstream-down.html"), "{site}");
    }

    #[test]
    fn caddyfile_serves_a_page_when_a_site_cannot_be_served() {
        let ports = Ports {
            http: 80,
            https: 443,
        };

        let mut waiting = route("acme.test");
        waiting.problem = Some(Problem::MissingPhp);
        let text = caddyfile(Path::new("/data"), &[waiting], ports, Modules::default());
        assert!(text.contains("rewrite * /php-missing.html"), "{text}");
        assert!(text.contains("status 503"), "{text}");
        assert!(!text.contains("php_fastcgi"), "{text}");

        let mut rootless = route("acme.test");
        rootless.problem = Some(Problem::MissingRoot);
        let text = caddyfile(Path::new("/data"), &[rootless], ports, Modules::default());
        assert!(text.contains("rewrite * /root-missing.html"), "{text}");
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
    fn caddyfile_serves_the_catch_all_before_any_site_exists() {
        let ports = Ports {
            http: 8080,
            https: 8443,
        };
        let text = caddyfile(
            Path::new("/data"),
            &[],
            ports,
            Modules {
                certs: true,
                wake: false,
            },
        );

        assert!(text.contains("http://:8080 {"), "{text}");
        assert!(text.contains("https://:8443 {"), "{text}");
        assert!(text.contains("rewrite * /not-found.html"), "{text}");
        assert!(!text.contains("php_fastcgi"), "{text}");
    }

    #[test]
    fn caddyfile_answers_unknown_names_with_a_page() {
        let ports = Ports {
            http: 8080,
            https: 8443,
        };
        let text = caddyfile(
            Path::new("/data"),
            &[route("acme.test")],
            ports,
            Modules::default(),
        );

        // HTTP always; HTTPS only when Lair's module can issue a certificate
        // for an arbitrary name.
        assert!(text.contains("http://:8080 {"), "{text}");
        assert!(text.contains("root * \"/data/server/pages\""), "{text}");
        assert!(text.contains("rewrite * /not-found.html"), "{text}");
        assert!(!text.contains("https://:8443 {"), "{text}");

        let modules = Modules {
            certs: true,
            wake: false,
        };
        let text = caddyfile(Path::new("/data"), &[route("acme.test")], ports, modules);
        assert!(text.contains("https://:8443 {"), "{text}");
        assert_eq!(
            text.matches("get_certificate lair").count(),
            2,
            "the site and the HTTPS catch-all: {text}"
        );
    }

    #[test]
    fn the_not_found_page_is_written_before_the_server_starts() {
        let dir = std::env::temp_dir().join("lair-server-pages-test");
        let _ = fs::remove_dir_all(&dir);

        write_pages(&dir).expect("pages");

        let page = fs::read_to_string(dir.join("pages").join("not-found.html")).expect("page");
        assert!(page.contains("No site at this address"), "{page}");
        assert!(page.contains("lang=\"es\""), "{page}");

        for name in [
            "not-found.html",
            "php-missing.html",
            "root-missing.html",
            "upstream-down.html",
            "https-off.html",
        ] {
            assert!(dir.join("pages").join(name).exists(), "{name} is missing");
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn caddyfile_keeps_a_sites_handlers_in_a_route() {
        let ports = Ports {
            http: 80,
            https: 443,
        };
        let mut with_handlers = route("acme.test");
        with_handlers.handlers = "header X-Debug on\nrespond \"maintenance\" 503".to_string();

        let text = caddyfile(
            Path::new("/data"),
            &[with_handlers],
            ports,
            Modules::default(),
        );
        let site = text.split("\nhttp://:").next().unwrap_or(&text);

        // The handlers come first, inside the route that keeps the order.
        assert!(site.contains("\troute {\n"), "{site}");
        assert!(site.contains("\t\theader X-Debug on\n"), "{site}");
        assert!(site.contains("\t\trespond \"maintenance\" 503\n"), "{site}");
        assert!(site.contains("\t\tphp_fastcgi"), "{site}");
        let handlers = site.find("X-Debug").expect("handlers");
        let dispatch = site.find("php_fastcgi").expect("dispatch");
        assert!(handlers < dispatch, "handlers run before the dispatch");
    }

    #[test]
    fn caddyfile_proxies_a_sites_reverb_requests() {
        let ports = Ports {
            http: 80,
            https: 443,
        };
        let mut with_reverb = route("acme.test");
        with_reverb.reverb = Some("http://127.0.0.1:23001".to_string());

        let text = caddyfile(
            Path::new("/data"),
            &[with_reverb],
            ports,
            Modules::default(),
        );
        let site = text.split("\nhttp://:").next().unwrap_or(&text);

        assert!(site.contains("@reverb {"), "{site}");
        assert!(site.contains("path /app/* /apps/*"), "{site}");
        assert!(site.contains("reverse_proxy \"http://127.0.0.1:23001\""), "{site}");
        // Reverb's handle comes before the site's PHP dispatch.
        let reverb = site.find("@reverb").expect("reverb");
        let php = site.find("php_fastcgi").expect("php");
        assert!(reverb < php, "reverb runs first");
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
        // Only the site's own file server, not the catch-all's.
        let site = text.split("\nhttp://:").next().unwrap_or(&text);
        assert_eq!(site.matches("file_server").count(), 1, "{site}");
    }

    #[test]
    fn the_privileged_step_labels_the_dns_port_only_under_selinux() {
        let plain = privileged_script(false);
        assert!(!plain.contains("setcap"), "no capability is needed: {plain}");
        assert!(plain.contains("resolved.conf.d/lair.conf"));
        assert!(!plain.contains("semanage"), "{plain}");

        let labeled = privileged_script(true);
        assert!(labeled.contains("semanage port -a -t dns_port_t -p tcp \"$2\""));
        assert!(labeled.contains("semanage port -a -t dns_port_t -p udp \"$2\""));
        assert!(labeled.contains("semanage port -m -t dns_port_t -p tcp \"$2\""));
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
