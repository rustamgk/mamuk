//! Notification-area icon: open the window, quick actions, quit.

use crate::views::{handle_actions, show_main};
use mamuk_core::LaunchAction;
use mamuk_core::layout::Tab;
use mamuk_core::service::{Service, compose_url, new_event_url};
use tauri::AppHandle;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

const TRAY: &str = "mamuk-tray";

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open Mamuk", true, None::<&str>)?;
    let compose = MenuItem::with_id(app, "compose", "Compose email", true, None::<&str>)?;
    let event = MenuItem::with_id(app, "new-event", "New calendar event", true, None::<&str>)?;
    let gemini = MenuItem::with_id(app, "gemini", "Ask Gemini", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit Mamuk", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(app, &[&open, &compose, &event, &gemini, &separator, &quit])?;

    let mut builder = TrayIconBuilder::with_id(TRAY)
        .tooltip("Mamuk")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "compose" => {
                handle_actions(app, vec![LaunchAction::Navigate(Service::Gmail, compose_url())], true)
            }
            "new-event" => {
                handle_actions(app, vec![LaunchAction::Navigate(Service::Calendar, new_event_url())], true)
            }
            "gemini" => handle_actions(app, vec![LaunchAction::Open(Tab::Gemini)], true),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }
    builder.build(app)?;
    Ok(())
}

pub fn set_unread(app: &AppHandle, count: u32) {
    if let Some(tray) = app.tray_by_id(TRAY) {
        let tip = match count {
            0 => "Mamuk".to_string(),
            1 => "Mamuk – 1 unread email".to_string(),
            n => format!("Mamuk – {n} unread emails"),
        };
        let _ = tray.set_tooltip(Some(tip));
    }
}
