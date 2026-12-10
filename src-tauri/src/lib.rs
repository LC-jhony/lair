mod binaries;
mod commands;
mod debugger;
mod dumps;
mod logs;
mod mail;
mod services;
mod sites;

use std::path::PathBuf;

use tauri::Manager;
use tauri::webview::PageLoadEvent;
use tauri_plugin_opener::OpenerExt;
use tauri_plugin_log::{Target, TargetKind};

pub struct AppState {
    pub catalog: tokio::sync::Mutex<binaries::catalog::Catalog>,
    pub sites: tokio::sync::Mutex<Vec<sites::Site>>,
    pub services: tokio::sync::Mutex<services::Registry>,
    pub procs: tokio::sync::Mutex<services::Supervisor>,
    pub mail: tokio::sync::Mutex<Option<mail::Running>>,
    pub debugger: tokio::sync::Mutex<debugger::DebuggerState>,
    pub debug_space: std::sync::Arc<debugger::DebugSpace>,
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
    tauri::Builder::default()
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
            commands::sites_list,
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
            commands::app_versions
        ])
        .setup(|app| {
            let data_dir = app.path().data_dir()?.join("lair");
            std::fs::create_dir_all(&data_dir)?;

            let source =
                binaries::manifest::Source::new(data_dir.join("cache").join("binaries"))?;

            app.manage(AppState {
                catalog: tokio::sync::Mutex::new(binaries::catalog::Catalog::new(source)),
                sites: tokio::sync::Mutex::new(sites::load(&data_dir)),
                services: tokio::sync::Mutex::new(services::load(&data_dir)),
                procs: tokio::sync::Mutex::new(services::Supervisor::default()),
                mail: tokio::sync::Mutex::new(None),
                debugger: tokio::sync::Mutex::new(debugger::load(&data_dir)),
                debug_space: std::sync::Arc::new(debugger::DebugSpace::default()),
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

            Ok(())
        })
        .on_page_load(|webview, payload| {
            if webview.label() == "main" && matches!(payload.event(), PageLoadEvent::Finished) {
                log::info!("main webview finished loading");
                let _ = webview.window().show();
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
