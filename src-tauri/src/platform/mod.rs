//! Windows integration. Every function has a no-op fallback so the rest of the app also builds
//! on other systems (handy for `cargo check` on a Linux or macOS machine).

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use self::windows::*;

/// Name under which Mamuk appears in Settings > Apps > Default apps.
pub const REGISTERED_APP_NAME: &str = "Mamuk";

/// Settings > Apps > Default apps, opened at Mamuk's own page.
pub const DEFAULT_APPS_URI: &str = "ms-settings:defaultapps?registeredAppUser=Mamuk";

#[cfg(not(windows))]
mod fallback {
    use std::path::Path;

    pub fn set_app_id(_aumid: &str) {}
    pub fn register_app_id(_aumid: &str, _display_name: &str, _icon: &Path) -> std::io::Result<()> {
        Ok(())
    }
    pub fn register_handlers(_exe: &Path) -> std::io::Result<()> {
        Ok(())
    }
    pub fn is_default_mail_app() -> bool {
        false
    }
    pub fn set_jump_list(_aumid: &str, _exe: &Path) -> Result<(), String> {
        Ok(())
    }
    pub fn set_memory_low(_webview: &tauri::Webview, _low: bool) {}
    pub fn on_close_requested<F: Fn() + Send + 'static>(_webview: &tauri::Webview, _f: F) {}
    pub fn suspend_webview<F: FnOnce(bool) + Send + 'static>(_webview: &tauri::Webview, done: F) {
        done(false)
    }
    pub fn set_unread_overlay(_window: &tauri::Window, _count: u32) {}
    pub fn show_toast<F: Fn() + Send + Sync + 'static>(_aumid: &str, title: &str, body: &str, _on_click: F) {
        log::info!("notification: {title}: {body}");
    }
    pub fn show_toast_with_buttons<F: Fn(Option<String>) + Send + Sync + 'static>(
        _aumid: &str,
        title: &str,
        body: &str,
        _buttons: &[(&str, &str)],
        _on_activate: F,
    ) {
        log::info!("notification: {title}: {body}");
    }
    pub fn set_thumb_buttons<F: Fn(u32) + Send + Sync + 'static>(
        _window: &tauri::Window,
        _buttons: &[(u32, &'static str, mamuk_core::glyph::Glyph)],
        _on_click: F,
    ) -> Result<(), String> {
        Ok(())
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum WebviewFailure {
        Renderer,
        Browser,
    }
    pub fn watch_webview<Z: Fn(f64) + Send + 'static, F: Fn(WebviewFailure) + Send + 'static>(
        _webview: &tauri::Webview,
        _zoom: Option<f64>,
        _on_zoom: Z,
        _on_failure: F,
    ) {
    }
}
#[cfg(not(windows))]
pub use fallback::*;
