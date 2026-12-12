//! Tabs and where each webview sits in the window.
//!
//! The window holds one local "shell" webview that fills it (sidebar, settings page, the splitter
//! between Calendar and Tasks) and one webview per Google service laid over it. Hidden webviews
//! stay alive, so switching tabs is instant and Gmail keeps delivering notifications.

use crate::service::Service;

/// Width of the shell's left sidebar, in logical pixels.
pub const SIDEBAR_WIDTH: f64 = 64.0;
/// Height of the draggable gap between Calendar and Tasks on the Home tab.
pub const SPLITTER_HEIGHT: f64 = 8.0;
pub const MIN_SPLIT: f64 = 0.2;
pub const MAX_SPLIT: f64 = 0.85;
pub const DEFAULT_SPLIT: f64 = 0.55;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    /// Calendar on top, Tasks below.
    #[default]
    Home,
    Mail,
    Keep,
    Gemini,
    /// Rendered by the shell itself; every service webview is hidden.
    Settings,
}

impl Tab {
    pub fn as_str(self) -> &'static str {
        match self {
            Tab::Home => "home",
            Tab::Mail => "mail",
            Tab::Keep => "keep",
            Tab::Gemini => "gemini",
            Tab::Settings => "settings",
        }
    }

    pub const ALL: [Tab; 5] = [Tab::Home, Tab::Mail, Tab::Keep, Tab::Gemini, Tab::Settings];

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
        }
    }

    pub fn services(self) -> &'static [Service] {
        match self {
            Tab::Home => &[Service::Calendar, Service::Tasks],
            Tab::Mail => &[Service::Gmail],
            Tab::Keep => &[Service::Keep],
            Tab::Gemini => &[Service::Gemini],
            Tab::Settings => &[],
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

/// Compute the bounds for `tab` in a window of `width` x `height` logical pixels. `split` is the
/// share of the Home tab's height given to Calendar.
pub fn compute(tab: Tab, width: f64, height: f64, split: f64) -> Layout {
    let x = SIDEBAR_WIDTH;
    let w = (width - SIDEBAR_WIDTH).max(0.0);
    let h = height.max(0.0);
    let bounds = Service::ALL
        .into_iter()
        .map(|service| {
            let rect = match (tab, service) {
                (Tab::Mail, Service::Gmail) | (Tab::Keep, Service::Keep) | (Tab::Gemini, Service::Gemini) => {
                    Some(Rect { x, y: 0.0, width: w, height: h })
                }
                (Tab::Home, Service::Calendar) => {
                    let top = ((h - SPLITTER_HEIGHT).max(0.0) * clamp_split(split)).round();
                    Some(Rect { x, y: 0.0, width: w, height: top })
                }
                (Tab::Home, Service::Tasks) => {
                    let top = ((h - SPLITTER_HEIGHT).max(0.0) * clamp_split(split)).round();
                    let y = top + SPLITTER_HEIGHT;
                    Some(Rect { x, y, width: w, height: (h - y).max(0.0) })
                }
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
    fn home_splits_calendar_and_tasks() {
        let l = compute(Tab::Home, 1264.0, 808.0, 0.5);
        let cal = l.get(Service::Calendar).unwrap();
        let tasks = l.get(Service::Tasks).unwrap();
        assert_eq!(cal, Rect { x: 64.0, y: 0.0, width: 1200.0, height: 400.0 });
        assert_eq!(tasks, Rect { x: 64.0, y: 408.0, width: 1200.0, height: 400.0 });
        assert!(l.get(Service::Gmail).is_none());
        assert!(l.get(Service::Keep).is_none());
    }

    #[test]
    fn single_service_tabs_fill_the_content_area() {
        let l = compute(Tab::Mail, 1000.0, 700.0, 0.5);
        assert_eq!(l.get(Service::Gmail), Some(Rect { x: 64.0, y: 0.0, width: 936.0, height: 700.0 }));
        assert_eq!(l.bounds.iter().filter(|(_, r)| r.is_some()).count(), 1);
        let l = compute(Tab::Gemini, 1000.0, 700.0, 0.5);
        assert_eq!(l.get(Service::Gemini), Some(Rect { x: 64.0, y: 0.0, width: 936.0, height: 700.0 }));
        assert_eq!(l.bounds.iter().filter(|(_, r)| r.is_some()).count(), 1);
    }

    #[test]
    fn settings_hides_everything() {
        let l = compute(Tab::Settings, 1000.0, 700.0, 0.5);
        assert!(l.bounds.iter().all(|(_, r)| r.is_none()));
    }

    #[test]
    fn split_is_clamped_and_tiny_windows_do_not_go_negative() {
        assert_eq!(clamp_split(2.0), MAX_SPLIT);
        assert_eq!(clamp_split(f64::NAN), DEFAULT_SPLIT);
        let l = compute(Tab::Home, 10.0, 4.0, 0.5);
        for (_, r) in l.bounds.iter().filter_map(|(s, r)| r.map(|r| (s, r))) {
            assert!(r.width >= 0.0 && r.height >= 0.0);
        }
    }

    #[test]
    fn tabs_round_trip() {
        for t in Tab::ALL {
            assert_eq!(Tab::parse(t.as_str()), Some(t));
        }
        assert_eq!(Tab::of(Service::Tasks), Tab::Home);
        for s in Service::ALL {
            assert!(Tab::of(s).services().contains(&s));
        }
    }
}
