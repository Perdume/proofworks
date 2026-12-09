//! The comparison as JSON for the page (and `doccompare --json`): both files, the counts,
//! the change list with key terms marked, and the two views as HTML.

use std::fmt::Write;

use crate::view::{self, esc};
use crate::{Change, Class, Comparison, Options, Side, Tracked};

pub fn string(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    wdiff::json::escape(&mut o, s);
    o
}

fn side(out: &mut String, s: &Side) {
    let chars = s.lin.text.chars().filter(|c| !c.is_whitespace()).count();
    let _ = write!(
        out,
        "{{\"name\":{},\"title\":{},\"format\":\"{}\",\"format_label\":{},\"paragraphs\":{},\"tables\":{},\"units\":{},\"chars\":{},\"tracked\":{},\"hidden\":{},\"encoding\":{}}}",
        string(&s.name),
        string(s.title()),
        s.format.id(),
        string(s.format.label_ko()),
        s.lin.paragraphs,
        s.lin.tables,
        s.lin.units.len(),
        chars,
        s.tracked,
        s.hidden,
        s.encoding.map_or(String::from("null"), string),
    );
}

/// `text` with the byte ranges `parts` wrapped in `<b>`, shortened to about `max`
/// characters around the first part.
pub fn marked_html(text: &str, parts: &[(usize, usize)], max: usize) -> String {
    let total = text.chars().count();
    let (from, to) = if total <= max {
        (0, text.len())
    } else {
        let focus = parts.first().map_or(0, |p| p.0);
        let lead = text[..focus].chars().count().saturating_sub(max / 4);
        let start = text.char_indices().nth(lead).map_or(0, |x| x.0);
        let end = text[start..].char_indices().nth(max).map_or(text.len(), |x| start + x.0);
        (start, end)
    };
    let (mut from, mut to) = (from, to);
    while from < to && text.as_bytes()[from] == b'\n' {
        from += 1;
    }
    while to > from && text.as_bytes()[to - 1] == b'\n' {
        to -= 1;
    }
    let mut out = String::new();
    if from > 0 && !text[..from].trim_matches('\n').is_empty() {
        out.push('…');
    }
    let mut p = from;
    for &(s, e) in parts {
        let (s, e) = (s.clamp(from, to), e.clamp(from, to));
        if s < p || e <= s {
            continue;
        }
        esc(&mut out, &text[p..s]);
        out.push_str("<b>");
        esc(&mut out, &text[s..e]);
        out.push_str("</b>");
        p = e;
    }
    esc(&mut out, &text[p..to]);
    if to < text.len() && !text[to..].trim_matches('\n').is_empty() {
        out.push('…');
    }
    out.replace('\n', "<br>")
}

/// A few words around the change with the changed text underlined: `계약 기간은 <u>60일로</u> 한다.`
pub fn context_html(c: &Change) -> String {
    if c.before.trim().is_empty() && c.after.trim().is_empty() {
        return String::new();
    }
    let t = if c.kind == crate::Kind::Delete { &c.old } else { &c.new };
    let t = t.replace('\n', " ");
    let mut short: String = t.chars().take(24).collect();
    if t.chars().count() > 24 {
        short.push('…');
    }
    let mut out = String::new();
    esc(&mut out, &c.before);
    out.push_str("<u>");
    esc(&mut out, &short);
    out.push_str("</u>");
    esc(&mut out, &c.after);
    out
}

fn change(out: &mut String, c: &Change) {
    let _ = write!(
        out,
        "{{\"n\":{},\"kind\":\"{}\",\"kind_label\":{},\"class\":\"{}\",\"label\":{},\"key\":{},\"where\":{},\"from\":{},\"table\":{},\"old\":{},\"new\":{},\"before\":{},\"after\":{},\"old_html\":{},\"new_html\":{},\"context_html\":{}}}",
        c.n,
        c.kind.name(),
        string(c.kind_ko()),
        c.class.name(),
        string(c.label_ko()),
        c.is_key(),
        string(&c.where_ko),
        c.from_ko.as_deref().map_or(String::from("null"), string),
        c.in_table,
        string(&c.old),
        string(&c.new),
        string(&c.before),
        string(&c.after),
        string(&marked_html(&c.old, &c.old_parts, 240)),
        string(&marked_html(&c.new, &c.new_parts, 240)),
        string(&context_html(c)),
    );
}

pub fn options(out: &mut String, o: &Options) {
    let _ = write!(
        out,
        "{{\"ignore_space\":{},\"ignore_number_format\":{},\"ignore_line_breaks\":{},\"moves\":{},\"tracked\":\"{}\"}}",
        o.ignore_space,
        o.ignore_number_format,
        o.ignore_line_breaks,
        o.moves,
        if o.tracked == Tracked::Accept { "accept" } else { "reject" }
    );
}

/// The whole comparison. `views`: include the side-by-side and inline HTML.
pub fn meta(c: &Comparison, views: bool) -> String {
    let s = c.stats();
    let mut out = String::with_capacity(4096 + if views { c.a.lin.text.len() * 3 + c.b.lin.text.len() * 4 } else { 0 });
    out.push_str("{\"a\":");
    side(&mut out, &c.a);
    out.push_str(",\"b\":");
    side(&mut out, &c.b);
    out.push_str(",\"options\":");
    options(&mut out, &c.opts);
    let _ = write!(
        out,
        ",\"same\":{},\"stats\":{{\"changes\":{},\"key\":{},\"insert\":{},\"delete\":{},\"replace\":{},\"move\":{}",
        c.changes.is_empty(),
        s.changes,
        c.key_changes().count(),
        s.inserts,
        s.deletes,
        s.replaces,
        s.moves
    );
    for cl in Class::ALL {
        let _ = write!(out, ",\"{}\":{}", cl.name(), s.count(cl));
    }
    let _ = write!(
        out,
        ",\"in_tables\":{},\"ignored_space\":{},\"ignored_format\":{},\"a_changed_chars\":{},\"b_changed_chars\":{}}}",
        c.changes.iter().filter(|x| x.in_table).count(),
        s.ignored_space,
        s.ignored_format,
        s.a_changed_chars,
        s.b_changed_chars
    );
    out.push_str(",\"notes\":[");
    for (i, n) in c.notes_ko().iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&string(n));
    }
    out.push_str("],\"changes\":[");
    for (i, ch) in c.changes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        change(&mut out, ch);
    }
    out.push(']');
    if views {
        out.push_str(",\"side\":");
        out.push_str(&string(&view::side(c)));
        out.push_str(",\"inline\":");
        out.push_str(&string(&view::inline(c, false)));
    }
    out.push('}');
    out
}

/// Reads the page's options: `{"ignore_space":true,"ignore_number_format":false,
/// "ignore_line_breaks":false,"moves":true,"tracked":"accept"}` (any field may be missing).
pub fn parse_options(s: &str) -> Options {
    let mut o = Options::default();
    let flag = |k: &str| -> Option<bool> {
        let i = s.find(&format!("\"{k}\""))?;
        let rest = s[i + k.len() + 2..].trim_start().strip_prefix(':')?.trim_start();
        if rest.starts_with("true") {
            Some(true)
        } else if rest.starts_with("false") {
            Some(false)
        } else {
            None
        }
    };
    if let Some(v) = flag("ignore_space") {
        o.ignore_space = v;
    }
    if let Some(v) = flag("ignore_number_format") {
        o.ignore_number_format = v;
    }
    if let Some(v) = flag("ignore_line_breaks") {
        o.ignore_line_breaks = v;
    }
    if let Some(v) = flag("moves") {
        o.moves = v;
    }
    if string_field(s, "tracked").as_deref() == Some("reject") {
        o.tracked = Tracked::Reject;
    }
    o
}

/// A string field of a flat JSON object (`"date":"2026-12-09 15:30"`), unescaped.
pub fn string_field(s: &str, key: &str) -> Option<String> {
    let i = s.find(&format!("\"{key}\""))?;
    let rest = s[i + key.len() + 2..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let mut cp = u32::from_str_radix(&hex, 16).ok()?;
                    if (0xD800..0xDC00).contains(&cp) {
                        let mut look = chars.clone();
                        if look.next() == Some('\\') && look.next() == Some('u') {
                            let lo: String = look.by_ref().take(4).collect();
                            if let Ok(lo) = u32::from_str_radix(&lo, 16)
                                && (0xDC00..0xE000).contains(&lo)
                            {
                                cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                chars = look;
                            }
                        }
                    }
                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
    None
}
