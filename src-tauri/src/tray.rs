//! The background app: a tray icon in the desktop's top bar with quick access
//! to the panels, like Flock's StatusNotifierItem. The menu carries a subset of
//! the in-app status menu; the window stays alive when it is closed.

use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager,
};

fn item(app: &AppHandle, id: &str, text: &str) -> tauri::Result<MenuItem<tauri::Wry>> {
    MenuItem::with_id(app, id, text, true, None::<&str>)
}

/// Adds the tray icon and its menu. On desktops without a tray (GNOME without
/// the AppIndicator extension) the main window is still the way in.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    let open = item(app, "open", "Open Lair")?;
    let mail = item(app, "mail", "Mail")?;
    let dumps = item(app, "dumps", "Dumps")?;
    let logs = item(app, "logs", "Logs")?;
    let settings = item(app, "settings", "Settings…")?;
    let restart = item(app, "restart", "Restart Lair")?;
    let quit = item(app, "quit", "Quit Lair")?;
    let menu = Menu::with_items(
        app,
        &[
            &open,
            &PredefinedMenuItem::separator(app)?,
            &mail,
            &dumps,
            &logs,
            &PredefinedMenuItem::separator(app)?,
            &settings,
            &PredefinedMenuItem::separator(app)?,
            &restart,
            &quit,
        ],
    )?;

    let mut builder = TrayIconBuilder::with_id("lair")
        .tooltip("Lair")
        .menu(&menu)
        .on_menu_event(|app, event| handle(app, event.id.as_ref()));

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

/// Brings the window back and, for the panel items, asks the frontend to open
/// one (it listens to `lair://navigate`).
fn handle(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "restart" => app.restart(),
        "open" => show(app),
        panel => {
            let panel = match panel {
                "mail" => "mail",
                "dumps" => "dumps",
                "logs" => "logs",
                _ => "general",
            };
            show(app);
            let _ = app.emit("lair://navigate", panel);
        }
    }
}

fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}
