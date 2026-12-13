// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod platform;
mod settings;
mod shortcut;
mod tray;
mod updater;
mod views;

use mamuk_core::glyph::Glyph;
use mamuk_core::layout::Tab;
use mamuk_core::service::{Service, compose_url, new_event_url};
use mamuk_core::{LaunchAction, parse_args};
use tauri::{Manager, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_window_state::StateFlags;
use views::{AppState, MAIN};

/// AppUserModelID; equals `identifier` in tauri.conf.json, which the installer gives the Start
/// menu shortcut.
pub const APP_ID: &str = "io.github.rustamgk.mamuk";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Run by the installer: register handlers and exit without opening a window.
    if args.iter().any(|a| a == "--register-handlers") {
        let result = std::env::current_exe().and_then(|exe| platform::register_handlers(&exe));
        std::process::exit(i32::from(result.is_err()));
    }

    let context = tauri::generate_context!();
    debug_assert_eq!(context.config().identifier, APP_ID);
    platform::set_app_id(APP_ID);

    let first_actions = parse_args(&args);

    tauri::Builder::default()
        // First, so a second launch hands its arguments over before anything else starts.
        .plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            views::handle_actions(app, parse_args(argv.iter().skip(1)), true);
        }))
        // %LOCALAPPDATA%\io.github.rustamgk.mamuk\logs\Mamuk.log
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(log::LevelFilter::Info)
                .max_file_size(1024 * 1024)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                .build(),
        )
        .plugin(
            tauri_plugin_window_state::Builder::default()
                // Visibility is ours to decide (start minimised to the tray).
                .with_state_flags(StateFlags::all() - StateFlags::VISIBLE)
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec!["--minimized"])))
        .plugin(tauri_plugin_opener::init())
        .plugin(shortcut::plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::web_notification,
            commands::unread_changed,
            commands::open_link,
            commands::get_state,
            commands::switch_tab,
            commands::set_split,
            commands::update_settings,
            commands::reload_tab,
            commands::register_default_apps,
            commands::open_default_apps_settings,
            commands::set_home_layout,
            commands::check_update,
            commands::install_update,
        ])
        .setup(move |app| {
            log::info!("Mamuk {} starting, args {:?}", app.package_info().version, args);
            // Release builds abort on panic; leave the reason in the log first.
            std::panic::set_hook(Box::new(|info| log::error!("panic: {info}")));
            let handle = app.handle().clone();
            let config_dir = app.path().app_config_dir()?;
            app.manage(AppState::new(config_dir.join("settings.json")));

            register_with_windows(&handle);
            let window = views::build_main_window(&handle)?;
            set_thumb_buttons(&handle, &window);
            tray::create(&handle)?;
            shortcut::register_saved(&handle);
            updater::start(&handle);
            views::start_suspender(&handle);
            log::info!("window and tray ready");

            // Started with Windows: minimised on the taskbar, or hidden in the tray.
            if !first_actions.contains(&LaunchAction::StartMinimized) {
                views::show_main(&handle);
            } else if !app.state::<AppState>().inner.lock().unwrap().settings.start_in_tray {
                views::show_minimized(&handle);
            }
            views::handle_actions(&handle, first_actions.clone(), false);
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() != MAIN {
                return;
            }
            match event {
                WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => {
                    views::apply_layout(window.app_handle());
                }
                WindowEvent::CloseRequested { api, .. } => {
                    let state = window.state::<AppState>();
                    if state.inner.lock().unwrap().settings.close_to_tray {
                        api.prevent_close();
                        let _ = window.hide();
                    }
                }
                _ => {}
            }
        })
        .run(context)
        .expect("error while running Mamuk");
}

/// Toast identity, jump list and (in installed builds) the mail/calendar handlers. All of it is
/// per-user registry state, refreshed on each start so it follows the exe if it moves.
fn register_with_windows(app: &tauri::AppHandle) {
    let Ok(exe) = std::env::current_exe() else { return };

    if let Ok(dir) = app.path().app_local_data_dir() {
        let icon = dir.join("mamuk.png");
        let written = std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(&icon, include_bytes!("../icons/128x128.png")));
        if written.is_ok()
            && let Err(e) = platform::register_app_id(APP_ID, "Mamuk", &icon)
        {
            log::warn!("could not register the app id: {e}");
        }
    }

    match platform::set_jump_list(APP_ID, &exe) {
        Ok(()) => log::info!("jump list set"),
        Err(e) => log::warn!("could not set the jump list: {e}"),
    }

    // Development builds run from target/ and must not take over mailto: links.
    if !cfg!(debug_assertions)
        && let Err(e) = platform::register_handlers(&exe)
    {
        log::warn!("could not register handlers: {e}");
    }
}

/// Compose, New event and Gemini under the taskbar thumbnail.
fn set_thumb_buttons(app: &tauri::AppHandle, window: &tauri::Window) {
    const BUTTONS: [(u32, &str, Glyph); 3] = [
        (1, "Compose email", Glyph::Compose),
        (2, "New calendar event", Glyph::NewEvent),
        (3, "Ask Gemini", Glyph::Gemini),
    ];
    let click_app = app.clone();
    let result = platform::set_thumb_buttons(window, &BUTTONS, move |id| {
        let action = match id {
            1 => LaunchAction::Navigate(Service::Gmail, compose_url()),
            2 => LaunchAction::Navigate(Service::Calendar, new_event_url()),
            _ => LaunchAction::Open(Tab::Gemini),
        };
        views::handle_actions(&click_app, vec![action], true);
    });
    if let Err(e) = result {
        log::warn!("thumbnail buttons: {e}");
    }
}
