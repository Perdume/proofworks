//! JSON for user interfaces (the fairdraw app and the CLI's `--json`). Roster and slot
//! numbers are 1-based, as `#n` in the record.

use crate::draw::{Kind, Outcome};
use crate::record::{Announcement, Draw, Verdict, hex};
use crate::text::Roster;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

/// A JSON string literal.
pub fn string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn opt(s: Option<&str>) -> String {
    s.map_or_else(|| String::from("null"), string)
}

/// The announcement's fields and its SHA-256.
pub fn announcement(a: &Announcement) -> String {
    let kind = match &a.kind {
        Kind::Order => String::from("{\"name\":\"order\"}"),
        Kind::Pick(k) => format!("{{\"name\":\"pick\",\"count\":{k}}}"),
        Kind::Groups(g) => format!("{{\"name\":\"groups\",\"groups\":{g}}}"),
        Kind::Tiers(t) => format!(
            "{{\"name\":\"tiers\",\"tiers\":[{}]}}",
            t.iter()
                .map(|t| format!("{{\"size\":{},\"label\":{}}}", t.size, string(&t.label)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Kind::Assign => String::from("{\"name\":\"assign\"}"),
    };
    format!(
        "{{\"sha256\":\"{}\",\"text\":{},\"title\":{},\"notes\":[{}],\"kind\":{},\"roster_count\":{},\"roster_sha256\":\"{}\",\"slots_count\":{},\"slots_sha256\":{},\"commitment\":\"{}\",\"beacon_format\":\"{}\",\"beacon\":{}}}",
        hex(&a.sha256()),
        string(&a.text()),
        string(&a.title),
        a.notes.iter().map(|n| string(n)).collect::<Vec<_>>().join(","),
        kind,
        a.roster_count,
        hex(&a.roster_sha256),
        a.slots.map_or_else(|| String::from("null"), |(n, _)| format!("{n}")),
        a.slots.map_or_else(|| String::from("null"), |(_, h)| format!("\"{}\"", hex(&h))),
        hex(&a.commitment),
        a.beacon_format.name(),
        opt(a.beacon.as_deref()),
    )
}

/// A roster's entries, count, SHA-256 and repeated names.
pub fn roster(r: &Roster) -> String {
    format!(
        "{{\"count\":{},\"sha256\":\"{}\",\"entries\":[{}],\"duplicates\":[{}]}}",
        r.len(),
        hex(&r.sha256()),
        r.entries().iter().map(|e| string(e)).collect::<Vec<_>>().join(","),
        r.duplicates()
            .iter()
            .map(|g| format!("[{}]", g.iter().map(|n| format!("{n}")).collect::<Vec<_>>().join(",")))
            .collect::<Vec<_>>()
            .join(","),
    )
}

/// A draw: the announcement, the revealed values, the seed, the outcome and the record text.
pub fn draw(d: &Draw) -> String {
    let e = d.roster.entries();
    let who = |i: u32| format!("{{\"number\":{},\"entry\":{}}}", i + 1, string(&e[i as usize]));
    let result = match &d.outcome {
        Outcome::Ranked(p) => format!("{{\"ranked\":[{}]}}", p.iter().map(|&i| who(i)).collect::<Vec<_>>().join(",")),
        Outcome::Grouped(g) => format!(
            "{{\"groups\":[{}]}}",
            g.iter()
                .map(|g| format!(
                    "{{\"label\":{},\"members\":[{}]}}",
                    string(&g.label),
                    g.members.iter().map(|&i| who(i)).collect::<Vec<_>>().join(",")
                ))
                .collect::<Vec<_>>()
                .join(",")
        ),
        Outcome::Assigned { pairs, waitlist, by_draw } => {
            let s = d.slots.as_ref().expect("assign has slots").entries();
            format!(
                "{{\"by_draw\":{},\"pairs\":[{}],\"waitlist\":[{}]}}",
                by_draw,
                pairs
                    .iter()
                    .map(|&(i, j)| format!(
                        "{{\"number\":{},\"entry\":{},\"slot_number\":{},\"slot\":{}}}",
                        i + 1,
                        string(&e[i as usize]),
                        j + 1,
                        string(&s[j as usize])
                    ))
                    .collect::<Vec<_>>()
                    .join(","),
                waitlist.iter().map(|&i| who(i)).collect::<Vec<_>>().join(","),
            )
        }
    };
    format!(
        "{{\"announcement\":{},\"secret\":{},\"beacon_value\":{},\"seed\":\"{}\",\"result\":{},\"record\":{}}}",
        announcement(&d.announcement),
        string(&d.secret),
        opt(d.beacon_value.as_deref()),
        hex(&d.seed),
        result,
        string(&d.record()),
    )
}

/// A verdict: `ok`, every check, the warnings and the recomputed draw (or null).
pub fn verdict(v: &Verdict) -> String {
    format!(
        "{{\"ok\":{},\"checks\":[{}],\"warnings\":[{}],\"draw\":{}}}",
        v.ok,
        v.checks
            .iter()
            .map(|c| format!("{{\"id\":\"{}\",\"ok\":{},\"detail\":{}}}", c.id, c.ok, string(&c.detail)))
            .collect::<Vec<_>>()
            .join(","),
        v.warnings
            .iter()
            .map(|w| format!("{{\"code\":\"{}\",\"detail\":{}}}", w.code, string(&w.detail)))
            .collect::<Vec<_>>()
            .join(","),
        v.draw.as_ref().map_or_else(|| String::from("null"), draw),
    )
}
