//! The JSON every front end prints: the command line's lines (CLI.md), the
//! page's metadata, and the records the result workbook is made from.

use crate::json::push_str;
use crate::{FileReport, Hit, Kind, Status, Tier, Why};

/// Hits listed per file (the counts are always complete).
pub const MAX_HITS: usize = 200;

/// When a file fails the check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailOn {
    /// Any find, or a document not (fully) read.
    Check,
    /// A sure find, or a document not (fully) read.
    Sure,
    /// Never.
    Never,
}

impl FailOn {
    /// Parse `check`, `sure`, `never`.
    pub fn from_id(s: &str) -> Option<FailOn> {
        match s {
            "check" => Some(FailOn::Check),
            "sure" => Some(FailOn::Sure),
            "never" => Some(FailOn::Never),
            _ => None,
        }
    }
}

/// The file passes: nothing found at the level, and everything read.
pub fn passes(r: &FileReport, fail_on: FailOn) -> bool {
    let (sure, check) = r.counts();
    match fail_on {
        FailOn::Never => true,
        FailOn::Sure => sure == 0 && !r.incomplete(),
        FailOn::Check => sure + check == 0 && !r.incomplete(),
    }
}

/// CLI.md severity of a find.
pub fn severity(h: &Hit) -> &'static str {
    match (h.kind, h.tier) {
        (Kind::Rrn | Kind::Frn, Tier::Sure) => "high",
        (Kind::Rrn | Kind::Frn, Tier::Check) => "medium",
        (Kind::Passport | Kind::License | Kind::Card | Kind::Account, Tier::Sure) => "medium",
        _ => "low",
    }
}

fn kv_str(o: &mut String, k: &str, v: &str) {
    push_str(o, k);
    o.push(':');
    push_str(o, v);
}

fn hit_json(h: &Hit) -> String {
    let mut o = String::from("{");
    kv_str(&mut o, "kind", h.kind.id());
    o.push(',');
    kv_str(&mut o, "label", h.kind.label());
    o.push(',');
    kv_str(&mut o, "tier", h.tier.id());
    o.push(',');
    kv_str(&mut o, "masked", &h.masked);
    o.push(',');
    kv_str(&mut o, "where", &h.place);
    o.push(',');
    kv_str(&mut o, "why", h.reason.code());
    o.push(',');
    kv_str(&mut o, "reason", h.reason.ko());
    o.push_str(&format!(",\"count\":{}}}", h.count));
    o
}

/// The report's fields, without braces: `"format":…,"status":…,…`.
pub fn fields(r: &FileReport) -> String {
    let mut o = String::new();
    kv_str(&mut o, "format", r.format);
    o.push(',');
    kv_str(&mut o, "status", r.status.id());
    o.push_str(",\"why\":");
    match r.why {
        Some(w) => push_str(&mut o, w.id()),
        None => o.push_str("null"),
    }
    o.push(',');
    kv_str(&mut o, "message", r.why.map_or("", Why::ko));
    o.push(',');
    kv_str(&mut o, "detail", &r.detail);
    let (sure, check) = r.counts();
    o.push_str(&format!(",\"sure\":{sure},\"check\":{check},\"kinds\":["));
    let mut first = true;
    for k in Kind::ALL {
        let (s, c) = r.kind_counts(k);
        if s + c == 0 {
            continue;
        }
        if !first {
            o.push(',');
        }
        first = false;
        o.push('{');
        kv_str(&mut o, "kind", k.id());
        o.push(',');
        kv_str(&mut o, "label", k.label());
        o.push_str(&format!(",\"sure\":{s},\"check\":{c}}}"));
    }
    o.push_str("],\"hits\":[");
    o.push_str(&r.hits.iter().take(MAX_HITS).map(hit_json).collect::<Vec<_>>().join(","));
    o.push_str(&format!("],\"more\":{},\"notes\":[", r.hits.len().saturating_sub(MAX_HITS)));
    for (i, n) in r.notes.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        push_str(&mut o, n);
    }
    o.push_str(&format!(
        "],\"partial\":{},\"incomplete\":{},\"chars\":{},\"entries\":[",
        r.partial,
        r.incomplete(),
        r.chars
    ));
    for (i, (name, e)) in r.entries.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('{');
        kv_str(&mut o, "name", name);
        o.push(',');
        o.push_str(&fields(e));
        o.push('}');
    }
    o.push(']');
    o
}

/// The page's metadata for one file: `{"ok":true,…fields}`.
pub fn page_meta(r: &FileReport) -> String {
    format!("{{\"ok\":true,{}}}", fields(r))
}

/// A record of the result workbook: `{"path":…,…fields}`.
pub fn record(path: &str, r: &FileReport) -> String {
    let mut o = String::from("{");
    kv_str(&mut o, "path", path);
    o.push(',');
    o.push_str(&fields(r));
    o.push('}');
    o
}

fn finding(o: &mut Vec<String>, rule: &str, severity: &str, message: &str, extra: &str) {
    let mut f = String::from("{");
    kv_str(&mut f, "rule", rule);
    f.push(',');
    kv_str(&mut f, "severity", severity);
    f.push(',');
    kv_str(&mut f, "message", message);
    f.push_str(extra);
    f.push('}');
    o.push(f);
}

/// CLI.md findings of a file and its members (`prefix`: the member path so far).
pub fn findings(r: &FileReport, prefix: &str, out: &mut Vec<String>) {
    let at = if prefix.is_empty() { String::new() } else { format!("{prefix}: ") };
    if r.status == Status::Unread {
        if let Some(w) = r.why {
            finding(out, &format!("piscan/{}", w.id()), "medium", &format!("{at}{}", w.ko()), "");
        }
    }
    if r.partial {
        let notes = r.notes.join(" / ");
        finding(out, "piscan/partial", "medium", &format!("{at}일부를 읽지 못했어요: {notes}"), "");
    }
    for h in r.hits.iter().take(MAX_HITS) {
        let mut extra = String::from(",");
        kv_str(&mut extra, "kind", h.kind.id());
        extra.push(',');
        kv_str(&mut extra, "tier", h.tier.id());
        extra.push(',');
        kv_str(&mut extra, "masked", &h.masked);
        extra.push(',');
        kv_str(&mut extra, "where", &h.place);
        let msg = format!("{at}{} {} ({}, {}): {}", h.kind.label(), h.masked, h.tier.ko(), h.place, h.reason.ko());
        finding(out, &format!("piscan/{}", h.kind.id()), severity(h), &msg, &extra);
    }
    for (name, e) in &r.entries {
        let p = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
        findings(e, &p, out);
    }
}

/// One command-line JSON line: `{"input","ok","findings",…fields}`.
pub fn line(input: &str, r: &FileReport, fail_on: FailOn) -> String {
    let mut fs = Vec::new();
    findings(r, "", &mut fs);
    let mut o = String::from("{");
    kv_str(&mut o, "input", input);
    o.push_str(&format!(",\"ok\":{},\"findings\":[{}],", passes(r, fail_on), fs.join(",")));
    o.push_str(&fields(r));
    o.push('}');
    o
}
