//! User settings, stored as JSON in the app's config folder (%APPDATA%\io.github.rustamgk.mamuk).

use mamuk_core::hotkey::DEFAULT_SHORTCUT;
use mamuk_core::layout::{DEFAULT_SPLIT, Tab, clamp_split};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Closing the window hides it to the tray, so mail notifications keep arriving.
    pub close_to_tray: bool,
    /// Turn web notifications into Windows toasts.
    pub notifications: bool,
    /// Share of the Home tab's height given to Calendar.
    pub split: f64,
    /// Tab shown at the next start.
    pub last_tab: String,
    /// Global shortcut that shows or hides the window from any app, in the canonical form of
    /// `mamuk_core::hotkey`. Empty means off.
    pub global_shortcut: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            close_to_tray: true,
            notifications: true,
            split: DEFAULT_SPLIT,
            last_tab: Tab::Home.as_str().into(),
            global_shortcut: DEFAULT_SHORTCUT.into(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        let mut s: Settings = std::fs::read(path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        s.split = clamp_split(s.split);
        s
    }

    pub fn save(&self, path: &Path) {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            // Write then rename, so a crash never leaves half a file.
            let tmp: PathBuf = path.with_extension("json.tmp");
            std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            std::fs::rename(&tmp, path)
        };
        if let Err(e) = write() {
            log::warn!("could not save settings to {}: {e}", path.display());
        }
    }

    pub fn start_tab(&self) -> Tab {
        match Tab::parse(&self.last_tab) {
            // Settings is not a useful place to start.
            Some(Tab::Settings) | None => Tab::Home,
            Some(t) => t,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_or_partial_files_fall_back_to_defaults() {
        let dir = std::env::temp_dir().join(format!("mamuk-settings-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());

        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, r#"{"closeToTray": false, "split": 5}"#).unwrap();
        let s = Settings::load(&path);
        assert!(!s.close_to_tray);
        assert!(s.notifications);
        assert_eq!(s.global_shortcut, DEFAULT_SHORTCUT);
        assert_eq!(s.split, mamuk_core::layout::MAX_SPLIT);

        s.save(&path);
        assert_eq!(Settings::load(&path), s);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
