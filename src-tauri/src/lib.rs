mod autostart;
mod binaries;
mod certs;
mod commands;
mod database;
mod daemon;
mod debugger;
mod devserver;
mod dumps;
mod exec;
mod logs;
#[cfg(target_os = "linux")]
mod linux;
mod mail;
mod mcp;
mod server;
mod services;
mod settings;
mod sites;
mod tray;

use std::path::PathBuf;

use tauri::Manager;
use tauri::webview::PageLoadEvent;
use tauri_plugin_log::{Target, TargetKind};
use tauri_plugin_opener::OpenerExt;

pub struct AppState {
    pub catalog: tokio::sync::Mutex<binaries::catalog::Catalog>,
    pub sites: tokio::sync::Mutex<Vec<sites::Site>>,
    pub services: tokio::sync::Mutex<services::Registry>,
    pub procs: tokio::sync::Mutex<services::Supervisor>,
    pub mail: tokio::sync::Mutex<Option<mail::Running>>,
    pub debugger: tokio::sync::Mutex<debugger::DebuggerState>,
    pub debug_space: std::sync::Arc<debugger::DebugSpace>,
    pub settings: tokio::sync::Mutex<settings::Settings>,
    /// The main window's size before the welcome screen shrank it, restored
    /// when the setup finishes so tauri.conf.json stays the source of truth.
    pub window_size: std::sync::Mutex<Option<(f64, f64)>>,
    /// The running FPM/Caddy/DNS processes, while the server is on.
    pub server: tokio::sync::Mutex<Option<server::Running>>,
    /// Serializes server (re)starts so two site changes cannot race.
    pub server_ops: tokio::sync::Mutex<()>,
    pub log_dir: PathBuf,
    pub data_dir: PathBuf,
}

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

fn external_navigation_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    tauri::plugin::Builder::<R>::new("external-navigation")
        .on_navigation(|webview, url| {
            let is_internal_host = matches!(
                url.host_str(),
                Some("localhost") | Some("127.0.0.1") | Some("tauri.localhost") | Some("::1")
            );

            let is_internal = url.scheme() == "tauri" || is_internal_host;

            if is_internal {
                return true;
            }

            let is_external_link = matches!(url.scheme(), "http" | "https" | "mailto" | "tel");

            if is_external_link {
                log::info!("opening external link in system browser: {}", url);
                let _ = webview.opener().open_url(url.as_str(), None::<&str>);
                return false;
            }

            true
        })
        .build()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // The shims call `lair exec <tool> …`, and `lair serve` / `lair daemon …`
    // run or manage the background server: handle them without opening a window.
    let args: Vec<String> = std::env::args().skip(1).collect();

    if let Some(code) = exec::from_args(&args) {
        std::process::exit(code);
    }
    if let Some(code) = daemon::from_args(&args) {
        std::process::exit(code);
    }
    if let Some(code) = mcp::from_args(&args) {
        std::process::exit(code);
    }

    // Before anything creates the webview: WebKitGTK needs this on Wayland.
    #[cfg(target_os = "linux")]
    linux::tune_webkit_environment();

    tauri::Builder::default()
        // First: a second launch focuses the running window instead of
        // opening another process (two webviews share WebKit's cache and
        // freeze each other).
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.show();
                let _ = window.unminimize();
                let _ = window.set_focus();
            }
        }))
        .plugin(
            tauri_plugin_log::Builder::new()
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::LogDir { file_name: None }),
                    Target::new(TargetKind::Webview),
                ])
                .build(),
        )
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(external_navigation_plugin())
        .invoke_handler(tauri::generate_handler![
            greet,
            commands::runtime_versions,
            commands::runtime_install,
            commands::runtime_uninstall,
            commands::runtime_set_default,
            commands::runtime_installed,
            commands::runtime_ini_get,
            commands::runtime_ini_set,
            commands::runtime_setup,
            commands::certificate_status,
            commands::certificate_trust,
            commands::app_uninstall,
            commands::sites_list,
            commands::sites_sync,
            commands::site_detect,
            commands::site_add,
            commands::site_update,
            commands::site_remove,
            commands::services_list,
            commands::service_install,
            commands::service_uninstall,
            commands::service_set_port,
            commands::service_start,
            commands::service_stop,
            commands::postgres_extensions,
            commands::postgres_extension_install,
            commands::postgres_extension_remove,
            commands::mail_start,
            commands::mail_stop,
            commands::mail_status,
            commands::mail_list,
            commands::mail_read,
            commands::mail_clear,
            commands::dumps_list,
            commands::dump_append,
            commands::dumps_clear,
            commands::debugger_get,
            commands::debugger_save,
            commands::debugger_probe,
            commands::debugger_listen,
            commands::debugger_unlisten,
            commands::debugger_status,
            commands::debugger_resume,
            commands::logs_sources,
            commands::logs_read,
            commands::logs_clear,
            commands::app_versions,
            commands::window_resize,
            commands::window_main,
            commands::app_quit,
            commands::app_restart,
            commands::settings_get,
            commands::settings_save,
            commands::server_status,
            commands::server_start,
            commands::server_stop,
            commands::databases_connections,
            commands::databases_list,
            commands::database_create,
            commands::database_drop,
            commands::database_query,
            commands::database_cancel,
            commands::database_tables
        ])
        .setup(|app| {
            let data_dir = app.path().data_dir()?.join("lair");
            std::fs::create_dir_all(&data_dir)?;

            let saved_settings = settings::load(&data_dir);
            let setup_completed = saved_settings.setup_completed;

            // An entry pointing at an older build is repointed at this one.
            autostart::refresh();

            // The welcome screen is a small dialog, the Lair window is large.
            // The window is still hidden here, so sizing it now avoids a flash.
            let window_size = app.get_webview_window("main").and_then(|window| {
                let size = window.inner_size().ok()?;
                let logical = size.to_logical::<f64>(window.scale_factor().ok()?);
                Some((logical.width, logical.height))
            });

            if !saved_settings.setup_completed {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.set_resizable(false);
                    let _ = window.set_size(tauri::LogicalSize::new(560.0, 780.0));
                    let _ = window.center();
                }
            }

            let source = binaries::manifest::Source::new(data_dir.join("cache").join("binaries"))?;

            app.manage(AppState {
                catalog: tokio::sync::Mutex::new(binaries::catalog::Catalog::new(source)),
                sites: tokio::sync::Mutex::new(sites::load(&data_dir)),
                services: tokio::sync::Mutex::new(services::load(&data_dir)),
                procs: tokio::sync::Mutex::new(services::Supervisor::default()),
                mail: tokio::sync::Mutex::new(None),
                debugger: tokio::sync::Mutex::new(debugger::load(&data_dir)),
                debug_space: std::sync::Arc::new(debugger::DebugSpace::default()),
                settings: tokio::sync::Mutex::new(saved_settings),
                window_size: std::sync::Mutex::new(window_size),
                server: tokio::sync::Mutex::new(None),
                server_ops: tokio::sync::Mutex::new(()),
                log_dir: app.path().app_log_dir()?,
                data_dir,
            });

            // The mail catcher starts with the app; the Mail panel can stop it.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                let mut running = state.mail.lock().await;

                if running.is_none() {
                    if let Ok(server) = mail::start(&state.data_dir, mail::DEFAULT_PORT).await {
                        *running = Some(server);
                    }
                }
            });

            // `running` is the desired state: bring back the services that
            // were on when Lair last quit. The supervisor starts empty.
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                let state = handle.state::<AppState>();
                let wanted: Vec<String> = {
                    let registry = state.services.lock().await;
                    registry
                        .iter()
                        .filter(|(_, entry)| entry.running)
                        .map(|(id, _)| id.clone())
                        .collect()
                };

                for id in wanted {
                    if let Err(error) = commands::start_service(&state, &id).await {
                        log::warn!("service {id} did not start: {error}");
                    }
                }
            });

            // The web server is part of the app, not something to switch on:
            // bring up FPM, Caddy and DNS as soon as Lair starts. On the first
            // run the welcome setup installs the runtimes and starts it
            // itself, so they don't race for the same downloads.
            if setup_completed {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    let state = handle.state::<AppState>();

                    if let Err(error) = commands::start_server(&handle, &state).await {
                        log::info!("server not started: {error}");
                    }
                });
            }

            // The tray is the background app: without it, closing the window
            // would leave no way back in.
            if let Err(error) = tray::build(app.handle()) {
                log::warn!("tray: {error}");
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            // Lair keeps running in the background: closing the window hides
            // it, and the tray icon (or "Open Lair") brings it back.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
            }
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main" && matches!(payload.event(), PageLoadEvent::Finished) {
                log::info!("main webview finished loading");

                // The app lives in the tray: the window only comes up on its
                // own for the first-run setup, or when there is no tray to
                // reach the app from.
                let app = webview.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    let setup_completed = {
                        let state = app.state::<AppState>();
                        let settings = state.settings.lock().await;
                        settings.setup_completed
                    };
                    let has_tray = app.tray_by_id(tray::ID).is_some();

                    if !setup_completed || !has_tray {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.show();
                        }
                    }
                });
            }
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app, event| {
            // The FPM, Caddy and DNS children must not outlive the app.
            if let tauri::RunEvent::Exit = event {
                let state = app.state::<AppState>();

                if let Ok(mut slot) = state.server.try_lock() {
                    if let Some(mut running) = slot.take() {
                        running.kill_now();
                    }
                }
            }
        });
}
