//! User settings, stored as JSON in the app's config folder (%APPDATA%\io.github.rustamgk.mamuk).

use mamuk_core::Service;
use mamuk_core::hotkey::DEFAULT_SHORTCUT;
use mamuk_core::layout::{DEFAULT_SIDE_SPLIT, DEFAULT_SPLIT, HomeLayout, HomeView, Tab, clamp_split};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    /// Closing the window hides it to the tray, so mail notifications keep arriving.
    pub close_to_tray: bool,
    /// When started with Windows: stay hidden in the tray instead of minimised on the taskbar.
    pub start_in_tray: bool,
    /// Turn web notifications into Windows toasts.
    pub notifications: bool,
    /// Show Tasks next to Calendar on the Home tab; off leaves Calendar alone.
    pub show_tasks: bool,
    /// Home tab: "stacked" (Calendar above Tasks) or "side" (side by side).
    pub home_layout: String,
    /// Share of the Home tab's height given to Calendar when stacked.
    pub split: f64,
    /// Share of the Home tab's width given to Calendar when side by side.
    pub side_split: f64,
    /// Zoom factor of each app, by webview label, when not 100 %.
    pub zoom: BTreeMap<String, f64>,
    /// Check GitHub releases for a new version and offer it.
    pub auto_update: bool,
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
            start_in_tray: false,
            notifications: true,
            show_tasks: true,
            home_layout: HomeLayout::Stacked.as_str().into(),
            split: DEFAULT_SPLIT,
            side_split: DEFAULT_SIDE_SPLIT,
            zoom: BTreeMap::new(),
            auto_update: true,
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
        s.side_split = clamp_split(s.side_split);
        s.zoom.retain(|_, z| z.is_finite() && (0.25..=5.0).contains(z));
        s
    }

    pub fn home_layout(&self) -> HomeLayout {
        HomeLayout::parse(&self.home_layout).unwrap_or_default()
    }

    /// Calendar's share for the current Home layout.
    pub fn home_split(&self) -> f64 {
        match self.home_layout() {
            HomeLayout::Stacked => self.split,
            HomeLayout::SideBySide => self.side_split,
        }
    }

    /// Everything the layout needs to arrange the Home tab.
    pub fn home_view(&self) -> HomeView {
        HomeView { layout: self.home_layout(), split: self.home_split(), tasks: self.show_tasks }
    }

    /// Whether `service`'s page is wanted at all (Tasks can be turned off).
    pub fn wants(&self, service: Service) -> bool {
        service != Service::Tasks || self.show_tasks
    }

    pub fn set_home_split(&mut self, split: f64) {
        match self.home_layout() {
            HomeLayout::Stacked => self.split = clamp_split(split),
            HomeLayout::SideBySide => self.side_split = clamp_split(split),
        }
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
        assert_eq!(s.home_layout(), HomeLayout::Stacked);
        assert!(s.auto_update);

        let mut side = s.clone();
        side.home_layout = "side".into();
        assert_eq!(side.home_split(), DEFAULT_SIDE_SPLIT);
        side.set_home_split(0.4);
        assert_eq!((side.side_split, side.split), (0.4, s.split));

        s.save(&path);
        assert_eq!(Settings::load(&path), s);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
