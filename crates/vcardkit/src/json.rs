//! JSON for the command line and web pages (no_std, no dependencies).
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::findings::Finding;
use crate::read::{Contact, Report};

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

fn arr(v: &[String]) -> String {
    let items: Vec<String> = v.iter().map(|s| json_str(s)).collect();
    format!("[{}]", items.join(","))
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

impl Contact {
    /// The contact as one JSON object: values as written (escapes removed),
    /// each phone also normalized (`phone`, null when it is not a number).
    pub fn to_json(&self) -> String {
        let n = self.name.as_ref().map_or_else(
            || String::from("null"),
            |n| {
                format!(
                    "{{\"family\":{},\"given\":{},\"additional\":{},\"prefix\":{},\"suffix\":{}}}",
                    json_str(&n.family),
                    json_str(&n.given),
                    json_str(&n.additional),
                    json_str(&n.prefix),
                    json_str(&n.suffix)
                )
            },
        );
        let tels: Vec<String> = self
            .tels
            .iter()
            .map(|t| {
                format!(
                    "{{\"value\":{},\"phone\":{},\"class\":{},\"types\":{},\"label\":{}}}",
                    json_str(&t.value),
                    opt(t.phone.as_ref().map(|p| p.domestic()).as_deref()),
                    opt(t.phone.as_ref().map(|p| p.class.as_str())),
                    arr(&t.types),
                    opt(t.label.as_deref())
                )
            })
            .collect();
        let emails: Vec<String> = self
            .emails
            .iter()
            .map(|e| {
                format!(
                    "{{\"value\":{},\"types\":{},\"label\":{}}}",
                    json_str(&e.value),
                    arr(&e.types),
                    opt(e.label.as_deref())
                )
            })
            .collect();
        let adrs: Vec<String> = self
            .adrs
            .iter()
            .map(|a| {
                format!(
                    "{{\"types\":{},\"label\":{},\"po_box\":{},\"extended\":{},\"street\":{},\"locality\":{},\"region\":{},\"code\":{},\"country\":{}}}",
                    arr(&a.types),
                    opt(a.label.as_deref()),
                    json_str(&a.po_box),
                    json_str(&a.extended),
                    json_str(&a.street),
                    json_str(&a.locality),
                    json_str(&a.region),
                    json_str(&a.code),
                    json_str(&a.country)
                )
            })
            .collect();
        format!(
            "{{\"line\":{},\"version\":{},\"display_name\":{},\"fn\":{},\"n\":{n},\"nickname\":{},\"tels\":[{}],\"emails\":[{}],\
\"org\":{},\"title\":{},\"notes\":{},\"bday\":{},\"categories\":{},\"urls\":{},\"uid\":{},\"adrs\":[{}],\"photos\":{},\"photo_bytes\":{}}}",
            self.line,
            opt(self.version.as_deref()),
            json_str(&self.display_name()),
            opt(self.full_name.as_deref()),
            opt(self.nickname.as_deref()),
            tels.join(","),
            emails.join(","),
            arr(&self.org),
            opt(self.title.as_deref()),
            arr(&self.notes),
            opt(self.bday.as_deref()),
            arr(&self.categories),
            arr(&self.urls),
            opt(self.uid.as_deref()),
            adrs.join(","),
            self.photos,
            self.photo_bytes
        )
    }
}

impl Report {
    /// Counts for a report line: `{"contacts","phones","emails","photos"}`.
    pub fn counts_json(&self) -> String {
        format!(
            "{{\"contacts\":{},\"phones\":{},\"emails\":{},\"photos\":{}}}",
            self.contacts.len(),
            self.contacts.iter().map(|c| c.tels.len()).sum::<usize>(),
            self.contacts.iter().map(|c| c.emails.len()).sum::<usize>(),
            self.contacts.iter().map(|c| c.photos as usize).sum::<usize>()
        )
    }

    /// The findings as a JSON array.
    pub fn findings_json(&self) -> String {
        let f: Vec<String> = self.findings.iter().map(Finding::to_json).collect();
        format!("[{}]", f.join(","))
    }

    /// Everything: `{"findings":[...],"contacts":[...]}`.
    pub fn to_json(&self) -> String {
        let cs: Vec<String> = self.contacts.iter().map(Contact::to_json).collect();
        format!("{{\"findings\":{},\"contacts\":[{}]}}", self.findings_json(), cs.join(","))
    }
}
