//! Automatic updates. The release workflow signs the installer and publishes `latest.json` with
//! each GitHub release; the updater plugin checks it against the public key in tauri.conf.json.
//!
//! Mamuk checks 30 seconds after start and then every 6 hours. A new version is announced with a
//! toast and in Settings; it is installed only when the user agrees, because installing restarts
//! the app.

use crate::views::{self, AppState};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt as _};

const FIRST_CHECK: Duration = Duration::from_secs(30);
const INTERVAL: Duration = Duration::from_secs(6 * 60 * 60);

/// The update found by the last check, kept to install it later.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

/// Background checks, on their own thread.
pub fn start(app: &AppHandle) {
    app.manage(Pending::default());
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            let enabled = app.state::<AppState>().inner.lock().unwrap().settings.auto_update;
            if enabled && let Err(e) = tauri::async_runtime::block_on(check(&app, false)) {
                log::warn!("update check: {e}");
            }
            std::thread::sleep(INTERVAL);
        }
    });
}

/// Look for a new version. `asked` is true when the user pressed "Check for updates"; background
/// checks announce each version once with a toast.
pub async fn check(app: &AppHandle, asked: bool) -> Result<Option<String>, String> {
    set_status(app, "checking");
    let found = match app.updater().map_err(|e| e.to_string())?.check().await {
        Ok(found) => found,
        Err(e) => {
            set_status(app, "error");
            return Err(e.to_string());
        }
    };
    let version = found.as_ref().map(|u| u.version.clone());
    let announced = {
        let state = app.state::<AppState>();
        let mut inner = state.inner.lock().unwrap();
        let announced = inner.update_version.is_some() && inner.update_version == version;
        inner.update_version = version.clone();
        inner.update_status = if version.is_some() { "available" } else { "current" };
        announced
    };
    *app.state::<Pending>().0.lock().unwrap() = found;
    views::emit_state(app);

    if let Some(v) = &version {
        log::info!("update {v} available");
        if !asked && !announced {
            let click_app = app.clone();
            crate::platform::show_toast_with_buttons(
                crate::APP_ID,
                &format!("Mamuk {v} is available"),
                "Restart Mamuk to update. Mail, calendar and notes are kept.",
                &[("Restart and update", "install"), ("Later", "later")],
                move |action| match action.as_deref() {
                    Some("later") => {}
                    Some("install") => install_later(&click_app),
                    _ => views::open_settings_later(&click_app),
                },
            );
        }
    }
    Ok(version)
}

fn install_later(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(e) = install(&app).await {
            log::warn!("update install: {e}");
        }
    });
}

/// Download and run the installer of the pending update, then restart.
pub async fn install(app: &AppHandle) -> Result<(), String> {
    let pending = app.state::<Pending>().0.lock().unwrap().take();
    let update = match pending {
        Some(u) => u,
        None => match app.updater().map_err(|e| e.to_string())?.check().await.map_err(|e| e.to_string())? {
            Some(u) => u,
            None => return Err("Mamuk is already up to date.".into()),
        },
    };
    log::info!("installing update {}", update.version);
    set_status(app, "downloading");
    if let Err(e) = update.download_and_install(|_, _| {}, || {}).await {
        set_status(app, "error");
        return Err(e.to_string());
    }
    // On Windows the installer usually ends the process itself; restart in case it did not.
    app.restart();
}

fn set_status(app: &AppHandle, status: &'static str) {
    app.state::<AppState>().inner.lock().unwrap().update_status = status;
    views::emit_state(app);
}
