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

    const TASKS: [(&str, &str); 6] = [
        ("Compose email", "--compose"),
        ("New calendar event", "--new-event"),
        ("Mail", "--mail"),
        ("Calendar and Tasks", "--home"),
        ("Keep notes", "--keep"),
        ("Gemini", "--gemini"),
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
    use tauri_winrt_notification::Toast;
    let toast = Toast::new(aumid).title(title).text1(body).on_activated(move |_action| {
        on_click();
        Ok(())
    });
    if let Err(e) = toast.show() {
        log::warn!("toast failed: {e:?}");
    }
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
