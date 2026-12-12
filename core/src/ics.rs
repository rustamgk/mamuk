//! Opening `.ics` files: a file with one event becomes a pre-filled Google Calendar "new event"
//! form; a file with several goes to Calendar's import page.
//!
//! This is a deliberately small reader of RFC 5545: it understands the properties the event form
//! can take (summary, start, end or duration, location, description) and ignores the rest.

use url::Url;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IcsTime {
    /// All-day: `YYYYMMDD`.
    Date(String),
    /// `YYYYMMDDTHHMMSSZ`.
    Utc(String),
    /// Wall-clock time `YYYYMMDDTHHMMSS`, with the IANA zone if the file gave one.
    Local(String, Option<String>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Event {
    pub summary: String,
    pub location: String,
    pub description: String,
    pub start: Option<IcsTime>,
    pub end: Option<IcsTime>,
    /// DURATION in minutes, used when there is no DTEND.
    pub duration_minutes: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IcsImport {
    /// Open this pre-filled "new event" form.
    Single(Url),
    /// The file holds this many events: use Calendar's import page.
    Multiple(usize),
    /// No usable event in the file.
    Empty,
}

const MAX_DESCRIPTION: usize = 1500;

pub fn import(text: &str) -> IcsImport {
    let events: Vec<Event> = parse(text).into_iter().filter(|e| e.start.is_some()).collect();
    match events.len() {
        0 => IcsImport::Empty,
        1 => IcsImport::Single(template_url(&events[0])),
        n => IcsImport::Multiple(n),
    }
}

/// The events of an iCalendar document; properties of nested components such as VALARM are
/// not mixed into their event.
pub fn parse(text: &str) -> Vec<Event> {
    let mut events = Vec::new();
    let mut current: Option<Event> = None;
    let mut nested = 0usize;
    for line in unfold(text) {
        let Some((name, params, value)) = split_property(&line) else { continue };
        match name.as_str() {
            "BEGIN" if value.eq_ignore_ascii_case("VEVENT") && current.is_none() => {
                current = Some(Event::default());
                nested = 0;
            }
            "BEGIN" if current.is_some() => nested += 1,
            "END" if current.is_some() && nested > 0 => nested -= 1,
            "END" if value.eq_ignore_ascii_case("VEVENT") => events.extend(current.take()),
            _ => {
                let Some(ev) = current.as_mut().filter(|_| nested == 0) else { continue };
                match name.as_str() {
                    "SUMMARY" => ev.summary = unescape(&value),
                    "LOCATION" => ev.location = unescape(&value),
                    "DESCRIPTION" => ev.description = unescape(&value),
                    "DTSTART" => ev.start = parse_time(&params, &value),
                    "DTEND" => ev.end = parse_time(&params, &value),
                    "DURATION" => ev.duration_minutes = parse_duration(&value),
                    _ => {}
                }
            }
        }
    }
    events
}

/// Google Calendar's pre-filled event form for `ev`.
pub fn template_url(ev: &Event) -> Url {
    let mut url = Url::parse("https://calendar.google.com/calendar/u/0/r/eventedit").expect("static URL");
    {
        let mut q = url.query_pairs_mut();
        q.append_pair("text", &ev.summary);
        if let Some(dates) = dates_param(ev) {
            q.append_pair("dates", &dates);
        }
        if let Some(IcsTime::Local(_, Some(tz))) = &ev.start {
            q.append_pair("ctz", tz);
        }
        if !ev.location.is_empty() {
            q.append_pair("location", &ev.location);
        }
        if !ev.description.is_empty() {
            let details: String = ev.description.chars().take(MAX_DESCRIPTION).collect();
            q.append_pair("details", &details);
        }
    }
    url
}

fn dates_param(ev: &Event) -> Option<String> {
    let start = ev.start.as_ref()?;
    let end = match (&ev.end, start) {
        (Some(end), _) => end.clone(),
        (None, IcsTime::Date(d)) => IcsTime::Date(add_minutes_date(d, 24 * 60)?),
        (None, IcsTime::Utc(t)) => {
            IcsTime::Utc(format!("{}Z", add_minutes(&t[..15], ev.duration_minutes.unwrap_or(60))?))
        }
        (None, IcsTime::Local(t, tz)) => {
            IcsTime::Local(add_minutes(t, ev.duration_minutes.unwrap_or(60))?, tz.clone())
        }
    };
    Some(format!("{}/{}", raw(start), raw(&end)))
}

fn raw(t: &IcsTime) -> &str {
    match t {
        IcsTime::Date(s) | IcsTime::Utc(s) | IcsTime::Local(s, _) => s,
    }
}

/// Join folded lines (a line starting with a space or tab continues the previous one).
fn unfold(text: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(cont), Some(last)) => last.push_str(cont),
            _ if line.is_empty() => {}
            _ => lines.push(line.to_string()),
        }
    }
    lines
}

/// Upper-case property name, its parameters, its value.
type Property = (String, Vec<(String, String)>, String);

/// `NAME;P1=a;P2="b:c":value` into the upper-case name, the parameters and the value.
fn split_property(line: &str) -> Option<Property> {
    let mut in_quotes = false;
    let colon = line.char_indices().find_map(|(i, c)| {
        match c {
            '"' => in_quotes = !in_quotes,
            ':' if !in_quotes => return Some(i),
            _ => {}
        }
        None
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut parts = head.split(';');
    let name = parts.next()?.trim().to_ascii_uppercase();
    let params = parts
        .filter_map(|p| p.split_once('='))
        .map(|(k, v)| (k.trim().to_ascii_uppercase(), v.trim_matches('"').to_string()))
        .collect();
    Some((name, params, value.to_string()))
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn parse_time(params: &[(String, String)], value: &str) -> Option<IcsTime> {
    let value = value.trim();
    let is_date = params.iter().any(|(k, v)| k == "VALUE" && v.eq_ignore_ascii_case("DATE"));
    let digits_ok = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    if is_date || (value.len() == 8 && digits_ok(value)) {
        return (value.len() >= 8 && digits_ok(&value[..8])).then(|| IcsTime::Date(value[..8].to_string()));
    }
    let valid =
        value.len() >= 15 && digits_ok(&value[..8]) && &value[8..9] == "T" && digits_ok(&value[9..15]);
    if !valid {
        return None;
    }
    if value.ends_with('Z') {
        return Some(IcsTime::Utc(format!("{}Z", &value[..15])));
    }
    // Google wants an IANA zone; Windows zone names from Outlook ("W. Europe Standard Time") are
    // dropped, so the time is read in the calendar's own zone.
    let tz = params
        .iter()
        .find(|(k, _)| k == "TZID")
        .map(|(_, v)| v.trim_start_matches('/').to_string())
        .filter(|v| v.contains('/') && !v.contains(' '));
    Some(IcsTime::Local(value[..15].to_string(), tz))
}

/// `PT1H30M`, `P1D`, `P1W` into minutes.
fn parse_duration(value: &str) -> Option<i64> {
    let v = value.trim();
    let (sign, v) = match v.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, v.strip_prefix('+').unwrap_or(v)),
    };
    let v = v.strip_prefix('P')?;
    let (mut total, mut num) = (0i64, String::new());
    for c in v.chars() {
        match c {
            '0'..='9' => num.push(c),
            'T' => {}
            'W' | 'D' | 'H' | 'M' | 'S' => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += match c {
                    'W' => n * 7 * 24 * 60,
                    'D' => n * 24 * 60,
                    'H' => n * 60,
                    'M' => n,
                    _ => n / 60,
                };
            }
            _ => return None,
        }
    }
    Some(sign * total)
}

/// Add minutes to `YYYYMMDDTHHMMSS`.
fn add_minutes(t: &str, minutes: i64) -> Option<String> {
    let num = |r: std::ops::Range<usize>| t.get(r)?.parse::<i64>().ok();
    let (y, m, d) = (num(0..4)?, num(4..6)?, num(6..8)?);
    let (hh, mm, ss) = (num(9..11)?, num(11..13)?, num(13..15)?);
    let total = days_from_civil(y, m, d) * 1440 + hh * 60 + mm + minutes;
    let (days, mins) = (total.div_euclid(1440), total.rem_euclid(1440));
    let (y, m, d) = civil_from_days(days);
    Some(format!("{y:04}{m:02}{d:02}T{:02}{:02}{ss:02}", mins / 60, mins % 60))
}

fn add_minutes_date(d: &str, minutes: i64) -> Option<String> {
    add_minutes(&format!("{d}T000000"), minutes).map(|s| s[..8].to_string())
}

// Howard Hinnant's days-from-civil algorithms (proleptic Gregorian calendar).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(url: &Url, key: &str) -> Option<String> {
        url.query_pairs().find(|(k, _)| k == key).map(|(_, v)| v.into_owned())
    }

    const INVITE: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nUID:1\r\n\
DTSTART;TZID=Europe/Berlin:20261214T093000\r\nDTEND;TZID=Europe/Berlin:20261214T150000\r\n\
SUMMARY:Toyota recall service\r\nLOCATION:M.C.F. Motor Company\\, Berlin\r\n\
DESCRIPTION:Bring the key\\nand papers. This line is long and gets fol\r\n ded here.\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nDESCRIPTION:Reminder\r\nTRIGGER:-PT15M\r\nEND:VALARM\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";

    #[test]
    fn single_event_becomes_prefilled_form() {
        let IcsImport::Single(url) = import(INVITE) else { panic!("expected one event") };
        assert_eq!(query(&url, "text").as_deref(), Some("Toyota recall service"));
        assert_eq!(query(&url, "dates").as_deref(), Some("20261214T093000/20261214T150000"));
        assert_eq!(query(&url, "ctz").as_deref(), Some("Europe/Berlin"));
        assert_eq!(query(&url, "location").as_deref(), Some("M.C.F. Motor Company, Berlin"));
        assert_eq!(
            query(&url, "details").as_deref(),
            Some("Bring the key\nand papers. This line is long and gets folded here.")
        );
    }

    #[test]
    fn all_day_without_end_lasts_one_day() {
        let ics = "BEGIN:VEVENT\nDTSTART;VALUE=DATE:20261231\nSUMMARY:NYE\nEND:VEVENT\n";
        let IcsImport::Single(url) = import(ics) else { panic!() };
        assert_eq!(query(&url, "dates").as_deref(), Some("20261231/20270101"));
    }

    #[test]
    fn utc_with_duration() {
        let ics = "BEGIN:VEVENT\nDTSTART:20261212T233000Z\nDURATION:PT1H15M\nSUMMARY:Call\nEND:VEVENT";
        let IcsImport::Single(url) = import(ics) else { panic!() };
        assert_eq!(query(&url, "dates").as_deref(), Some("20261212T233000Z/20261213T004500Z"));
        assert_eq!(query(&url, "ctz"), None);
    }

    #[test]
    fn windows_zone_names_are_dropped() {
        let ics =
            "BEGIN:VEVENT\nDTSTART;TZID=\"W. Europe Standard Time\":20260301T100000\nSUMMARY:x\nEND:VEVENT";
        let IcsImport::Single(url) = import(ics) else { panic!() };
        assert_eq!(query(&url, "ctz"), None);
        assert_eq!(query(&url, "dates").as_deref(), Some("20260301T100000/20260301T110000"));
    }

    #[test]
    fn several_events_go_to_import() {
        let ics = "BEGIN:VEVENT\nDTSTART:20260101\nEND:VEVENT\nBEGIN:VEVENT\nDTSTART:20260102\nEND:VEVENT";
        assert_eq!(import(ics), IcsImport::Multiple(2));
        assert_eq!(import("BEGIN:VCALENDAR\nEND:VCALENDAR"), IcsImport::Empty);
    }

    #[test]
    fn date_math() {
        assert_eq!(add_minutes("20240228T230000", 120).as_deref(), Some("20240229T010000"));
        assert_eq!(add_minutes("20261231T235900", 1).as_deref(), Some("20270101T000000"));
        assert_eq!(parse_duration("P1W"), Some(10080));
        assert_eq!(parse_duration("-PT30M"), Some(-30));
    }
}
