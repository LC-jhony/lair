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

/// The tray icon's id, shared with the window code that looks it up.
pub const ID: &str = "lair";

fn item(app: &AppHandle, id: &str, text: &str) -> tauri::Result<MenuItem<Wry>> {
    MenuItem::with_id(app, id, text, true, None::<&str>)
}

/// The address a site answers on, HTTPS when the site allows it, with the
/// port when it isn't the scheme's default.
fn site_url(address: &str, https: bool, http_port: u16, https_port: u16) -> String {
    let (scheme, port, default) = if https {
        ("https", https_port, 443)
    } else {
        ("http", http_port, 80)
    };

    if port == default {
        format!("{scheme}://{address}")
    } else {
        format!("{scheme}://{address}:{port}")
    }
}

/// Builds the tray menu from the current sites: one entry per site, plus the
/// app shortcuts.
fn menu(
    app: &AppHandle,
    sites: &[crate::sites::Site],
    http_port: u16,
    https_port: u16,
) -> tauri::Result<Menu<Wry>> {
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
        let url = site_url(&site.address, site.https, http_port, https_port);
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
    let (sites, http_port, https_port) = {
        let state = app.state::<AppState>();
        let sites = state.sites.lock().await.clone();
        let settings = state.settings.lock().await;
        (sites, settings.http_port, settings.https_port)
    };

    let Some(tray) = app.tray_by_id(ID) else {
        return;
    };

    if let Ok(menu) = menu(app, &sites, http_port, https_port) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Adds the tray icon and its menu. On desktops without a tray (GNOME without
/// the AppIndicator extension) the main window is still the way in.
pub fn build(app: &AppHandle) -> tauri::Result<()> {
    // The state is already managed here (setup runs after manage) and nothing
    // else holds the locks yet, so the first menu can be built synchronously.
    let state = app.state::<AppState>();
    let sites = state
        .sites
        .try_lock()
        .map(|list| list.clone())
        .unwrap_or_default();
    let (http_port, https_port) = state
        .settings
        .try_lock()
        .map(|settings| (settings.http_port, settings.https_port))
        .unwrap_or_else(|_| {
            let defaults = crate::settings::Settings::default();
            (defaults.http_port, defaults.https_port)
        });
    let menu = menu(app, &sites, http_port, https_port)?;

    let mut builder = TrayIconBuilder::with_id(ID)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn site_urls_carry_the_port_only_when_it_is_not_the_default() {
        assert_eq!(site_url("acme.test", true, 8080, 443), "https://acme.test");
        assert_eq!(
            site_url("acme.test", true, 8080, 8443),
            "https://acme.test:8443"
        );
        assert_eq!(site_url("acme.test", false, 80, 8443), "http://acme.test");
        assert_eq!(
            site_url("acme.test", false, 8080, 8443),
            "http://acme.test:8080"
        );
    }
}
