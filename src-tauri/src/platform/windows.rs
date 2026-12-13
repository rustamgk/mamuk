//! Windows 11 integration: app identity, default-app registration, jump list, toasts, taskbar
//! badge and WebView2 memory hints.

use super::REGISTERED_APP_NAME;
use std::io;
use std::path::Path;
use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

// ---- App identity -------------------------------------------------------------------------------

/// Tie the process to the AppUserModelID the installer gives the Start menu shortcut, so the
/// taskbar button, the jump list and toasts all belong to the same app.
pub fn set_app_id(aumid: &str) {
    use windows::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;
    use windows::core::HSTRING;
    if let Err(e) = unsafe { SetCurrentProcessExplicitAppUserModelID(&HSTRING::from(aumid)) } {
        log::warn!("SetCurrentProcessExplicitAppUserModelID failed: {e}");
    }
}

/// Register the AppUserModelID with a display name and icon. With this, toasts work for an
/// unpackaged exe even without a Start menu shortcut (a portable copy, `tauri dev`).
pub fn register_app_id(aumid: &str, display_name: &str, icon: &Path) -> io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let (key, _) = hkcu.create_subkey(format!(r"Software\Classes\AppUserModelId\{aumid}"))?;
    key.set_value("DisplayName", &display_name)?;
    key.set_value("IconUri", &icon.as_os_str())?;
    Ok(())
}

// ---- Default apps -------------------------------------------------------------------------------

const PROGID_MAILTO: &str = "Mamuk.mailto";
const PROGID_WEBCAL: &str = "Mamuk.webcal";
const PROGID_ICS: &str = "Mamuk.ics";

/// Register Mamuk for `mailto:`, `webcal:`, `webcals:` and `.ics` under HKCU (no admin rights
/// needed) and list it in Settings > Apps > Default apps. Since Windows 8 an app cannot make
/// itself the default; the user picks it there (see `DEFAULT_APPS_URI`).
pub fn register_handlers(exe: &Path) -> io::Result<()> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let exe = exe.display().to_string();
    let command = format!("\"{exe}\" \"%1\"");
    let icon = format!("\"{exe}\",0");

    let prog_id = |id: &str, description: &str, url_protocol: bool| -> io::Result<()> {
        let (key, _) = hkcu.create_subkey(format!(r"Software\Classes\{id}"))?;
        key.set_value("", &description)?;
        if url_protocol {
            key.set_value("URL Protocol", &"")?;
        }
        key.set_value("FriendlyTypeName", &description)?;
        let (app, _) = key.create_subkey("Application")?;
        app.set_value("ApplicationName", &REGISTERED_APP_NAME)?;
        app.set_value("AppUserModelID", &crate::APP_ID)?;
        key.create_subkey("DefaultIcon")?.0.set_value("", &icon)?;
        key.create_subkey(r"shell\open\command")?.0.set_value("", &command)?;
        Ok(())
    };
    prog_id(PROGID_MAILTO, "Mamuk email link", true)?;
    prog_id(PROGID_WEBCAL, "Mamuk calendar subscription", true)?;
    prog_id(PROGID_ICS, "iCalendar event", false)?;

    // "Open with" for .ics files.
    hkcu.create_subkey(r"Software\Classes\.ics\OpenWithProgids")?.0.set_value(PROGID_ICS, &"")?;

    let caps_path = format!(r"Software\{REGISTERED_APP_NAME}\Capabilities");
    let (caps, _) = hkcu.create_subkey(&caps_path)?;
    caps.set_value("ApplicationName", &REGISTERED_APP_NAME)?;
    caps.set_value("ApplicationDescription", &"Gmail, Google Calendar, Tasks and Keep for Windows")?;
    caps.set_value("ApplicationIcon", &icon)?;
    let (urls, _) = caps.create_subkey("URLAssociations")?;
    urls.set_value("mailto", &PROGID_MAILTO)?;
    urls.set_value("webcal", &PROGID_WEBCAL)?;
    urls.set_value("webcals", &PROGID_WEBCAL)?;
    caps.create_subkey("FileAssociations")?.0.set_value(".ics", &PROGID_ICS)?;
    hkcu.create_subkey(r"Software\RegisteredApplications")?.0.set_value(REGISTERED_APP_NAME, &caps_path)?;

    notify_association_change();
    Ok(())
}

/// Whether the user chose Mamuk for `mailto:` in Default apps.
pub fn is_default_mail_app() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\mailto\UserChoice")
        .and_then(|k| k.get_value::<String, _>("ProgId"))
        .is_ok_and(|p| p == PROGID_MAILTO)
}

fn notify_association_change() {
    use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

// ---- Jump list ----------------------------------------------------------------------------------

/// Tasks in the taskbar button's right-click menu. Each starts `mamuk.exe` with an argument;
/// the running instance receives it through the single-instance plugin.
pub fn set_jump_list(aumid: &str, exe: &Path) -> Result<(), String> {
    use windows::Win32::Foundation::PROPERTYKEY;
    use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
    use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    };
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
    use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
    use windows::Win32::UI::Shell::{
        DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, SHStrDupW,
        ShellLink,
    };
    use windows::core::{HSTRING, Interface};

    const TASKS: [(&str, &str); 7] = [
        ("Compose email", "--compose"),
        ("New calendar event", "--new-event"),
        ("Mail", "--mail"),
        ("Calendar and Tasks", "--home"),
        ("Keep notes", "--keep"),
        ("Gemini", "--gemini"),
        ("Drive and Docs", "--drive"),
    ];

    let exe = HSTRING::from(exe.as_os_str());
    let result: windows::core::Result<()> = unsafe {
        // Already initialised on the UI thread by the windowing library: S_FALSE is fine.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        (|| {
            let list: ICustomDestinationList =
                CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;
            list.SetAppID(&HSTRING::from(aumid))?;
            let mut slots = 0u32;
            let _removed: IObjectArray = list.BeginList(&mut slots)?;
            let tasks: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            for (title, arg) in TASKS {
                let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                link.SetPath(&exe)?;
                link.SetArguments(&HSTRING::from(arg))?;
                link.SetIconLocation(&exe, 0)?;
                link.SetDescription(&HSTRING::from(title))?;

                // The task's label is the link's PKEY_Title, a VT_LPWSTR. PROPVARIANT's Drop
                // calls PropVariantClear, which frees the string with CoTaskMemFree, so the
                // string must come from the COM allocator (SHStrDupW), never from a Rust Vec.
                let mut value = PROPVARIANT::default();
                (*value.Anonymous.Anonymous).vt = VT_LPWSTR;
                (*value.Anonymous.Anonymous).Anonymous.pwszVal = SHStrDupW(&HSTRING::from(title))?;
                let store: IPropertyStore = link.cast()?;
                store.SetValue(&PKEY_Title as *const PROPERTYKEY, &value)?;
                store.Commit()?;
                tasks.AddObject(&link)?;
            }
            list.AddUserTasks(&tasks.cast::<IObjectArray>()?)?;
            list.CommitList()
        })()
    };
    result.map_err(|e| e.to_string())
}

// ---- Toasts -------------------------------------------------------------------------------------

/// Show a Windows toast; `on_click` runs when the user clicks it.
pub fn show_toast<F: Fn() + Send + Sync + 'static>(aumid: &str, title: &str, body: &str, on_click: F) {
    show_toast_with_buttons(aumid, title, body, &[], move |_| on_click());
}

/// A toast with buttons, each `(label, action)`. `on_activate` gets the action of the button
/// clicked, or `None` when the toast itself was clicked.
pub fn show_toast_with_buttons<F>(
    aumid: &str,
    title: &str,
    body: &str,
    buttons: &[(&str, &str)],
    on_activate: F,
) where
    F: Fn(Option<String>) + Send + Sync + 'static,
{
    use tauri_winrt_notification::Toast;
    let mut toast = Toast::new(aumid).title(title).text1(body);
    for (label, action) in buttons {
        toast = toast.add_button(label, action);
    }
    let toast = toast.on_activated(move |action| {
        on_activate(action);
        Ok(())
    });
    if let Err(e) = toast.show() {
        log::warn!("toast failed: {e:?}");
    }
}

// ---- Taskbar thumbnail buttons ------------------------------------------------------------------

struct ThumbBar {
    /// `(id, tooltip, icon)`; the icon is an HICON kept as an integer so it can live in a static.
    buttons: Vec<(u32, &'static str, isize)>,
    on_click: Box<dyn Fn(u32) + Send + Sync>,
    button_created: u32,
}

static THUMB_BAR: std::sync::OnceLock<ThumbBar> = std::sync::OnceLock::new();

/// Buttons under the taskbar thumbnail. Windows forgets them whenever the taskbar button goes
/// away (hidden to the tray), so they are added again on every "TaskbarButtonCreated" message,
/// which the window receives through a subclass procedure. Call once, on the UI thread.
pub fn set_thumb_buttons<F>(
    window: &tauri::Window,
    buttons: &[(u32, &'static str, mamuk_core::glyph::Glyph)],
    on_click: F,
) -> Result<(), String>
where
    F: Fn(u32) + Send + Sync + 'static,
{
    use mamuk_core::glyph;
    use windows::Win32::UI::Shell::SetWindowSubclass;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateIconFromResourceEx, LR_DEFAULTCOLOR, RegisterWindowMessageW,
    };
    use windows::core::w;

    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    let mut made = Vec::new();
    for (id, tip, g) in buttons {
        let image = glyph::ico_image(&glyph::render(*g), glyph::SIZE);
        let size = glyph::SIZE as i32;
        let icon =
            unsafe { CreateIconFromResourceEx(&image, true, 0x0003_0000, size, size, LR_DEFAULTCOLOR) }
                .map_err(|e| e.to_string())?;
        made.push((*id, *tip, icon.0 as isize));
    }
    let button_created = unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) };
    THUMB_BAR
        .set(ThumbBar { buttons: made, on_click: Box::new(on_click), button_created })
        .map_err(|_| "thumbnail buttons are already set".to_string())?;
    unsafe {
        if !SetWindowSubclass(hwnd, Some(thumb_subclass), 0x4D414D, 0).as_bool() {
            return Err("SetWindowSubclass failed".into());
        }
    }
    // The taskbar button may already exist (window shown before this ran).
    let _ = add_thumb_buttons(hwnd);
    Ok(())
}

fn add_thumb_buttons(hwnd: windows::Win32::Foundation::HWND) -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::{
        ITaskbarList3, THB_FLAGS, THB_ICON, THB_TOOLTIP, THBF_ENABLED, THUMBBUTTON, TaskbarList,
    };
    use windows::Win32::UI::WindowsAndMessaging::HICON;

    let Some(bar) = THUMB_BAR.get() else { return Ok(()) };
    let buttons: Vec<THUMBBUTTON> = bar
        .buttons
        .iter()
        .map(|(id, tip, icon)| {
            let mut b = THUMBBUTTON {
                dwMask: THB_ICON | THB_TOOLTIP | THB_FLAGS,
                iId: *id,
                hIcon: HICON(*icon as *mut core::ffi::c_void),
                dwFlags: THBF_ENABLED,
                ..Default::default()
            };
            for (dst, src) in b.szTip.iter_mut().zip(tip.encode_utf16().take(259)) {
                *dst = src;
            }
            b
        })
        .collect();
    unsafe {
        let list: ITaskbarList3 = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
        list.HrInit()?;
        list.ThumbBarAddButtons(hwnd, &buttons)
    }
}

unsafe extern "system" fn thumb_subclass(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
    _id: usize,
    _data: usize,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::Shell::{DefSubclassProc, THBN_CLICKED};
    use windows::Win32::UI::WindowsAndMessaging::WM_COMMAND;

    if let Some(bar) = THUMB_BAR.get() {
        if msg == bar.button_created {
            if let Err(e) = add_thumb_buttons(hwnd) {
                log::warn!("thumbnail buttons: {e}");
            }
        } else if msg == WM_COMMAND && ((wparam.0 >> 16) & 0xFFFF) as u32 == THBN_CLICKED {
            (bar.on_click)((wparam.0 & 0xFFFF) as u32);
            return windows::Win32::Foundation::LRESULT(0);
        }
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

// ---- WebView2 health and zoom -------------------------------------------------------------------

/// What went wrong in a webview's browser processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WebviewFailure {
    /// The page's renderer crashed or hung: reloading the page fixes it.
    Renderer,
    /// The shared WebView2 browser process exited: every webview is dead.
    Browser,
}

/// Apply a saved zoom, report zoom changes (Ctrl+wheel, Ctrl+plus/minus) and report crashes.
pub fn watch_webview<Z, F>(webview: &tauri::Webview, zoom: Option<f64>, on_zoom: Z, on_failure: F)
where
    Z: Fn(f64) + Send + 'static,
    F: Fn(WebviewFailure) + Send + 'static,
{
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_FAILED_KIND, COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED,
        COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE,
    };
    use webview2_com::{ProcessFailedEventHandler, ZoomFactorChangedEventHandler};

    let _ = webview.with_webview(move |platform| unsafe {
        let controller = platform.controller();
        if let Some(z) = zoom
            && let Err(e) = controller.SetZoomFactor(z)
        {
            log::warn!("zoom: {e}");
        }
        let mut token = 0i64;
        let zoom_handler = ZoomFactorChangedEventHandler::create(Box::new(move |controller, _| {
            if let Some(c) = controller {
                let mut z = 1.0;
                c.ZoomFactor(&mut z)?;
                on_zoom(z);
            }
            Ok(())
        }));
        if let Err(e) = controller.add_ZoomFactorChanged(&zoom_handler, &mut token) {
            log::warn!("zoom events: {e}");
        }

        let Ok(core) = controller.CoreWebView2() else { return };
        let failed_handler = ProcessFailedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
            args.ProcessFailedKind(&mut kind)?;
            log::warn!("webview process failed: kind {}", kind.0);
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
            {
                on_failure(WebviewFailure::Renderer);
            } else if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED {
                on_failure(WebviewFailure::Browser);
            }
            Ok(())
        }));
        if let Err(e) = core.add_ProcessFailed(&failed_handler, &mut token) {
            log::warn!("crash events: {e}");
        }
    });
}

// ---- Taskbar badge ------------------------------------------------------------------------------

/// Unread count drawn over the taskbar button.
pub fn set_unread_overlay(window: &tauri::Window, count: u32) {
    let icon = mamuk_core::badge::render(count).map(|rgba| {
        let size = mamuk_core::badge::SIZE as u32;
        tauri::image::Image::new_owned(rgba, size, size)
    });
    if let Err(e) = window.set_overlay_icon(icon) {
        log::warn!("overlay icon failed: {e}");
    }
}

// ---- WebView2 memory ----------------------------------------------------------------------------

/// Ask WebView2 to trim the memory of a hidden webview (it keeps running, so Gmail still
/// notifies) and to go back to normal when it is shown again.
/// Suspend a hidden webview's page; `done` gets whether WebView2 did it. Showing the webview
/// resumes it.
pub fn suspend_webview<F: FnOnce(bool) + Send + 'static>(webview: &tauri::Webview, done: F) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_3;
    use webview2_com::TrySuspendCompletedHandler;
    use windows::core::Interface;
    let result = webview.with_webview(move |platform| unsafe {
        let Ok(core) = platform.controller().CoreWebView2().and_then(|c| c.cast::<ICoreWebView2_3>()) else {
            return done(false);
        };
        let handler = TrySuspendCompletedHandler::create(Box::new(move |result, suspended| {
            done(result.is_ok() && suspended);
            Ok(())
        }));
        if let Err(e) = core.TrySuspend(&handler) {
            log::warn!("suspend: {e}");
        }
    });
    if let Err(e) = result {
        log::warn!("suspend: {e}");
    }
}

/// Runs `f` when the page calls `window.close()`. WebView2 leaves that to the host, and wry only
/// tears down the webview, so a window Gmail closes after Archive or Delete would stay open.
pub fn on_close_requested<F: Fn() + Send + 'static>(webview: &tauri::Webview, f: F) {
    use webview2_com::WindowCloseRequestedEventHandler;
    let result = webview.with_webview(move |platform| unsafe {
        let Ok(core) = platform.controller().CoreWebView2() else { return };
        let handler = WindowCloseRequestedEventHandler::create(Box::new(move |_, _| {
            f();
            Ok(())
        }));
        let mut token = 0i64;
        if let Err(e) = core.add_WindowCloseRequested(&handler, &mut token) {
            log::warn!("close events: {e}");
        }
    });
    if let Err(e) = result {
        log::warn!("close events: {e}");
    }
}

pub fn set_memory_low(webview: &tauri::Webview, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        ICoreWebView2_19,
    };
    use windows::core::Interface;
    let _ = webview.with_webview(move |platform| unsafe {
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        if let Ok(core) = platform.controller().CoreWebView2()
            && let Ok(core19) = core.cast::<ICoreWebView2_19>()
        {
            let _ = core19.SetMemoryUsageTargetLevel(level);
        }
    });
}
