//! The main window and its webviews: one local shell (sidebar, settings, splitter) and one per
//! Google app, created when first needed and kept alive while hidden.
//!
//! Threading: creating a webview blocks until the UI thread has built it, so it must never run
//! on the UI thread outside `setup`. Everything that may create one goes through
//! `tauri::async_runtime::spawn`; the resize handler only moves webviews that already exist.

use crate::platform::{self, WebviewFailure};
use crate::settings::Settings;
use mamuk_core::ics::{self, IcsImport};
use mamuk_core::layout::{self, HomeLayout, Tab};
use mamuk_core::notify::Dedupe;
use mamuk_core::service::{self, Service};
use mamuk_core::{LaunchAction, NavDecision, NavPolicy, NewWindowDecision, decide_new_window};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tauri::utils::config::WindowEffectsConfig;
use tauri::webview::{DownloadEvent, NewWindowResponse, WebviewBuilder};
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
/// A page that crashes more often than this is left for the user to reload.
const MAX_RELOADS: usize = 3;
const RELOAD_WINDOW: Duration = Duration::from_secs(10 * 60);
/// The same notification within this time is shown once.
const DEDUPE_MS: u64 = 2 * 60 * 1000;
/// Restart after a WebView2 browser crash at most this often, to never loop.
const RESTART_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// An app hidden this long is suspended (Gmail and Calendar never are: they raise notifications).
const SUSPEND_AFTER: Duration = Duration::from_secs(5 * 60);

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
    /// When each hidden app was hidden, for suspending it.
    hidden_since: HashMap<Service, Instant>,
    suspended: HashSet<Service>,
    /// Version offered by the updater, if any.
    pub update_version: Option<String>,
    /// idle, checking, available, current, downloading or error.
    pub update_status: &'static str,
    dedupe: Dedupe,
    /// Recent automatic reloads per app, to stop reloading a page that keeps crashing.
    reloads: HashMap<Service, Vec<Instant>>,
}

impl AppState {
    pub fn new(settings_path: PathBuf) -> Self {
        let settings = Settings::load(&settings_path);
        let inner = Inner {
            tab: settings.start_tab(),
            settings,
            unread: 0,
            shown: HashSet::new(),
            hidden_since: HashMap::new(),
            suspended: HashSet::new(),
            update_version: None,
            update_status: "idle",
            dedupe: Dedupe::new(DEDUPE_MS),
            reloads: HashMap::new(),
        };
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
    update_version: Option<String>,
    update_status: &'static str,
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
        update_version: inner.update_version.clone(),
        update_status: inner.update_status,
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
    let (start, settings) = {
        let state = app.state::<AppState>();
        let inner = state.inner.lock().unwrap();
        (inner.tab, inner.settings.clone())
    };
    for service in Service::ALL {
        let early =
            matches!(service, Service::Gmail | Service::Calendar) || start.services().contains(&service);
        if early && settings.wants(service) {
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
    let download_app = app.clone();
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
        .on_new_window(move |url, features| {
            let decision = decide_new_window(service, &url);
            log_new_window(service, &url, &decision);
            match decision {
                // An empty window that Gmail then sends to a link: a Mamuk window, so that address
                // is decided too.
                NewWindowDecision::Popup if url.scheme() == "about" => {
                    match open_popup(&popup_app, service, features) {
                        Ok(window) => NewWindowResponse::Create { window },
                        Err(e) => {
                            log::warn!("popup: {e}");
                            NewWindowResponse::Deny
                        }
                    }
                }
                // A real page that belongs in its own window, such as the message a notification
                // opens: WebView2's own window, which keeps Gmail's link to its opener and closes
                // itself after Archive or Delete. A Mamuk window left these pages stuck loading.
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
            }
        })
        .on_download(move |_webview, event| {
            if let DownloadEvent::Finished { path: Some(path), success: true, .. } = event {
                download_finished(&download_app, path);
            }
            true
        });
    // Created off-screen and hidden; apply_layout places it.
    let webview = window.add_child(builder, LogicalPosition::new(0.0, 0.0), LogicalSize::new(1.0, 1.0))?;
    webview.hide()?;

    let zoom = app.state::<AppState>().inner.lock().unwrap().settings.zoom.get(service.label()).copied();
    let zoom_app = app.clone();
    let failure_app = app.clone();
    platform::watch_webview(
        &webview,
        zoom,
        move |z| save_zoom(&zoom_app, service, z),
        move |failure| webview_failed(&failure_app, service, failure),
    );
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
    let plan = layout::compute(inner.tab, size.width, size.height, inner.settings.home_view());
    for (service, rect) in plan.bounds {
        let Some(webview) = app.get_webview(service.label()) else { continue };
        let was_shown = inner.shown.contains(&service);
        match rect {
            Some(r) => {
                let _ = webview.set_position(LogicalPosition::new(r.x, r.y));
                let _ = webview.set_size(LogicalSize::new(r.width, r.height));
                if !was_shown {
                    // Showing also resumes a suspended page.
                    let _ = webview.show();
                    platform::set_memory_low(&webview, false);
                    inner.shown.insert(service);
                    inner.hidden_since.remove(&service);
                    if inner.suspended.remove(&service) {
                        log::info!("{} resumed", service.label());
                    }
                }
            }
            None if was_shown => {
                let _ = webview.hide();
                platform::set_memory_low(&webview, true);
                inner.shown.remove(&service);
                inner.hidden_since.insert(service, Instant::now());
            }
            None => {}
        }
    }
}

/// Show a tab, creating its webviews if needed. Not on the UI thread.
pub fn switch_tab(app: &AppHandle, tab: Tab) -> tauri::Result<()> {
    let settings = app.state::<AppState>().inner.lock().unwrap().settings.clone();
    for service in tab.services().iter().filter(|s| settings.wants(**s)) {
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
    // WebView2 refuses focus while the window is hidden or minimised (it logs an error).
    let window_up = app
        .get_window(MAIN)
        .is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(true));
    let focus =
        tab.services().first().and_then(|s| app.get_webview(s.label())).or_else(|| app.get_webview(SHELL));
    if let Some(webview) = focus.filter(|_| window_up) {
        let _ = webview.set_focus();
    }
    emit_state(app);
    Ok(())
}

/// Show the tab of `service` and load `url` in it. Not on the UI thread.
pub fn navigate(app: &AppHandle, service: Service, url: Url) -> tauri::Result<()> {
    let webview = ensure_webview(app, service)?;
    switch_tab(app, Tab::of(service))?;
    // Gmail addresses messages by the #fragment: change only that, so the open page switches to
    // the message instead of loading Gmail again.
    if let (Ok(current), Some(fragment)) = (webview.url(), url.fragment())
        && current.as_str().split('#').next() == url.as_str().split('#').next()
    {
        let fragment = serde_json::to_string(fragment).unwrap_or_default();
        return webview.eval(format!("location.hash = {fragment}"));
    }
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
    match app.opener().open_url(url.as_str(), None::<&str>) {
        Ok(()) => log::info!("opened a {} link in the browser", url.host_str().unwrap_or(url.scheme())),
        Err(e) => log::warn!("open {url}: {e}"),
    }
}

/// A window a Google page asked for. Gmail opens every link in a message as an empty
/// `about:blank` window that it then sends to the link, so each navigation in the popup is decided
/// like a new-window request: links leave for the browser or another tab and the popup closes;
/// print views, pop-out compose and sign-in stay. The window shows only if it is still open after
/// a moment, so a link does not flash an empty window.
fn open_popup(
    app: &AppHandle,
    from: Service,
    features: tauri::webview::NewWindowFeatures,
) -> tauri::Result<tauri::WebviewWindow> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let label = format!("popup-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let nav_app = app.clone();
    let nav_label = label.clone();
    let blank = Url::parse("about:blank").expect("valid URL");
    let window = tauri::WebviewWindowBuilder::new(app, &label, WebviewUrl::External(blank))
        .window_features(features)
        .title("Mamuk")
        .visible(false)
        .on_navigation(move |url| {
            match decide_new_window(from, url) {
                NewWindowDecision::Popup => return true,
                NewWindowDecision::Route(target, url) => navigate_later(&nav_app, target, url),
                NewWindowDecision::External(url) => open_external(&nav_app, &url),
                NewWindowDecision::Deny => {}
            }
            close_later(&nav_app, &nav_label);
            false
        })
        .on_document_title_changed(|webview, title| {
            let _ = webview.set_title(&title);
        })
        .build()?;
    // Gmail closes its message windows itself after Archive or Delete.
    let close_app = app.clone();
    let close_label = label.clone();
    platform::on_close_requested(window.as_ref(), move || {
        log::info!("{close_label} closed by the page");
        close_later(&close_app, &close_label);
    });
    let show_app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        if let Some(window) = show_app.get_webview_window(&label) {
            let _ = window.show();
            let _ = window.set_focus();
        }
    });
    Ok(window)
}

/// Logs a new-window request by host, path and query names, never the query values or fragment.
fn log_new_window(from: Service, url: &Url, decision: &NewWindowDecision) {
    let kind = match decision {
        NewWindowDecision::Popup => "popup",
        NewWindowDecision::Route(..) => "tab",
        NewWindowDecision::External(_) => "browser",
        NewWindowDecision::Deny => "denied",
    };
    let keys: Vec<String> = url.query_pairs().map(|(k, _)| k.into_owned()).collect();
    log::info!(
        "{} asked for a window: {}{} [{}]{} -> {kind}",
        from.label(),
        url.host_str().unwrap_or(url.scheme()),
        url.path(),
        keys.join(","),
        if url.fragment().is_some() { " #" } else { "" },
    );
}

/// A link the page handed over (inject/google.js): decided like a new-window request.
pub fn open_link(app: &AppHandle, from: Service, url: Url) {
    match decide_new_window(from, &url) {
        NewWindowDecision::External(url) => open_external(app, &url),
        NewWindowDecision::Route(target, url) => navigate_later(app, target, url),
        NewWindowDecision::Popup | NewWindowDecision::Deny => {
            log::info!("{} link to {} ignored", from.label(), url.host_str().unwrap_or_default());
        }
    }
}

fn close_later(app: &AppHandle, label: &str) {
    let app = app.clone();
    let label = label.to_string();
    tauri::async_runtime::spawn(async move {
        if let Some(window) = app.get_webview_window(&label) {
            let _ = window.destroy();
        }
    });
}

pub fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_window(MAIN) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// On the taskbar but not in the way: the window and its pages load behind the scenes.
pub fn show_minimized(app: &AppHandle) {
    if let Some(window) = app.get_window(MAIN) {
        let _ = window.minimize();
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
pub fn web_notification(app: &AppHandle, service: Service, id: String, tag: &str, title: &str, body: &str) {
    {
        let state = app.state::<AppState>();
        let mut inner = state.inner.lock().unwrap();
        if !inner.settings.notifications {
            return;
        }
        let key = Dedupe::key(service.label(), tag, title, body);
        if !inner.dedupe.admit(&key, now_ms()) {
            log::info!("duplicate {} notification dropped", service.label());
            return;
        }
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
        let Some(webview) = app.get_webview(service.label()) else { continue };
        // A page that is not the app itself (a pop-out view that ended up in the tab, an error
        // page) would only reload into the same state: start the app again instead.
        match webview.url() {
            Ok(url) if mamuk_core::nav::is_app_page(*service, &url) => {
                let _ = webview.eval("location.reload()");
            }
            _ => {
                log::info!("{} reloaded from its start page", service.label());
                let _ = webview.navigate(service.home_url());
            }
        }
    }
}

// ---- Home layout --------------------------------------------------------------------------------

/// Stack Calendar above Tasks, or put them side by side. Not on the UI thread.
pub fn set_home_layout(app: &AppHandle, home: HomeLayout) {
    app.state::<AppState>().update_settings(|s| s.home_layout = home.as_str().into());
    apply_layout(app);
    emit_state(app);
}

/// Show Tasks next to Calendar, or Calendar alone. Not on the UI thread.
pub fn set_show_tasks(app: &AppHandle, show: bool) -> tauri::Result<()> {
    app.state::<AppState>().update_settings(|s| s.show_tasks = show);
    if show {
        ensure_webview(app, Service::Tasks)?;
    }
    apply_layout(app);
    emit_state(app);
    Ok(())
}

/// Open the settings page (from a toast). Not on the UI thread.
pub fn open_settings_later(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        show_main(&app);
        let _ = switch_tab(&app, Tab::Settings);
    });
}

// ---- Suspending hidden apps ----------------------------------------------------------------------

/// Every minute, suspend apps hidden for `SUSPEND_AFTER`: their page stops running and most of its
/// memory is released. Opening the tab resumes it where it was.
pub fn start_suspender(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(Duration::from_secs(60));
            let due: Vec<Service> = {
                let state = app.state::<AppState>();
                let inner = state.inner.lock().unwrap();
                inner
                    .hidden_since
                    .iter()
                    .filter(|(s, since)| {
                        !matches!(s, Service::Gmail | Service::Calendar)
                            && !inner.suspended.contains(*s)
                            && since.elapsed() >= SUSPEND_AFTER
                    })
                    .map(|(s, _)| *s)
                    .collect()
            };
            for service in due {
                let Some(webview) = app.get_webview(service.label()) else { continue };
                app.state::<AppState>().inner.lock().unwrap().suspended.insert(service);
                let done_app = app.clone();
                platform::suspend_webview(&webview, move |ok| {
                    if ok {
                        log::info!("{} suspended", service.label());
                    } else {
                        // Busy (playing media, for one): try again next minute.
                        done_app.state::<AppState>().inner.lock().unwrap().suspended.remove(&service);
                    }
                });
            }
        }
    });
}

// ---- Zoom, crashes, downloads -------------------------------------------------------------------

fn save_zoom(app: &AppHandle, service: Service, zoom: f64) {
    app.state::<AppState>().update_settings(|s| {
        if (zoom - 1.0).abs() < 0.01 {
            s.zoom.remove(service.label());
        } else {
            s.zoom.insert(service.label().into(), (zoom * 100.0).round() / 100.0);
        }
    });
}

/// A crashed or hung page is reloaded, at most `MAX_RELOADS` times in `RELOAD_WINDOW`. If the
/// shared browser process died, every page is gone and the app restarts.
fn webview_failed(app: &AppHandle, service: Service, failure: WebviewFailure) {
    match failure {
        WebviewFailure::Renderer => {
            let allowed = {
                let state = app.state::<AppState>();
                let mut inner = state.inner.lock().unwrap();
                let recent = inner.reloads.entry(service).or_default();
                recent.retain(|t| t.elapsed() < RELOAD_WINDOW);
                recent.push(Instant::now());
                recent.len() <= MAX_RELOADS
            };
            if allowed {
                log::warn!("{} page crashed or hung; reloading", service.label());
                if let Some(webview) = app.get_webview(service.label()) {
                    let _ = webview.reload();
                }
            } else {
                log::warn!("{} keeps crashing; not reloading again", service.label());
                notify(app, "A page keeps crashing", "Press F5 in Mamuk to load it again.");
            }
        }
        WebviewFailure::Browser => {
            let stamp = app.path().app_local_data_dir().map(|d| d.join("restart.stamp"));
            let recently = stamp
                .as_ref()
                .ok()
                .and_then(|p| std::fs::metadata(p).ok())
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age < RESTART_INTERVAL);
            if recently {
                log::error!("WebView2 stopped again; not restarting automatically");
                let click_app = app.clone();
                platform::show_toast(
                    crate::APP_ID,
                    "Mamuk stopped working",
                    "Click to restart it.",
                    move || click_app.restart(),
                );
            } else {
                log::error!("WebView2 stopped; restarting Mamuk");
                if let Ok(p) = stamp {
                    let _ = std::fs::write(p, b"");
                }
                app.restart();
            }
        }
    }
}

/// A toast with Open and Show in folder when an attachment or file has downloaded.
fn download_finished(app: &AppHandle, path: PathBuf) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let click_app = app.clone();
    platform::show_toast_with_buttons(
        crate::APP_ID,
        "Download complete",
        &name,
        &[("Open", "open"), ("Show in folder", "folder")],
        move |action| {
            let opener = click_app.opener();
            let result = match action.as_deref() {
                Some("folder") => opener.reveal_item_in_dir(&path),
                _ => opener.open_path(path.to_string_lossy(), None::<&str>),
            };
            if let Err(e) = result {
                log::warn!("open download: {e}");
            }
        },
    );
}

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or_default()
}
