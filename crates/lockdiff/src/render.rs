//! Output: a short text summary and one-line JSON.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write as _;

use crate::{Change, ChangeKind, Report, Severity, Signal};

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn change_label(c: &Change) -> &'static str {
    match c.kind {
        ChangeKind::Upgraded => c.level.map(|l| l.name()).unwrap_or("upgraded"),
        ChangeKind::Downgraded => "downgrade",
        ChangeKind::Changed => "changed",
        ChangeKind::Added => "added",
        ChangeKind::Removed => "removed",
        ChangeKind::AddedVersion => "+version",
        ChangeKind::RemovedVersion => "-version",
    }
}

fn change_line(c: &Change) -> String {
    let mut s = format!("  {:<10} {}", change_label(c), c.name);
    match (&c.from, &c.to) {
        (Some(f), Some(t)) => {
            let _ = write!(s, " {} -> {}", show_version(f), show_version(t));
        }
        (Some(v), None) | (None, Some(v)) => {
            let _ = write!(s, " {}", show_version(v));
        }
        (None, None) => {}
    }
    let mut tags: Vec<String> = Vec::new();
    if let Some(k) = c.direct {
        tags.push(if k == crate::DepKind::Prod {
            String::from("direct")
        } else {
            format!("direct {}", k.name())
        });
    }
    if c.breaking && !matches!(c.level, Some(crate::Level::Major | crate::Level::Premajor)) {
        tags.push(format!("outside ^{}", c.from.as_deref().unwrap_or("")));
    }
    if matches!(
        c.kind,
        ChangeKind::AddedVersion | ChangeKind::RemovedVersion
    ) {
        tags.push(format!(
            "{} -> {} versions",
            c.versions_before, c.versions_after
        ));
    }
    if !tags.is_empty() {
        let _ = write!(s, "  ({})", tags.join(", "));
    }
    s
}

fn show_version(v: &str) -> &str {
    if v.is_empty() { "(no version)" } else { v }
}

fn signal_subject(s: &Signal) -> String {
    if s.name.is_empty() {
        return s.id.clone();
    }
    let what = if s.version.is_empty() {
        s.name.clone()
    } else {
        format!("{}@{}", s.name, s.version)
    };
    // npm names the install location; the other formats' ids are the
    // package itself unless two entries share a name and version
    if s.id == what || s.id == s.name {
        what
    } else {
        format!("{what} ({})", s.id)
    }
}

fn signal_detail(s: &Signal) -> String {
    match (&s.before, &s.after) {
        (Some(b), Some(a)) => format!("{b} -> {a}"),
        (Some(b), None) => b.clone(),
        (None, Some(a)) => a.clone(),
        (None, None) => String::new(),
    }
}

/// One line describing a signal: what, where, and the detail.
pub fn signal_message(s: &Signal) -> String {
    let mut m = signal_subject(s);
    let d = signal_detail(s);
    if !d.is_empty() {
        let _ = write!(m, ": {d}");
    }
    if s.more > 0 {
        let _ = write!(m, " (and {} more)", s.more);
    }
    m
}

fn signal_lines(s: &Signal, out: &mut String) {
    let what = signal_subject(s);
    let _ = writeln!(
        out,
        "  {:<6} {:<19} {}",
        s.severity().name(),
        s.kind.name(),
        what
    );
    let detail = signal_detail(s);
    if !detail.is_empty() {
        let _ = writeln!(out, "         {detail}");
    }
    if s.more > 0 {
        let _ = writeln!(out, "         and {} more", s.more);
    }
}

/// The text summary. `top` limits the change list (0 = all).
pub fn text(r: &Report, top: usize) -> String {
    let c = &r.counts;
    let mut out = String::new();
    let fb = r.before.0.label(r.before.1);
    let fa = r.after.0.label(r.after.1);
    let fmt = if fb == fa {
        fb
    } else {
        format!("{fb} -> {fa}")
    };
    let _ = writeln!(
        out,
        "{fmt}: {} -> {} packages ({} -> {} names)",
        c.packages_before, c.packages_after, c.names_before, c.names_after
    );
    let upgraded = c.major + c.minor + c.patch + c.prerelease;
    let mut parts = Vec::new();
    if c.major > 0 {
        parts.push(format!("{} major", c.major));
    }
    if c.minor > 0 {
        parts.push(format!("{} minor", c.minor));
    }
    if c.patch > 0 {
        parts.push(format!("{} patch", c.patch));
    }
    if c.prerelease > 0 {
        parts.push(format!("{} prerelease", c.prerelease));
    }
    let mut up = plural(upgraded, "upgraded", "upgraded");
    if !parts.is_empty() {
        up.push_str(&format!(" ({}", parts.join(", ")));
        if c.breaking > 0 {
            up.push_str(&format!("; {} outside the old caret range", c.breaking));
        }
        up.push(')');
    }
    let _ = write!(
        out,
        "{} added, {} removed, {up}, {} downgraded",
        c.added, c.removed, c.downgraded
    );
    if c.changed > 0 {
        let _ = write!(out, ", {} changed", c.changed);
    }
    let _ = writeln!(
        out,
        "; names with several versions {} -> {}",
        c.duplicated_before, c.duplicated_after
    );
    for n in &r.notes {
        let _ = writeln!(out, "note: {n}");
    }
    if r.signals.is_empty() {
        let _ = writeln!(out, "signals: none");
    } else {
        let count = |sev: Severity| {
            r.signals
                .iter()
                .filter(|s| s.severity() == sev)
                .map(|s| 1 + s.more)
                .sum::<usize>()
        };
        let _ = writeln!(
            out,
            "signals: {} high, {} medium, {} low",
            count(Severity::High),
            count(Severity::Medium),
            count(Severity::Low)
        );
        for s in &r.signals {
            signal_lines(s, &mut out);
        }
    }
    if r.changes.is_empty() {
        let _ = writeln!(out, "changes: none");
    } else {
        let n = if top == 0 {
            r.changes.len()
        } else {
            top.min(r.changes.len())
        };
        if n == r.changes.len() {
            let _ = writeln!(out, "changes ({}):", n);
        } else {
            let _ = writeln!(
                out,
                "changes ({n} of {}, most significant first):",
                r.changes.len()
            );
        }
        for ch in &r.changes[..n] {
            let _ = writeln!(out, "{}", change_line(ch));
        }
        if n < r.changes.len() {
            let _ = writeln!(
                out,
                "  ... {} more (--top 0 lists all)",
                r.changes.len() - n
            );
        }
    }
    out
}

/// A JSON string literal.
pub fn js(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn opt(s: &Option<String>) -> String {
    match s {
        Some(v) => js(v),
        None => String::from("null"),
    }
}

/// Whether a report passes `--fail-on LEVEL`: no signal at `fail_on` or
/// above (`None` = never fail).
pub fn passes(r: &Report, fail_on: Option<Severity>) -> bool {
    match (fail_on, r.max_severity()) {
        (Some(level), Some(max)) => max < level,
        _ => true,
    }
}

/// The report as one line of JSON in the repository's JSON Lines shape
/// (CLI.md): `input` (the two files compared), `ok` ([`passes`] at
/// `fail_on`), `findings` (one per signal: `rule` `lockdiff/<signal>`,
/// `severity`, `message`, and the signal's fields), then the counts and
/// changes. `top` limits the change list (0 = all); `changes_total` always
/// gives the full count.
pub fn json(r: &Report, top: usize, input: [&str; 2], fail_on: Option<Severity>) -> String {
    let c = &r.counts;
    let mut o = String::new();
    let _ = write!(
        o,
        "{{\"input\":[{},{}],\"ok\":{},",
        js(input[0]),
        js(input[1]),
        passes(r, fail_on)
    );
    let side = |f: crate::Format, schema: u32, packages: usize, names: usize, dup: usize| {
        format!(
            "{{\"format\":{},\"schema\":{schema},\"packages\":{packages},\"names\":{names},\"duplicated\":{dup}}}",
            js(f.name())
        )
    };
    let _ = write!(
        o,
        "\"before\":{},",
        side(
            r.before.0,
            r.before.1,
            c.packages_before,
            c.names_before,
            c.duplicated_before
        )
    );
    let _ = write!(
        o,
        "\"after\":{},",
        side(
            r.after.0,
            r.after.1,
            c.packages_after,
            c.names_after,
            c.duplicated_after
        )
    );
    let _ = write!(
        o,
        "\"counts\":{{\"added\":{},\"removed\":{},\"major\":{},\"minor\":{},\"patch\":{},\"prerelease\":{},\"breaking\":{},\"downgraded\":{},\"changed\":{}}},",
        c.added,
        c.removed,
        c.major,
        c.minor,
        c.patch,
        c.prerelease,
        c.breaking,
        c.downgraded,
        c.changed
    );
    let max = r
        .max_severity()
        .map(|s| js(s.name()))
        .unwrap_or_else(|| String::from("null"));
    let _ = write!(o, "\"max_severity\":{max},\"findings\":[");
    for (i, s) in r.signals.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let _ = write!(
            o,
            "{{\"rule\":{},\"severity\":{},\"message\":{},\"kind\":{},\"name\":{},\"version\":{},\"id\":{},\"before\":{},\"after\":{},\"more\":{}}}",
            js(&format!("lockdiff/{}", s.kind.name())),
            js(s.severity().name()),
            js(&signal_message(s)),
            js(s.kind.name()),
            js(&s.name),
            js(&s.version),
            js(&s.id),
            opt(&s.before),
            opt(&s.after),
            s.more
        );
    }
    o.push_str("],\"changes\":[");
    let n = if top == 0 {
        r.changes.len()
    } else {
        top.min(r.changes.len())
    };
    for (i, ch) in r.changes[..n].iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        let direct = ch
            .direct
            .map(|k| js(k.name()))
            .unwrap_or_else(|| String::from("null"));
        let level = ch
            .level
            .map(|l| js(l.name()))
            .unwrap_or_else(|| String::from("null"));
        let _ = write!(
            o,
            "{{\"kind\":{},\"name\":{},\"from\":{},\"to\":{},\"level\":{level},\"breaking\":{},\"direct\":{direct},\"dev\":{},\"versions_before\":{},\"versions_after\":{}}}",
            js(ch.kind.name()),
            js(&ch.name),
            opt(&ch.from),
            opt(&ch.to),
            ch.breaking,
            ch.dev,
            ch.versions_before,
            ch.versions_after
        );
    }
    let _ = write!(
        o,
        "],\"changes_total\":{},\"records_direct\":{},\"notes\":[",
        r.changes.len(),
        r.records_direct
    );
    for (i, n) in r.notes.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&js(n));
    }
    o.push_str("]}");
    o
}
