//! The main window and its webviews: one local shell (sidebar, settings, splitter) and one per
//! Google app, created when first needed and kept alive while hidden.
//!
//! Threading: creating a webview blocks until the UI thread has built it, so it must never run
//! on the UI thread outside `setup`. Everything that may create one goes through
//! `tauri::async_runtime::spawn`; the resize handler only moves webviews that already exist.

use crate::platform;
use crate::settings::Settings;
use mamuk_core::ics::{self, IcsImport};
use mamuk_core::layout::{self, Tab};
use mamuk_core::service::{self, Service};
use mamuk_core::{LaunchAction, NavDecision, NavPolicy, NewWindowDecision, decide_new_window};
use serde::Serialize;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::utils::config::WindowEffectsConfig;
use tauri::webview::{NewWindowResponse, WebviewBuilder};
use tauri::window::{Effect, WindowBuilder};
use tauri::{AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, Webview, WebviewUrl, Window};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_opener::OpenerExt as _;
use url::Url;

pub const MAIN: &str = "main";
pub const SHELL: &str = "shell";
pub const STATE_EVENT: &str = "mamuk:state";
const GOOGLE_JS: &str = include_str!("../inject/google.js");
/// Largest .ics file read; real invitations are a few kilobytes.
const MAX_ICS_BYTES: u64 = 4 * 1024 * 1024;

pub struct AppState {
    pub inner: Mutex<Inner>,
    pub settings_path: PathBuf,
    /// Serialises webview creation so two requests never create the same label.
    create_lock: Mutex<()>,
}

pub struct Inner {
    pub tab: Tab,
    pub settings: Settings,
    pub unread: u32,
    /// Webviews currently shown, to send memory hints only when visibility changes.
    shown: HashSet<Service>,
}

impl AppState {
    pub fn new(settings_path: PathBuf) -> Self {
        let settings = Settings::load(&settings_path);
        let inner = Inner { tab: settings.start_tab(), settings, unread: 0, shown: HashSet::new() };
        Self { inner: Mutex::new(inner), settings_path, create_lock: Mutex::new(()) }
    }

    pub fn update_settings(&self, f: impl FnOnce(&mut Settings)) {
        let mut inner = self.inner.lock().unwrap();
        f(&mut inner.settings);
        inner.settings.save(&self.settings_path);
    }
}

/// What the shell page shows.
#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ShellState {
    tab: &'static str,
    unread: u32,
    settings: Settings,
    autostart: bool,
    default_mail_app: bool,
    version: String,
}

pub fn shell_state(app: &AppHandle) -> ShellState {
    let state = app.state::<AppState>();
    let inner = state.inner.lock().unwrap();
    ShellState {
        tab: inner.tab.as_str(),
        unread: inner.unread,
        settings: inner.settings.clone(),
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        default_mail_app: platform::is_default_mail_app(),
        version: app.package_info().version.to_string(),
    }
}

pub fn emit_state(app: &AppHandle) {
    let _ = app.emit_to(SHELL, STATE_EVENT, shell_state(app));
}

// ---- Window -------------------------------------------------------------------------------------

/// Build the main window, hidden. Runs in `setup`, where creating webviews is safe.
pub fn build_main_window(app: &AppHandle) -> tauri::Result<Window> {
    let window = WindowBuilder::new(app, MAIN)
        .title("Mamuk")
        .inner_size(1400.0, 900.0)
        .min_inner_size(760.0, 480.0)
        .visible(false)
        // Mica behind the sidebar, the Windows 11 material.
        .transparent(true)
        .effects(WindowEffectsConfig { effects: vec![Effect::Mica], ..Default::default() })
        .build()?;

    let size = logical_size(&window)?;
    window.add_child(
        WebviewBuilder::new(SHELL, WebviewUrl::App("index.html".into())).transparent(true).auto_resize(),
        LogicalPosition::new(0.0, 0.0),
        size,
    )?;

    // Gmail and Calendar start at once so their notifications work from the first minute; Tasks
    // and Keep wait until their tab is opened, unless it is the start tab.
    let start = app.state::<AppState>().inner.lock().unwrap().tab;
    for service in Service::ALL {
        if matches!(service, Service::Gmail | Service::Calendar) || start.services().contains(&service) {
            create_service_webview(app, &window, service)?;
        }
    }
    apply_layout(app);
    Ok(window)
}

fn logical_size(window: &Window) -> tauri::Result<LogicalSize<f64>> {
    Ok(window.inner_size()?.to_logical(window.scale_factor()?))
}

fn create_service_webview(app: &AppHandle, window: &Window, service: Service) -> tauri::Result<Webview> {
    let policy = Mutex::new(NavPolicy::new(service));
    let nav_app = app.clone();
    let popup_app = app.clone();
    let builder = WebviewBuilder::new(service.label(), WebviewUrl::External(service.home_url()))
        .initialization_script(GOOGLE_JS)
        .zoom_hotkeys_enabled(true)
        // Tauri's own file-drop handler replaces WebView2's and swallows HTML5 drops, which
        // would stop attachments dragged into Gmail compose or images into Keep.
        .disable_drag_drop_handler()
        .on_navigation(move |url| match policy.lock().unwrap().decide(url) {
            NavDecision::Allow => true,
            NavDecision::Route(target, url) => {
                navigate_later(&nav_app, target, url);
                false
            }
            NavDecision::External(url) => {
                open_external(&nav_app, &url);
                false
            }
        })
        .on_new_window(move |url, _features| match decide_new_window(service, &url) {
            NewWindowDecision::Popup => NewWindowResponse::Allow,
            NewWindowDecision::Route(target, url) => {
                navigate_later(&popup_app, target, url);
                NewWindowResponse::Deny
            }
            NewWindowDecision::External(url) => {
                open_external(&popup_app, &url);
                NewWindowResponse::Deny
            }
            NewWindowDecision::Deny => NewWindowResponse::Deny,
        });
    // Created off-screen and hidden; apply_layout places it.
    let webview = window.add_child(builder, LogicalPosition::new(0.0, 0.0), LogicalSize::new(1.0, 1.0))?;
    webview.hide()?;
    Ok(webview)
}

/// The webview of `service`, created if needed. Never call on the UI thread outside `setup`.
fn ensure_webview(app: &AppHandle, service: Service) -> tauri::Result<Webview> {
    if let Some(w) = app.get_webview(service.label()) {
        return Ok(w);
    }
    let state = app.state::<AppState>();
    let _guard = state.create_lock.lock().unwrap();
    if let Some(w) = app.get_webview(service.label()) {
        return Ok(w);
    }
    let window = app.get_window(MAIN).ok_or(tauri::Error::WindowNotFound)?;
    create_service_webview(app, &window, service)
}

/// Place the webviews for the current tab and window size. Only moves existing webviews, so it is
/// safe on the UI thread (window resize).
pub fn apply_layout(app: &AppHandle) {
    let Some(window) = app.get_window(MAIN) else { return };
    let Ok(size) = logical_size(&window) else { return };
    if size.width < 1.0 || size.height < 1.0 {
        return; // minimised
    }
    let state = app.state::<AppState>();
    let mut inner = state.inner.lock().unwrap();
    let plan = layout::compute(inner.tab, size.width, size.height, inner.settings.split);
    for (service, rect) in plan.bounds {
        let Some(webview) = app.get_webview(service.label()) else { continue };
        let was_shown = inner.shown.contains(&service);
        match rect {
            Some(r) => {
                let _ = webview.set_position(LogicalPosition::new(r.x, r.y));
                let _ = webview.set_size(LogicalSize::new(r.width, r.height));
                if !was_shown {
                    let _ = webview.show();
                    platform::set_memory_low(&webview, false);
                    inner.shown.insert(service);
                }
            }
            None if was_shown => {
                let _ = webview.hide();
                platform::set_memory_low(&webview, true);
                inner.shown.remove(&service);
            }
            None => {}
        }
    }
}

/// Show a tab, creating its webviews if needed. Not on the UI thread.
pub fn switch_tab(app: &AppHandle, tab: Tab) -> tauri::Result<()> {
    for service in tab.services() {
        ensure_webview(app, *service)?;
    }
    {
        let state = app.state::<AppState>();
        let mut inner = state.inner.lock().unwrap();
        inner.tab = tab;
        if tab != Tab::Settings && inner.settings.last_tab != tab.as_str() {
            inner.settings.last_tab = tab.as_str().into();
            inner.settings.save(&state.settings_path);
        }
    }
    apply_layout(app);
    let focus =
        tab.services().first().and_then(|s| app.get_webview(s.label())).or_else(|| app.get_webview(SHELL));
    if let Some(webview) = focus {
        let _ = webview.set_focus();
    }
    emit_state(app);
    Ok(())
}

/// Show the tab of `service` and load `url` in it. Not on the UI thread.
pub fn navigate(app: &AppHandle, service: Service, url: Url) -> tauri::Result<()> {
    let webview = ensure_webview(app, service)?;
    switch_tab(app, Tab::of(service))?;
    webview.navigate(url)
}

fn navigate_later(app: &AppHandle, service: Service, url: Url) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = navigate(&app, service, url) {
            log::warn!("navigate {service:?}: {e}");
        }
    });
}

pub fn open_external(app: &AppHandle, url: &Url) {
    if let Err(e) = app.opener().open_url(url.as_str(), None::<&str>) {
        log::warn!("open {url}: {e}");
    }
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

// ---- Launch actions -----------------------------------------------------------------------------

/// Carry out command-line actions (first start, second instance, jump list, tray menu).
pub fn handle_actions(app: &AppHandle, actions: Vec<LaunchAction>, show: bool) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut minimized = false;
        for action in actions {
            let result = match action {
                LaunchAction::StartMinimized => {
                    minimized = true;
                    Ok(())
                }
                LaunchAction::Open(tab) => switch_tab(&app, tab),
                LaunchAction::Navigate(service, url) => navigate(&app, service, url),
                LaunchAction::ImportIcs(path) => import_ics(&app, &path),
            };
            if let Err(e) = result {
                log::warn!("launch action failed: {e}");
            }
        }
        if show && !minimized {
            show_main(&app);
        }
    });
}

fn import_ics(app: &AppHandle, path: &Path) -> tauri::Result<()> {
    use std::io::Read;
    let mut text = String::new();
    std::fs::File::open(path)?.take(MAX_ICS_BYTES).read_to_string(&mut text)?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    match ics::import(&text) {
        IcsImport::Single(url) => navigate(app, Service::Calendar, url),
        IcsImport::Multiple(n) => {
            notify(
                app,
                "Import events",
                &format!("{name} holds {n} events. Choose it under “Import” to add them all."),
            );
            navigate(app, Service::Calendar, service::calendar_import_url())
        }
        IcsImport::Empty => {
            notify(app, "No events found", &format!("{name} does not contain a calendar event."));
            Ok(())
        }
    }
}

// ---- Notifications and unread count -------------------------------------------------------------

/// A toast from the app itself; clicking it brings the window forward.
pub fn notify(app: &AppHandle, title: &str, body: &str) {
    let click_app = app.clone();
    platform::show_toast(crate::APP_ID, title, body, move || show_main(&click_app));
}

/// A web notification raised by one of the Google pages.
pub fn web_notification(app: &AppHandle, service: Service, id: String, title: &str, body: &str) {
    if !app.state::<AppState>().inner.lock().unwrap().settings.notifications {
        return;
    }
    let click_app = app.clone();
    platform::show_toast(crate::APP_ID, title, body, move || {
        let app = click_app.clone();
        let id = id.clone();
        tauri::async_runtime::spawn(async move {
            show_main(&app);
            let _ = switch_tab(&app, Tab::of(service));
            if let Some(webview) = app.get_webview(service.label()) {
                let id = serde_json::to_string(&id).unwrap_or_default();
                let _ = webview.eval(format!("window.__mamuk && window.__mamuk.click({id})"));
            }
        });
    });
}

pub fn set_unread(app: &AppHandle, count: u32) {
    {
        let state = app.state::<AppState>();
        let mut inner = state.inner.lock().unwrap();
        if inner.unread == count {
            return;
        }
        inner.unread = count;
    }
    if let Some(window) = app.get_window(MAIN) {
        platform::set_unread_overlay(&window, count);
        let title = if count > 0 { format!("Mamuk ({count})") } else { "Mamuk".into() };
        let _ = window.set_title(&title);
    }
    crate::tray::set_unread(app, count);
    emit_state(app);
}

/// Reload the webviews of the current tab.
pub fn reload_tab(app: &AppHandle) {
    let tab = app.state::<AppState>().inner.lock().unwrap().tab;
    for service in tab.services() {
        if let Some(webview) = app.get_webview(service.label()) {
            let _ = webview.eval("location.reload()");
        }
    }
}
