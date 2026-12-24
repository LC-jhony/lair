use std::{
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::{
    AppState,
    binaries::{
        self, Error, composer, config, install, shims,
        manifest::{Channel, compare_versions, platform},
    },
    certs, database, debugger, dumps, logs, mail, server, services, settings, sites, tray,
};
const MAX_AGE: Duration = Duration::from_secs(6 * 60 * 60);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeVersion {
    pub version: String,
    pub build: u32,
    pub size: i64,
    pub published: String,
    pub lts: bool,
    pub prerelease: bool,
    pub yanked: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InstalledRuntimes {
    pub installed: Vec<String>,
    pub default: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeProgress {
    pub kind: String,
    pub version: String,
    pub downloaded: u64,
    pub total: u64,
}

fn package(kind: &str) -> Result<&'static str, String> {
    match kind {
        "php" => Ok("php"),
        "node" => Ok("node"),
        "frankenphp" => Ok("frankenphp"),
        other => Err(format!("unknown runtime {other:?}")),
    }
}

fn current_platform() -> Result<&'static str, String> {
    platform().ok_or_else(|| Error::Platform.to_string())
}

#[tauri::command]
pub async fn runtime_versions(
    state: State<'_, AppState>,
    kind: String,
    channel: String,
) -> Result<Vec<RuntimeVersion>, String> {
    let package = package(&kind)?;
    let platform = current_platform()?;
    let channel = Channel::parse(&channel).map_err(|error| error.to_string())?;

    let manifest = state
        .catalog
        .lock()
        .await
        .manifest(channel, MAX_AGE)
        .await
        .map_err(|error| error.to_string())?;

    Ok(manifest
        .versions(package, platform)
        .into_iter()
        .map(|(version, entry)| RuntimeVersion {
            version,
            build: entry.build,
            size: entry.size,
            published: entry.published.to_rfc3339(),
            lts: entry.lts,
            prerelease: entry.prerelease,
            yanked: entry.yank_reason(entry.build).map(str::to_string),
        })
        .collect())
}

#[tauri::command]
pub async fn runtime_install(
    app: AppHandle,
    state: State<'_, AppState>,
    kind: String,
    version: String,
    channel: String,
) -> Result<(), String> {
    let package = package(&kind)?;
    let platform = current_platform()?;
    let channel = Channel::parse(&channel).map_err(|error| error.to_string())?;

    let entry = {
        let mut catalog = state.catalog.lock().await;
        let manifest = catalog
            .manifest(channel, MAX_AGE)
            .await
            .map_err(|error| error.to_string())?;

        manifest
            .packages
            .get(package)
            .and_then(|versions| versions.get(&version))
            .and_then(|platforms| platforms.get(platform))
            .cloned()
            .ok_or_else(|| format!("{package} {version} is not published for {platform}"))?
    };

    let target = state.data_dir.join("runtimes").join(&kind).join(&version);
    let client = binaries::download_client(DOWNLOAD_TIMEOUT).map_err(|error| error.to_string())?;

    let event_kind = kind.clone();
    let event_version = version.clone();

    install::install(&client, &entry, &target, move |downloaded, total| {
        let _ = app.emit(
            "runtime://progress",
            RuntimeProgress {
                kind: event_kind.clone(),
                version: event_version.clone(),
                downloaded,
                total,
            },
        );
    })
    .await
    .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn runtime_uninstall(
    state: State<'_, AppState>,
    kind: String,
    version: String,
) -> Result<(), String> {
    package(&kind)?;
    let root = state.data_dir.join("runtimes").join(&kind);
    let target = root.join(&version);

    if !target.exists() {
        return Err(format!("{kind} {version} is not installed"));
    }

    tokio::fs::remove_dir_all(&target)
        .await
        .map_err(|error| error.to_string())?;

    let default_file = root.join("default");
    let is_default = fs::read_to_string(&default_file)
        .map(|value| value.trim() == version)
        .unwrap_or(false);

    if is_default {
        // Promote the newest version left, or clear the default when none is.
        let mut remaining: Vec<String> = fs::read_dir(&root)
            .map(|entries| {
                entries
                    .flatten()
                    .filter(|entry| {
                        entry
                            .file_type()
                            .map(|kind| kind.is_dir())
                            .unwrap_or(false)
                    })
                    .filter_map(|entry| entry.file_name().to_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        remaining.sort_by(|a, b| compare_versions(b, a));

        match remaining.first() {
            Some(next) => fs::write(&default_file, format!("{next}\n"))
                .map_err(|error| error.to_string())?,
            None => {
                let _ = fs::remove_file(&default_file);
            }
        }
    }

    // The terminal shims follow the default.
    if let Err(error) = shims::refresh(&state.data_dir) {
        log::warn!("could not refresh the shims: {error}");
    }

    Ok(())
}

#[tauri::command]
pub async fn runtime_set_default(
    state: State<'_, AppState>,
    kind: String,
    version: String,
) -> Result<(), String> {
    package(&kind)?;
    let root = state.data_dir.join("runtimes").join(&kind);

    if !root.join(&version).exists() {
        return Err(format!("{kind} {version} is not installed"));
    }

    fs::create_dir_all(&root).map_err(|error| error.to_string())?;
    fs::write(root.join("default"), format!("{version}\n")).map_err(|error| error.to_string())?;

    if let Err(error) = shims::refresh(&state.data_dir) {
        log::warn!("could not refresh the shims: {error}");
    }

    Ok(())
}

#[tauri::command]
pub fn runtime_installed(
    state: State<'_, AppState>,
    kind: String,
) -> Result<InstalledRuntimes, String> {
    package(&kind)?;
    let root = state.data_dir.join("runtimes").join(&kind);

    let default = fs::read_to_string(root.join("default"))
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());

    let mut installed = Vec::new();

    if let Ok(entries) = fs::read_dir(&root) {
        for entry in entries.flatten() {
            if entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                if let Some(name) = entry.file_name().to_str() {
                    installed.push(name.to_string());
                }
            }
        }
    }

    installed.sort_by(|a, b| compare_versions(b, a));

    Ok(InstalledRuntimes { installed, default })
}

#[tauri::command]
pub fn runtime_ini_get(
    state: State<'_, AppState>,
    kind: String,
    version: String,
) -> Result<config::IniSettings, String> {
    package(&kind)?;
    config::read(&state.data_dir, &kind, &version).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn runtime_ini_set(
    state: State<'_, AppState>,
    kind: String,
    version: String,
    memory_limit: String,
    max_execution_time: String,
    upload_max_filesize: String,
    post_max_size: String,
) -> Result<config::IniSettings, String> {
    package(&kind)?;
    config::write(
        &state.data_dir,
        &kind,
        &version,
        &memory_limit,
        &max_execution_time,
        &upload_max_filesize,
        &post_max_size,
    )
    .map_err(|error| error.to_string())
}

fn installed_default(data_dir: &std::path::Path, kind: &str) -> String {
    fs::read_to_string(data_dir.join("runtimes").join(kind).join("default"))
        .map(|value| value.trim().to_string())
        .unwrap_or_default()
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SetupStep {
    pub id: String,
    pub label: String,
    /// Required steps decide whether the setup counts as done.
    pub required: bool,
    pub ok: bool,
    pub message: String,
}

impl SetupStep {
    fn new(id: &str, label: &str, required: bool, result: Result<String, String>) -> Self {
        match result {
            Ok(message) => Self {
                id: id.to_string(),
                label: label.to_string(),
                required,
                ok: true,
                message,
            },
            Err(message) => Self {
                id: id.to_string(),
                label: label.to_string(),
                required,
                ok: false,
                message,
            },
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SetupReport {
    pub ok: bool,
    pub steps: Vec<SetupStep>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct SetupProgress {
    pub step: u32,
    pub total: u32,
    /// 0 to 1 over the whole setup, not one step.
    pub fraction: f64,
}

fn emit_setup(app: &AppHandle, step: u32, total: u32, inner: f64) {
    let fraction = ((step as f64 + inner.clamp(0.0, 1.0)) / total.max(1) as f64).clamp(0.0, 1.0);
    let _ = app.emit(
        "setup://progress",
        SetupProgress {
            step,
            total,
            fraction,
        },
    );
}

/// Installs the newest runtime of a kind from the channel's manifest, marks it
/// default when nothing valid is, and reports the version. `step` is its place
/// in the whole setup, for the single progress bar.
async fn setup_runtime(
    app: &AppHandle,
    state: &AppState,
    kind: &str,
    channel: Channel,
    step: u32,
    total: u32,
) -> Result<String, String> {
    let package = package(kind)?;
    let platform = current_platform()?;

    let (version, entry) = {
        let mut catalog = state.catalog.lock().await;
        let manifest = catalog
            .manifest(channel, MAX_AGE)
            .await
            .map_err(|error| error.to_string())?;

        manifest
            .versions(package, platform)
            .into_iter()
            .next()
            .ok_or_else(|| format!("{package} has no published builds for {platform}"))?
    };

    let target = state.data_dir.join("runtimes").join(kind).join(&version);

    if !target.exists() {
        let client =
            binaries::download_client(DOWNLOAD_TIMEOUT).map_err(|error| error.to_string())?;
        let event_kind = kind.to_string();
        let event_version = version.clone();

        install::install(&client, &entry, &target, move |downloaded, total_bytes| {
            let _ = app.emit(
                "runtime://progress",
                RuntimeProgress {
                    kind: event_kind.clone(),
                    version: event_version.clone(),
                    downloaded,
                    total: total_bytes,
                },
            );
            let inner = if total_bytes > 0 {
                downloaded as f64 / total_bytes as f64
            } else {
                0.0
            };
            emit_setup(app, step, total, inner);
        })
        .await
        .map_err(|error| error.to_string())?;
    }

    let current = installed_default(&state.data_dir, kind);
    let current_installed = !current.is_empty()
        && state
            .data_dir
            .join("runtimes")
            .join(kind)
            .join(&current)
            .exists();

    let current = if current_installed {
        current
    } else {
        fs::write(
            state.data_dir.join("runtimes").join(kind).join("default"),
            format!("{version}\n"),
        )
        .map_err(|error| error.to_string())?;
        version.clone()
    };

    // The PHP shim exports PHPRC: make sure the ini it points at exists.
    if kind == "php" || kind == "frankenphp" {
        if let Err(error) = config::read(&state.data_dir, kind, &current) {
            log::warn!("could not write the default php.ini for {kind} {current}: {error}");
        }
    }

    Ok(version)
}

/// `composer global require laravel/installer`, run with Lair's PHP and a
/// COMPOSER_HOME inside Lair's data directory.
async fn install_laravel_installer(state: &AppState) -> Result<String, String> {
    let php_version = installed_default(&state.data_dir, "php");

    if php_version.is_empty() {
        return Err("install PHP first".to_string());
    }

    let php = shims::runtime_binary(&state.data_dir, "php", &php_version, "php")
        .ok_or_else(|| "the PHP binary was not found".to_string())?;
    let phar = composer::phar(&state.data_dir);

    if !phar.exists() {
        return Err("Composer is not downloaded".to_string());
    }

    let home = composer::home(&state.data_dir);
    fs::create_dir_all(&home).map_err(|error| error.to_string())?;

    let mut command = tokio::process::Command::new(&php);
    command
        .arg(&phar)
        .args(["global", "require", "laravel/installer"])
        .env("COMPOSER_HOME", &home)
        .env("COMPOSER_NO_INTERACTION", "1")
        .stdin(Stdio::null());

    if let Ok(ini) = config::path(&state.data_dir, "php", &php_version) {
        command.env("PHPRC", ini);
    }

    let output = command
        .output()
        .await
        .map_err(|error| format!("{}: {error}", php.display()))?;

    if !output.status.success() {
        let mut text = String::from_utf8_lossy(&output.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        let tail: Vec<&str> = text.trim().lines().rev().take(8).collect();
        return Err(tail.into_iter().rev().collect::<Vec<_>>().join("\n"));
    }

    Ok(format!(
        "the laravel command is ready ({})",
        home.join("vendor").join("bin").join("laravel").display()
    ))
}

/// The welcome screen's "Set Up Lair": installs the default runtimes, Composer,
/// the Laravel installer and the terminal shims, reporting each step.
#[tauri::command]
pub async fn runtime_setup(
    app: AppHandle,
    state: State<'_, AppState>,
    channel: String,
) -> Result<SetupReport, String> {
    let channel = Channel::parse(&channel).map_err(|error| error.to_string())?;
    let domain = state.settings.lock().await.domain.clone();

    // Every project lives under ~/Lair; the Laravel installer creates them there.
    let projects = sites::projects_dir()?;
    std::fs::create_dir_all(&projects).map_err(|error| {
        format!("could not create {}: {error}", projects.display())
    })?;

    const TOTAL: u32 = 6;
    let mut step = 0;
    let mut steps = Vec::new();

    for (kind, label) in [("php", "PHP"), ("node", "Node.js")] {
        emit_setup(&app, step, TOTAL, 0.0);
        let result = setup_runtime(&app, &state, kind, channel, step, TOTAL)
            .await
            .map(|version| format!("{label} {version} is ready"));
        step += 1;
        steps.push(SetupStep::new(kind, label, true, result));
    }

    let client = binaries::download_client(DOWNLOAD_TIMEOUT).map_err(|error| error.to_string())?;
    emit_setup(&app, step, TOTAL, 0.0);
    let composer_app = app.clone();
    let composer_step = composer::ensure(&client, &state.data_dir, move |downloaded, total| {
        let _ = composer_app.emit(
            "runtime://progress",
            RuntimeProgress {
                kind: "composer".to_string(),
                version: String::new(),
                downloaded,
                total,
            },
        );
        let inner = if total > 0 {
            downloaded as f64 / total as f64
        } else {
            0.0
        };
        emit_setup(&composer_app, step, TOTAL, inner);
    })
    .await
    .map(|path| format!("Composer is ready ({})", path.display()))
    .map_err(|error| error.to_string());

    step += 1;
    steps.push(SetupStep::new("composer", "Composer", true, composer_step));

    emit_setup(&app, step, TOTAL, 0.0);
    let laravel = install_laravel_installer(&state).await;
    step += 1;
    steps.push(SetupStep::new("laravel", "Laravel installer", false, laravel));

    emit_setup(&app, step, TOTAL, 0.0);
    let shims = shims::refresh(&state.data_dir).map(|()| {
        "php, composer, node, npm, npx, frankenphp and laravel are in your terminal".to_string()
    });
    step += 1;
    steps.push(SetupStep::new("shims", "Terminal shims", true, shims));

    // The local authority plus trusting it: one administrator prompt, like
    // Flock's setup. Optional: without it everything else still works.
    emit_setup(&app, step, TOTAL, 0.0);
    let certificates = match certs::ensure_ca(&state.data_dir, &domain) {
        Err(error) => Err(error),
        Ok(_) => {
            let data_dir = state.data_dir.clone();
            tokio::task::spawn_blocking(move || certs::trust(&data_dir))
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result)
        }
    };
    steps.push(SetupStep::new(
        "certificates",
        "HTTPS certificate",
        false,
        certificates,
    ));

    // Register ~/Lair's projects: the panel and the web server (which installs
    // the Caddy front on demand) pick them up from the registry.
    let root = sites::projects_dir()?;
    let php = installed_default(&state.data_dir, "php");
    let node = installed_default(&state.data_dir, "node");

    {
        let mut list = state.sites.lock().await;
        sites::sync(&state.data_dir, &mut list, &root, &php, &node);
    }

    tray::refresh(&app).await;

    emit_setup(&app, TOTAL, TOTAL, 0.0);

    let ok = steps
        .iter()
        .filter(|step| step.required)
        .all(|step| step.ok);

    Ok(SetupReport { ok, steps })
}

#[tauri::command]
pub fn certificate_status(state: State<'_, AppState>) -> Result<certs::Status, String> {
    certs::status(&state.data_dir)
}

/// Trusts Lair's authority in the system store, asking for the administrator
/// password through polkit on Linux.
#[tauri::command]
pub async fn certificate_trust(state: State<'_, AppState>) -> Result<String, String> {
    let data_dir = state.data_dir.clone();
    tokio::task::spawn_blocking(move || certs::trust(&data_dir))
        .await
        .map_err(|error| error.to_string())?
}

/// Checks a site's Caddy directives with the real Caddy before they are
/// saved: a broken one would keep the whole server from starting (every site,
/// not just this one).
async fn validate_handlers(state: &AppState, handlers: &str) -> Result<(), String> {
    if handlers.trim().is_empty() {
        return Ok(());
    }

    let frankenphp = shims::default_version(&state.data_dir, "frankenphp").and_then(|version| {
        shims::runtime_binary(&state.data_dir, "frankenphp", &version, "frankenphp")
    });

    let Some(frankenphp) = frankenphp else {
        // Nothing to check with yet: the server reports it when it starts.
        return Ok(());
    };

    // The same shape the server writes: the handlers in a route of a site.
    let config = format!(
        "{{\n\thttp_port 80\n\thttps_port 443\n}}\n\nhttp://check.test {{\n\troute {{\n{}\n\t\trespond \"ok\"\n\t}}\n}}\n",
        handlers
            .trim()
            .lines()
            .map(|line| format!("\t\t{line}"))
            .collect::<Vec<_>>()
            .join("\n")
    );

    tokio::task::spawn_blocking(move || {
        use std::io::Write as _;

        let mut child = std::process::Command::new(&frankenphp)
            .args(["adapt", "--adapter", "caddyfile", "--config", "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("caddy adapt: {error}"))?;

        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(config.as_bytes())
                .map_err(|error| error.to_string())?;
        }

        let output = child
            .wait_with_output()
            .map_err(|error| error.to_string())?;

        if output.status.success() {
            return Ok(());
        }

        let mut text = String::from_utf8_lossy(&output.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&output.stderr));
        Err(text.trim().to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn sites_list(state: State<'_, AppState>) -> Result<Vec<sites::Site>, String> {
    Ok(state.sites.lock().await.clone())
}

/// Adds every project under ~/Lair that isn't a site yet, and returns the
/// new ones.
#[tauri::command]
pub async fn sites_sync(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<Vec<sites::Site>, String> {
    let root = sites::projects_dir()?;
    let php = installed_default(&state.data_dir, "php");
    let node = installed_default(&state.data_dir, "node");

    let added = {
        let mut list = state.sites.lock().await;
        sites::sync(&state.data_dir, &mut list, &root, &php, &node)
    };
    tray::refresh(&app).await;

    // New sites need routes in the running server.
    if !added.is_empty() {
        let _ = reload_server(&app, &state).await;
    }

    Ok(added)
}

#[tauri::command]
pub fn site_detect(path: String) -> Result<sites::Detected, String> {
    let dir = std::path::PathBuf::from(&path);

    if !dir.is_dir() {
        return Err(format!("{path} is not a directory"));
    }

    Ok(sites::detect(&dir))
}

#[tauri::command]
pub async fn site_add(
    app: AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<sites::Site, String> {
    let dir = std::path::PathBuf::from(&path);

    if !dir.is_dir() {
        return Err(format!("{path} is not a directory"));
    }

    let detected = sites::detect(&dir);
    let name = dir
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("site")
        .to_lowercase();
    let address = format!("{name}.test");
    let site = sites::Site {
        id: sites::new_id("site"),
        name,
        path: dir.display().to_string(),
        address: address.clone(),
        domains: vec![address],
        document_root: detected.document_root,
        php_version: installed_default(&state.data_dir, "php"),
        node_version: installed_default(&state.data_dir, "node"),
        served_by: "PHP-FPM".to_string(),
        status: "stopped".to_string(),
        framework: detected.framework,
        kind: detected.kind,
        reverb: false,
        reverb_port: 0,
        share: false,
        share_url: None,
        laravel_boost: false,
        worktrees: Vec::new(),
        proxies: Vec::new(),
        handlers: String::new(),
        https: true,
        http: true,
    };

    validate_handlers(&state, &site.handlers).await?;

    let mut list = state.sites.lock().await;

    if list.iter().any(|existing| existing.path == site.path) {
        return Err(format!("{} is already a site", site.path));
    }

    list.push(site.clone());
    sites::save(&state.data_dir, &list)?;
    drop(list);

    // The site's HTTPS certificate, ready for when the daemon serves it.
    if let Err(error) = certs::site_cert(&state.data_dir, &site.address) {
        log::warn!("could not issue the certificate for {}: {error}", site.address);
    }

    tray::refresh(&app).await;
    let _ = reload_server(&app, &state).await;

    Ok(site)
}

/// A free loopback port for a site's Reverb server: one no other site's
/// Reverb uses and nothing is listening on.
async fn free_reverb_port(state: &AppState) -> Result<u16, String> {
    const FIRST: u16 = 23000;
    const LAST: u16 = 24000;

    let taken: Vec<u16> = {
        let sites = state.sites.lock().await;
        sites
            .iter()
            .filter(|site| site.reverb_port != 0)
            .map(|site| site.reverb_port)
            .collect()
    };

    for port in FIRST..LAST {
        if taken.contains(&port) {
            continue;
        }

        if tokio::net::TcpListener::bind(("127.0.0.1", port))
            .await
            .is_ok()
        {
            return Ok(port);
        }
    }

    Err("there is no free port for Reverb".to_string())
}

#[tauri::command]
pub async fn site_update(
    app: AppHandle,
    state: State<'_, AppState>,
    mut site: sites::Site,
) -> Result<sites::Site, String> {
    let previous = {
        let list = state.sites.lock().await;
        list.iter()
            .find(|existing| existing.id == site.id)
            .cloned()
            .ok_or_else(|| format!("no site with id {}", site.id))?
    };

    // Broken directives would keep the whole server from starting.
    if previous.handlers != site.handlers {
        validate_handlers(&state, &site.handlers).await?;
    }

    // Reverb is the project's own WebSocket server: it needs its package and
    // a loopback port the web server proxies to.
    if site.reverb {
        if !site.has_reverb() {
            return Err("Laravel Reverb is not installed in this project".to_string());
        }

        if site.reverb_port == 0 {
            site.reverb_port = free_reverb_port(&state).await?;
        }
    }

    {
        let mut list = state.sites.lock().await;
        let slot = list
            .iter_mut()
            .find(|existing| existing.id == site.id)
            .ok_or_else(|| format!("no site with id {}", site.id))?;

        *slot = site.clone();
        sites::save(&state.data_dir, &list)?;
    }

    tray::refresh(&app).await;

    // Only a change the server actually serves restarts it. Toggling Reverb,
    // sharing or Boost is metadata and must not trigger the administrator
    // password prompt.
    if previous.needs_server_reload(&site) {
        if let Err(error) = reload_server(&app, &state).await {
            // The reload stopped the old server before the failed start, but
            // the registry must not keep a change the user could not apply
            // (for example after cancelling the password prompt).
            {
                let mut list = state.sites.lock().await;

                if let Some(slot) = list.iter_mut().find(|existing| existing.id == previous.id) {
                    *slot = previous;
                }

                let _ = sites::save(&state.data_dir, &list);
            }
            tray::refresh(&app).await;

            return Err(error);
        }
    }

    Ok(site)
}

#[tauri::command]
pub async fn site_remove(
    app: AppHandle,
    state: State<'_, AppState>,
    id: String,
) -> Result<(), String> {
    {
        let mut list = state.sites.lock().await;
        list.retain(|site| site.id != id);
        sites::save(&state.data_dir, &list)?;
    }
    tray::refresh(&app).await;
    let _ = reload_server(&app, &state).await;
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServiceInfo {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub port: u16,
    pub version: String,
    pub latest_version: Option<String>,
    pub versions: Vec<String>,
    pub status: String,
    pub size: u64,
    pub connection: String,
    pub database: String,
}

fn effective_port(registry: &services::Registry, kind: &services::Kind) -> u16 {
    registry
        .get(kind.id)
        .map(|entry| entry.port)
        .filter(|port| *port != 0)
        .unwrap_or(kind.port)
}

#[tauri::command]
pub async fn services_list(
    state: State<'_, AppState>,
    channel: String,
) -> Result<Vec<ServiceInfo>, String> {
    let platform = current_platform()?;
    let channel = Channel::parse(&channel).map_err(|error| error.to_string())?;
    let manifest = state
        .catalog
        .lock()
        .await
        .manifest(channel, MAX_AGE)
        .await
        .map_err(|error| error.to_string())?;
    let running = {
        let mut procs = state.procs.lock().await;
        let _ = procs.reap();
        procs.running_ids()
    };
    let registry = state.services.lock().await.clone();

    Ok(services::KINDS
        .iter()
        .map(|kind| {
            let entry = registry.get(kind.id).cloned().unwrap_or_default();
            let versions: Vec<String> = manifest
                .versions(kind.package, platform)
                .into_iter()
                .map(|(version, _)| version)
                .collect();
            let latest = versions.first().cloned();
            let installed = !entry.version.is_empty()
                && services::runtime_dir(&state.data_dir, kind.id, &entry.version)
                    .map(|dir| dir.exists())
                    .unwrap_or(false);
            let size = if installed {
                services::runtime_dir(&state.data_dir, kind.id, &entry.version)
                    .map(|dir| services::dir_size(&dir))
                    .unwrap_or(0)
            } else {
                0
            };
            let port = effective_port(&registry, kind);
            let status = if !installed {
                "not-installed"
            } else if running.contains(kind.id) {
                "running"
            } else {
                "stopped"
            };

            ServiceInfo {
                id: kind.id.to_string(),
                name: kind.name.to_string(),
                category: kind.category.to_string(),
                description: kind.description.to_string(),
                port,
                version: if installed {
                    entry.version
                } else {
                    String::new()
                },
                latest_version: latest,
                versions,
                status: status.to_string(),
                size,
                connection: kind.connection(port),
                database: kind.database().to_string(),
            }
        })
        .collect())
}

#[tauri::command]
pub async fn service_install(
    state: State<'_, AppState>,
    id: String,
    version: Option<String>,
    channel: String,
) -> Result<(), String> {
    let kind = services::kind(&id).ok_or_else(|| format!("unknown service {id:?}"))?;
    let platform = current_platform()?;
    let channel = Channel::parse(&channel).map_err(|error| error.to_string())?;

    let (chosen, entry) = {
        let mut catalog = state.catalog.lock().await;
        let manifest = catalog
            .manifest(channel, MAX_AGE)
            .await
            .map_err(|error| error.to_string())?;
        let versions = manifest.versions(kind.package, platform);
        let found = match &version {
            Some(wanted) => versions.into_iter().find(|(version, _)| version == wanted),
            None => versions.into_iter().next(),
        };

        found.ok_or_else(|| match &version {
            Some(wanted) => format!("{} {wanted} is not published for {platform}", kind.package),
            None => format!("{} has no published builds", kind.package),
        })?
    };

    let target = services::runtime_dir(&state.data_dir, kind.id, &chosen)
        .ok_or_else(|| format!("invalid version {chosen:?}"))?;

    if !target.exists() {
        let client =
            binaries::download_client(DOWNLOAD_TIMEOUT).map_err(|error| error.to_string())?;

        install::install(&client, &entry, &target, |_, _| {})
            .await
            .map_err(|error| error.to_string())?;
    }

    let mut registry = state.services.lock().await;
    let slot = registry.entry(kind.id.to_string()).or_default();
    slot.version = chosen;
    slot.running = false;
    if slot.port == 0 {
        slot.port = kind.port;
    }
    services::save(&state.data_dir, &registry)
}

#[tauri::command]
pub async fn service_uninstall(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let kind = services::kind(&id).ok_or_else(|| format!("unknown service {id:?}"))?;
    let mut registry = state.services.lock().await;

    if let Some(entry) = registry.get(&id) {
        if entry.running {
            return Err(format!("stop {} before uninstalling it", kind.name));
        }

        if let Some(dir) = services::runtime_dir(&state.data_dir, kind.id, &entry.version) {
            if dir.exists() {
                tokio::fs::remove_dir_all(&dir)
                    .await
                    .map_err(|error| error.to_string())?;
            }
        }
    }

    registry.remove(&id);
    services::save(&state.data_dir, &registry)
}

#[tauri::command]
pub async fn service_set_port(
    state: State<'_, AppState>,
    id: String,
    port: u16,
) -> Result<(), String> {
    let kind = services::kind(&id).ok_or_else(|| format!("unknown service {id:?}"))?;

    if !(1024..=65535).contains(&port) {
        return Err("port must be between 1024 and 65535".to_string());
    }

    let mut registry = state.services.lock().await;

    for other in services::KINDS {
        if other.id != kind.id && effective_port(&registry, other) == port {
            return Err(format!("port {port} is used by {}", other.name));
        }
    }

    registry.entry(kind.id.to_string()).or_default().port = port;
    services::save(&state.data_dir, &registry)
}

#[tauri::command]
pub async fn service_start(state: State<'_, AppState>, id: String) -> Result<(), String> {
    start_service(&state, &id).await
}

/// Starts one service and records it as the desired state. Shared by the
/// `service_start` command and the startup that follows a previous run.
pub async fn start_service(state: &AppState, id: &str) -> Result<(), String> {
    let kind = services::kind(id).ok_or_else(|| format!("unknown service {id:?}"))?;

    let (version, port) = {
        let registry = state.services.lock().await;
        let version = registry
            .get(id)
            .map(|entry| entry.version.clone())
            .filter(|version| !version.is_empty())
            .ok_or_else(|| format!("install {} first", kind.name))?;
        (version, effective_port(&registry, kind))
    };

    let install_dir = services::runtime_dir(&state.data_dir, kind.id, &version)
        .ok_or_else(|| format!("invalid version {version:?}"))?;

    if !install_dir.exists() {
        return Err(format!("{version} is not installed on disk"));
    }

    let launch = services::prepare(&state.data_dir, kind, &install_dir, port).await?;
    let log = services::log_file(&state.data_dir, kind.id);
    state.procs.lock().await.start(kind.id, launch, &log)?;

    let mut registry = state.services.lock().await;
    registry.entry(kind.id.to_string()).or_default().running = true;
    services::save(&state.data_dir, &registry)
}

#[tauri::command]
pub async fn service_stop(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let kind = services::kind(&id).ok_or_else(|| format!("unknown service {id:?}"))?;

    state.procs.lock().await.stop(kind.id).await?;

    let mut registry = state.services.lock().await;
    if let Some(entry) = registry.get_mut(kind.id) {
        entry.running = false;
    }
    services::save(&state.data_dir, &registry)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtensionInfo {
    pub name: String,
    pub package: String,
    pub latest: Option<String>,
    pub installed: String,
}

fn installed_extension_version(root: &std::path::Path, name: &str, major: &str) -> String {
    services::extension_dir(root, name, major)
        .and_then(|dir| fs::read_dir(dir).ok())
        .and_then(|entries| entries.flatten().next())
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .unwrap_or_default()
}

#[tauri::command]
pub async fn postgres_extensions(
    state: State<'_, AppState>,
    channel: String,
) -> Result<Vec<ExtensionInfo>, String> {
    let platform = current_platform()?;
    let channel = Channel::parse(&channel).map_err(|error| error.to_string())?;
    let version = state
        .services
        .lock()
        .await
        .get("postgres")
        .map(|entry| entry.version.clone())
        .unwrap_or_default();

    if version.is_empty() {
        return Err("install PostgreSQL first".to_string());
    }

    let major = services::postgres_major(&version);
    let manifest = state
        .catalog
        .lock()
        .await
        .manifest(channel, MAX_AGE)
        .await
        .map_err(|error| error.to_string())?;

    Ok(services::EXTENSIONS
        .iter()
        .map(|name| {
            let package = format!("{name}-pg{major}");
            let latest = manifest
                .versions(&package, platform)
                .into_iter()
                .next()
                .map(|(version, _)| version);

            ExtensionInfo {
                name: name.to_string(),
                installed: installed_extension_version(&state.data_dir, name, &major),
                package,
                latest,
            }
        })
        .collect())
}

#[tauri::command]
pub async fn postgres_extension_install(
    state: State<'_, AppState>,
    name: String,
    channel: String,
) -> Result<(), String> {
    if !services::EXTENSIONS.contains(&name.as_str()) {
        return Err(format!("unknown extension {name:?}"));
    }

    let platform = current_platform()?;
    let channel = Channel::parse(&channel).map_err(|error| error.to_string())?;
    let (major, pg_dir) = {
        let registry = state.services.lock().await;
        let version = registry
            .get("postgres")
            .map(|entry| entry.version.clone())
            .filter(|version| !version.is_empty())
            .ok_or_else(|| "install PostgreSQL first".to_string())?;
        let major = services::postgres_major(&version);
        let dir = services::runtime_dir(&state.data_dir, "postgres", &version)
            .ok_or_else(|| "invalid postgres version".to_string())?;
        (major, dir)
    };
    let package = format!("{name}-pg{major}");
    let (chosen, entry) = {
        let mut catalog = state.catalog.lock().await;
        let manifest = catalog
            .manifest(channel, MAX_AGE)
            .await
            .map_err(|error| error.to_string())?;
        manifest
            .versions(&package, platform)
            .into_iter()
            .next()
            .ok_or_else(|| format!("{package} has no published builds"))?
    };
    let dir = services::extension_dir(&state.data_dir, &name, &major)
        .ok_or_else(|| "invalid extension".to_string())?
        .join(&chosen);

    if !dir.exists() {
        let client =
            binaries::download_client(DOWNLOAD_TIMEOUT).map_err(|error| error.to_string())?;

        install::install(&client, &entry, &dir, |_, _| {})
            .await
            .map_err(|error| error.to_string())?;
    }

    services::link_extension(&pg_dir, &dir)
}

#[tauri::command]
pub async fn postgres_extension_remove(
    state: State<'_, AppState>,
    name: String,
) -> Result<(), String> {
    if !services::EXTENSIONS.contains(&name.as_str()) {
        return Err(format!("unknown extension {name:?}"));
    }

    let major = {
        let registry = state.services.lock().await;
        let version = registry
            .get("postgres")
            .map(|entry| entry.version.clone())
            .filter(|version| !version.is_empty())
            .ok_or_else(|| "install PostgreSQL first".to_string())?;
        services::postgres_major(&version)
    };
    let dir = services::extension_dir(&state.data_dir, &name, &major)
        .ok_or_else(|| "invalid extension".to_string())?;

    if dir.exists() {
        tokio::fs::remove_dir_all(&dir)
            .await
            .map_err(|error| error.to_string())?;
    }

    Ok(())
}

#[tauri::command]
pub async fn mail_start(state: State<'_, AppState>, port: Option<u16>) -> Result<String, String> {
    let mut running = state.mail.lock().await;

    if let Some(server) = running.as_ref() {
        return Ok(server.addr.clone());
    }

    let server = mail::start(&state.data_dir, port.unwrap_or(mail::DEFAULT_PORT)).await?;
    let addr = server.addr.clone();
    *running = Some(server);
    Ok(addr)
}

#[tauri::command]
pub async fn mail_stop(state: State<'_, AppState>) -> Result<(), String> {
    if let Some(server) = state.mail.lock().await.take() {
        server.task.abort();
    }

    Ok(())
}

#[tauri::command]
pub async fn mail_status(state: State<'_, AppState>) -> Result<Option<String>, String> {
    Ok(state
        .mail
        .lock()
        .await
        .as_ref()
        .map(|server| server.addr.clone()))
}

#[tauri::command]
pub async fn mail_list(state: State<'_, AppState>) -> Result<Vec<mail::Message>, String> {
    Ok(mail::list(&state.data_dir))
}

#[tauri::command]
pub async fn mail_read(state: State<'_, AppState>, path: String) -> Result<String, String> {
    mail::read_message(&state.data_dir, &path)
}

#[tauri::command]
pub async fn mail_clear(state: State<'_, AppState>, inbox: String) -> Result<(), String> {
    mail::clear(&state.data_dir, &inbox)
}

#[tauri::command]
pub async fn dumps_list(state: State<'_, AppState>) -> Result<Vec<dumps::DumpRequest>, String> {
    Ok(dumps::requests(&state.data_dir))
}

#[tauri::command]
pub async fn dump_append(
    state: State<'_, AppState>,
    entry: dumps::Entry,
) -> Result<dumps::Entry, String> {
    // The capture switch (top bar) decides whether the agent's events are kept.
    if !state.settings.lock().await.capture_dumps {
        return Ok(entry);
    }

    dumps::append(&state.data_dir, entry)
}

#[tauri::command]
pub async fn dumps_clear(state: State<'_, AppState>) -> Result<(), String> {
    dumps::clear(&state.data_dir)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebuggerInfo {
    pub state: debugger::DebuggerState,
    pub xdebug: Vec<String>,
}

#[tauri::command]
pub async fn debugger_get(state: State<'_, AppState>) -> Result<DebuggerInfo, String> {
    Ok(DebuggerInfo {
        state: state.debugger.lock().await.clone(),
        xdebug: debugger::xdebug_versions(&state.data_dir),
    })
}

#[tauri::command]
pub async fn debugger_save(
    state: State<'_, AppState>,
    next: debugger::DebuggerState,
) -> Result<debugger::DebuggerState, String> {
    *state.debugger.lock().await = next.clone();
    debugger::save(&state.data_dir, &next)?;
    Ok(next)
}

/// Whether something (an IDE's Xdebug listener) accepts connections on port.
#[tauri::command]
pub async fn debugger_probe(port: u16) -> Result<bool, String> {
    let attempt = tokio::net::TcpStream::connect(("127.0.0.1", port));

    match tokio::time::timeout(std::time::Duration::from_millis(800), attempt).await {
        Ok(Ok(_)) => Ok(true),
        Ok(Err(_)) | Err(_) => Ok(false),
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebuggerStatus {
    pub listening: Option<String>,
    pub sessions: Vec<debugger::SessionView>,
}

/// Listens on the DBGp port so Xdebug can connect to lair itself.
#[tauri::command]
pub async fn debugger_listen(
    state: State<'_, AppState>,
    port: Option<u16>,
) -> Result<String, String> {
    let (port, breakpoints) = {
        let debugger = state.debugger.lock().await;
        (port.unwrap_or(debugger.port), debugger.breakpoints.clone())
    };

    debugger::listen(&state.debug_space, port, breakpoints).await
}

#[tauri::command]
pub async fn debugger_unlisten(state: State<'_, AppState>) -> Result<(), String> {
    state.debug_space.stop_listening();
    Ok(())
}

#[tauri::command]
pub async fn debugger_status(state: State<'_, AppState>) -> Result<DebuggerStatus, String> {
    Ok(DebuggerStatus {
        listening: state.debug_space.listening(),
        sessions: state.debug_space.sessions(),
    })
}

/// Sends a DBGp command to one attached session.
#[tauri::command]
pub async fn debugger_resume(
    state: State<'_, AppState>,
    session: String,
    action: String,
) -> Result<(), String> {
    let handle = state
        .debug_space
        .find(&session)
        .ok_or_else(|| format!("no session {session}"))?;
    let name = match action.as_str() {
        "run" => "run",
        "step_into" => "step_into",
        "step_over" => "step_over",
        "step_out" => "step_out",
        "stop" => "stop",
        other => return Err(format!("unknown action {other:?}")),
    };

    handle.command(name).await
}

#[tauri::command]
pub async fn logs_sources(state: State<'_, AppState>) -> Result<Vec<logs::Source>, String> {
    let sites = state.sites.lock().await.clone();
    Ok(logs::sources(&state.log_dir, &sites))
}

#[tauri::command]
pub async fn logs_read(
    state: State<'_, AppState>,
    path: String,
    limit: Option<usize>,
) -> Result<Vec<logs::Entry>, String> {
    let sites = state.sites.lock().await.clone();
    logs::read(&state.log_dir, &sites, &path, limit.unwrap_or(200))
}

#[tauri::command]
pub async fn logs_clear(state: State<'_, AppState>, path: String) -> Result<(), String> {
    let sites = state.sites.lock().await.clone();
    logs::clear(&state.log_dir, &sites, &path)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppVersions {
    pub lair: String,
    pub tauri: String,
    pub php: String,
    pub node: String,
    pub frankenphp: String,
    pub os: String,
    pub data_dir: String,
}

#[tauri::command]
pub async fn app_versions(state: State<'_, AppState>) -> Result<AppVersions, String> {
    let default_of = |kind: &str| {
        fs::read_to_string(state.data_dir.join("runtimes").join(kind).join("default"))
            .map(|value| value.trim().to_string())
            .ok()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| "None".to_string())
    };

    Ok(AppVersions {
        lair: env!("CARGO_PKG_VERSION").to_string(),
        tauri: tauri::VERSION.to_string(),
        php: default_of("php"),
        node: default_of("node"),
        frankenphp: default_of("frankenphp"),
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        data_dir: state.data_dir.display().to_string(),
    })
}

/// Sizes the main window for the current screen: the welcome screen is a
/// small fixed dialog, the Lair window a large resizable one.
#[tauri::command]
pub async fn window_resize(
    app: AppHandle,
    width: f64,
    height: f64,
    resizable: bool,
) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "the main window is not available".to_string())?;

    window
        .set_resizable(resizable)
        .map_err(|error| error.to_string())?;
    window
        .set_size(tauri::LogicalSize::new(width, height))
        .map_err(|error| error.to_string())?;
    window.center().map_err(|error| error.to_string())
}

/// Restores the Lair window after the welcome screen: its size from
/// tauri.conf.json (captured at startup), resizable and centered.
#[tauri::command]
pub async fn window_main(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let window = app
        .get_webview_window("main")
        .ok_or_else(|| "the main window is not available".to_string())?;
    let size = *state
        .window_size
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());

    window
        .set_resizable(true)
        .map_err(|error| error.to_string())?;

    if let Some((width, height)) = size {
        window
            .set_size(tauri::LogicalSize::new(width, height))
            .map_err(|error| error.to_string())?;
    }

    window.center().map_err(|error| error.to_string())
}

fn emit_uninstall(app: &AppHandle, step: u32, fraction: f64) {
    // Six stages: stop everything, shims, login item, certificate, data
    // folder, system installation.
    const TOTAL: u32 = 6;
    let fraction = ((step as f64 + fraction.clamp(0.0, 1.0)) / TOTAL as f64).clamp(0.0, 1.0);
    let _ = app.emit(
        "uninstall://progress",
        SetupProgress {
            step,
            total: TOTAL,
            fraction,
        },
    );
}

/// What the uninstall actually removed, so the UI can say it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallReport {
    /// The system installation removed, when there was one ("lair (deb)").
    pub system_removed: Option<String>,
    /// Non-fatal problems (a declined password, a locked file).
    pub warnings: Vec<String>,
}

/// Removes the Lair installed on the system: the package that owns this
/// executable, or the AppImage file. Returns what was removed, if anything.
fn remove_system_install() -> Result<Option<String>, String> {
    // An AppImage is the installation: the file itself.
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let path = std::path::PathBuf::from(appimage);
        fs::remove_file(&path)
            .map_err(|error| format!("could not remove {}: {error}", path.display()))?;
        return Ok(Some(format!("AppImage {}", path.display())));
    }

    let exe = std::env::current_exe().map_err(|error| error.to_string())?;
    let exe = exe.canonicalize().unwrap_or(exe);
    let exe = exe.to_string_lossy().to_string();

    // Debian/Ubuntu: which package owns the binary.
    let deb = std::process::Command::new("dpkg").args(["-S", &exe]).output();
    if let Ok(output) = deb {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some(package) = text.split(':').next().map(str::trim).filter(|p| !p.is_empty()) {
                let status = std::process::Command::new("pkexec")
                    .args(["dpkg", "-r", package])
                    .stdin(Stdio::null())
                    .status()
                    .map_err(|error| format!("pkexec: {error}"))?;
                if !status.success() {
                    return Err("the administrator step was cancelled".to_string());
                }
                return Ok(Some(format!("{package} (deb)")));
            }
        }
    }

    // Fedora/RHEL: rpm owns it.
    let rpm = std::process::Command::new("rpm").args(["-qf", &exe]).output();
    if let Ok(output) = rpm {
        if output.status.success() {
            let package = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !package.is_empty() {
                let status = std::process::Command::new("pkexec")
                    .args(["rpm", "-e", &package])
                    .stdin(Stdio::null())
                    .status()
                    .map_err(|error| format!("pkexec: {error}"))?;
                if !status.success() {
                    return Err("the administrator step was cancelled".to_string());
                }
                return Ok(Some(format!("{package} (rpm)")));
            }
        }
    }

    Ok(None)
}

/// The About panel's uninstall: removes everything the setup configured
/// (running services, runtimes, Composer and its global packages, shims and
/// PATH, the login item, the trusted certificate, the data folder and, when
/// asked, the system installation) and reports what it removed.
#[tauri::command]
pub async fn app_uninstall(
    app: AppHandle,
    state: State<'_, AppState>,
    remove_system: bool,
) -> Result<UninstallReport, String> {
    let mut warnings = Vec::new();
    emit_uninstall(&app, 0, 0.0);

    // Stop what keeps files open in the data folder: the web server, the
    // mail catcher and every managed service (databases, caches…).
    if let Some(mut running) = state.server.lock().await.take() {
        running.kill_now();
    }
    emit_uninstall(&app, 0, 0.3);

    if let Some(server) = state.mail.lock().await.take() {
        server.task.abort();
    }
    emit_uninstall(&app, 0, 0.6);

    {
        let mut procs = state.procs.lock().await;
        for id in procs.running_ids() {
            if let Err(error) = procs.stop(&id).await {
                warnings.push(format!("could not stop {id}: {error}"));
            }
        }
    }
    emit_uninstall(&app, 0, 1.0);

    shims::remove(&state.data_dir)?;
    emit_uninstall(&app, 1, 1.0);

    if let Err(error) = crate::autostart::set(false) {
        log::warn!("could not remove the login item: {error}");
        warnings.push(format!("login item: {error}"));
    }
    emit_uninstall(&app, 2, 1.0);

    // A declined password leaves the certificate trusted, but the rest goes on.
    let certs_dir = state.data_dir.clone();
    let untrusted = tokio::task::spawn_blocking(move || certs::untrust(&certs_dir))
        .await
        .map_err(|error| error.to_string())
        .and_then(|result| result);

    if let Err(error) = untrusted {
        log::warn!("could not untrust the certificate: {error}");
        warnings.push(format!("certificate: {error}"));
    }
    emit_uninstall(&app, 3, 1.0);

    // Lair's DNS drop-in (and its SELinux port label) is a system file too.
    match tokio::task::spawn_blocking(server::remove_resolved).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => warnings.push(format!("DNS setup: {error}")),
        Err(error) => warnings.push(format!("DNS setup: {error}")),
    }

    if state.data_dir.exists() {
        fs::remove_dir_all(&state.data_dir).map_err(|error| error.to_string())?;
    }

    // The webview profile, the desktop entry and the icons live outside the
    // data folder; an uninstall that leaves them behind is not one.
    let identifier = app.config().identifier.clone();
    let mut leftovers = Vec::new();

    if let Ok(dir) = app.path().app_data_dir() {
        leftovers.push(dir);
    }
    if let Ok(dir) = app.path().app_cache_dir() {
        leftovers.push(dir);
    }
    if let Ok(dir) = app.path().data_dir() {
        leftovers.push(dir.join("applications").join(format!("{identifier}.desktop")));
        for size in ["32x32", "128x128", "256x256"] {
            leftovers.push(
                dir.join("icons/hicolor")
                    .join(size)
                    .join("apps")
                    .join(format!("{identifier}.png")),
            );
        }
    }

    for path in leftovers {
        if !path.exists() {
            continue;
        }
        if let Err(error) = fs::remove_dir_all(&path).or_else(|_| fs::remove_file(&path)) {
            warnings.push(format!("could not remove {}: {error}", path.display()));
        }
    }
    emit_uninstall(&app, 4, 1.0);

    // Last: removing the package deletes the binary this process runs from.
    // The running process survives it; the UI quits afterwards.
    let mut system_removed = None;

    if remove_system {
        emit_uninstall(&app, 5, 0.0);
        match tokio::task::spawn_blocking(remove_system_install).await {
            Ok(Ok(removed)) => {
                if removed.is_none() {
                    warnings.push("no system installation found".to_string());
                }
                system_removed = removed;
            }
            Ok(Err(error)) => {
                log::warn!("could not remove the system installation: {error}");
                warnings.push(format!("system installation: {error}"));
            }
            Err(error) => warnings.push(format!("system installation: {error}")),
        }
    }
    emit_uninstall(&app, 6, 0.0);

    // The process still holds the old state in memory. Reset it so a reload
    // shows the welcome again when Lair was not removed from the system.
    *state.settings.lock().await = settings::Settings::default();
    *state.sites.lock().await = Vec::new();
    *state.services.lock().await = services::Registry::new();
    *state.debugger.lock().await = debugger::DebuggerState::default();

    Ok(UninstallReport {
        system_removed,
        warnings,
    })
}

#[tauri::command]
pub fn app_quit(app: AppHandle) {
    app.exit(0);
}

#[tauri::command]
pub fn app_restart(app: AppHandle) {
    app.restart();
}

#[tauri::command]
pub async fn settings_get(state: State<'_, AppState>) -> Result<settings::Settings, String> {
    let mut current = state.settings.lock().await.clone();
    current.data_dir = state.data_dir.display().to_string();
    Ok(current)
}

#[tauri::command]
pub async fn settings_save(
    app: AppHandle,
    state: State<'_, AppState>,
    next: settings::Settings,
) -> Result<settings::Settings, String> {
    let setup_was_completed = state.settings.lock().await.setup_completed;
    let mut saved = next;
    saved.data_dir = state.data_dir.display().to_string();
    settings::save(&state.data_dir, &saved)?;
    *state.settings.lock().await = saved.clone();

    // The login switch is applied, not only stored.
    if let Err(error) = crate::autostart::set(saved.open_at_login) {
        log::warn!("could not change the login item: {error}");
    }

    // The first-run setup installs the toolchain; the web server (and the
    // Caddy front it installs on demand) starts once it is done.
    if saved.setup_completed && !setup_was_completed {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            let state = handle.state::<AppState>();

            if let Err(error) = start_server(&handle, &state).await {
                log::info!("server not started after the setup: {error}");
            }
        });
    }

    Ok(saved)
}

#[tauri::command]
pub async fn server_status(state: State<'_, AppState>) -> Result<server::ServerStatus, String> {
    let mut slot = state.server.lock().await;

    if let Some(running) = slot.as_mut() {
        if running.alive() {
            return Ok(server::ServerStatus {
                running: true,
                http_port: running.ports.http,
                https_port: running.ports.https,
                sites: running.sites,
            });
        }

        if let Some(stale) = slot.take() {
            stale.stop().await;
        }
    }

    Ok(server::ServerStatus {
        running: false,
        http_port: 80,
        https_port: 443,
        sites: 0,
    })
}

/// Serves every registered site: PHP-FPM per version, Caddy from the
/// FrankenPHP package (installed on demand), the local DNS and the trusted
/// certificate. One administrator prompt the first time.
pub(crate) async fn start_server(
    app: &AppHandle,
    state: &AppState,
) -> Result<server::ServerStatus, String> {
    // One server operation at a time: two starts would bind 80/443 twice
    // (SO_REUSEPORT) and leave an unreferenced set of processes behind.
    let _guard = state.server_ops.lock().await;
    start_server_locked(app, state).await
}

/// What starting the server needs, built before touching anything: the Caddy
/// binary, the plan for the sites, the modules it has and the ports. The
/// in-place reload compares it with the running server.
struct Prepared {
    frankenphp: PathBuf,
    plan: server::Plan,
    modules: server::Modules,
    tld: String,
    ports: server::Ports,
}

async fn prepare_server(app: &AppHandle, state: &AppState) -> Result<Prepared, String> {
    // FrankenPHP is the Caddy front: install it on demand.
    let mut franken = shims::default_version(&state.data_dir, "frankenphp");

    if franken.is_none() {
        let channel = Channel::parse(&state.settings.lock().await.update_channel)
            .map_err(|error| error.to_string())?;
        setup_runtime(app, state, "frankenphp", channel, 0, 1).await?;
        franken = shims::default_version(&state.data_dir, "frankenphp");
    }

    let frankenphp = franken
        .and_then(|version| {
            shims::runtime_binary(&state.data_dir, "frankenphp", &version, "frankenphp")
        })
        .ok_or_else(|| "the FrankenPHP binary was not found".to_string())?;
    // Lair's own Caddy build adds the on-demand certificate and wake modules.
    let modules = server::Modules::detect(&frankenphp);

    let (domain, http_port, https_port) = {
        let settings = state.settings.lock().await;
        (
            settings.domain.clone(),
            settings.http_port,
            settings.https_port,
        )
    };
    let tld = domain.trim_start_matches('.').to_string();
    let sites = state.sites.lock().await.clone();

    // Starting with no sites is fine: the server still answers the local TLD
    // with the catch-all page, and the UI stays usable while the first
    // project is created.
    let debug = state.debugger.lock().await.clone();
    let plan = server::plan(&state.data_dir, &sites, &domain, &debug)?;

    Ok(Prepared {
        frankenphp,
        plan,
        modules,
        tld,
        ports: server::Ports {
            http: http_port,
            https: https_port,
        },
    })
}

impl Prepared {
    fn start<'a>(&'a self, data_dir: &'a Path, privileged: bool) -> server::Start<'a> {
        server::Start {
            data_dir,
            routes: &self.plan.routes,
            frankenphp: &self.frankenphp,
            fpm: &self.plan.fpm,
            xdebug_fpm: &self.plan.xdebug_fpm,
            xdebug_port: self.plan.xdebug_port,
            dev: &self.plan.dev,
            reverb: &self.plan.reverb,
            modules: self.modules,
            tld: &self.tld,
            ports: self.ports,
            privileged,
        }
    }

    /// The PHP pools a plan needs, labelled as the server names them.
    fn pool_labels(&self) -> Vec<String> {
        let mut pools: Vec<String> = self.plan.fpm.keys().cloned().collect();
        pools.extend(
            self.plan
                .xdebug_fpm
                .keys()
                .map(|version| format!("{version} (xdebug)")),
        );
        pools
    }

    /// Whether the running server already has everything a reload cannot
    /// change (pools, dev servers, ports, TLD): only Caddy's routes differ.
    fn reloadable(&self, running: &server::Running) -> bool {
        let mut expected = self.pool_labels();
        let mut current: Vec<String> = running.pools().into_iter().map(str::to_string).collect();
        expected.sort();
        current.sort();

        running.ports.http == self.ports.http
            && running.ports.https == self.ports.https
            && running.tld == self.tld
            && running.xdebug_port == self.plan.xdebug_port
            && current == expected
            && running.devs.specs() == self.plan.dev
            && running.reverbs() == self.plan.reverb.iter().collect::<Vec<_>>()
    }
}

async fn start_server_locked(
    app: &AppHandle,
    state: &AppState,
) -> Result<server::ServerStatus, String> {
    // One server per machine: the background daemon may hold the ports.
    if crate::daemon::active() {
        return Err(
            "the Lair background daemon is running: stop it (`lair daemon stop`) to use the app's server"
                .to_string(),
        );
    }

    {
        let mut slot = state.server.lock().await;

        if let Some(running) = slot.as_mut() {
            if running.alive() {
                return Ok(server::ServerStatus {
                    running: true,
                    http_port: running.ports.http,
                    https_port: running.ports.https,
                    sites: running.sites,
                });
            }

            if let Some(stale) = slot.take() {
                stale.stop().await;
            }
        }
    }

    let prepared = prepare_server(app, state).await?;
    let running = server::start(prepared.start(&state.data_dir, true)).await?;

    let status = server::ServerStatus {
        running: true,
        http_port: running.ports.http,
        https_port: running.ports.https,
        sites: running.sites,
    };
    *state.server.lock().await = Some(running);
    Ok(status)
}

#[tauri::command]
pub async fn server_start(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<server::ServerStatus, String> {
    start_server(&app, &state).await
}

/// Rebuilds the web server after the site list changed. When only the routes
/// changed, Caddy swaps its configuration through the admin socket and FPM,
/// DNS and the dev servers keep running; anything a reload cannot change
/// (pools, dev servers, ports, TLD) falls back to a full restart. Serialized
/// so two changes cannot start two servers. Returns the start error so
/// callers can undo their change.
pub(crate) async fn reload_server(app: &AppHandle, state: &AppState) -> Result<(), String> {
    let _guard = state.server_ops.lock().await;
    let running = state.server.lock().await.take();

    let Some(mut running) = running else {
        return start_server_locked(app, state).await.map(|_| ());
    };

    if !running.alive() {
        running.stop().await;
        return start_server_locked(app, state).await.map(|_| ());
    }

    let prepared = match prepare_server(app, state).await {
        Ok(prepared) => prepared,
        Err(error) => {
            running.stop().await;
            return Err(error);
        }
    };

    if !prepared.reloadable(&running) {
        running.stop().await;
        return start_server_locked(app, state).await.map(|_| ());
    }

    // The served names may have changed: /etc/hosts follows them (it only
    // prompts when it is out of date). A cancelled prompt keeps the old
    // server, still serving the old routes.
    let hosts = server::hosts_content(&prepared.plan.routes);
    let data_dir = state.data_dir.clone();
    let tld = prepared.tld.clone();
    let dns_port = running.dns_port;
    let privileged =
        tokio::task::spawn_blocking(move || server::privileged(&data_dir, &hosts, &tld, dns_port))
            .await
            .map_err(|error| error.to_string())?;

    if let Err(error) = privileged {
        *state.server.lock().await = Some(running);
        return Err(error);
    }

    match server::reload(prepared.start(&state.data_dir, true)).await {
        Ok(()) => {
            // The same processes, serving the new route list.
            running.sites = prepared.plan.routes.len();
            *state.server.lock().await = Some(running);
            Ok(())
        }
        Err(error) => {
            log::info!("reload failed, restarting the server: {error}");
            running.stop().await;
            start_server_locked(app, state).await.map(|_| ())
        }
    }
}

#[tauri::command]
pub async fn server_stop(state: State<'_, AppState>) -> Result<server::ServerStatus, String> {
    // Waits for any start in flight instead of racing it.
    let _guard = state.server_ops.lock().await;

    if let Some(running) = state.server.lock().await.take() {
        running.stop().await;
    }

    Ok(server::ServerStatus {
        running: false,
        http_port: 80,
        https_port: 443,
        sites: 0,
    })
}

#[tauri::command]
pub async fn databases_connections(
    state: State<'_, AppState>,
) -> Result<Vec<database::Connection>, String> {
    let running = {
        let mut procs = state.procs.lock().await;
        let _ = procs.reap();
        procs.running_ids()
    };
    let registry = state.services.lock().await.clone();
    Ok(database::connections(&registry, &state.data_dir, &running))
}

#[tauri::command]
pub async fn databases_list(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<database::DatabaseInfo>, String> {
    let registry = state.services.lock().await.clone();
    database::list(&registry, &state.data_dir, &id).await
}

#[tauri::command]
pub async fn database_create(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<(), String> {
    let registry = state.services.lock().await.clone();
    database::create(&registry, &state.data_dir, &id, &name).await
}

#[tauri::command]
pub async fn database_drop(
    state: State<'_, AppState>,
    id: String,
    name: String,
) -> Result<(), String> {
    let registry = state.services.lock().await.clone();
    database::drop(&registry, &state.data_dir, &id, &name).await
}

#[tauri::command]
pub async fn database_query(
    state: State<'_, AppState>,
    id: String,
    database: String,
    sql: String,
) -> Result<database::QueryResult, String> {
    let registry = state.services.lock().await.clone();
    database::query(&registry, &state.data_dir, &id, &database, &sql).await
}

/// Stops the database query in flight (the panel's Cancel button).
#[tauri::command]
pub async fn database_cancel() {
    database::cancel().await;
}

#[tauri::command]
pub async fn database_tables(
    state: State<'_, AppState>,
    id: String,
    database: String,
) -> Result<Vec<database::Table>, String> {
    let registry = state.services.lock().await.clone();
    database::tables(&registry, &state.data_dir, &id, &database).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pool_labels_name_the_xdebug_pool_too() {
        let prepared = Prepared {
            frankenphp: PathBuf::from("/runtimes/frankenphp"),
            plan: server::Plan {
                routes: Vec::new(),
                fpm: std::collections::BTreeMap::from([
                    ("8.4.28".to_string(), PathBuf::from("fpm")),
                    ("8.5.13".to_string(), PathBuf::from("fpm")),
                ]),
                xdebug_fpm: std::collections::BTreeMap::from([(
                    "8.5.13".to_string(),
                    PathBuf::from("fpm"),
                )]),
                xdebug_port: 9003,
                dev: Vec::new(),
                reverb: Vec::new(),
            },
            modules: server::Modules::default(),
            tld: "test".to_string(),
            ports: server::Ports {
                http: 8080,
                https: 8443,
            },
        };

        assert_eq!(
            prepared.pool_labels(),
            vec!["8.4.28", "8.5.13", "8.5.13 (xdebug)"]
        );
    }
}
