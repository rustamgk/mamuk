fn main() {
    // Commands of this app. Declaring them makes Tauri check every call against the capability
    // files, which is what keeps the Google pages limited to the two commands they need.
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(
        tauri_build::AppManifest::new().commands(&[
            "web_notification",
            "unread_changed",
            "open_link",
            "get_state",
            "switch_tab",
            "set_split",
            "update_settings",
            "reload_tab",
            "register_default_apps",
            "open_default_apps_settings",
            "set_home_layout",
            "check_update",
            "install_update",
        ]),
    ))
    .expect("failed to run tauri-build");
}
