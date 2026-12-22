//! PDF input (copied from doccompare's `pdf.rs`, which this bundle cannot depend on: both
//! export the same WASM symbols): pdfpages reads the file (cross-reference, object streams, filters, inherited page
//! entries), this module hands every page to pdftext as plain data (`PageInput`), and rebuilds
//! what a PDF no longer has from pdftext's lines: paragraphs (a PDF only knows lines), tables
//! drawn with ruling lines (as cells), and running headers, footers and page numbers (left out).
//!
//! A page that is a picture (a scan, a photo of handwriting), bare or with a stamped line on it,
//! has nothing to compare: it is left out and said; a file of nothing but such pages is
//! refused. Codes with no Unicode are never made up (pdftext counts them), and the count is
//! said, as are the pages that do not decode.

use crate::input::LoadError;
use doctext::{Block, Doc, Para, Table};
use pdfpages::{Dict, Obj};
use pdftext::lex::{Lexer, Tok};
use pdftext::{BBox, Encoding, FontInput, FontKind, FormInput, GState, ImageInput, PageInput, Resources, WItem};
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Deepest form XObject nesting copied into a page (pdftext follows 8).
const DEPTH: usize = 8;

/// Most forms copied into a page: forms that draw one another grow with every level.
const FORMS: usize = 4096;

/// What a PDF gave.
pub struct Read {
    pub doc: Doc,
    pub pages: usize,
    /// The pages left out because they are pictures ([`picture_pages`]), counted from 1.
    pub scanned: Vec<usize>,
    /// The pages that were not read to their end, counted from 1: a stream that does not decode,
    /// a page over pdftext's limits.
    pub cut: Vec<usize>,
    /// Pages read whose pictures cover a twentieth of them or more.
    pub pictures: usize,
    /// Letters read, white space left out.
    pub letters: u64,
    /// Letters of fonts that do not say which they are.
    pub unmapped: u64,
    /// Running header, footer and page number lines left out.
    pub running: usize,
    /// The running header lines left out, each once, and the running footer lines.
    pub headers: Vec<String>,
    pub footers: Vec<String>,
}

/// Reads the text of a PDF file.
pub fn read(bytes: &[u8]) -> Result<Read, LoadError> {
    read_with(bytes, &pdftext::Options::default())
}

/// [`read`] with pdftext's limits given.
pub fn read_with(bytes: &[u8], opts: &pdftext::Options) -> Result<Read, LoadError> {
    let pdf = pdfpages::Doc::open(bytes).map_err(|e| match e {
        pdfpages::Error::Encrypted => LoadError::PdfLocked,
        e => LoadError::PdfBroken(e.to_string()),
    })?;
    let n = pdf.page_count();
    if n == 0 {
        return Err(LoadError::PdfBroken(String::from("no pages")));
    }
    let mut pages = Vec::with_capacity(n);
    let mut cut = Vec::new();
    let (mut letters, mut unmapped) = (0u64, 0u64);
    for i in 0..n {
        let mut reader = Reader { pdf: &pdf, forms: 0, whole: true };
        let input = reader.page(i);
        let t = pdftext::page(&input, opts);
        if !reader.whole || t.truncated {
            cut.push(i + 1);
        }
        letters += t.glyphs.iter().filter(|g| !g.ch.is_whitespace()).count() as u64;
        unmapped += u64::from(t.unmapped);
        let lines = pdftext::lines(&t);
        let tables = if t.rotate.rem_euclid(360) == 0 {
            pdftext::tables(&t, pdftext::Mode::Lattice)
                .into_iter()
                .filter(|tb| tb.rows.iter().any(|r| r.len() >= 2))
                .collect()
        } else {
            Vec::new()
        };
        let (width, height) = (t.media_box[2] - t.media_box[0], t.media_box[3] - t.media_box[1]);
        let ink: f32 = t.glyphs.iter().filter(|g| !g.ch.is_whitespace()).map(|g| g.size * g.adv).sum();
        pages.push(PageLines {
            letters: t.glyphs.iter().filter(|g| g.ch.is_alphanumeric()).count() + t.unmapped as usize,
            ink: ink / (width * height).abs().max(1.0),
            text: t,
            lines,
            parts: Vec::new(),
            tables,
            width,
        });
    }
    let scanned = picture_pages(&pages);
    for &i in &scanned {
        pages[i - 1].lines.clear();
        pages[i - 1].tables.clear();
    }
    if pages.iter().all(|p| p.lines.is_empty()) {
        return Err(if scanned.len() == n {
            LoadError::PdfScanned
        } else if unmapped > 0 {
            LoadError::PdfUnmapped
        } else if !cut.is_empty() {
            LoadError::PdfBroken(String::from("the pages do not decode"))
        } else if scanned.is_empty() {
            LoadError::PdfEmpty
        } else {
            LoadError::PdfScanned
        });
    }
    let pictures = pages.iter().filter(|p| !p.lines.is_empty() && p.text.image_cover >= 0.05).count();
    let (running, headers, footers) = drop_running_lines(&mut pages);
    let drawn_spaces = breaks_inside_words(&pdf) || draws_spaces(&pages);
    for p in &mut pages {
        p.parts = pdftext::columns(&p.text, std::mem::take(&mut p.lines), &p.tables);
    }
    let blocks = paragraphs(&pages, drawn_spaces);
    let doc = Doc { blocks, ..Doc::default() };
    Ok(Read { doc, pages: n, scanned, cut, pictures, letters, unmapped, running, headers, footers })
}

// ---- pdfpages objects -> pdftext's page input

/// Makes one page into what pdftext takes.
struct Reader<'a> {
    pdf: &'a pdfpages::Doc,
    /// Forms copied so far.
    forms: usize,
    /// No part of the page was left out: all of it decodes, its forms are within [`FORMS`].
    whole: bool,
}

impl Reader<'_> {
    fn page(&mut self, i: usize) -> PageInput {
        let info = self.pdf.page_info(i);
        let content = self.decoded(self.pdf.page_contents(i));
        let resources = match self.pdf.page_dict(i).get(b"Resources") {
            Some(r) => self.resources(r, &content, &[]),
            None => Resources::default(),
        };
        PageInput { media_box: info.media_box, rotate: i32::from(info.rotate), content, resources }
    }

    fn decoded(&mut self, data: Result<Vec<u8>, pdfpages::Error>) -> Vec<u8> {
        data.unwrap_or_else(|_| {
            self.whole = false;
            Vec::new()
        })
    }

    /// The resources that `content` names, drawn through the forms `chain`. Not all there are:
    /// FPDF and TCPDF give every page the fonts and forms of the whole file.
    fn resources(&mut self, o: &Obj, content: &[u8], chain: &[u32]) -> Resources {
        let pdf = self.pdf;
        let mut r = Resources::default();
        let Some(d) = dict(pdf, o) else { return r };
        let entries = |k: &[u8]| d.get(k).and_then(|x| dict(pdf, x)).unwrap_or_default();
        let (fonts, xobjects, gstates) = (entries(b"Font"), entries(b"XObject"), entries(b"ExtGState"));
        let mut used = BTreeSet::new();
        let mut names = names(content);
        while let Some(k) = names.pop() {
            if !used.insert(k.clone()) {
                continue;
            }
            if let Some(f) = fonts.get(&k).and_then(|v| dict(pdf, v)) {
                r.fonts.push((k.clone(), font(pdf, &f)));
            }
            if let Some(g) = gstates.get(&k).and_then(|v| dict(pdf, v)) {
                r.gstates.push((k.clone(), gstate(pdf, &g)));
            }
            let Some((n, _)) = xobjects.get(&k).and_then(Obj::as_ref) else { continue };
            let Some(Obj::Stream(x)) = pdf.get(n) else { continue };
            if x.get(b"Subtype").is_some_and(|s| pdf.resolve(s).is_name(b"Image")) {
                let w = num(pdf, x.get(b"Width")).unwrap_or(0.0) as u32;
                let h = num(pdf, x.get(b"Height")).unwrap_or(0.0) as u32;
                r.images.push((k, ImageInput { width: w, height: h }));
            } else if x.get(b"Subtype").is_some_and(|s| pdf.resolve(s).is_name(b"Form"))
                && chain.len() < DEPTH
                && !chain.contains(&n)
            {
                if self.forms == FORMS {
                    self.whole = false;
                    continue;
                }
                self.forms += 1;
                let m = nums(pdf, x.get(b"Matrix"));
                let matrix =
                    if m.len() == 6 { [m[0], m[1], m[2], m[3], m[4], m[5]] } else { [1.0, 0.0, 0.0, 1.0, 0.0, 0.0] };
                let b = nums(pdf, x.get(b"BBox"));
                let bbox = (b.len() == 4).then(|| [b[0], b[1], b[2], b[3]]);
                let content = self.decoded(pdf.stream_decoded(n));
                let resources = x.get(b"Resources").map(|own| self.resources(own, &content, &[chain, &[n]].concat()));
                if resources.is_none() {
                    // it draws with these
                    names.extend(self::names(&content));
                }
                r.forms.push((k, FormInput { matrix, bbox, content, resources }));
            }
        }
        r
    }
}

/// The names in a content stream, each once: all it can ask its resources for.
fn names(content: &[u8]) -> Vec<Vec<u8>> {
    let names = Lexer::new(content).filter_map(|t| if let Tok::Name(n) = t { Some(n) } else { None });
    names.collect::<BTreeSet<_>>().into_iter().map(Cow::into_owned).collect()
}

fn dict(pdf: &pdfpages::Doc, o: &Obj) -> Option<Dict> {
    match pdf.resolve(o) {
        Obj::Dict(d) | Obj::Stream(d) => Some(d),
        _ => None,
    }
}

fn num(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Option<f64> {
    pdf.resolve(o?).as_f64().filter(|v| v.is_finite())
}

fn nums(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Vec<f64> {
    match o.map(|o| pdf.resolve(o)) {
        Some(Obj::Array(a)) => a.iter().map(|x| num(pdf, Some(x)).unwrap_or(0.0)).collect(),
        _ => Vec::new(),
    }
}

fn name(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Option<Vec<u8>> {
    pdf.resolve(o?).as_name().map(<[u8]>::to_vec)
}

/// The decoded data of a stream given by reference.
fn stream(pdf: &pdfpages::Doc, o: Option<&Obj>) -> Option<Vec<u8>> {
    let (n, _) = o?.as_ref()?;
    pdf.stream_decoded(n).ok()
}

fn gstate(pdf: &pdfpages::Doc, g: &Dict) -> GState {
    let blend = match g.get(b"BM").map(|b| pdf.resolve(b)) {
        Some(Obj::Name(n)) => Some(n),
        Some(Obj::Array(a)) => a.first().and_then(|x| pdf.resolve(x).as_name().map(<[u8]>::to_vec)),
        _ => None,
    };
    let smask = g.get(b"SMask").is_some_and(|s| !pdf.resolve(s).is_name(b"None"));
    GState { ca: num(pdf, g.get(b"ca")), blend, smask }
}

fn font(pdf: &pdfpages::Doc, d: &Dict) -> FontInput {
    let subtype = match name(pdf, d.get(b"Subtype")).as_deref() {
        Some(b"Type0") => FontKind::Type0,
        Some(b"TrueType") => FontKind::TrueType,
        Some(b"Type1") => FontKind::Type1,
        Some(b"Type3") => FontKind::Type3,
        Some(b"MMType1") => FontKind::MMType1,
        _ => FontKind::Other,
    };
    let mut f = FontInput {
        subtype,
        base_font: name(pdf, d.get(b"BaseFont")).unwrap_or_default(),
        to_unicode: stream(pdf, d.get(b"ToUnicode")),
        ..FontInput::default()
    };
    let enc = d.get(b"Encoding");
    if subtype == FontKind::Type0 {
        f.encoding = match enc.map(|e| (e, pdf.resolve(e))) {
            Some((_, Obj::Name(n))) => Encoding::CMapName(n),
            Some((e, Obj::Stream(_))) => stream(pdf, Some(e)).map_or(Encoding::None, Encoding::EmbeddedCMap),
            _ => Encoding::None,
        };
        let desc = match d.get(b"DescendantFonts").map(|x| pdf.resolve(x)) {
            Some(Obj::Array(a)) => a.first().and_then(|x| dict(pdf, x)),
            _ => None,
        };
        if let Some(df) = desc {
            if let Some(Obj::Array(w)) = df.get(b"W").map(|w| pdf.resolve(w)) {
                for item in &w {
                    match pdf.resolve(item) {
                        Obj::Array(l) => {
                            f.cid_widths.push(WItem::List(l.iter().map(|x| num(pdf, Some(x)).unwrap_or(0.0)).collect()))
                        }
                        o => f.cid_widths.push(WItem::Num(o.as_f64().unwrap_or(0.0))),
                    }
                }
            }
            f.dw = num(pdf, df.get(b"DW"));
            if let Some(c) = df.get(b"CIDSystemInfo").and_then(|c| dict(pdf, c)) {
                let s =
                    |k: &[u8]| c.get(k).and_then(|v| pdf.resolve(v).as_str().map(<[u8]>::to_vec)).unwrap_or_default();
                let sup = num(pdf, c.get(b"Supplement")).unwrap_or(0.0) as i32;
                f.cid_system_info = Some((s(b"Registry"), s(b"Ordering"), sup));
            }
        }
    } else {
        f.encoding = match enc.map(|e| pdf.resolve(e)) {
            Some(Obj::Name(n)) => Encoding::Named(n),
            Some(Obj::Dict(e)) => {
                let mut diffs = Vec::new();
                let mut code = 0u32;
                if let Some(Obj::Array(a)) = e.get(b"Differences").map(|x| pdf.resolve(x)) {
                    for x in &a {
                        match pdf.resolve(x) {
                            Obj::Name(n) => {
                                diffs.push((code, n));
                                code = code.saturating_add(1);
                            }
                            o => code = o.as_f64().unwrap_or(0.0).max(0.0) as u32,
                        }
                    }
                }
                Encoding::Differences { base: name(pdf, e.get(b"BaseEncoding")), diffs }
            }
            _ => Encoding::None,
        };
        f.first_char = num(pdf, d.get(b"FirstChar")).unwrap_or(0.0).max(0.0) as u32;
        f.widths = nums(pdf, d.get(b"Widths"));
        let m = nums(pdf, d.get(b"FontMatrix"));
        f.font_matrix = (m.len() == 6).then(|| [m[0], m[1], m[2], m[3], m[4], m[5]]);
        if let Some(fd) = d.get(b"FontDescriptor").and_then(|x| dict(pdf, x)) {
            f.missing_width = num(pdf, fd.get(b"MissingWidth"));
            f.symbolic = num(pdf, fd.get(b"Flags")).is_some_and(|v| (v as i64) & 4 != 0);
        }
    }
    f
}

// ---- lines -> paragraphs and tables

struct PageLines {
    text: pdftext::PageText,
    /// The lines that run across the page, until its running lines are out.
    lines: Vec<pdftext::Line>,
    /// Then the same in the order they are read in: each column to its end.
    parts: Vec<pdftext::Part>,
    tables: Vec<pdftext::Table>,
    /// The page's width (media box).
    width: f32,
    /// Letters and digits on the page, those without Unicode too.
    letters: usize,
    /// The share of the page its letters take up (size x advance).
    ink: f32,
}

impl PageLines {
    /// Its lines in reading order.
    fn read(&self) -> impl Iterator<Item = &pdftext::Line> {
        self.parts.iter().flat_map(|q| &q.lines)
    }
}

/// Most letters a stamped line, a fax header or a typed name line leave on a scanned page.
const STAMP: usize = 100;

/// The pages (from 1) that are pictures of a page, with at most a stamped line on them (a
/// scanner app's mark, a fax header, a name typed above the photo of a handwritten page):
/// images cover two fifths of the page or more, and it has under [`STAMP`] letters on less than
/// 3 % of it (a slide has few letters too, but large ones). Compared as text, the mark alone
/// makes any two scans 100 % the same. A picture that lies just as large behind a page full of
/// text is a background: such pages are text.
fn picture_pages(pages: &[PageLines]) -> Vec<usize> {
    let cover = |p: &PageLines| p.text.image_cover;
    let background: Vec<f32> = pages.iter().filter(|p| p.letters >= STAMP).map(cover).collect();
    let picture = |p: &PageLines| {
        (p.text.scanned && p.text.unmapped == 0)
            || (cover(p) >= 0.4
                && p.letters < STAMP
                && p.ink < 0.03
                && !background.iter().any(|c| (c - cover(p)).abs() < 0.02))
    };
    (1..).zip(pages).filter(|(_, p)| picture(p)).map(|(i, _)| i).collect()
}

/// Running headers and footers: the first and last lines of a page that are page numbers
/// (`3`, `- 3 -`, `3 / 12`, `3쪽`), or that recur, digits aside, at the top or the bottom of
/// at least half of the pages (and two). They are dropped; how many there were, and the texts
/// of the headers and of the footers.
fn drop_running_lines(pages: &mut [PageLines]) -> (usize, Vec<String>, Vec<String>) {
    let shape = |s: &str| -> String {
        let t: String =
            s.chars().filter(|c| !c.is_whitespace()).map(|c| if c.is_ascii_digit() { '#' } else { c }).collect();
        let mut out = String::new();
        for c in t.chars() {
            if !(c == '#' && out.ends_with('#')) {
                out.push(c);
            }
        }
        out
    };
    let page_number = |s: &str| {
        let k = shape(s);
        let rest: String = k.chars().filter(|c| !"#-–—/|()·.쪽페이지pPageof ".contains(*c)).collect();
        k.contains('#') && rest.is_empty() && k.chars().count() <= 12
    };
    let edge = |p: &PageLines, top: bool| -> Option<usize> {
        let n = p.lines.len();
        if n < 2 {
            return None;
        }
        Some(if top { 0 } else { n - 1 })
    };
    let mut counts: Vec<(bool, String, usize)> = Vec::new();
    for p in pages.iter() {
        for top in [true, false] {
            if let Some(i) = edge(p, top) {
                let k = shape(&p.lines[i].text);
                match counts.iter_mut().find(|(t, s, _)| *t == top && *s == k) {
                    Some(c) => c.2 += 1,
                    None => counts.push((top, k, 1)),
                }
            }
        }
    }
    let total = pages.len();
    let many = |top: bool, k: &str| {
        total >= 2 && counts.iter().any(|(t, s, n)| *t == top && s == k && *n >= 2 && *n * 2 >= total)
    };
    let mut dropped = 0;
    let (mut headers, mut footers) = (BTreeSet::new(), BTreeSet::new());
    for p in pages.iter_mut() {
        let mut drop = Vec::new();
        for top in [true, false] {
            if let Some(i) = edge(p, top) {
                let t = &p.lines[i].text;
                if page_number(t) || many(top, &shape(t)) {
                    if top { &mut headers } else { &mut footers }.insert(t.clone());
                    drop.push(i);
                }
            }
        }
        drop.sort_unstable();
        dropped += drop.len();
        for i in drop.into_iter().rev() {
            p.lines.remove(i);
        }
    }
    (dropped, headers.into_iter().collect(), footers.into_iter().collect())
}

fn inside(b: &BBox, t: &BBox) -> bool {
    let (cx, cy) = ((b.x0 + b.x1) / 2.0, (b.y0 + b.y1) / 2.0);
    cx >= t.x0 - 1.0 && cx <= t.x1 + 1.0 && cy >= t.y0 - 1.0 && cy <= t.y1 + 1.0
}

/// `제5조`, `제 12 조(목적)`: an article heading (doccompare's `lin::article_label`, as a test).
fn article_heading(t: &str) -> bool {
    let Some(rest) = t.trim_start().strip_prefix('제') else { return false };
    let rest = rest.trim_start();
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits == 0 {
        return false;
    }
    match rest[digits..].trim_start().strip_prefix('조') {
        // 제5조항? 제3조문? — not an article heading
        Some(after) => !after.starts_with(|c: char| c.is_alphabetic() && c != '의'),
        None => false,
    }
}

/// Starts a paragraph of its own: an article, a numbered or bulleted item.
fn starts_item(s: &str) -> bool {
    let t = s.trim_start();
    let mut cs = t.chars();
    let Some(c0) = cs.next() else { return false };
    if article_heading(t) || t.starts_with('제') && t.chars().nth(1).is_some_and(|c| c.is_ascii_digit()) {
        return true;
    }
    if "①②③④⑤⑥⑦⑧⑨⑩⑪⑫⑬⑭⑮⑯⑰⑱⑲⑳㉠㉡㉢㉣㉤㉮㉯㉰㉱㉲○◦●□■▪▫◆◇※•·-–*".contains(c0)
    {
        return true;
    }
    // 1.  1)  (1)  가.  가)  (가)  a.
    let body = t.strip_prefix('(').unwrap_or(t);
    let head: String = body.chars().take_while(|c| c.is_ascii_digit()).collect();
    let after = if head.is_empty() {
        let mut b = body.chars();
        match b.next() {
            Some(c) if ('가'..='하').contains(&c) && (c as u32 - 0xAC00) % 588 == 0 => b.next(),
            Some(c) if c.is_ascii_lowercase() => b.next(),
            _ => None,
        }
    } else if head.len() <= 3 {
        body[head.len()..].chars().next()
    } else {
        None
    };
    matches!(after, Some('.' | ')')) && body.chars().filter(|c| *c == ' ').count() > 0
}

/// Width of a line's first word (dir 0), from its glyphs.
fn first_word(p: &PageLines, l: &pdftext::Line) -> f32 {
    let mut x0 = None;
    let mut x1 = 0.0f32;
    for &g in &l.chars {
        if g == u32::MAX {
            if x0.is_some() {
                break;
            }
            continue;
        }
        if let Some(gl) = p.text.glyphs.get(g as usize) {
            if gl.ch.is_whitespace() {
                // a space the producer drew
                if x0.is_some() {
                    break;
                }
                continue;
            }
            x0.get_or_insert(gl.x);
            x1 = x1.max(gl.x + gl.adv);
        }
    }
    x0.map_or(0.0, |a| (x1 - a).max(0.0))
}

/// Counter words written right after a number in Korean (`2026년`, `9,400,000원`, `제1조`).
const UNITS: &str = "원년월일조항호개명쪽회차시분초세장절권번천만억배%";

fn hangul(c: char) -> bool {
    ('가'..='힣').contains(&c)
}

/// How narrow a gap pdftext filled with a space may be, against the font size, for it to be
/// no space in the document: half to three quarters of the document's own word space. A word
/// processor puts a small gap (a fifth of the size in LibreOffice) between hangul and a number
/// from a Latin font, and `2026 년` and `제 1조` are `2026년` and `제1조` in the document.
fn tight_gap(pages: &[PageLines]) -> f32 {
    let mut gaps: Vec<f32> = Vec::new();
    for p in pages {
        for l in p.read().filter(|l| l.dir == 0) {
            let cs: Vec<char> = l.text.chars().collect();
            for i in 1..cs.len().saturating_sub(1) {
                if cs[i] == ' ' && l.chars.get(i) == Some(&u32::MAX) && hangul(cs[i - 1]) && hangul(cs[i + 1]) {
                    if let Some(g) = gap(p, l, i) {
                        gaps.push(g);
                    }
                }
            }
        }
    }
    if gaps.len() < 5 {
        return 0.24;
    }
    gaps.sort_by(f32::total_cmp);
    (0.75 * gaps[gaps.len() / 2]).clamp(0.15, 0.3)
}

/// The gap at the space pdftext put at `i` (between characters `i - 1` and `i + 1`), against
/// the font size.
fn gap(p: &PageLines, l: &pdftext::Line, i: usize) -> Option<f32> {
    let glyph = |i: usize| l.chars.get(i).and_then(|&g| p.text.glyphs.get(g as usize));
    let (a, b) = (glyph(i - 1)?, glyph(i + 1)?);
    let size = a.size.max(b.size);
    (size > 0.0).then(|| (b.x - (a.x + a.adv)) / size)
}

/// A line's text without the spaces pdftext put between a number and hangul (either way round)
/// where the gap is narrower than `tight` (see [`tight_gap`]).
fn line_text(p: &PageLines, l: &pdftext::Line, tight: f32) -> String {
    let cs: Vec<char> = l.text.chars().collect();
    let mut out = String::with_capacity(l.text.len());
    for (i, &c) in cs.iter().enumerate() {
        if c == ' ' && l.chars.get(i) == Some(&u32::MAX) && i > 0 && l.dir == 0 {
            let (a, b) = (cs[i - 1], cs.get(i + 1).copied().unwrap_or(' '));
            if ((a.is_ascii_digit() && hangul(b)) || (hangul(a) && b.is_ascii_digit()))
                && gap(p, l, i).is_some_and(|g| g < tight)
            {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// The first and last glyph of a line (dir 0): its characters as drawn, a drawn space included.
fn ends(p: &PageLines, l: &pdftext::Line) -> (Option<char>, Option<char>) {
    let ch = |g: Option<&u32>| g.and_then(|&g| p.text.glyphs.get(g as usize)).map(|g| g.ch);
    (ch(l.chars.first()), ch(l.chars.last()))
}

/// Where a line's ink ends (dir 0): a space the producer drew after the last word may hang
/// past the margin.
fn ink_x1(p: &PageLines, l: &pdftext::Line) -> f32 {
    l.chars
        .iter()
        .rev()
        .filter_map(|&g| p.text.glyphs.get(g as usize))
        .find(|g| !g.ch.is_whitespace())
        .map_or(l.bbox.x1, |g| g.x + g.adv)
}

/// The width of what must start a line together where any two syllables may be broken
/// apart: one syllable (or ideograph) with the closing marks after it (`다.`), else up to the
/// next space or syllable (`2026`, `(이`).
fn first_chunk(p: &PageLines, l: &pdftext::Line) -> f32 {
    let (mut x0, mut x1) = (None, 0.0f32);
    let mut closing = false; // after a syllable: only closing marks go with it
    for &g in &l.chars {
        let Some(gl) = p.text.glyphs.get(g as usize) else {
            if x0.is_some() {
                break;
            }
            continue;
        };
        if gl.ch.is_whitespace() {
            if x0.is_some() {
                break;
            }
            continue;
        }
        let wide = hangul(gl.ch) || ('\u{4e00}'..='\u{9fff}').contains(&gl.ch);
        if (wide && x0.is_some()) || (closing && !".,!?;:)]}」』”’%…·".contains(gl.ch)) {
            break;
        }
        x0.get_or_insert(gl.x);
        x1 = x1.max(gl.x + gl.adv);
        closing |= wide;
    }
    x0.map_or(0.0, |a| (x1 - a).max(0.0))
}

/// The advance of a space the producer drew at the end of a line (dir 0).
fn trailing_space(p: &PageLines, l: &pdftext::Line) -> Option<f32> {
    let g = p.text.glyphs.get(*l.chars.last()? as usize)?;
    g.ch.is_whitespace().then_some(g.adv)
}

/// Hangul, CJK ideographs and digits: a word processor that wraps lines between any two of
/// them (LibreOffice does for Korean) leaves no space where the line broke.
fn cjk(c: char) -> bool {
    hangul(c) || ('\u{4e00}'..='\u{9fff}').contains(&c) || c.is_ascii_digit()
}

/// A table cell's text with the same gaps closed where the hangul is a counter word.
fn cell_text(t: &str) -> String {
    let cs: Vec<char> = t.trim().chars().collect();
    let mut out = String::with_capacity(t.len());
    for (i, &c) in cs.iter().enumerate() {
        if c == ' ' && i > 0 && cs[i - 1].is_ascii_digit() && cs.get(i + 1).is_some_and(|n| UNITS.contains(*n)) {
            continue;
        }
        out.push(c);
    }
    out
}

/// A table with its raw cell texts (made tidy by [`cell_text`] once tables cut by page breaks
/// are joined).
fn table_block(p: &PageLines, t: &pdftext::Table, tight: f32, mid_word: bool) -> Block {
    let rows = cells_again(p, t, tight, mid_word)
        .unwrap_or_else(|| t.rows.iter().map(|r| r.iter().map(|c| c.text.clone()).collect()).collect());
    Block::Table(Table { rows })
}

/// Positions within 1.5 pt of each other are one (their mean), as pdftext clusters ruling
/// lines.
fn positions(mut v: Vec<f32>) -> Vec<f32> {
    v.sort_by(f32::total_cmp);
    let mut groups: Vec<Vec<f32>> = Vec::new();
    for x in v {
        match groups.last_mut() {
            Some(g) if x - g[g.len() - 1] <= 1.5 => g.push(x),
            _ => groups.push(vec![x]),
        }
    }
    groups.iter().map(|g| g.iter().sum::<f32>() / g.len() as f32).collect()
}

/// A table's cell texts read again from the glyphs, on the grid of ruling lines pdftext found
/// (`None` when the grid is not found again, or a cell holds other characters than pdftext's):
/// a cell line that broke inside a word (`이` + `내`) joins with no space, and so does a
/// number with the hangul after it when the gap is narrow (see [`tight_gap`]).
fn cells_again(p: &PageLines, t: &pdftext::Table, tight: f32, mid_word: bool) -> Option<Vec<Vec<String>>> {
    const TOL: f32 = 1.5;
    let b = t.bbox;
    let (mut xs, mut ys) = (Vec::new(), Vec::new());
    for s in &p.text.segments {
        let (lo_x, hi_x, lo_y, hi_y) = (s.x0.min(s.x1), s.x0.max(s.x1), s.y0.min(s.y1), s.y0.max(s.y1));
        if hi_y - lo_y < 0.5 && hi_x - lo_x > 3.0 {
            let y = (s.y0 + s.y1) / 2.0;
            if y >= b.y0 - TOL && y <= b.y1 + TOL && hi_x >= b.x0 - TOL && lo_x <= b.x1 + TOL {
                ys.push(y);
            }
        } else if hi_x - lo_x < 0.5 && hi_y - lo_y > 3.0 {
            let x = (s.x0 + s.x1) / 2.0;
            if x >= b.x0 - TOL && x <= b.x1 + TOL && hi_y >= b.y0 - TOL && lo_y <= b.y1 + TOL {
                xs.push(x);
            }
        }
    }
    let xs = positions(xs);
    let mut ys = positions(ys);
    ys.reverse();
    let (nr, nc) = (t.rows.len(), t.rows.first()?.len());
    if nr == 0 || nc == 0 || xs.len() != nc + 1 || ys.len() != nr + 1 || t.rows.iter().any(|r| r.len() != nc) {
        return None;
    }
    let mut owner = vec![usize::MAX; nr * nc];
    for (r, row) in t.rows.iter().enumerate() {
        for (c, cell) in row.iter().enumerate() {
            if cell.row_span == 0 || cell.col_span == 0 {
                continue;
            }
            for rr in r..(r + cell.row_span as usize).min(nr) {
                for cc in c..(c + cell.col_span as usize).min(nc) {
                    if owner[rr * nc + cc] == usize::MAX {
                        owner[rr * nc + cc] = r * nc + c;
                    }
                }
            }
        }
    }
    let mut bins: Vec<Vec<&pdftext::Glyph>> = vec![Vec::new(); nr * nc];
    for g in p.text.glyphs.iter().filter(|g| g.dir == 0) {
        let (cx, cy) = (g.x + g.adv / 2.0, g.y + 0.25 * g.size);
        if cx < xs[0] || cx >= xs[nc] || cy > ys[0] || cy <= ys[nr] {
            continue;
        }
        let c = xs.partition_point(|&x| x <= cx).saturating_sub(1).min(nc - 1);
        let r = ys.partition_point(|&y| y >= cy).saturating_sub(1).min(nr - 1);
        if let Some(bin) = owner.get(r * nc + c).and_then(|&o| bins.get_mut(o)) {
            bin.push(g);
        }
    }
    let mut out = vec![vec![String::new(); nc]; nr];
    for (k, bin) in bins.iter_mut().enumerate() {
        if !bin.is_empty() {
            out[k / nc][k % nc] = cell_glyph_text(bin, tight, mid_word);
        }
    }
    let ink = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
    let same = t.rows.iter().zip(&out).all(|(a, b)| a.iter().zip(b).all(|(x, y)| ink(&x.text) == ink(y)));
    same.then_some(out)
}

/// A cell's text from its glyphs as pdftext writes it (rows by baseline, a space where the
/// gap is over a fifth of the size, rows joined with a space), but with no space where a row
/// broke inside a word or a number meets hangul across a narrow gap.
fn cell_glyph_text(gl: &mut [&pdftext::Glyph], tight: f32, mid_word: bool) -> String {
    gl.sort_by(|a, b| ((b.y * 10.0).round() as i64).cmp(&((a.y * 10.0).round() as i64)).then(a.x.total_cmp(&b.x)));
    let mut rows: Vec<(f32, Vec<&pdftext::Glyph>)> = Vec::new();
    for g in gl.iter() {
        match rows.last_mut() {
            Some(r) if (r.0 - g.y).abs() < g.size.max(1.0) * 0.4 => r.1.push(g),
            _ => rows.push((g.y, vec![*g])),
        }
    }
    let mut out = String::new();
    let mut last: Option<char> = None;
    for (_, mut r) in rows {
        r.sort_by(|a, b| a.x.total_cmp(&b.x));
        if !out.is_empty() && !out.ends_with(' ') {
            let first = r.iter().map(|g| g.ch).find(|c| !c.is_whitespace());
            let glued = mid_word && last.zip(first).is_some_and(|(a, b)| !a.is_whitespace() && (cjk(a) || cjk(b)));
            if !glued {
                out.push(' ');
            }
        }
        let mut end: Option<(f32, char)> = None;
        for g in &r {
            if let Some((e, a)) = end {
                let gap = g.x - e;
                let number_hangul = (a.is_ascii_digit() && hangul(g.ch)) || (hangul(a) && g.ch.is_ascii_digit());
                if gap > g.size * 0.2 && !out.ends_with(' ') && g.ch != ' ' && !(number_hangul && gap < tight * g.size)
                {
                    out.push(' ');
                }
            }
            if !(g.ch == ' ' && (out.is_empty() || out.ends_with(' '))) {
                out.push(g.ch);
            }
            end = Some((g.x + g.adv, g.ch));
        }
        last = r.last().map(|g| g.ch);
    }
    out
}

/// Whether the file was written by LibreOffice (or OpenOffice), from its `/Info /Producer`:
/// it breaks Korean lines between any two syllables, so a line that ends with no drawn space
/// broke inside a word.
fn breaks_inside_words(pdf: &pdfpages::Doc) -> bool {
    let info = pdf.trailer().get(b"Info").and_then(|o| dict(pdf, o));
    let producer = match info.as_ref().and_then(|d| d.get(b"Producer")).map(|o| pdf.resolve(o)) {
        Some(Obj::Str(s)) => s.clone(),
        _ => return false,
    };
    // PDFDocEncoding or UTF-16BE (every other byte)
    let ascii: Vec<u8> = if producer.starts_with(&[0xFE, 0xFF]) {
        producer[2..].chunks(2).filter_map(|c| (c.len() == 2 && c[0] == 0).then_some(c[1])).collect()
    } else {
        producer
    };
    let has = |w: &[u8]| ascii.windows(w.len()).any(|x| x.eq_ignore_ascii_case(w));
    has(b"LibreOffice") || has(b"OpenOffice")
}

/// Whether the producer draws the space a line broke at: then a line with no space at its end
/// broke inside a word (`기간` + `을` is `기간을`).
fn draws_spaces(pages: &[PageLines]) -> bool {
    let at_end = |p: &PageLines, l: &pdftext::Line| ends(p, l).1 == Some(' ') && l.text.trim_end() != l.text;
    pages.iter().any(|p| p.lines.iter().any(|l| l.dir == 0 && at_end(p, l)))
}

/// Whether a paragraph's text ends a sentence (`.`, `?`, `!`, then closing marks).
fn ends_sentence(t: &str) -> bool {
    let t = t.trim_end_matches(|c: char| c.is_whitespace() || ")]}\"'”’」』".contains(c));
    t.ends_with(['.', '?', '!', '。'])
}

/// Tables cut by a page break are one table: a table that starts a page continues the one
/// that ended the page before, when they have the same number of columns (a header row the
/// word processor repeated is left out). A row the break cut in two (the part on the new page
/// has an empty first cell and text only under cells with text) is one row again. Cell texts
/// are still raw here: a space drawn at the end tells a word break from a syllable break.
fn push_table(out: &mut Vec<Block>, new: Block, continues: bool, mid_word: bool) {
    let Block::Table(new) = new else { return };
    let Some(Block::Table(old)) = out.last_mut().filter(|_| continues) else {
        out.push(Block::Table(new));
        return;
    };
    let cols = |t: &Table| t.rows.first().map_or(0, Vec::len);
    if cols(old) != cols(&new) || cols(old) == 0 {
        out.push(Block::Table(new));
        return;
    }
    let trimmed = |r: Option<&Vec<String>>| r.map(|r| r.iter().map(|c| c.trim().to_string()).collect::<Vec<_>>());
    let repeated = new.rows.len() > 1 && trimmed(old.rows.first()) == trimmed(new.rows.first());
    let mut rows = new.rows.into_iter().skip(usize::from(repeated)).peekable();
    if let (Some(first), Some(last)) = (rows.peek(), old.rows.last_mut()) {
        let empty = |c: &String| c.trim().is_empty();
        let cut = first.first().is_some_and(empty)
            && first.iter().any(|c| !empty(c))
            && first.iter().zip(last.iter()).all(|(n, o)| empty(n) || !empty(o));
        if cut {
            for (o, n) in last.iter_mut().zip(first.iter()) {
                if empty(n) {
                    continue;
                }
                let (a, b) = (o.chars().last(), n.trim_start().chars().next());
                let glued = mid_word
                    && a.zip(b).is_some_and(|(a, b)| !a.is_whitespace() && (cjk(a) || cjk(b)) && !".?!。".contains(a));
                let head = o.trim_end().to_string();
                *o = if glued { head + n.trim_start() } else { head + " " + n.trim_start() };
            }
            rows.next();
        }
    }
    old.rows.extend(rows);
}

/// What is read to its end before the next: a page, or one column of it.
struct Sheet<'a> {
    page: &'a PageLines,
    lines: Vec<&'a pdftext::Line>,
    tables: Vec<&'a pdftext::Table>,
    /// Where its text begins and ends across the page.
    left: f32,
    right: f32,
    /// It takes up where the one before broke off: a new page, the next column.
    goes_on: bool,
}

fn sheets(pages: &[PageLines]) -> Vec<Sheet<'_>> {
    // the text column: from the leftmost to the rightmost line of the document (a last page of
    // short lines has the same margins)
    let edges = |p: &PageLines, l: &pdftext::Line| (l.dir == 0).then(|| (l.bbox.x0, ink_x1(p, l)));
    let widest = |(a, z): (f32, f32), (b, y): (f32, f32)| (a.min(b), z.max(y));
    let none = (f32::INFINITY, f32::NEG_INFINITY);
    let (left, right) = pages.iter().flat_map(|p| p.read().filter_map(move |l| edges(p, l))).fold(none, widest);
    // a document of short lines never reaches its right margin: take it as wide as the left
    // one (when the text is on the left half of the page)
    let page_width = pages.iter().map(|p| p.width).fold(0.0f32, f32::max);
    let right = if left.is_finite() && left < page_width / 2.0 { right.max(page_width - left) } else { right };
    let mut out = Vec::new();
    for page in pages {
        let holds = |q: &pdftext::Part, t: &pdftext::Table| q.lines.iter().any(|l| inside(&l.bbox, &t.bbox));
        let home = |t| page.parts.iter().position(|q| holds(q, t)).unwrap_or(0);
        let homes: Vec<usize> = page.tables.iter().map(home).collect();
        let column = |q: &pdftext::Part| q.lines.iter().filter_map(|l| edges(page, l)).fold(none, widest);
        // columns are as wide as the widest beside them: the last one may be of short lines
        let columns = page.parts.iter().filter(|q| q.column).map(column);
        let width = columns.map(|(a, z)| z - a).fold(0.0f32, f32::max);
        for (i, q) in page.parts.iter().enumerate() {
            let (left, right) = if q.column { (column(q).0, column(q).0 + width) } else { (left, right) };
            let here = |h: &usize| *h == i;
            let elsewhere =
                |l: &pdftext::Line| page.tables.iter().zip(&homes).any(|(t, h)| !here(h) && inside(&l.bbox, &t.bbox));
            out.push(Sheet {
                page,
                lines: q.lines.iter().filter(|l| !elsewhere(l)).collect(),
                tables: page.tables.iter().zip(&homes).filter(|(_, h)| here(h)).map(|(t, _)| t).collect(),
                left,
                right,
                goes_on: i == 0 || (q.column && page.parts[i - 1].column),
            });
        }
    }
    out
}

/// The line before, as paragraphs are made.
#[derive(Clone, Copy)]
struct Prev {
    /// Its box, ending where its ink ends.
    bbox: BBox,
    size: f32,
    /// The sheet it is on, and that one's margins.
    sheet: usize,
    left: f32,
    right: f32,
    /// Its last glyph (a drawn space included).
    last: Option<char>,
    /// The advance of a space drawn at its end.
    space: Option<f32>,
}

fn paragraphs(pages: &[PageLines], drawn_spaces: bool) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut cur: Option<(String, usize)> = None; // text, lines in it
    let flush = |out: &mut Vec<Block>, cur: &mut Option<(String, usize)>| {
        if let Some((t, _)) = cur.take() {
            if !t.trim().is_empty() {
                out.push(Block::Para(Para { text: t, ..Para::default() }));
            }
        }
    };
    let mut prev: Option<Prev> = None;
    let tight = tight_gap(pages);
    let sheets = sheets(pages);
    // the distance between two lines of one paragraph: a low one among the distances between
    // lines in a row of one size, outside tables (most may be between paragraphs)
    let mut pitches: Vec<f32> = Vec::new();
    for s in &sheets {
        let body: Vec<&&pdftext::Line> =
            s.lines.iter().filter(|l| l.dir == 0 && !s.tables.iter().any(|t| inside(&l.bbox, &t.bbox))).collect();
        for w in body.windows(2) {
            let (size, d) = (w[0].size.max(1.0), w[0].bbox.y0 - w[1].bbox.y0);
            if (w[1].size - w[0].size).abs() <= 0.15 * size && d > 0.5 * size && d < 3.0 * size {
                pitches.push(d);
            }
        }
    }
    pitches.sort_by(f32::total_cmp);
    let pitch = pitches.get(pitches.len() / 10).copied();
    // the last block came from the end of the sheet before (a table there may go on here)
    let mut sheet_end_table = false;
    for (si, s) in sheets.iter().enumerate() {
        let p = s.page;
        let mut done = vec![false; s.tables.len()];
        // nothing of this sheet out yet
        let mut fresh = true;
        let continued = sheet_end_table && s.goes_on;
        let table = |out: &mut Vec<Block>, cur: &mut Option<(String, usize)>, t: &pdftext::Table, fresh: &mut bool| {
            flush(out, cur);
            push_table(out, table_block(p, t, tight, drawn_spaces), *fresh && continued, drawn_spaces);
            *fresh = false;
        };
        for l in &s.lines {
            if let Some(k) = s.tables.iter().position(|t| inside(&l.bbox, &t.bbox)) {
                if !done[k] {
                    table(&mut out, &mut cur, s.tables[k], &mut fresh);
                    done[k] = true;
                }
                prev = None;
                continue;
            }
            // tables above this line that held no text line come first
            for (k, t) in s.tables.iter().enumerate() {
                if !done[k] && t.bbox.y0 >= l.bbox.y1 {
                    table(&mut out, &mut cur, t, &mut fresh);
                    done[k] = true;
                }
            }
            let text = line_text(p, l, tight);
            let text = text.trim();
            if text.is_empty() {
                continue;
            }
            let joins = match (&cur, prev) {
                (Some(c), Some(Prev { bbox: pb, size: ps, space: pl, right, .. })) if l.dir == 0 => {
                    let size = ps.max(l.size);
                    let same_size = (l.size - ps).abs() <= 0.15 * ps.max(1.0);
                    let would_fit = if drawn_spaces {
                        // lines break between any two syllables: the first syllable (or number,
                        // or Latin word) would have fit, after the space the line broke at
                        // (a number next to hangul keeps a fifth of the size apart)
                        let (a, b) = (prev.and_then(|p| p.last), ends(p, l).0);
                        let apart = a.zip(b).is_some_and(|(a, b)| {
                            (a.is_ascii_alphanumeric() && hangul(b)) || (hangul(a) && b.is_ascii_alphanumeric())
                        });
                        let unit = first_chunk(p, l) + if apart { 0.2 * size } else { 0.0 };
                        pb.x1 + pl.unwrap_or(0.0) + unit <= right - 0.05 * size
                    } else {
                        pb.x1 + 0.3 * size + first_word(p, l) <= right + 0.5 * size
                    };
                    let gap_ok = if prev.is_some_and(|p| p.sheet == si) {
                        let d = pb.y0 - l.bbox.y0;
                        match pitch {
                            Some(m) if m <= 1.9 * size => d > 0.0 && d <= m * 1.35 + 1.0,
                            // every distance measured may be between paragraphs (a document of
                            // one-line paragraphs): a full stop ends the paragraph
                            Some(m) => d > 0.0 && d <= m * 1.35 + 1.0 && !ends_sentence(&c.0),
                            None => d > 0.0 && d <= 2.0 * size,
                        }
                    } else {
                        // over a page or column break the gap says nothing: a paragraph goes
                        // on unless the page ended with a full stop
                        !ends_sentence(&c.0)
                    };
                    let flush_left = prev.is_some_and(|p| pb.x0 <= p.left + 0.5 * size);
                    let indented = c.1 >= 2 && l.bbox.x0 > s.left + 0.8 * size && flush_left;
                    same_size && !would_fit && gap_ok && !indented && !starts_item(text)
                }
                _ => false,
            };
            if joins {
                // the line broke with no space drawn, next to hangul (`기간` + `을`, `누리디자인`
                // + `(이하`)
                let (a, b) = (prev.and_then(|p| p.last), ends(p, l).0);
                let glued = drawn_spaces
                    && a.zip(b).is_some_and(|(a, b)| {
                        !a.is_whitespace() && !b.is_whitespace() && (cjk(a) || cjk(b)) && !".?!。".contains(a)
                    });
                if let Some(c) = cur.as_mut() {
                    if !glued {
                        c.0.push(' ');
                    }
                    c.0.push_str(text);
                    c.1 += 1;
                }
            } else {
                flush(&mut out, &mut cur);
                cur = Some((text.to_string(), 1));
            }
            fresh = false;
            prev = (l.dir == 0).then(|| Prev {
                bbox: BBox { x1: ink_x1(p, l), ..l.bbox },
                size: l.size,
                sheet: si,
                left: s.left,
                right: s.right,
                last: ends(p, l).1,
                space: trailing_space(p, l),
            });
        }
        let mut last_table = false;
        for (k, t) in s.tables.iter().enumerate() {
            if !done[k] {
                table(&mut out, &mut cur, t, &mut fresh);
                prev = None;
                last_table = true;
            }
        }
        // a table whose lines were the last on the sheet also ends it
        if !last_table {
            last_table = matches!(out.last(), Some(Block::Table(_))) && cur.is_none() && prev.is_none() && !fresh;
        }
        sheet_end_table = last_table;
    }
    flush(&mut out, &mut cur);
    for b in &mut out {
        if let Block::Table(t) = b {
            for c in t.rows.iter_mut().flatten() {
                *c = cell_text(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(rows: &[&[&str]]) -> Block {
        Block::Table(Table { rows: rows.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect() })
    }

    #[test]
    fn tables_cut_by_a_page_break() {
        // a repeated header row is left out, a row cut in two is one again
        let mut out = vec![table(&[&["회차", "시기", "금액"], &["1차", "2026년 12월 24일 ", "100원"]])];
        push_table(
            &mut out,
            table(&[&["회차", "시기", "금액"], &["", "이내", ""], &["2차", "검수 후", "200원"]]),
            true,
            true,
        );
        assert_eq!(
            out,
            vec![table(&[
                &["회차", "시기", "금액"],
                &["1차", "2026년 12월 24일 이내", "100원"],
                &["2차", "검수 후", "200원"]
            ])]
        );
        // a syllable break in a cut row (no space drawn) joins with no space
        let mut out = vec![table(&[&["a", "b"], &["1차", "계약 체결 후 7일 이"]])];
        push_table(&mut out, table(&[&["", "내"]]), true, true);
        assert_eq!(out, vec![table(&[&["a", "b"], &["1차", "계약 체결 후 7일 이내"]])]);
        // a new row with its first cell filled, another column count, or no continuation
        let mut out = vec![table(&[&["a", "b"], &["1", "2"]])];
        push_table(&mut out, table(&[&["3", "4"]]), true, true);
        push_table(&mut out, table(&[&["x", "y", "z"]]), true, true);
        push_table(&mut out, table(&[&["5", "6"]]), false, true);
        assert_eq!(
            out,
            vec![table(&[&["a", "b"], &["1", "2"], &["3", "4"]]), table(&[&["x", "y", "z"]]), table(&[&["5", "6"]])]
        );
    }

    #[test]
    fn sentences_and_items() {
        assert!(ends_sentence("지급한다."));
        assert!(ends_sentence("“지급한다.”"));
        assert!(!ends_sentence("2026년 7월 일정"));
        assert!(starts_item("1. 계약 금액"));
        assert!(starts_item("제5조(대금 지급)"));
        assert!(!starts_item("2026년 1월 5일부터"));
    }
}
