//! Text helpers shared by the writer and the outline: plain text, code lines,
//! link targets, table sizing.

use crate::model::{Inline, Table};
use crate::xml::keep_char;
use alloc::string::String;
use alloc::vec::Vec;

/// Tab stops in code blocks.
pub const CODE_TAB: usize = 4;
/// Box written in front of an open task item.
pub const TASK_OPEN: &str = "☐ ";
/// Box written in front of a checked task item.
pub const TASK_DONE: &str = "☑ ";
/// Indent per list depth and per quote depth, and the hanging indent of a list
/// item's number (twips, 20 pt).
pub const STEP: u32 = 400;
/// Largest number Word keeps as a list start.
pub const MAX_START: u32 = 32767;

/// Display width of text in table sizing (wide characters count 2).
pub fn display_width(s: &str) -> usize {
    s.chars()
        .map(|c| {
            let u = c as u32;
            if (0x1100..=0x115F).contains(&u)
                || (0x2E80..=0xA4CF).contains(&u)
                || (0xAC00..=0xD7A3).contains(&u)
                || (0xF900..=0xFAFF).contains(&u)
                || (0xFE30..=0xFE4F).contains(&u)
                || (0xFF00..=0xFF60).contains(&u)
                || (0xFFE0..=0xFFE6).contains(&u)
                || u >= 0x1F300
            {
                2
            } else {
                1
            }
        })
        .sum()
}

/// Plain text of inlines (tabs and breaks as characters).
pub fn plain(inl: &[Inline]) -> String {
    let mut s = String::new();
    for i in inl {
        match i {
            Inline::Text { text, .. } => s.push_str(text),
            Inline::Break => s.push('\n'),
        }
    }
    s
}

/// Expand tabs to spaces at multiples of [`CODE_TAB`] columns.
pub fn expand_tabs(line: &str) -> String {
    let mut s = String::new();
    let mut col = 0;
    for c in line.chars() {
        if c == '\t' {
            let n = CODE_TAB - col % CODE_TAB;
            for _ in 0..n {
                s.push(' ');
            }
            col += n;
        } else {
            s.push(c);
            col += 1;
        }
    }
    s
}

/// Lines of a code block: split at `\n`, characters XML cannot carry (and `\r`)
/// dropped, tabs expanded, one final empty line dropped.
pub fn code_lines(text: &str) -> Vec<String> {
    let mut lines: Vec<String> =
        text.split('\n').map(|l| expand_tabs(&l.chars().filter(|&c| keep_char(c)).collect::<String>())).collect();
    if lines.len() > 1 && lines.last().is_some_and(|l| l.is_empty()) {
        lines.pop();
    }
    lines
}

/// Where a link points once written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// Not a link (empty address, or `#` alone).
    None,
    /// A bookmark in this document (`w:anchor`).
    Anchor(String),
    /// An external address (a relationship with `TargetMode="External"`),
    /// already percent-encoded.
    External(String),
}

/// What a model link becomes: characters XML cannot carry dropped (with tab
/// and line feed), `#name` a bookmark, anything else an address in which every
/// byte a URI may not carry is percent-encoded as UTF-8 (space, `"<>\^`{|}`,
/// non-ASCII, a `%` not followed by two hex digits, a second `#`).
pub fn link_target(url: &str) -> Target {
    let clean: String = url.chars().filter(|&c| keep_char(c) && c != '\n' && c != '\t').collect();
    if clean.is_empty() {
        return Target::None;
    }
    if let Some(name) = clean.strip_prefix('#') {
        return if name.is_empty() { Target::None } else { Target::Anchor(String::from(name)) };
    }
    let b = clean.as_bytes();
    let mut s = String::new();
    let mut hash = false;
    for (i, &c) in b.iter().enumerate() {
        let ok = match c {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' => true,
            b'-' | b'.' | b'_' | b'~' | b':' | b'/' | b'?' | b'[' | b']' | b'@' => true,
            b'!' | b'$' | b'&' | b'\'' | b'(' | b')' | b'*' | b'+' | b',' | b';' | b'=' => true,
            b'#' => !core::mem::replace(&mut hash, true),
            b'%' => b.get(i + 1).is_some_and(u8::is_ascii_hexdigit) && b.get(i + 2).is_some_and(u8::is_ascii_hexdigit),
            _ => false,
        };
        if ok {
            s.push(c as char);
        } else {
            const HEX: &[u8; 16] = b"0123456789ABCDEF";
            s.push('%');
            s.push(HEX[(c >> 4) as usize] as char);
            s.push(HEX[(c & 15) as usize] as char);
        }
    }
    Target::External(s)
}

/// The address after a case-insensitive `mailto:`.
pub fn strip_mailto(url: &str) -> Option<&str> {
    match url.get(..7) {
        Some(p) if p.eq_ignore_ascii_case("mailto:") => Some(&url[7..]),
        _ => None,
    }
}

/// The ` (address)` shown after a link, if any: none for bookmarks and empty
/// links, or when the text already is the address (`mailto:` ignored). The
/// address is shown as the model gave it (unusable characters dropped).
pub fn link_suffix(text: &str, url: &str) -> Option<String> {
    let clean: String = url.chars().filter(|&c| keep_char(c) && c != '\n' && c != '\t').collect();
    if !matches!(link_target(&clean), Target::External(_)) {
        return None;
    }
    let bare = strip_mailto(&clean).unwrap_or(&clean);
    let t = text.trim();
    if t == clean || t == bare {
        return None;
    }
    let mut s = String::from(" (");
    s.push_str(bare);
    s.push(')');
    Some(s)
}

/// Column count of a table.
pub fn table_cols(t: &Table) -> usize {
    let mut n = t.align.len();
    if let Some(h) = &t.header {
        n = n.max(h.len());
    }
    for r in &t.rows {
        n = n.max(r.len());
    }
    n
}

/// Column widths summing to `avail`: proportional to the widest cell text
/// (display width, clamped to 4..=40), at least 1/3 of an even share.
pub fn column_widths(t: &Table, cols: usize, avail: u32) -> Vec<u32> {
    let mut want = alloc::vec![4u32; cols];
    for row in t.header.iter().chain(t.rows.iter()) {
        for (i, cell) in row.iter().enumerate().take(cols) {
            let w = plain(cell).split('\n').map(display_width).max().unwrap_or(0) as u32;
            want[i] = want[i].max(w.min(40));
        }
    }
    let floor = avail / cols as u32 / 3;
    let sum: u64 = want.iter().map(|&w| w as u64).sum();
    let spare = avail - floor * cols as u32;
    let mut widths: Vec<u32> = want.iter().map(|&w| floor + (spare as u64 * w as u64 / sum) as u32).collect();
    let used: u32 = widths.iter().sum();
    if let Some(last) = widths.last_mut() {
        *last += avail - used;
    }
    widths
}
