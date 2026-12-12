//! The background app: a tray icon in the desktop's top bar with quick access
//! to the panels, like Flock's StatusNotifierItem. The menu lists the sites,
//! so each one opens in the browser from there, and it carries a subset of the
//! in-app status menu; the window stays alive when it is closed.

use tauri::{
    image::Image,
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    AppHandle, Emitter, Manager, Wry,
};
use tauri_plugin_opener::OpenerExt;

use crate::AppState;

fn item(app: &AppHandle, id: &str, text: &str) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, id, text, true, None::<&str>)
}

/// The address a site answers on, HTTPS when the site allows it.
fn site_url(site: &crate::sites::Site) -> String {
    let scheme = if site.https { "https" } else { "http" };
    format!("{scheme}://{}", site.address)
}

/// Builds the tray menu from the current sites: one entry per site, plus the
/// app shortcuts.
fn menu(app: &AppHandle, sites: &[crate::sites::Site]) -> tauri::Result<Menu<Wry>> {
    let open = item(app, "open", "Open Lair")?;
    let mail = item(app, "mail", "Mail")?;
    let dumps = item(app, "dumps", "Dumps")?;
    let logs = item(app, "logs", "Logs")?;
    let settings = item(app, "settings", "Settings…")?;
    let restart = item(app, "restart", "Restart Lair")?;
    let quit = item(app, "quit", "Quit Lair")?;
    let sites_header = MenuItem::with_id(app, "sites-header", "Sites", false, None::<&str>)?;
    let no_sites = MenuItem::with_id(app, "no-sites", "No sites yet", false, None::<&str>)?;
    let first = PredefinedMenuItem::separator(app)?;
    let second = PredefinedMenuItem::separator(app)?;
    let third = PredefinedMenuItem::separator(app)?;
    let fourth = PredefinedMenuItem::separator(app)?;

    let mut site_items = Vec::new();

    for site in sites {
        let url = site_url(site);
        site_items.push(MenuItem::with_id(
            app,
            format!("site:{url}"),
            &site.address,
            true,
            None::<&str>,
        )?);
    }

    let mut items: Vec<&dyn tauri::menu::IsMenuItem<Wry>> = Vec::new();

    items.push(&open);
    items.push(&first);
    items.push(&sites_header);

    if site_items.is_empty() {
        items.push(&no_sites);
    } else {
        for entry in &site_items {
            items.push(entry);
        }
    }

    items.push(&second);
    items.push(&mail);
    items.push(&dumps);
    items.push(&logs);
    items.push(&third);
    items.push(&settings);
    items.push(&fourth);
    items.push(&restart);
    items.push(&quit);

    Menu::with_items(app, &items)
}

/// Rebuilds the tray menu from the site registry. Call it after any change to
/// the sites so the dropdown never shows a stale list.
pub async fn refresh(app: &AppHandle) {
    let sites = {
        let state = app.state::<AppState>();
        state.sites.lock().await.clone()
    };

    let Some(tray) = app.tray_by_id("lair") else {
        return;
    };

    if let Ok(menu) = menu(app, &sites) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Adds the tray icon and its menu. On desktops without a tray (GNOME without
/// the AppIndicator extension) the main window is still the way in.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    // The state is already managed here (setup runs after manage) and nothing
    // else holds the lock yet, so the first menu can be built synchronously.
    let sites = app
        .state::<AppState>()
        .sites
        .try_lock()
        .map(|list| list.clone())
        .unwrap_or_default();
    let menu = menu(app, &sites)?;

    let mut builder = TrayIconBuilder::with_id("lair")
        .tooltip("Lair")
        .menu(&menu)
        .on_menu_event(|app, event| handle(app, event.id.as_ref()));

    // The tray shows the monochrome mark (a white square with a black L),
    // which reads on both light and dark top bars; the window keeps the
    // colored app icon.
    match Image::from_bytes(include_bytes!("../icons/tray.png")) {
        Ok(icon) => builder = builder.icon(icon),
        Err(_) => {
            if let Some(icon) = app.default_window_icon() {
                builder = builder.icon(icon.clone());
            }
        }
    }

    builder.build(app)?;
    Ok(())
}

/// Brings the window back and, for the panel items, asks the frontend to open
/// one (it listens to `lair://navigate`); site items open in the browser.
fn handle(app: &AppHandle, id: &str) {
    match id {
        "quit" => app.exit(0),
        "restart" => app.restart(),
        "open" => show(app),
        site if site.starts_with("site:") => {
            let url = site.trim_start_matches("site:");
            if let Err(error) = app.opener().open_url(url, None::<&str>) {
                log::warn!("could not open {url} in the browser: {error}");
            }
        }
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
