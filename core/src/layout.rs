//! Tabs and where each webview sits in the window.
//!
//! The window holds one local "shell" webview that fills it (sidebar, settings page, the splitter
//! between Calendar and Tasks) and one webview per Google service laid over it. Hidden webviews
//! stay alive, so switching tabs is instant and Gmail keeps delivering notifications.

use crate::service::Service;

/// Width of the shell's left sidebar, in logical pixels.
pub const SIDEBAR_WIDTH: f64 = 64.0;
/// Thickness of the draggable gap between Calendar and Tasks on the Home tab.
pub const SPLITTER: f64 = 8.0;
pub const MIN_SPLIT: f64 = 0.2;
pub const MAX_SPLIT: f64 = 0.85;
/// Calendar's share when stacked (Calendar above Tasks).
pub const DEFAULT_SPLIT: f64 = 0.55;
/// Calendar's share when side by side: the week view needs more width than the task lists.
pub const DEFAULT_SIDE_SPLIT: f64 = 0.68;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// Calendar and Tasks.
    #[default]
    Home,
    Mail,
    Keep,
    Gemini,
    Drive,
    /// Rendered by the shell itself; every service webview is hidden.
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Home, Tab::Mail, Tab::Keep, Tab::Gemini, Tab::Drive, Tab::Settings];

    pub fn as_str(self) -> &'static str {
        match self {
            Tab::Home => "home",
            Tab::Mail => "mail",
            Tab::Keep => "keep",
            Tab::Gemini => "gemini",
            Tab::Drive => "drive",
            Tab::Settings => "settings",
        }
    }

    pub fn parse(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.as_str() == s)
    }

    /// The tab that shows a service.
    pub fn of(service: Service) -> Tab {
        match service {
            Service::Gmail => Tab::Mail,
            Service::Calendar | Service::Tasks => Tab::Home,
            Service::Keep => Tab::Keep,
            Service::Gemini => Tab::Gemini,
            Service::Drive => Tab::Drive,
        }
    }

    pub fn services(self) -> &'static [Service] {
        match self {
            Tab::Home => &[Service::Calendar, Service::Tasks],
            Tab::Mail => &[Service::Gmail],
            Tab::Keep => &[Service::Keep],
            Tab::Gemini => &[Service::Gemini],
            Tab::Drive => &[Service::Drive],
            Tab::Settings => &[],
        }
    }
}

/// How the Home tab places Calendar and Tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HomeLayout {
    /// Calendar above Tasks.
    #[default]
    Stacked,
    /// Calendar on the left, Tasks on the right.
    SideBySide,
}

impl HomeLayout {
    pub fn as_str(self) -> &'static str {
        match self {
            HomeLayout::Stacked => "stacked",
            HomeLayout::SideBySide => "side",
        }
    }

    pub fn parse(s: &str) -> Option<HomeLayout> {
        [HomeLayout::Stacked, HomeLayout::SideBySide].into_iter().find(|l| l.as_str() == s)
    }

    pub fn default_split(self) -> f64 {
        match self {
            HomeLayout::Stacked => DEFAULT_SPLIT,
            HomeLayout::SideBySide => DEFAULT_SIDE_SPLIT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Bounds of every service webview for one window size; `None` means hidden.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub bounds: Vec<(Service, Option<Rect>)>,
}

impl Layout {
    pub fn get(&self, service: Service) -> Option<Rect> {
        self.bounds.iter().find(|(s, _)| *s == service).and_then(|(_, r)| *r)
    }
}

pub fn clamp_split(split: f64) -> f64 {
    if split.is_finite() { split.clamp(MIN_SPLIT, MAX_SPLIT) } else { DEFAULT_SPLIT }
}

/// Calendar's and Tasks' bounds on the Home tab. `split` is Calendar's share of the height
/// (stacked) or width (side by side). The shell page places its splitter with the same formula.
pub fn home(home: HomeLayout, x: f64, w: f64, h: f64, split: f64) -> (Rect, Rect) {
    let split = clamp_split(split);
    match home {
        HomeLayout::Stacked => {
            let top = ((h - SPLITTER).max(0.0) * split).round();
            let y = top + SPLITTER;
            (Rect { x, y: 0.0, width: w, height: top }, Rect { x, y, width: w, height: (h - y).max(0.0) })
        }
        HomeLayout::SideBySide => {
            let left = ((w - SPLITTER).max(0.0) * split).round();
            let tx = x + left + SPLITTER;
            (
                Rect { x, y: 0.0, width: left, height: h },
                Rect { x: tx, y: 0.0, width: (w - left - SPLITTER).max(0.0), height: h },
            )
        }
    }
}

/// How the Home tab is arranged.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HomeView {
    pub layout: HomeLayout,
    /// Calendar's share, as in [`home`].
    pub split: f64,
    /// Show Tasks next to Calendar; when off, Calendar fills the tab.
    pub tasks: bool,
}

/// Compute the bounds for `tab` in a window of `width` x `height` logical pixels.
pub fn compute(tab: Tab, width: f64, height: f64, view: HomeView) -> Layout {
    let x = SIDEBAR_WIDTH;
    let w = (width - SIDEBAR_WIDTH).max(0.0);
    let h = height.max(0.0);
    let full = Rect { x, y: 0.0, width: w, height: h };
    let (calendar, tasks) = if view.tasks { home(view.layout, x, w, h, view.split) } else { (full, full) };
    let bounds = Service::ALL
        .into_iter()
        .map(|service| {
            let rect = match (tab, service) {
                (Tab::Home, Service::Calendar) => Some(calendar),
                (Tab::Home, Service::Tasks) => view.tasks.then_some(tasks),
                (tab, service) if tab != Tab::Home && tab.services().contains(&service) => Some(full),
                _ => None,
            };
            (service, rect)
        })
        .collect();
    Layout { bounds }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stacked_home_splits_the_height() {
        let l = compute(
            Tab::Home,
            1264.0,
            808.0,
            HomeView { layout: HomeLayout::Stacked, split: 0.5, tasks: true },
        );
        assert_eq!(l.get(Service::Calendar), Some(Rect { x: 64.0, y: 0.0, width: 1200.0, height: 400.0 }));
        assert_eq!(l.get(Service::Tasks), Some(Rect { x: 64.0, y: 408.0, width: 1200.0, height: 400.0 }));
        assert!(l.get(Service::Gmail).is_none());
        assert!(l.get(Service::Keep).is_none());
    }

    #[test]
    fn calendar_alone_fills_the_home_tab() {
        let view = HomeView { layout: HomeLayout::Stacked, split: 0.5, tasks: false };
        let l = compute(Tab::Home, 1264.0, 808.0, view);
        assert_eq!(l.get(Service::Calendar), Some(Rect { x: 64.0, y: 0.0, width: 1200.0, height: 808.0 }));
        assert!(l.get(Service::Tasks).is_none());
    }

    #[test]
    fn side_by_side_home_splits_the_width() {
        let l = compute(
            Tab::Home,
            1072.0,
            800.0,
            HomeView { layout: HomeLayout::SideBySide, split: 0.6, tasks: true },
        );
        let cal = l.get(Service::Calendar).unwrap();
        let tasks = l.get(Service::Tasks).unwrap();
        assert_eq!(cal, Rect { x: 64.0, y: 0.0, width: 600.0, height: 800.0 });
        assert_eq!(tasks, Rect { x: 672.0, y: 0.0, width: 400.0, height: 800.0 });
        assert_eq!(tasks.x + tasks.width, 1072.0);
    }

    #[test]
    fn single_service_tabs_fill_the_content_area() {
        for (tab, service) in [
            (Tab::Mail, Service::Gmail),
            (Tab::Keep, Service::Keep),
            (Tab::Gemini, Service::Gemini),
            (Tab::Drive, Service::Drive),
        ] {
            let l = compute(
                tab,
                1000.0,
                700.0,
                HomeView { layout: HomeLayout::SideBySide, split: 0.5, tasks: true },
            );
            assert_eq!(l.get(service), Some(Rect { x: 64.0, y: 0.0, width: 936.0, height: 700.0 }));
            assert_eq!(l.bounds.iter().filter(|(_, r)| r.is_some()).count(), 1);
        }
    }

    #[test]
    fn settings_hides_everything() {
        let l = compute(
            Tab::Settings,
            1000.0,
            700.0,
            HomeView { layout: HomeLayout::Stacked, split: 0.5, tasks: true },
        );
        assert!(l.bounds.iter().all(|(_, r)| r.is_none()));
    }

    #[test]
    fn split_is_clamped_and_tiny_windows_do_not_go_negative() {
        assert_eq!(clamp_split(2.0), MAX_SPLIT);
        assert_eq!(clamp_split(f64::NAN), DEFAULT_SPLIT);
        for home in [HomeLayout::Stacked, HomeLayout::SideBySide] {
            let l = compute(Tab::Home, 10.0, 4.0, HomeView { layout: home, split: 0.5, tasks: true });
            for (_, r) in l.bounds.iter().filter_map(|(s, r)| r.map(|r| (s, r))) {
                assert!(r.width >= 0.0 && r.height >= 0.0);
            }
        }
    }

    #[test]
    fn names_round_trip() {
        for t in Tab::ALL {
            assert_eq!(Tab::parse(t.as_str()), Some(t));
        }
        for l in [HomeLayout::Stacked, HomeLayout::SideBySide] {
            assert_eq!(HomeLayout::parse(l.as_str()), Some(l));
        }
        for s in Service::ALL {
            assert!(Tab::of(s).services().contains(&s));
        }
    }
}
