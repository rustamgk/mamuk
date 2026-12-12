//! Command-line arguments: what Windows passes when Mamuk is the handler for `mailto:`,
//! `webcal:` or `.ics`, what the jump list and the autostart entry pass, and what a second
//! instance forwards to the running one.

use crate::layout::Tab;
use crate::nav::{mailto_to_gmail, webcal_to_calendar};
use crate::service::{Service, compose_url, new_event_url};
use std::path::PathBuf;
use url::Url;

pub const ARG_MINIMIZED: &str = "--minimized";
pub const ARG_COMPOSE: &str = "--compose";
pub const ARG_NEW_EVENT: &str = "--new-event";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LaunchAction {
    /// Start hidden in the tray (used by the "start with Windows" entry).
    StartMinimized,
    /// Show a tab.
    Open(Tab),
    /// Show the tab of a service and navigate its webview.
    Navigate(Service, Url),
    /// Add the events of an iCalendar file to Google Calendar.
    ImportIcs(PathBuf),
}

/// Parse arguments, without the program name.
pub fn parse_args<I, S>(args: I) -> Vec<LaunchAction>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    args.into_iter().filter_map(|a| parse_one(a.as_ref().trim())).collect()
}

fn parse_one(arg: &str) -> Option<LaunchAction> {
    let lower = arg.to_ascii_lowercase();
    let action = match lower.as_str() {
        ARG_MINIMIZED => LaunchAction::StartMinimized,
        ARG_COMPOSE => LaunchAction::Navigate(Service::Gmail, compose_url()),
        ARG_NEW_EVENT => LaunchAction::Navigate(Service::Calendar, new_event_url()),
        "--home" | "--calendar" | "--tasks" => LaunchAction::Open(Tab::Home),
        "--mail" => LaunchAction::Open(Tab::Mail),
        "--keep" | "--notes" => LaunchAction::Open(Tab::Keep),
        "--gemini" => LaunchAction::Open(Tab::Gemini),
        "--drive" | "--docs" => LaunchAction::Open(Tab::Drive),
        "--settings" => LaunchAction::Open(Tab::Settings),
        _ if lower.starts_with("mailto:") => LaunchAction::Navigate(Service::Gmail, mailto_to_gmail(arg)),
        _ if lower.starts_with("webcal://") || lower.starts_with("webcals://") => {
            LaunchAction::Navigate(Service::Calendar, webcal_to_calendar(arg))
        }
        _ if lower.ends_with(".ics") && !lower.starts_with("http") => {
            LaunchAction::ImportIcs(PathBuf::from(arg))
        }
        _ if lower.starts_with("https://") => {
            let url = Url::parse(arg).ok()?;
            let service = url.host_str().and_then(Service::for_host)?;
            LaunchAction::Navigate(service, url)
        }
        _ => return None,
    };
    Some(action)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protocol_and_file_handlers() {
        let actions = parse_args([
            "MAILTO:team@example.com",
            "webcal://example.com/cal.ics",
            r"C:\Users\me\Downloads\invite.ICS",
        ]);
        assert!(
            matches!(&actions[0], LaunchAction::Navigate(Service::Gmail, u) if u.as_str().contains("extsrc=mailto"))
        );
        assert!(
            matches!(&actions[1], LaunchAction::Navigate(Service::Calendar, u) if u.as_str().contains("cid="))
        );
        assert_eq!(actions[2], LaunchAction::ImportIcs(PathBuf::from(r"C:\Users\me\Downloads\invite.ICS")));
    }

    #[test]
    fn flags() {
        assert_eq!(parse_args(["--minimized"]), vec![LaunchAction::StartMinimized]);
        assert_eq!(parse_args(["--keep"]), vec![LaunchAction::Open(Tab::Keep)]);
        assert_eq!(parse_args(["--gemini"]), vec![LaunchAction::Open(Tab::Gemini)]);
        assert_eq!(parse_args(["--compose"]), vec![LaunchAction::Navigate(Service::Gmail, compose_url())]);
    }

    #[test]
    fn google_app_links_and_noise() {
        let actions = parse_args(["https://keep.google.com/#NOTE/1", "https://example.com", "--unknown", ""]);
        assert_eq!(actions.len(), 1);
        assert!(matches!(&actions[0], LaunchAction::Navigate(Service::Keep, _)));
    }
}
