//! Commands callable from JavaScript. The capability files decide which webview may call which:
//! the Google pages only get `web_notification`, `unread_changed` and `switch_tab`.

use crate::platform;
use crate::views::{self, AppState, ShellState};
use mamuk_core::Service;
use mamuk_core::layout::{Tab, clamp_split};
use tauri::{AppHandle, Manager, Webview};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt as _;

type CmdResult<T = ()> = Result<T, String>;

// ---- From the Google pages ----------------------------------------------------------------------

#[tauri::command]
pub fn web_notification(app: AppHandle, webview: Webview, id: String, title: String, body: String) {
    if let Some(service) = Service::from_label(webview.label()) {
        let title: String = title.chars().take(200).collect();
        let body: String = body.chars().take(500).collect();
        views::web_notification(&app, service, id, &title, &body);
    }
}

#[tauri::command]
pub fn unread_changed(app: AppHandle, webview: Webview, count: u32) {
    if webview.label() == Service::Gmail.label() {
        views::set_unread(&app, count);
    }
}

// ---- From the shell -----------------------------------------------------------------------------

#[tauri::command]
pub fn get_state(app: AppHandle) -> ShellState {
    views::shell_state(&app)
}

/// Async, so it runs off the UI thread: switching may create a webview.
#[tauri::command]
pub async fn switch_tab(app: AppHandle, tab: String) -> CmdResult {
    let tab = Tab::parse(&tab).ok_or_else(|| format!("unknown tab {tab}"))?;
    views::switch_tab(&app, tab).map_err(|e| e.to_string())
}

/// Move the Calendar/Tasks splitter; `persist` once the drag ends.
#[tauri::command]
pub fn set_split(app: AppHandle, split: f64, persist: bool) {
    let state = app.state::<AppState>();
    {
        let mut inner = state.inner.lock().unwrap();
        inner.settings.split = clamp_split(split);
        if persist {
            inner.settings.save(&state.settings_path);
        }
    }
    views::apply_layout(&app);
}

/// Async, so it runs off the UI thread: registering a global shortcut waits for the UI thread.
#[tauri::command]
pub async fn update_settings(
    app: AppHandle,
    close_to_tray: Option<bool>,
    notifications: Option<bool>,
    autostart: Option<bool>,
    global_shortcut: Option<String>,
) -> CmdResult<ShellState> {
    app.state::<AppState>().update_settings(|s| {
        if let Some(v) = close_to_tray {
            s.close_to_tray = v;
        }
        if let Some(v) = notifications {
            s.notifications = v;
        }
    });
    if let Some(input) = global_shortcut {
        crate::shortcut::change(&app, &input)?;
    }
    if let Some(enable) = autostart {
        let launcher = app.autolaunch();
        let result = if enable { launcher.enable() } else { launcher.disable() };
        result.map_err(|e| e.to_string())?;
    }
    views::emit_state(&app);
    Ok(views::shell_state(&app))
}

#[tauri::command]
pub fn reload_tab(app: AppHandle) {
    views::reload_tab(&app);
}

/// Register the protocol and file handlers, then open Default apps so the user can pick Mamuk.
#[tauri::command]
pub fn register_default_apps(app: AppHandle) -> CmdResult {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    platform::register_handlers(&exe).map_err(|e| e.to_string())?;
    open_default_apps_settings(app)
}

#[tauri::command]
pub fn open_default_apps_settings(app: AppHandle) -> CmdResult {
    app.opener().open_url(platform::DEFAULT_APPS_URI, None::<&str>).map_err(|e| e.to_string())
}
