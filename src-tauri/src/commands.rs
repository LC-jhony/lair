use std::{fs, time::Duration};

use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::{
    binaries::{
        config,
        install,
        manifest::{compare_versions, platform, Channel},
        Error,
    },
    debugger, dumps, logs, mail, services, sites, AppState,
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
    let client = reqwest::Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .user_agent(format!("Lair/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|error| error.to_string())?;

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
        let _ = fs::remove_file(default_file);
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
    fs::write(root.join("default"), format!("{version}\n")).map_err(|error| error.to_string())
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

#[tauri::command]
pub async fn sites_list(state: State<'_, AppState>) -> Result<Vec<sites::Site>, String> {
    Ok(state.sites.lock().await.clone())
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
pub async fn site_add(state: State<'_, AppState>, path: String) -> Result<sites::Site, String> {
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
        share: false,
        share_url: None,
        laravel_boost: false,
        worktrees: Vec::new(),
        proxies: Vec::new(),
    };

    let mut list = state.sites.lock().await;

    if list.iter().any(|existing| existing.path == site.path) {
        return Err(format!("{} is already a site", site.path));
    }

    list.push(site.clone());
    sites::save(&state.data_dir, &list)?;
    Ok(site)
}

#[tauri::command]
pub async fn site_update(
    state: State<'_, AppState>,
    site: sites::Site,
) -> Result<sites::Site, String> {
    let mut list = state.sites.lock().await;
    let slot = list
        .iter_mut()
        .find(|existing| existing.id == site.id)
        .ok_or_else(|| format!("no site with id {}", site.id))?;

    *slot = site.clone();
    sites::save(&state.data_dir, &list)?;
    Ok(site)
}

#[tauri::command]
pub async fn site_remove(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let mut list = state.sites.lock().await;
    list.retain(|site| site.id != id);
    sites::save(&state.data_dir, &list)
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
                version: if installed { entry.version } else { String::new() },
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
        let client = reqwest::Client::builder()
            .timeout(DOWNLOAD_TIMEOUT)
            .user_agent(format!("Lair/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| error.to_string())?;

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
    let kind = services::kind(&id).ok_or_else(|| format!("unknown service {id:?}"))?;

    let (version, port) = {
        let registry = state.services.lock().await;
        let version = registry
            .get(&id)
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
        let client = reqwest::Client::builder()
            .timeout(DOWNLOAD_TIMEOUT)
            .user_agent(format!("Lair/{}", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|error| error.to_string())?;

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
