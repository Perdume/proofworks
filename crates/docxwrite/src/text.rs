//! Text helpers shared by the writer and the outline: plain text, code lines,
//! link targets, table sizing.

use crate::model::{Block, Inline, Table};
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
/// links, or when the text already is the address. `mailto:`, `http://` and
/// `https://` (any case) and one trailing `/` are ignored in that comparison,
/// so `www.a.kr` linked to `http://www.a.kr/` gets no suffix. The address is
/// shown as the model gave it (unusable characters dropped).
pub fn link_suffix(text: &str, url: &str) -> Option<String> {
    let clean: String = url.chars().filter(|&c| keep_char(c) && c != '\n' && c != '\t').collect();
    if !matches!(link_target(&clean), Target::External(_)) {
        return None;
    }
    let bare = strip_mailto(&clean).unwrap_or(&clean);
    let t = text.trim();
    if t == clean || t == bare || same_address(t, &clean) {
        return None;
    }
    let mut s = String::from(" (");
    s.push_str(bare);
    s.push(')');
    Some(s)
}

/// `s` without a leading `http://` / `https://` (any case) and one trailing `/`.
fn web_address(s: &str) -> &str {
    let s = match (s.get(..7), s.get(..8)) {
        (Some(p), _) if p.eq_ignore_ascii_case("http://") => &s[7..],
        (_, Some(p)) if p.eq_ignore_ascii_case("https://") => &s[8..],
        _ => s,
    };
    s.strip_suffix('/').unwrap_or(s)
}

/// The link text names the same web address as the link.
fn same_address(text: &str, url: &str) -> bool {
    let t = web_address(text);
    !t.is_empty() && t == web_address(url)
}

/// Written heading levels as an outline, used when headings are numbered.
///
/// The levels of the headings that are still open form a stack: a heading
/// closes every open heading at its level or deeper, then opens itself, and
/// its written level is the stack depth. So siblings stay siblings
/// (`### A`, `### B`, `#### C`, `## D` → 1, 1, 2, 1) and no level is skipped
/// (a heading is at most one level below the one before it). Input that
/// starts at level 1 and never skips a level is unchanged.
#[derive(Clone, Copy, Debug, Default)]
pub struct HeadingLevels {
    open: [u8; 6],
    depth: u8,
}

impl HeadingLevels {
    /// The written level (1..=6) of the next heading, given its model level
    /// (clamped to 1..=6).
    pub fn next(&mut self, level: u8) -> u8 {
        let level = level.clamp(1, 6);
        while self.depth > 0 && self.open[usize::from(self.depth) - 1] >= level {
            self.depth -= 1;
        }
        // open levels are strictly increasing in 1..=6, so depth < 6 here
        self.open[usize::from(self.depth)] = level;
        self.depth += 1;
        self.depth
    }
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
    let nrows = t.rows.len() + usize::from(t.header.is_some());
    for c in &t.cells {
        if (c.row as usize) < nrows {
            n = n.max(c.col as usize + 1);
        }
    }
    n
}

/// What sits at one place of a table's grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    /// A cell's top-left place; the cell covers `rows` × `cols` places.
    Cell { rows: u32, cols: u32 },
    /// A place covered by the merged cell whose top-left place is (`row`, `col`).
    Covered { row: u32, col: u32 },
}

const SINGLE: Slot = Slot::Cell { rows: 1, cols: 1 };

/// The grid of a table with `nrows` rows and `cols` columns, its spans
/// applied: a span is cut at the table's edge; one that overlaps an earlier
/// span, or covers a single place, is ignored.
pub fn grid(t: &Table, nrows: usize, cols: usize) -> Vec<Vec<Slot>> {
    let mut g = alloc::vec![alloc::vec![SINGLE; cols]; nrows];
    for s in &t.spans {
        let (r, c) = (s.row as usize, s.col as usize);
        if r >= nrows || c >= cols || s.rows == 0 || s.cols == 0 {
            continue;
        }
        let rows = (s.rows as usize).min(nrows - r);
        let cs = (s.cols as usize).min(cols - c);
        if rows == 1 && cs == 1 {
            continue;
        }
        if !(r..r + rows).all(|i| g[i][c..c + cs].iter().all(|&x| x == SINGLE)) {
            continue;
        }
        for row in &mut g[r..r + rows] {
            for x in &mut row[c..c + cs] {
                *x = Slot::Covered { row: r as u32, col: c as u32 };
            }
        }
        g[r][c] = Slot::Cell { rows: rows as u32, cols: cs as u32 };
    }
    g
}

/// The blocks of the block cell at (`row`, `col`), if it is one (the last
/// entry for the cell wins).
pub fn block_cell(t: &Table, row: usize, col: usize) -> Option<&[Block]> {
    t.cells.iter().rev().find(|c| c.row as usize == row && c.col as usize == col).map(|c| &c.blocks[..])
}

/// Widest line of some blocks, for column sizing (nested tables and pictures
/// count as wide).
fn blocks_width(blocks: &[Block]) -> u32 {
    let mut w = 0;
    for b in blocks {
        let x = match b {
            Block::Heading { content, .. } | Block::Paragraph(content) | Block::Aligned { content, .. } => {
                plain(content).split('\n').map(display_width).max().unwrap_or(0) as u32
            }
            Block::Code { text, .. } => text.split('\n').map(display_width).max().unwrap_or(0) as u32,
            Block::List(l) => l.items.iter().map(|i| blocks_width(&i.blocks) + 4).max().unwrap_or(0),
            Block::Quote(inner) => blocks_width(inner) + 4,
            Block::Table(_) | Block::Image(_) => 40,
            Block::Rule | Block::PageBreak => 0,
        };
        w = w.max(x);
        if w >= 40 {
            break;
        }
    }
    w
}

/// Column widths summing to `avail`: proportional to the widest cell text
/// (display width, clamped to 4..=40), at least 1/3 of an even share.
pub fn column_widths(t: &Table, cols: usize, avail: u32) -> Vec<u32> {
    let mut want = alloc::vec![4u32; cols];
    let nrows = t.rows.len() + usize::from(t.header.is_some());
    let g = if t.spans.is_empty() { Vec::new() } else { grid(t, nrows, cols) };
    // a merged cell does not widen one column
    let single = |r: usize, c: usize| g.is_empty() || g[r][c] == SINGLE;
    for (r, row) in t.header.iter().chain(t.rows.iter()).enumerate() {
        for (i, cell) in row.iter().enumerate().take(cols) {
            if single(r, i) && block_cell(t, r, i).is_none() {
                let w = plain(cell).split('\n').map(display_width).max().unwrap_or(0) as u32;
                want[i] = want[i].max(w.min(40));
            }
        }
    }
    for c in &t.cells {
        let (r, i) = (c.row as usize, c.col as usize);
        if r < nrows && i < cols && single(r, i) {
            want[i] = want[i].max(blocks_width(&c.blocks).min(40));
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

/// Plain text of some blocks on one line (paragraphs and table cells joined
/// with spaces), for a table nested too deeply to be written as a table.
pub fn blocks_plain(blocks: &[Block]) -> String {
    let mut parts: Vec<String> = Vec::new();
    for b in blocks {
        match b {
            Block::Heading { content, .. } | Block::Paragraph(content) | Block::Aligned { content, .. } => {
                parts.push(plain(content))
            }
            Block::Code { text, .. } => parts.push(text.clone()),
            Block::List(l) => parts.extend(l.items.iter().map(|i| blocks_plain(&i.blocks))),
            Block::Quote(inner) => parts.push(blocks_plain(inner)),
            Block::Table(t) => {
                for (ri, row) in t.header.iter().chain(t.rows.iter()).enumerate() {
                    for (ci, c) in row.iter().enumerate() {
                        match block_cell(t, ri, ci) {
                            Some(b) => parts.push(blocks_plain(b)),
                            None => parts.push(plain(c)),
                        }
                    }
                }
                for c in &t.cells {
                    if t.header.iter().chain(t.rows.iter()).nth(c.row as usize).is_none_or(|r| r.len() <= c.col as usize) {
                        parts.push(blocks_plain(&c.blocks));
                    }
                }
            }
            Block::Image(im) => parts.push(im.alt.clone()),
            Block::Rule | Block::PageBreak => {}
        }
    }
    parts.retain(|p| !p.trim().is_empty());
    let mut s = parts.join(" ");
    s = s.replace(['\n', '\t'], " ");
    s
}
