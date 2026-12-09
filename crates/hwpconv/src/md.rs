//! Markdown (CommonMark with GFM tables and strikethrough) from a read `.hwp`
//! document.
//!
//! Paragraphs keep their number or bullet as text (escaped, so `1.` does not
//! turn into a Markdown list), bold, italic and strikeout; line breaks are hard
//! breaks (`\` at the end of the line). Tables are pipe tables, the first row
//! the header row, a merged cell's text in its top-left place, a cell's
//! paragraphs joined with `<br>`. Pictures stored in the file are
//! `![설명](<그림/BIN0001.png>)` (the pictures zip holds `그림/`), others
//! `[그림: 이름]`. Notes follow their paragraph; headers and footers stay where
//! their control sits.

use crate::Pictures;
use alloc::string::String;
use alloc::vec::Vec;
use hwp5read as h;

/// The document as Markdown, ending with one newline (empty for an empty document).
pub fn markdown(doc: &h::Document, pics: &Pictures) -> String {
    let mut out = String::new();
    blocks(&doc.blocks, pics, &mut out);
    while out.ends_with('\n') {
        out.pop();
    }
    if !out.is_empty() {
        out.push('\n');
    }
    out
}

fn blocks(bs: &[h::Block], pics: &Pictures, out: &mut String) {
    for b in bs {
        match b {
            h::Block::Para(p) => {
                let s = para(p);
                if !s.trim().is_empty() {
                    out.push_str(&s);
                    out.push_str("\n\n");
                }
            }
            h::Block::Table(t) => {
                let before = matches!(t.caption_side, h::Side::Top | h::Side::Left);
                if before {
                    blocks(&t.caption, pics, out);
                }
                table(t, pics, out);
                if !before {
                    blocks(&t.caption, pics, out);
                }
            }
            h::Block::Image(im) => {
                out.push_str(&image(im, pics));
                out.push_str("\n\n");
            }
            h::Block::Note(n) => {
                let mut s = String::new();
                let mut start = true;
                escape(&n.label, &mut s, &mut start);
                if !n.label.is_empty() {
                    s.push(' ');
                }
                escape_lines(&n.text, &mut s, &mut start);
                if !s.trim().is_empty() {
                    out.push_str(&s);
                    out.push_str("\n\n");
                }
            }
            h::Block::HeaderFooter(hf) => blocks(&hf.blocks, pics, out),
        }
    }
}

fn image(im: &h::Image, pics: &Pictures) -> String {
    let mut s = String::new();
    let mut start = false;
    match pics
        .get(im.bin_id)
        .filter(|p| p.format.is_some() && !im.linked)
    {
        Some(p) => {
            s.push_str("![");
            escape(im.alt.trim(), &mut s, &mut start);
            s.push_str("](<그림/");
            // inside <...> only <, > and \ need escaping; stream names have none
            s.push_str(&p.name);
            s.push_str(">)");
        }
        None => {
            start = true;
            let what = if !im.alt.trim().is_empty() {
                im.alt.trim()
            } else {
                im.name.as_str()
            };
            let text = if what.is_empty() {
                String::from("[그림]")
            } else {
                alloc::format!("[그림: {what}]")
            };
            escape(&text, &mut s, &mut start);
        }
    }
    s
}

/// One paragraph on Markdown lines (no trailing newline).
fn para(p: &h::Para) -> String {
    let mut s = String::new();
    let mut start = true;
    if !p.list_label.is_empty() {
        escape(&p.list_label, &mut s, &mut start);
        s.push(' ');
        start = false;
    }
    let runs: Vec<(String, bool, bool, bool)> = if p.runs.is_empty() {
        alloc::vec![(p.text.clone(), false, false, false)]
    } else {
        // neighbours with the same marks merged, so `**a****b**` does not happen
        let mut v: Vec<(String, bool, bool, bool)> = Vec::new();
        for r in &p.runs {
            let k = (r.bold, r.italic, r.strike);
            match v.last_mut() {
                Some(l) if (l.1, l.2, l.3) == k => l.0.push_str(&r.text),
                _ => v.push((r.text.clone(), k.0, k.1, k.2)),
            }
        }
        v
    };
    for (text, bold, italic, strike) in runs {
        let marks = match (bold, italic) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            _ => "",
        };
        let strike = if strike { "~~" } else { "" };
        // spaces stay outside the marks (`** 굵게**` is not bold)
        let core = text.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\n');
        if core.is_empty() || (marks.is_empty() && strike.is_empty()) {
            escape_lines(&text, &mut s, &mut start);
            continue;
        }
        let lead = &text[..text.len() - text.trim_start_matches([' ', '\t', '\n']).len()];
        let trail = &text[text.trim_end_matches([' ', '\t', '\n']).len()..];
        escape_lines(lead, &mut s, &mut start);
        s.push_str(strike);
        s.push_str(marks);
        start = false;
        escape_lines(core, &mut s, &mut start);
        s.push_str(marks);
        s.push_str(strike);
        escape_lines(trail, &mut s, &mut start);
    }
    // a paragraph ending in a hard break would leave a stray backslash
    while s.ends_with("\\\n") {
        s.truncate(s.len() - 2);
    }
    s
}

/// Text with `\n` as hard line breaks.
fn escape_lines(text: &str, s: &mut String, start: &mut bool) {
    for (i, line) in text.split('\n').enumerate() {
        if i > 0 {
            s.push_str("\\\n");
            *start = true;
        }
        escape(line, s, start);
    }
}

/// Escape text for a Markdown paragraph: ASCII punctuation that could start
/// markup, and at the start of a line what would start a block (list marks,
/// `1.`, headings, quotes, indented code).
fn escape(text: &str, s: &mut String, start: &mut bool) {
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let c = if c == '\t' { ' ' } else { c };
        if *start {
            if c == ' ' {
                // leading spaces would make indented code
                continue;
            }
            match c {
                '-' | '+' | '=' => {
                    s.push('\\');
                    s.push(c);
                    *start = false;
                    continue;
                }
                '0'..='9' => {
                    // 1. / 1) at the start of a line is a list
                    s.push(c);
                    while let Some(&d) = chars.peek() {
                        if d.is_ascii_digit() {
                            s.push(d);
                            chars.next();
                        } else {
                            break;
                        }
                    }
                    if let Some(&d) = chars.peek()
                        && (d == '.' || d == ')')
                    {
                        s.push('\\');
                        s.push(d);
                        chars.next();
                    }
                    *start = false;
                    continue;
                }
                _ => {}
            }
            *start = false;
        }
        match c {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' | '~' | '&' | '!' => {
                s.push('\\');
                s.push(c);
            }
            '\r' => {}
            c => s.push(c),
        }
    }
}

/// Text of some blocks for a table cell: paragraphs joined with `<br>`.
fn cell_text(bs: &[h::Block], pics: &Pictures) -> String {
    let mut parts: Vec<String> = Vec::new();
    for b in bs {
        match b {
            h::Block::Para(p) => {
                let s = para(p).replace("\\\n", "<br>");
                if !s.trim().is_empty() {
                    parts.push(s);
                }
            }
            h::Block::Image(im) => parts.push(image(im, pics)),
            h::Block::Table(t) => {
                // a table inside a cell: its text, rows joined with <br>
                let mut start = false;
                for row in &t.rows {
                    let mut s = String::new();
                    escape(&row.join(" / ").replace('\n', " "), &mut s, &mut start);
                    if !s.trim().is_empty() {
                        parts.push(s);
                    }
                }
            }
            h::Block::Note(n) => {
                let mut s = String::new();
                let mut start = false;
                escape(
                    &alloc::format!("{} {}", n.label, n.text).replace('\n', " "),
                    &mut s,
                    &mut start,
                );
                parts.push(s);
            }
            h::Block::HeaderFooter(hf) => parts.push(cell_text(&hf.blocks, pics)),
        }
    }
    parts.join("<br>").replace('\n', " ")
}

fn table(t: &h::Table, pics: &Pictures, out: &mut String) {
    let nrows = t.rows.len();
    let ncols = t.rows.iter().map(Vec::len).max().unwrap_or(0);
    if nrows == 0 || ncols == 0 {
        return;
    }
    let fits = t
        .cells
        .iter()
        .all(|c| (c.row as usize) < nrows && (c.col as usize) < ncols);
    let mut grid: Vec<Vec<String>> = (0..nrows)
        .map(|_| (0..ncols).map(|_| String::new()).collect())
        .collect();
    if fits {
        for c in &t.cells {
            grid[c.row as usize][c.col as usize] = cell_text(&c.blocks, pics);
        }
    } else {
        for (r, row) in t.rows.iter().enumerate() {
            for (k, txt) in row.iter().enumerate() {
                let mut s = String::new();
                let mut start = false;
                escape(&txt.replace('\n', " "), &mut s, &mut start);
                grid[r][k] = s;
            }
        }
    }
    for (r, row) in grid.iter().enumerate() {
        out.push('|');
        for cell in row {
            out.push(' ');
            out.push_str(cell.trim());
            out.push_str(" |");
        }
        out.push('\n');
        if r == 0 {
            out.push('|');
            for _ in 0..ncols {
                out.push_str(" --- |");
            }
            out.push('\n');
        }
    }
    out.push('\n');
}
