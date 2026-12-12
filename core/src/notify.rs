//! Dropping repeated notifications. Calendar raises the same reminder again when a page reloads
//! or when two of its tabs are open, and Gmail repeats an alert that has the same tag.

/// Remembers recent notifications and refuses a repeat within `window_ms`.
#[derive(Debug, Clone)]
pub struct Dedupe {
    window_ms: u64,
    recent: Vec<(String, u64)>,
}

impl Dedupe {
    pub fn new(window_ms: u64) -> Self {
        Self { window_ms, recent: Vec::new() }
    }

    /// The identity of a notification: its tag when the page gave one, otherwise its text.
    pub fn key(service: &str, tag: &str, title: &str, body: &str) -> String {
        if tag.is_empty() { format!("{service}\n{title}\n{body}") } else { format!("{service}\n#{tag}") }
    }

    /// True if `key` was not seen in the last `window_ms`; it is then remembered from `now_ms`.
    pub fn admit(&mut self, key: &str, now_ms: u64) -> bool {
        self.recent.retain(|(_, at)| now_ms.saturating_sub(*at) < self.window_ms);
        if self.recent.iter().any(|(k, _)| k == key) {
            return false;
        }
        self.recent.push((key.to_string(), now_ms));
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeats_inside_the_window_are_dropped() {
        let mut d = Dedupe::new(60_000);
        let k = Dedupe::key("calendar", "", "Stand-up", "10:00 – 10:15");
        assert!(d.admit(&k, 1_000));
        assert!(!d.admit(&k, 30_000));
        assert!(d.admit(&k, 61_001), "allowed again once the window has passed");
        assert!(d.admit(&Dedupe::key("calendar", "", "Retro", "11:00"), 61_002));
    }

    #[test]
    fn the_tag_identifies_a_notification() {
        assert_eq!(Dedupe::key("gmail", "t1", "a", "b"), Dedupe::key("gmail", "t1", "c", "d"));
        assert_ne!(Dedupe::key("gmail", "t1", "a", "b"), Dedupe::key("calendar", "t1", "a", "b"));
    }
}
