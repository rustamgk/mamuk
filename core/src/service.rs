//! The Google web apps Mamuk hosts, one embedded webview each.

use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    Gmail,
    Calendar,
    Tasks,
    Keep,
    Gemini,
}

impl Service {
    pub const ALL: [Service; 5] =
        [Service::Gmail, Service::Calendar, Service::Tasks, Service::Keep, Service::Gemini];

    /// Webview label, also used in the Tauri capability files.
    pub fn label(self) -> &'static str {
        match self {
            Service::Gmail => "gmail",
            Service::Calendar => "calendar",
            Service::Tasks => "tasks",
            Service::Keep => "keep",
            Service::Gemini => "gemini",
        }
    }

    pub fn from_label(label: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|s| s.label() == label)
    }

    /// Host the app itself lives on. Navigating to it from another service's webview routes the
    /// link to this service's tab instead of opening a browser.
    pub fn host(self) -> &'static str {
        match self {
            Service::Gmail => "mail.google.com",
            Service::Calendar => "calendar.google.com",
            Service::Tasks => "tasks.google.com",
            Service::Keep => "keep.google.com",
            Service::Gemini => "gemini.google.com",
        }
    }

    pub fn home_url(self) -> Url {
        let s = match self {
            Service::Gmail => "https://mail.google.com/mail/u/0/#inbox",
            Service::Calendar => "https://calendar.google.com/calendar/u/0/r/week",
            Service::Tasks => "https://tasks.google.com/tasks/",
            Service::Keep => "https://keep.google.com/u/0/",
            Service::Gemini => "https://gemini.google.com/app",
        };
        Url::parse(s).expect("static URL")
    }

    pub fn for_host(host: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|s| s.host() == host)
    }
}

/// Gmail's full-window compose form.
pub fn compose_url() -> Url {
    Url::parse("https://mail.google.com/mail/u/0/#inbox?compose=new").expect("static URL")
}

/// Google Calendar's new-event editor.
pub fn new_event_url() -> Url {
    Url::parse("https://calendar.google.com/calendar/u/0/r/eventedit").expect("static URL")
}

/// Google Calendar's import page, used for .ics files that hold more than one event.
pub fn calendar_import_url() -> Url {
    Url::parse("https://calendar.google.com/calendar/u/0/r/settings/export").expect("static URL")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_round_trip() {
        for s in Service::ALL {
            assert_eq!(Service::from_label(s.label()), Some(s));
            assert_eq!(Service::for_host(s.host()), Some(s));
            assert_eq!(s.home_url().host_str(), Some(s.host()));
        }
        assert_eq!(Service::from_label("shell"), None);
    }
}
