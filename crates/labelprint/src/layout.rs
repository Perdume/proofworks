//! Where every line goes, in millimetres: label sheets (A4, a grid of cells) and envelopes
//! (one address a page). Text is fitted to its cell by an upper bound of its width (every
//! Hangul syllable one em, the widest Latin letters 0.9 em), so what fits here fits in any
//! common Korean font; a line that cannot fit even at the smallest size is reported.

use std::collections::BTreeSet;

use crate::check::{Finding, Severity};
use crate::fields::Record;

/// Millimetres per point.
pub const MM_PER_PT: f64 = 25.4 / 72.0;
/// Line advance, as a multiple of the font size.
pub const LEADING: f64 = 1.2;
/// Smallest font size used (pt).
pub const MIN_PT: f64 = 5.5;
/// The largest font size a person may ask for (`max_pt`), in points.
pub const MAX_PT: f64 = 28.0;
/// Below this size a note says the text got small (pt).
pub const SMALL_PT: f64 = 7.0;

/// A label sheet or an envelope.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub id: String,
    /// What the page shows.
    pub title: String,
    pub envelope: bool,
    pub page_w: f64,
    pub page_h: f64,
    pub cols: usize,
    pub rows: usize,
    pub cell_w: f64,
    pub cell_h: f64,
    pub top: f64,
    pub left: f64,
    pub pitch_x: f64,
    pub pitch_y: f64,
}

/// The A4 sheets: (cells, columns, rows, cell width, height, top margin, left margin,
/// horizontal pitch, vertical pitch), as Label Planet publishes them (research/labelprint).
pub const SHEETS: &[(usize, usize, usize, f64, f64, f64, f64, f64, f64)] = &[
    (8, 2, 4, 99.1, 67.7, 13.1, 4.65, 101.6, 67.7),
    (10, 2, 5, 99.1, 57.0, 6.0, 4.65, 101.6, 57.0),
    (14, 2, 7, 99.1, 38.1, 15.15, 4.65, 101.6, 38.1),
    (16, 2, 8, 99.1, 33.9, 12.9, 4.65, 101.6, 33.9),
    (18, 3, 6, 63.5, 46.6, 8.7, 7.25, 66.0, 46.6),
    (21, 3, 7, 63.5, 38.1, 15.15, 7.25, 66.0, 38.1),
    (24, 3, 8, 63.5, 33.9, 12.9, 7.25, 66.0, 33.9),
    (65, 5, 13, 38.1, 21.2, 10.7, 4.75, 40.6, 21.2),
];

/// The default sheet: 14 labels of 99.1 × 38.1 mm, wide enough for a road address.
pub const DEFAULT: &str = "a4-14";

/// Every built-in template.
pub fn templates() -> Vec<Template> {
    let mut v: Vec<Template> = SHEETS
        .iter()
        .map(|&(n, cols, rows, cw, ch, top, left, px, py)| Template {
            id: format!("a4-{n}"),
            title: format!("A4 {n}칸 ({cols}×{rows}, {} × {} mm)", num(cw), num(ch)),
            envelope: false,
            page_w: 210.0,
            page_h: 297.0,
            cols,
            rows,
            cell_w: cw,
            cell_h: ch,
            top,
            left,
            pitch_x: px,
            pitch_y: py,
        })
        .collect();
    for (id, title, w, h) in [("env-small", "규격 봉투 소 (220 × 105 mm)", 220.0, 105.0), ("env-large", "대봉투 (330 × 245 mm)", 330.0, 245.0)] {
        v.push(Template {
            id: id.to_string(),
            title: title.to_string(),
            envelope: true,
            page_w: w,
            page_h: h,
            cols: 1,
            rows: 1,
            cell_w: w,
            cell_h: h,
            top: 0.0,
            left: 0.0,
            pitch_x: w,
            pitch_y: h,
        });
    }
    v
}

/// A number the way a person writes it (`99.1`, `57`).
pub fn num(x: f64) -> String {
    let s = format!("{:.2}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    s.to_string()
}

/// A grid the person measured: checked to sit inside an A4 page without overlapping.
pub fn custom(cols: usize, rows: usize, cell_w: f64, cell_h: f64, top: f64, left: f64, pitch_x: f64, pitch_y: f64) -> Result<Template, String> {
    let ok = |x: f64| x.is_finite() && (0.0..=400.0).contains(&x);
    if !(1..=10).contains(&cols) || !(1..=30).contains(&rows) {
        return Err(String::from("칸 수는 가로 1~10, 세로 1~30이어야 해요"));
    }
    if ![cell_w, cell_h, top, left, pitch_x, pitch_y].iter().all(|&x| ok(x)) || cell_w < 15.0 || cell_h < 8.0 {
        return Err(String::from("칸 크기는 가로 15 mm, 세로 8 mm 이상이어야 해요"));
    }
    if (cols > 1 && pitch_x + 1e-9 < cell_w) || (rows > 1 && pitch_y + 1e-9 < cell_h) {
        return Err(String::from("칸 간격(다음 칸까지 거리)이 칸 크기보다 작아 칸이 겹쳐요"));
    }
    let right = left + (cols - 1) as f64 * pitch_x + cell_w;
    let bottom = top + (rows - 1) as f64 * pitch_y + cell_h;
    if right > 210.0 + 0.05 || bottom > 297.0 + 0.05 {
        return Err(format!("칸이 A4 용지(210 × 297 mm) 밖으로 나가요(오른쪽 끝 {} mm, 아래 끝 {} mm)", num(right), num(bottom)));
    }
    Ok(Template {
        id: String::from("custom"),
        title: format!("직접 입력 {}칸 ({cols}×{rows}, {} × {} mm)", cols * rows, num(cell_w), num(cell_h)),
        envelope: false,
        page_w: 210.0,
        page_h: 297.0,
        cols,
        rows,
        cell_w,
        cell_h,
        top,
        left,
        pitch_x,
        pitch_y,
    })
}

/// Where the postcode goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeAt {
    Top,
    Bottom,
    None,
}

/// How to lay out.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub template: Template,
    /// Cells to skip on the first sheet (a sheet already partly used).
    pub start: usize,
    /// Labels per record.
    pub copies: usize,
    /// Word after the name: `귀하`, `님`, `선생님`, or empty.
    pub honorific: String,
    pub code_at: CodeAt,
    /// Order by postcode (bulk mail is sorted so).
    pub sort_postcode: bool,
    /// Leave out the second and later copies of the same person at the same address.
    pub skip_duplicates: bool,
    /// Printer correction (mm, right and down).
    pub offset_x: f64,
    pub offset_y: f64,
    /// Largest font size (pt); `None`: from the cell.
    pub max_pt: Option<f64>,
    /// Dashed outlines of the cells (a test print on plain paper).
    pub guides: bool,
    /// Envelopes: the sender's lines.
    pub sender: String,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            template: templates().into_iter().find(|t| t.id == DEFAULT).unwrap_or_else(|| templates().remove(0)),
            start: 0,
            copies: 1,
            honorific: String::from("귀하"),
            code_at: CodeAt::Top,
            sort_postcode: false,
            skip_duplicates: false,
            offset_x: 0.0,
            offset_y: 0.0,
            max_pt: None,
            guides: false,
            sender: String::new(),
        }
    }
}

/// One line of text, relative to its box.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub pt: f64,
    pub bold: bool,
}

/// One box on a page (a label cell, or a block on an envelope), in page millimetres.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    pub page: usize,
    /// Index of the record (`None`: the sender block of an envelope).
    pub record: Option<usize>,
    /// Its row in the spreadsheet (0 for the sender).
    pub row: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub lines: Vec<Line>,
    /// The text did not fit even at the smallest size.
    pub overflow: bool,
}

/// The whole job.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    pub template: Template,
    pub pages: usize,
    pub blocks: Vec<Block>,
    /// Records printed (after skipping duplicates), with copies counted once.
    pub printed: usize,
    pub labels: usize,
    pub guides: bool,
    pub offset_x: f64,
    pub offset_y: f64,
}

/// An upper bound of a character's advance, in em.
pub fn char_em(c: char) -> f64 {
    match c {
        ' ' => 0.35,
        'W' | 'M' | 'm' | 'w' | '@' | '%' | '&' => 0.95,
        c if c.is_ascii_uppercase() => 0.75,
        c if c.is_ascii_digit() => 0.62,
        c if c.is_ascii() => 0.62,
        '\u{00A0}'..='\u{02FF}' => 0.75,
        _ => 1.0,
    }
}

/// Width of `s` at `pt` points (mm, upper bound); bold adds 5 %.
pub fn width(s: &str, pt: f64, bold: bool) -> f64 {
    let em: f64 = s.chars().map(char_em).sum();
    em * pt * MM_PER_PT * if bold { 1.05 } else { 1.0 }
}

/// Break `text` into lines no wider than `w` (mm): at spaces, and inside a word only when
/// the word alone is too wide. Line breaks in the text are kept.
pub fn wrap(text: &str, pt: f64, bold: bool, w: f64) -> Vec<String> {
    let mut out = Vec::new();
    for para in text.split('\n') {
        let mut line = String::new();
        for word in para.split_whitespace() {
            let cand = if line.is_empty() { word.to_string() } else { format!("{line} {word}") };
            if width(&cand, pt, bold) <= w {
                line = cand;
                continue;
            }
            if !line.is_empty() {
                out.push(core::mem::take(&mut line));
            }
            if width(word, pt, bold) <= w {
                line = word.to_string();
                continue;
            }
            // a word wider than the line: break it by characters
            for c in word.chars() {
                let mut t = line.clone();
                t.push(c);
                if width(&t, pt, bold) > w && !line.is_empty() {
                    out.push(core::mem::take(&mut line));
                    line.push(c);
                } else {
                    line = t;
                }
            }
        }
        if !line.is_empty() {
            out.push(line);
        }
    }
    out
}

/// The pieces a label prints, top to bottom: (text, bold, size factor).
pub fn pieces(r: &Record, opt: &Options) -> Vec<(String, bool, f64)> {
    let code = crate::check::printed_postcode(&r.postcode);
    let mut v = Vec::new();
    if opt.code_at == CodeAt::Top && !code.is_empty() {
        v.push((code.clone(), false, 1.0));
    }
    v.push((r.address1.clone(), false, 1.0));
    if !r.address2.is_empty() {
        v.push((r.address2.clone(), false, 1.0));
    }
    if !r.org.is_empty() {
        v.push((r.org.clone(), false, 1.0));
    }
    let who: Vec<&str> = [r.name.as_str(), r.title.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    if !who.is_empty() {
        let mut name = who.join(" ");
        // 김민준 귀하, 김민준 님, but 김민준께 and 과장님
        let joined = opt.honorific.starts_with('께') || (opt.honorific.starts_with('님') && !r.title.is_empty());
        if !joined && !opt.honorific.is_empty() {
            name.push(' ');
        }
        name.push_str(&opt.honorific);
        v.push((name, true, 1.15));
    }
    if opt.code_at == CodeAt::Bottom && !code.is_empty() {
        v.push((code, false, 1.0));
    }
    v
}

/// Fit `pieces` into a `w` × `h` box with `pad_x`, `pad_y` inside, lines relative to the
/// box and centred vertically. First the largest size (down to 70 % of `max_pt`, at
/// least 8 pt) at which every piece stays on one line, so a road name keeps its
/// building number; else the largest size from `max_pt` down by quarter points at which
/// the wrapped lines fit. Returns the lines and whether everything fitted.
pub fn fit(pieces: &[(String, bool, f64)], w: f64, h: f64, pad_x: f64, pad_y: f64, max_pt: f64) -> (Vec<Line>, bool) {
    let inner_w = (w - 2.0 * pad_x).max(1.0);
    let inner_h = (h - 2.0 * pad_y).max(1.0);
    // a bounded start, so the quarter-point steps below always reach MIN_PT (1e308 - 0.25
    // is 1e308, and NaN compares false)
    let top = if max_pt.is_finite() { max_pt.clamp(MIN_PT, MAX_PT) } else { MIN_PT };
    let try_at = |pt: f64, wrapping: bool| -> Option<Vec<(String, f64, bool)>> {
        let mut lines: Vec<(String, f64, bool)> = Vec::new();
        for (text, bold, k) in pieces {
            let size = pt * k;
            let ls = wrap(text, size, *bold, inner_w);
            if !wrapping && ls.len() > text.split('\n').filter(|p| !p.trim().is_empty()).count() {
                return None;
            }
            for l in ls {
                lines.push((l, size, *bold));
            }
        }
        let total: f64 = lines.iter().map(|(_, s, _)| s * LEADING * MM_PER_PT).sum();
        let wide = lines.iter().all(|(t, s, b)| width(t, *s, *b) <= inner_w + 1e-9);
        (total <= inner_h + 1e-9 && wide).then_some(lines)
    };
    let place = |lines: Vec<(String, f64, bool)>| -> Vec<Line> {
        let total: f64 = lines.iter().map(|(_, s, _)| s * LEADING * MM_PER_PT).sum();
        let mut y = pad_y + ((inner_h - total) / 2.0).max(0.0);
        lines
            .into_iter()
            .map(|(text, size, bold)| {
                // the glyphs sit in the middle of the line's advance
                let t = y + (LEADING - 1.0) / 2.0 * size * MM_PER_PT;
                y += size * LEADING * MM_PER_PT;
                Line { text, x: pad_x, y: round2(t), pt: round2(size), bold }
            })
            .collect()
    };
    let floor = (top * 0.7).max(8.0).min(top);
    let mut pt = top;
    while pt >= floor - 1e-9 {
        if let Some(lines) = try_at(pt, false) {
            return (place(lines), true);
        }
        pt -= 0.25;
    }
    let mut pt = top;
    loop {
        if let Some(lines) = try_at(pt, true) {
            return (place(lines), true);
        }
        if pt <= MIN_PT + 1e-9 {
            let mut lines = Vec::new();
            for (text, bold, k) in pieces {
                for l in wrap(text, MIN_PT * k, *bold, inner_w) {
                    lines.push((l, MIN_PT * k, *bold));
                }
            }
            return (place(lines), false);
        }
        pt = (pt - 0.25).max(MIN_PT);
    }
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Padding inside a label cell (mm).
pub fn padding(t: &Template) -> (f64, f64) {
    ((t.cell_w * 0.06).clamp(1.5, 5.0), (t.cell_h * 0.08).clamp(1.2, 4.0))
}

/// The largest font size for a cell, unless the person set one.
pub fn max_pt(t: &Template, opt: &Options) -> f64 {
    if let Some(p) = opt.max_pt {
        return if p.is_finite() { p.clamp(MIN_PT, MAX_PT) } else { MAX_PT };
    }
    let (_, py) = padding(t);
    let inner_h = t.cell_h - 2.0 * py;
    (inner_h / (4.0 * LEADING * MM_PER_PT)).clamp(6.0, 12.0)
}

/// Lay out `records` (in the order given) on the template; adds `overflow` and
/// `small-text` notes.
pub fn layout(records: &[Record], opt: &Options, findings: &mut Vec<Finding>) -> Layout {
    let t = &opt.template;
    let mut order: Vec<usize> = (0..records.len()).collect();
    if opt.sort_postcode {
        // stable: equal postcodes keep the list's order; no postcode goes last
        let key = |i: &usize| {
            let c = crate::check::printed_postcode(&records[*i].postcode);
            (c.is_empty(), c)
        };
        order.sort_by_key(key);
    }
    if opt.skip_duplicates {
        let mut seen = BTreeSet::new();
        order.retain(|&i| crate::check::same(&records[i]).is_none_or(|k| seen.insert(k)));
    }
    let copies = opt.copies.clamp(1, 100);
    let mut blocks = Vec::new();
    let mut small: Vec<usize> = Vec::new();
    let mut over: Vec<usize> = Vec::new();
    let pages;
    if t.envelope {
        let (sx, sy, sw, sh, rx, ry, rw, rh, spt, rpt) = if t.page_w < 300.0 {
            (10.0, 8.0, 95.0, 34.0, 100.0, 45.0, 110.0, 52.0, 10.0, 14.0)
        } else {
            (20.0, 18.0, 140.0, 60.0, 140.0, 125.0, 170.0, 100.0, 13.0, 20.0)
        };
        let sender: Vec<(String, bool, f64)> =
            opt.sender.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| (l.to_string(), false, 1.0)).collect();
        // the same on every envelope
        let from = (!sender.is_empty()).then(|| fit(&sender, sw, sh, 2.0, 2.0, opt.max_pt.map_or(spt, |p| p.min(spt))));
        if from.as_ref().is_some_and(|(_, ok)| !ok) && !order.is_empty() {
            findings.push(Finding {
                id: "overflow",
                severity: Severity::High,
                row: 0,
                message: String::from("보내는 사람을 가장 작은 글자로도 다 넣지 못해 일부가 잘려요. 줄을 줄여 주세요"),
            });
        }
        let mut page = 0;
        for &i in &order {
            for _ in 0..copies {
                if let Some((lines, ok)) = &from {
                    blocks.push(Block { page, record: None, row: 0, x: sx, y: sy, w: sw, h: sh, lines: lines.clone(), overflow: !ok });
                }
                let p = pieces(&records[i], opt);
                let (lines, ok) = fit(&p, rw, rh, 2.0, 2.0, opt.max_pt.unwrap_or(rpt));
                note(&lines, ok, i, &mut small, &mut over);
                blocks.push(Block { page, record: Some(i), row: records[i].row, x: rx, y: ry, w: rw, h: rh, lines, overflow: !ok });
                page += 1;
            }
        }
        pages = page;
    } else {
        let per = t.cols * t.rows;
        let start = opt.start.min(per.saturating_sub(1));
        let (px, py) = padding(t);
        let mpt = max_pt(t, opt);
        let mut k = start;
        for &i in &order {
            let p = pieces(&records[i], opt);
            let (lines, ok) = fit(&p, t.cell_w, t.cell_h, px, py, mpt);
            note(&lines, ok, i, &mut small, &mut over);
            for _ in 0..copies {
                let page = k / per;
                let cell = k % per;
                let (c, r) = (cell % t.cols, cell / t.cols);
                blocks.push(Block {
                    page,
                    record: Some(i),
                    row: records[i].row,
                    x: round2(t.left + c as f64 * t.pitch_x),
                    y: round2(t.top + r as f64 * t.pitch_y),
                    w: t.cell_w,
                    h: t.cell_h,
                    lines: lines.clone(),
                    overflow: !ok,
                });
                k += 1;
            }
        }
        pages = if k > start { k.div_ceil(per) } else { 0 };
    }
    for i in over {
        let r = &records[i];
        findings.push(Finding {
            id: "overflow",
            severity: Severity::High,
            row: r.row,
            message: format!("{}행: 가장 작은 글자로도 칸에 다 들어가지 않아 일부가 잘려요. 주소를 줄이거나 더 큰 칸을 고르세요", r.row),
        });
    }
    for i in small {
        let r = &records[i];
        findings.push(Finding {
            id: "small-text",
            severity: Severity::Low,
            row: r.row,
            message: format!("{}행: 칸에 맞추느라 글자가 작아졌어요(7pt 미만). 더 큰 칸을 고르면 잘 보여요", r.row),
        });
    }
    let printed = order.len();
    let labels = blocks.iter().filter(|b| b.record.is_some()).count();
    Layout { template: t.clone(), pages, blocks, printed, labels, guides: opt.guides, offset_x: opt.offset_x, offset_y: opt.offset_y }
}

fn note(lines: &[Line], ok: bool, i: usize, small: &mut Vec<usize>, over: &mut Vec<usize>) {
    if !ok {
        if !over.contains(&i) {
            over.push(i);
        }
    } else if lines.iter().any(|l| l.pt < SMALL_PT - 1e-9 && !l.bold) && !small.contains(&i) {
        small.push(i);
    }
}
