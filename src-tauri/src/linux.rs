//! Workarounds for WebKitGTK on Linux desktops.
//!
//! On Wayland with the NVIDIA driver loaded, WebKitGTK's DMA-BUF renderer
//! leaves the web process waiting on a frame that never comes: the window
//! paints once and then stops reacting to the mouse and the keyboard. Turning
//! the renderer off falls back to shared-memory buffers, which works
//! (tauri-apps/tauri#9394, https://v2.tauri.app/develop/debug/linux-graphics/).

use std::env;

/// The first backend GDK would pick from a `GDK_BACKEND` list.
fn first_backend(backends: &str) -> Option<&str> {
    backends.split(',').map(str::trim).find(|name| !name.is_empty())
}

/// Whether GDK will talk to the Wayland compositor.
fn wayland() -> bool {
    if let Ok(backends) = env::var("GDK_BACKEND") {
        return first_backend(&backends) == Some("wayland");
    }

    env::var("XDG_SESSION_TYPE")
        .map(|kind| kind == "wayland")
        .unwrap_or(false)
        || env::var_os("WAYLAND_DISPLAY").is_some()
}

fn nvidia_present() -> bool {
    std::path::Path::new("/sys/module/nvidia").exists()
        || std::path::Path::new("/proc/driver/nvidia/version").exists()
}

/// Whether the user (or the distro) already picked a WebKit workaround.
fn already_tuned() -> bool {
    [
        "WEBKIT_DISABLE_DMABUF_RENDERER",
        "WEBKIT_DISABLE_COMPOSITING_MODE",
        "__NV_DISABLE_EXPLICIT_SYNC",
        "__EGL_VENDOR_LIBRARY_FILENAMES",
    ]
    .iter()
    .any(|name| env::var_os(name).is_some())
}

/// Applies the WebKitGTK workarounds this machine needs. Call it before the
/// Tauri builder creates the webview; a variable the user already set wins.
pub fn tune_webkit_environment() {
    if !wayland() || !nvidia_present() || already_tuned() {
        return;
    }

    // SAFETY: called at the start of `run`, before any thread is spawned.
    unsafe {
        env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_first_backend() {
        assert_eq!(first_backend("wayland,x11"), Some("wayland"));
        assert_eq!(first_backend("x11"), Some("x11"));
        assert_eq!(first_backend(" wayland "), Some("wayland"));
        assert_eq!(first_backend(","), None);
    }
}
