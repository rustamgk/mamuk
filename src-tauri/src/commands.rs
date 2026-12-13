//! Commands callable from JavaScript. The capability files decide which webview may call which:
//! the Google pages only get `web_notification`, `unread_changed` and `switch_tab`.

use crate::platform;
use crate::views::{self, AppState, ShellState};
use mamuk_core::Service;
use mamuk_core::layout::{HomeLayout, Tab};
use tauri::{AppHandle, Manager, Webview};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt as _;

type CmdResult<T = ()> = Result<T, String>;

// ---- From the Google pages ----------------------------------------------------------------------

#[tauri::command]
pub fn web_notification(
    app: AppHandle,
    webview: Webview,
    id: String,
    title: String,
    body: String,
    tag: Option<String>,
) {
    if let Some(service) = Service::from_label(webview.label()) {
        let title: String = title.chars().take(200).collect();
        let body: String = body.chars().take(500).collect();
        let tag: String = tag.unwrap_or_default().chars().take(200).collect();
        views::web_notification(&app, service, id, &tag, &title, &body);
    }
}

#[tauri::command]
pub fn unread_changed(app: AppHandle, webview: Webview, count: u32) {
    if webview.label() == Service::Gmail.label() {
        views::set_unread(&app, count);
    }
}

/// A link clicked in a Google page that leaves Google (see inject/google.js). Only http(s) links
/// are taken; they go where a new-window request for them would: the browser or another tab.
#[tauri::command]
pub fn open_link(app: AppHandle, webview: Webview, url: String) -> CmdResult {
    let service = Service::from_label(webview.label()).ok_or("not a Google page")?;
    let url = url::Url::parse(&url).map_err(|e| e.to_string())?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("only web links".into());
    }
    views::open_link(&app, service, url);
    Ok(())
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
        inner.settings.set_home_split(split);
        if persist {
            inner.settings.save(&state.settings_path);
        }
    }
    views::apply_layout(&app);
}

/// Settings changed on the settings page; absent fields stay as they are.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SettingsChange {
    close_to_tray: Option<bool>,
    notifications: Option<bool>,
    autostart: Option<bool>,
    start_in_tray: Option<bool>,
    show_tasks: Option<bool>,
    global_shortcut: Option<String>,
    auto_update: Option<bool>,
}

/// Async, so it runs off the UI thread: registering a global shortcut waits for the UI thread.
#[tauri::command]
pub async fn update_settings(app: AppHandle, change: SettingsChange) -> CmdResult<ShellState> {
    app.state::<AppState>().update_settings(|s| {
        if let Some(v) = change.auto_update {
            s.auto_update = v;
        }
        if let Some(v) = change.start_in_tray {
            s.start_in_tray = v;
        }
        if let Some(v) = change.close_to_tray {
            s.close_to_tray = v;
        }
        if let Some(v) = change.notifications {
            s.notifications = v;
        }
    });
    if let Some(show) = change.show_tasks {
        views::set_show_tasks(&app, show).map_err(|e| e.to_string())?;
    }
    if let Some(input) = change.global_shortcut {
        crate::shortcut::change(&app, &input)?;
    }
    if let Some(enable) = change.autostart {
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

/// Stack Calendar above Tasks ("stacked") or put them side by side ("side").
#[tauri::command]
pub async fn set_home_layout(app: AppHandle, layout: String) -> CmdResult {
    let home = HomeLayout::parse(&layout).ok_or_else(|| format!("unknown layout {layout}"))?;
    views::set_home_layout(&app, home);
    Ok(())
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> CmdResult<Option<String>> {
    crate::updater::check(&app, true).await
}

/// Installs the update and restarts; returns only if it fails.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> CmdResult {
    crate::updater::install(&app).await
}
