//! Where a link goes: stay in the webview, move to another tab, or open the default browser.

use crate::service::Service;
use url::Url;

/// What to do with a top-level navigation inside one of the Google webviews.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavDecision {
    /// Let the webview navigate.
    Allow,
    /// Cancel it, show the tab of this service and navigate that webview instead.
    Route(Service, Url),
    /// Cancel it and open the URL in the user's default browser.
    External(Url),
}

/// What to do with a `window.open` / `target=_blank` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewWindowDecision {
    /// Let WebView2 open its own popup window (print previews, pop-out compose, OAuth popups).
    Popup,
    Route(Service, Url),
    External(Url),
    Deny,
}

/// Navigation policy of one service webview. It remembers whether a sign-in is in progress:
/// while it is, every https navigation is allowed, because Workspace accounts can sign in through
/// any SAML identity provider (Okta, Entra ID, ...).
#[derive(Debug, Clone)]
pub struct NavPolicy {
    service: Service,
    in_sign_in: bool,
}

impl NavPolicy {
    pub fn new(service: Service) -> Self {
        Self { service, in_sign_in: false }
    }

    pub fn decide(&mut self, url: &Url) -> NavDecision {
        match url.scheme() {
            "https" | "http" => {}
            "about" | "data" | "blob" => return NavDecision::Allow,
            "mailto" => return NavDecision::Route(Service::Gmail, mailto_to_gmail(url.as_str())),
            _ => return NavDecision::External(url.clone()),
        }
        if let Some(target) = google_redirect_target(url) {
            return NavDecision::External(target);
        }
        if is_sign_in(url) {
            self.in_sign_in = true;
            return NavDecision::Allow;
        }
        let host = url.host_str().unwrap_or_default();
        if self.service.owns_host(host) {
            self.in_sign_in = false;
            return NavDecision::Allow;
        }
        if self.in_sign_in {
            return NavDecision::Allow;
        }
        match Service::for_host(host) {
            Some(other) => NavDecision::Route(other, url.clone()),
            None => NavDecision::External(url.clone()),
        }
    }
}

/// Decide a new-window request coming from the webview of `from`.
pub fn decide_new_window(from: Service, url: &Url) -> NewWindowDecision {
    match url.scheme() {
        "about" | "blob" => return NewWindowDecision::Popup,
        "https" | "http" => {}
        "mailto" => return NewWindowDecision::Route(Service::Gmail, mailto_to_gmail(url.as_str())),
        "javascript" | "data" | "file" => return NewWindowDecision::Deny,
        _ => return NewWindowDecision::External(url.clone()),
    }
    if let Some(target) = google_redirect_target(url) {
        return NewWindowDecision::External(target);
    }
    if is_sign_in(url) {
        return NewWindowDecision::Popup;
    }
    match url.host_str().and_then(Service::for_host) {
        // Only views that are meant to stand alone (Gmail's print view, pop-out compose and
        // attachment preview, Calendar's print view) get a window of their own. Everything else,
        // such as a message or an event opened from a notification, opens in the app's tab.
        Some(s) if s == from && is_popup_view(s, url) => NewWindowDecision::Popup,
        Some(s) => NewWindowDecision::Route(s, url.clone()),
        None => NewWindowDecision::External(url.clone()),
    }
}

/// Same-app pages that belong in a separate window.
fn is_popup_view(service: Service, url: &Url) -> bool {
    !is_app_page(service, url)
}

/// Whether `url` is the app itself, fit for its tab, as opposed to one of its stand-alone views.
/// Gmail is strict: only the main app with a `#` location (a folder or message, as a notification
/// opens) counts. Its print view (`?view=pt`), pop-out windows (`/popout`), attachments and the
/// like would replace the whole of Gmail in the tab.
pub fn is_app_page(service: Service, url: &Url) -> bool {
    if !url.host_str().is_some_and(|h| service.owns_host(h)) {
        return false;
    }
    match service {
        Service::Gmail => {
            url.path().starts_with("/mail/")
                && !url.path().contains("popout")
                && !url.query_pairs().any(|(k, _)| k == "view")
                && url.fragment().is_some_and(|f| !f.is_empty())
        }
        Service::Calendar => !url.path().contains("/print"),
        _ => true,
    }
}

/// Pages of the Google sign-in flow, which must stay inside the webview so its cookies land in
/// the app's profile.
fn is_sign_in(url: &Url) -> bool {
    let host = url.host_str().unwrap_or_default();
    let path = url.path();
    host == "accounts.google.com"
        || host.starts_with("accounts.google.")
        || host == "accounts.youtube.com"
        || host == "consent.google.com"
        || host == "gds.google.com"
        || (host == "www.google.com" && (path.starts_with("/accounts") || path.starts_with("/sorry")))
}

/// Gmail and Calendar wrap outgoing links as `https://www.google.com/url?q=<target>`.
fn google_redirect_target(url: &Url) -> Option<Url> {
    let host = url.host_str()?;
    if !(host == "www.google.com" || host == "google.com") || url.path() != "/url" {
        return None;
    }
    url.query_pairs()
        .find(|(k, _)| k == "q" || k == "url")
        .and_then(|(_, v)| Url::parse(&v).ok())
        .filter(|u| matches!(u.scheme(), "http" | "https"))
}

/// Gmail's handler for `mailto:` links: it opens the compose form with the fields filled in.
pub fn mailto_to_gmail(mailto: &str) -> Url {
    let encoded = percent_encoding::utf8_percent_encode(mailto, percent_encoding::NON_ALPHANUMERIC);
    Url::parse(&format!("https://mail.google.com/mail/u/0/?extsrc=mailto&url={encoded}"))
        .expect("encoded URL is valid")
}

/// Google Calendar's "add calendar by URL" page for a `webcal://` or `webcals://` subscription.
pub fn webcal_to_calendar(webcal: &str) -> Url {
    let feed = match webcal.get(..10) {
        Some(p) if p.eq_ignore_ascii_case("webcals://") => format!("https://{}", &webcal[10..]),
        _ => webcal.to_string(),
    };
    let encoded = percent_encoding::utf8_percent_encode(&feed, percent_encoding::NON_ALPHANUMERIC);
    Url::parse(&format!("https://calendar.google.com/calendar/u/0/r?cid={encoded}"))
        .expect("encoded URL is valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn u(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn same_service_navigation_stays() {
        let mut p = NavPolicy::new(Service::Gmail);
        assert_eq!(p.decide(&u("https://mail.google.com/mail/u/0/#inbox")), NavDecision::Allow);
    }

    #[test]
    fn other_service_is_routed_to_its_tab() {
        let mut p = NavPolicy::new(Service::Calendar);
        let url = u("https://mail.google.com/mail/u/0/#inbox/abc");
        assert_eq!(p.decide(&url), NavDecision::Route(Service::Gmail, url));
    }

    #[test]
    fn foreign_sites_open_in_browser() {
        let mut p = NavPolicy::new(Service::Gmail);
        let url = u("https://example.com/news");
        assert_eq!(p.decide(&url), NavDecision::External(url));
        let meet = u("https://meet.google.com/abc-defg-hij");
        assert_eq!(p.decide(&meet), NavDecision::External(meet));
    }

    #[test]
    fn documents_open_in_the_drive_tab() {
        let docs = u("https://docs.google.com/document/d/1/edit");
        let mut gmail = NavPolicy::new(Service::Gmail);
        assert_eq!(gmail.decide(&docs), NavDecision::Route(Service::Drive, docs.clone()));
        let mut drive = NavPolicy::new(Service::Drive);
        assert_eq!(drive.decide(&docs), NavDecision::Allow);
        // Drive opens documents with window.open; they replace the Drive page instead of a popup.
        assert_eq!(decide_new_window(Service::Drive, &docs), NewWindowDecision::Route(Service::Drive, docs));
    }

    #[test]
    fn sign_in_flow_allows_identity_providers_until_back_home() {
        let mut p = NavPolicy::new(Service::Gmail);
        assert_eq!(p.decide(&u("https://accounts.google.com/v3/signin/identifier")), NavDecision::Allow);
        assert_eq!(p.decide(&u("https://contoso.okta.com/app/saml")), NavDecision::Allow);
        assert_eq!(p.decide(&u("https://mail.google.com/mail/u/0/")), NavDecision::Allow);
        let after = u("https://contoso.okta.com/app/saml");
        assert_eq!(p.decide(&after), NavDecision::External(after));
    }

    #[test]
    fn google_redirects_are_unwrapped() {
        let mut p = NavPolicy::new(Service::Gmail);
        let wrapped = u("https://www.google.com/url?q=https://rust-lang.org/learn&sa=D");
        assert_eq!(p.decide(&wrapped), NavDecision::External(u("https://rust-lang.org/learn")));
        assert_eq!(
            decide_new_window(Service::Gmail, &wrapped),
            NewWindowDecision::External(u("https://rust-lang.org/learn"))
        );
    }

    #[test]
    fn mailto_goes_to_gmail_compose() {
        let mut p = NavPolicy::new(Service::Calendar);
        match p.decide(&u("mailto:a@b.de?subject=Hi%20there")) {
            NavDecision::Route(Service::Gmail, url) => {
                assert_eq!(url.host_str(), Some("mail.google.com"));
                let pair = url.query_pairs().find(|(k, _)| k == "url").unwrap().1.into_owned();
                assert_eq!(pair, "mailto:a@b.de?subject=Hi%20there");
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn new_windows() {
        assert_eq!(decide_new_window(Service::Gmail, &u("about:blank")), NewWindowDecision::Popup);
        assert_eq!(
            decide_new_window(Service::Gmail, &u("https://mail.google.com/mail/u/0/?view=pt&th=1")),
            NewWindowDecision::Popup
        );
        let message = u("https://mail.google.com/mail/u/0/#inbox/FMfcgzQ");
        assert_eq!(
            decide_new_window(Service::Gmail, &message),
            NewWindowDecision::Route(Service::Gmail, message)
        );
        let event = u("https://calendar.google.com/calendar/u/0/r/eventedit/abc");
        assert_eq!(
            decide_new_window(Service::Calendar, &event),
            NewWindowDecision::Route(Service::Calendar, event)
        );
        let popout = u("https://mail.google.com/mail/u/0/popout?ver=1&search=inbox&th=%23thread-f%3A1");
        assert_eq!(decide_new_window(Service::Gmail, &popout), NewWindowDecision::Popup);
        let bare = u("https://mail.google.com/mail/u/0/?ui=2&ik=abc&attid=0.1");
        assert_eq!(decide_new_window(Service::Gmail, &bare), NewWindowDecision::Popup);
        assert!(is_app_page(Service::Gmail, &Service::Gmail.home_url()));
        assert!(!is_app_page(Service::Gmail, &popout));
        let print = u("https://calendar.google.com/calendar/u/0/r/print");
        assert_eq!(decide_new_window(Service::Calendar, &print), NewWindowDecision::Popup);
        let meet = u("https://meet.google.com/abc-defg-hij");
        assert_eq!(decide_new_window(Service::Calendar, &meet), NewWindowDecision::External(meet));
        let chat = u("https://gemini.google.com/app/abc123");
        assert_eq!(decide_new_window(Service::Keep, &chat), NewWindowDecision::Route(Service::Gemini, chat));
        let gmail = u("https://mail.google.com/mail/u/0/#inbox/1");
        assert_eq!(
            decide_new_window(Service::Tasks, &gmail),
            NewWindowDecision::Route(Service::Gmail, gmail)
        );
        assert_eq!(decide_new_window(Service::Gmail, &u("javascript:alert(1)")), NewWindowDecision::Deny);
    }

    #[test]
    fn webcal_subscription() {
        let url = webcal_to_calendar("webcals://example.com/team.ics");
        let cid = url.query_pairs().find(|(k, _)| k == "cid").unwrap().1.into_owned();
        assert_eq!(cid, "https://example.com/team.ics");
        let url = webcal_to_calendar("webcal://example.com/a.ics");
        let cid = url.query_pairs().find(|(k, _)| k == "cid").unwrap().1.into_owned();
        assert_eq!(cid, "webcal://example.com/a.ics");
    }
}
