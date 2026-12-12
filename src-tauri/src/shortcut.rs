//! The global shortcut that brings Mamuk forward from any app, or hides it again when it is
//! already in front. The key combination is a setting; `mamuk_core::hotkey` checks it.

use crate::views::{AppState, MAIN, show_main};
use mamuk_core::hotkey;
use tauri::plugin::TauriPlugin;
use tauri::{AppHandle, Manager, Wry};
use tauri_plugin_global_shortcut::{GlobalShortcutExt as _, ShortcutState};

pub fn plugin() -> TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, _shortcut, event| {
            if event.state == ShortcutState::Pressed {
                toggle_main(app);
            }
        })
        .build()
}

/// In front: hide it. Hidden, minimised or behind other windows: bring it forward.
fn toggle_main(app: &AppHandle) {
    let Some(window) = app.get_window(MAIN) else { return };
    let in_front = window.is_visible().unwrap_or(false)
        && window.is_focused().unwrap_or(false)
        && !window.is_minimized().unwrap_or(false);
    if in_front {
        let _ = window.hide();
    } else {
        // A process that receives a hotkey may take the foreground, so this really focuses it.
        show_main(app);
    }
}

/// Register the saved shortcut at start. If another app already holds it, Mamuk starts anyway
/// and Settings shows the shortcut so the user can pick another one.
pub fn register_saved(app: &AppHandle) {
    let saved = app.state::<AppState>().inner.lock().unwrap().settings.global_shortcut.clone();
    match register(app, &saved) {
        Ok(c) if c.is_empty() => log::info!("no global shortcut"),
        Ok(c) => log::info!("global shortcut {c}"),
        Err(e) => log::warn!("global shortcut: {e}"),
    }
}

/// Switch to a new shortcut (empty turns it off) and save it. On failure the previous shortcut
/// stays registered and the error says why. Never call on the UI thread: registering waits for it.
pub fn change(app: &AppHandle, input: &str) -> Result<String, String> {
    let state = app.state::<AppState>();
    let previous = state.inner.lock().unwrap().settings.global_shortcut.clone();
    match register(app, input) {
        Ok(canonical) => {
            state.update_settings(|s| s.global_shortcut = canonical.clone());
            Ok(canonical)
        }
        Err(e) => {
            let _ = register(app, &previous);
            Err(e)
        }
    }
}

/// Replace whatever is registered with `input`; returns the canonical form ("" when off).
fn register(app: &AppHandle, input: &str) -> Result<String, String> {
    let canonical = hotkey::normalize(input)?;
    let shortcuts = app.global_shortcut();
    shortcuts.unregister_all().map_err(|e| e.to_string())?;
    if let Some(c) = &canonical {
        shortcuts.register(hotkey::to_plugin(c).as_str()).map_err(|e| {
            format!("Windows refused {c} ({e}). Another app probably uses it; try another combination.")
        })?;
    }
    Ok(canonical.unwrap_or_default())
}
