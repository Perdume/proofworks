//! JSON for the command line and web pages (no_std, no dependencies).
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::findings::Finding;
use crate::read::{Event, Report};
use crate::time::When;

/// `s` as a JSON string literal; control characters, DEL, U+2028 and U+2029
/// are escaped so one value is always one line.
pub fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn opt(s: Option<&str>) -> String {
    s.map_or_else(|| String::from("null"), json_str)
}

fn when(w: Option<&When>) -> (String, String) {
    match w {
        None => (String::from("null"), String::from("null")),
        Some(w) => (json_str(&w.iso()), opt(w.tzid())),
    }
}

impl Finding {
    /// `{"rule","severity","message","line","count"}`.
    pub fn to_json(&self) -> String {
        format!(
            "{{\"rule\":{},\"severity\":\"{}\",\"message\":{},\"line\":{},\"count\":{}}}",
            json_str(&self.rule()),
            self.severity().as_str(),
            json_str(&self.message),
            self.line,
            self.count
        )
    }
}

impl Event {
    /// The event as one JSON object: values as written (DTEND exclusive),
    /// plus `last_day` and `all_day`.
    pub fn to_json(&self) -> String {
        let (s, stz) = when(self.start.as_ref());
        let (e, etz) = when(self.end.as_ref());
        let cats: Vec<String> = self.categories.iter().map(|c| json_str(c)).collect();
        format!(
            "{{\"line\":{},\"uid\":{},\"summary\":{},\"location\":{},\"description\":{},\"start\":{s},\"start_tz\":{stz},\
\"end\":{e},\"end_tz\":{etz},\"duration\":{},\"all_day\":{},\"last_day\":{},\"rrule\":{},\"categories\":[{}],\"alarms\":{}}}",
            self.line,
            opt(self.uid.as_deref()),
            opt(self.summary.as_deref()),
            opt(self.location.as_deref()),
            opt(self.description.as_deref()),
            self.duration.map_or_else(|| String::from("null"), |d| json_str(&d.ics())),
            self.all_day(),
            self.last_day().map_or_else(|| String::from("null"), |d| json_str(&d.iso())),
            opt(self.rrule_canonical.as_deref()),
            cats.join(","),
            self.alarms.len()
        )
    }
}

impl Report {
    /// Counts for a report line: `{"calendars","events","todos","journals"}`.
    pub fn counts_json(&self) -> String {
        format!(
            "{{\"calendars\":{},\"events\":{},\"todos\":{},\"journals\":{}}}",
            self.calendars.len(),
            self.events().count(),
            self.calendars.iter().map(|c| c.todos).sum::<u32>(),
            self.calendars.iter().map(|c| c.journals).sum::<u32>()
        )
    }

    /// The findings as a JSON array.
    pub fn findings_json(&self) -> String {
        let f: Vec<String> = self.findings.iter().map(Finding::to_json).collect();
        format!("[{}]", f.join(","))
    }

    /// Everything: `{"findings":[...],"calendars":[{"name",...,"events":[...]}]}`.
    pub fn to_json(&self) -> String {
        let cals: Vec<String> = self
            .calendars
            .iter()
            .map(|c| {
                let evs: Vec<String> = c.events.iter().map(Event::to_json).collect();
                let tz: Vec<String> = c.timezones.iter().map(|t| json_str(t)).collect();
                format!(
                    "{{\"line\":{},\"name\":{},\"prodid\":{},\"version\":{},\"method\":{},\"timezones\":[{}],\"todos\":{},\"journals\":{},\"events\":[{}]}}",
                    c.line,
                    opt(c.name.as_deref()),
                    opt(c.prodid.as_deref()),
                    opt(c.version.as_deref()),
                    opt(c.method.as_deref()),
                    tz.join(","),
                    c.todos,
                    c.journals,
                    evs.join(",")
                )
            })
            .collect();
        format!("{{\"findings\":{},\"calendars\":[{}]}}", self.findings_json(), cals.join(","))
    }
}
