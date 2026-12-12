//! The Google web apps Mamuk hosts, one embedded webview each.

use url::Url;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Service {
    Gmail,
    Calendar,
    Tasks,
    Keep,
    Gemini,
    /// Google Drive, and the Docs, Sheets and Slides editors it opens.
    Drive,
}

impl Service {
    pub const ALL: [Service; 6] =
        [Service::Gmail, Service::Calendar, Service::Tasks, Service::Keep, Service::Gemini, Service::Drive];

    /// Webview label, also used in the Tauri capability files.
    pub fn label(self) -> &'static str {
        match self {
            Service::Gmail => "gmail",
            Service::Calendar => "calendar",
            Service::Tasks => "tasks",
            Service::Keep => "keep",
            Service::Gemini => "gemini",
            Service::Drive => "drive",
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
            Service::Drive => "drive.google.com",
        }
    }

    /// Whether pages on `host` belong to this service. Drive also owns the editors on
    /// docs.google.com, so a document opened from Drive stays in the Drive tab.
    pub fn owns_host(self, host: &str) -> bool {
        host == self.host() || (self == Service::Drive && host == "docs.google.com")
    }

    pub fn home_url(self) -> Url {
        let s = match self {
            Service::Gmail => "https://mail.google.com/mail/u/0/#inbox",
            Service::Calendar => "https://calendar.google.com/calendar/u/0/r/week",
            Service::Tasks => "https://tasks.google.com/tasks/",
            Service::Keep => "https://keep.google.com/u/0/",
            Service::Gemini => "https://gemini.google.com/app",
            Service::Drive => "https://drive.google.com/drive/my-drive",
        };
        Url::parse(s).expect("static URL")
    }

    pub fn for_host(host: &str) -> Option<Service> {
        Service::ALL.into_iter().find(|s| s.owns_host(host))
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
        assert_eq!(Service::for_host("docs.google.com"), Some(Service::Drive));
    }
}
