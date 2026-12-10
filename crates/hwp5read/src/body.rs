//! File header checks, section streams, and the paragraph tree → blocks.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::docinfo::{self, DocInfo};
use crate::rec::{self, Rec, u16at, u32at, wstr};
use crate::{
    Align, Block, Cell, Document, Error, HeaderFooter, Image, MarginKind, Note, NoteKind, Options, Pages, Para, Run,
    Side, Table, Warning, blocks_text, inflate, num,
};

const SIGNATURE: &[u8] = b"HWP Document File";
const MAX_LABEL: usize = 64;
/// Nesting limit whatever the options say, so recursion stays within a small stack.
const MAX_DEPTH: usize = 64;

const SECD: u32 = rec::id(b"secd");
const COLD: u32 = rec::id(b"cold");
const TBL: u32 = rec::id(b"tbl ");
const GSO: u32 = rec::id(b"gso ");
const EQED: u32 = rec::id(b"eqed");
const HEAD: u32 = rec::id(b"head");
const FOOT: u32 = rec::id(b"foot");
const FN: u32 = rec::id(b"fn  ");
const EN: u32 = rec::id(b"en  ");
const ATNO: u32 = rec::id(b"atno");
const NWNO: u32 = rec::id(b"nwno");
const PGHD: u32 = rec::id(b"pghd");
const PGCT: u32 = rec::id(b"pgct");
const PGNP: u32 = rec::id(b"pgnp");
const IDXM: u32 = rec::id(b"idxm");
const BOKM: u32 = rec::id(b"bokm");
const TCPS: u32 = rec::id(b"tcps");
const TDUT: u32 = rec::id(b"tdut");
const TCMT: u32 = rec::id(b"tcmt");
const FORM: u32 = rec::id(b"form");

pub fn read<'a>(streams: &dyn Fn(&str) -> Option<&'a [u8]>, opts: &Options) -> Result<Document, Error> {
    let fh = streams("FileHeader").ok_or(Error::NotHwp)?;
    if fh.len() < 40 || !fh.starts_with(SIGNATURE) {
        return Err(Error::NotHwp);
    }
    let ver = u32at(fh, 32);
    let prop = u32at(fh, 36);
    // bit 1 password, bit 2 distribution, bit 4 DRM, bit 8 certificate encryption,
    // bit 10 certificate DRM.
    if prop & (1 << 1) != 0 || prop & (1 << 8) != 0 {
        return Err(Error::Encrypted);
    }
    if prop & (1 << 2) != 0 {
        return Err(Error::Distribution);
    }
    if prop & (1 << 4) != 0 || prop & (1 << 10) != 0 {
        return Err(Error::Drm);
    }
    let compressed = prop & 1 != 0;
    let mut doc = Document::default();
    doc.info.version = [(ver >> 24) as u8, (ver >> 16) as u8, (ver >> 8) as u8, ver as u8];
    doc.info.compressed = compressed;

    let mut budget = opts.max_total;
    let mut load = |name: &str, raw: &[u8]| -> Result<(Vec<u8>, bool), Error> {
        if !compressed {
            if raw.len() > opts.max_stream || raw.len() > budget {
                return Err(Error::TooLarge);
            }
            budget -= raw.len();
            return Ok((raw.to_vec(), false));
        }
        let cap = opts.max_stream.min(budget);
        let mut out = Vec::new();
        let r = inflate::inflate_into(raw, &mut out, cap);
        budget -= out.len().min(budget);
        match r {
            Ok(_) => Ok((out, false)),
            // A stream cut short keeps what decoded; the caller reports it.
            Err(inflate::InflateError::Truncated) if !out.is_empty() => Ok((out, true)),
            Err(inflate::InflateError::TooLarge) => Err(Error::TooLarge),
            Err(why) => Err(Error::Inflate { stream: name.into(), why }),
        }
    };

    let di_raw = streams("DocInfo").ok_or(Error::Missing("DocInfo"))?;
    let (di_bytes, di_cut) = load("DocInfo", di_raw)?;
    let (di, di_damaged) = docinfo::parse(&di_bytes);
    doc.info.bin_data =
        di.bin.iter().enumerate().map(|(k, b)| ((k + 1).min(u16::MAX as usize) as u16, b.name())).collect();

    let mut cx = Cx::new(&di, opts);
    if di_cut || di_damaged {
        cx.warn("damaged", 1);
    }
    let mut k = 0usize;
    loop {
        let name = alloc::format!("BodyText/Section{k}");
        let Some(raw) = streams(&name) else {
            if k < di.section_count as usize {
                cx.warn("missing_section", 1);
                k += 1;
                if k < di.section_count as usize {
                    continue;
                }
            }
            break;
        };
        let (bytes, cut) = load(&name, raw)?;
        let (recs, rec_cut) = rec::parse(&bytes);
        if cut || rec_cut {
            cx.warn("damaged", 1);
        }
        let s = Sec { d: &bytes, r: &recs };
        let mut i = 0usize;
        while i < recs.len() {
            let before = i;
            let level = recs[i].level;
            let blocks = cx.paras(&s, &mut i, level, recs.len(), 0);
            doc.blocks.extend(blocks);
            if i == before {
                i += 1;
            }
        }
        doc.info.sections += 1;
        k += 1;
        if k > 4096 {
            break;
        }
    }
    if doc.info.sections == 0 {
        return Err(Error::Missing("BodyText/Section0"));
    }
    doc.stats = cx.stats;
    doc.warnings = cx.finish();
    Ok(doc)
}

struct Sec<'s> {
    d: &'s [u8],
    r: &'s [Rec],
}

impl<'s> Sec<'s> {
    fn data(&self, i: usize) -> &'s [u8] {
        let r = self.r[i];
        &self.d[r.start..r.end]
    }
}

#[derive(Clone, Copy, Default)]
struct NoteShape {
    shape: u8,
    prefix: u16,
    suffix: u16,
}

struct Cx<'d> {
    di: &'d DocInfo,
    opts: &'d Options,
    max_depth: usize,
    stats: crate::Stats,
    warn: BTreeMap<&'static str, usize>,
    unknown: BTreeMap<u32, usize>,
    outline_id: u16,
    outline: BTreeMap<usize, [u32; 7]>,
    numbers: BTreeMap<usize, [u32; 7]>,
    footnote: u32,
    endnote: u32,
    note_shapes: [NoteShape; 2],
    pua_kept: usize,
    pua_mapped: usize,
}

/// A paragraph being built: text, runs, and the character shape of the last run.
#[derive(Default)]
struct Builder {
    text: String,
    runs: Vec<Run>,
    shape: Option<u32>,
}

impl<'d> Cx<'d> {
    fn new(di: &'d DocInfo, opts: &'d Options) -> Self {
        Cx {
            di,
            opts,
            max_depth: opts.max_depth.min(MAX_DEPTH),
            stats: Default::default(),
            warn: BTreeMap::new(),
            unknown: BTreeMap::new(),
            outline_id: 1,
            outline: BTreeMap::new(),
            numbers: BTreeMap::new(),
            footnote: di.start_footnote as u32,
            endnote: di.start_endnote as u32,
            note_shapes: [NoteShape { shape: 0, prefix: 0, suffix: b')' as u16 }; 2],
            pua_kept: 0,
            pua_mapped: 0,
        }
    }

    fn warn(&mut self, code: &'static str, n: usize) {
        *self.warn.entry(code).or_insert(0) += n;
    }

    fn finish(self) -> Vec<Warning> {
        use alloc::format;
        let mut out = Vec::new();
        if self.pua_kept > 0 {
            out.push(Warning {
                code: "pua",
                count: self.pua_kept,
                message: format!(
                    "한글 전용 영역 글자(대개 옛한글) {}개를 그대로 두었습니다. 다른 프로그램에서는 빈 네모 등으로 보일 수 있습니다.",
                    self.pua_kept
                ),
            });
        }
        if self.pua_mapped > 0 {
            out.push(Warning {
                code: "pua_mapped",
                count: self.pua_mapped,
                message: format!("옛한글 {}자를 넣어 주신 표로 첫가끝 자모로 바꾸었습니다.", self.pua_mapped),
            });
        }
        for (code, n) in self.warn {
            let message = match code {
                "equation" => format!("수식 {n}개는 글자로 옮기지 않았습니다."),
                "ole" => format!("OLE 개체(다른 프로그램 내용) {n}개는 옮기지 않았습니다."),
                "chart" => format!("차트 {n}개는 옮기지 않았습니다."),
                "text_art" => format!("글맵시 {n}개는 옮기지 않았습니다."),
                "hidden_comment" => format!("숨은 설명 {n}개는 옮기지 않았습니다."),
                "form" => format!("양식 개체(입력 칸·단추) {n}개는 옮기지 않았습니다."),
                "missing_section" => format!("본문 구역 {n}개가 파일에 없습니다."),
                "damaged" => "파일 일부가 손상되어 읽을 수 있는 데까지만 읽었습니다.".into(),
                "deep_nesting" => format!("너무 깊게 겹친 표·글상자 {n}개는 건너뛰었습니다."),
                "big_table" => {
                    format!("칸 배치가 비정상적으로 큰 표 {n}개는 칸을 차례대로만 옮겼습니다.")
                }
                _ => format!("{code} {n}"),
            };
            out.push(Warning { code, count: n, message });
        }
        if !self.unknown.is_empty() {
            let total: usize = self.unknown.values().sum();
            let mut ids = String::new();
            for (k, (id, n)) in self.unknown.iter().enumerate() {
                if k > 0 {
                    ids.push_str(", ");
                }
                let b = id.to_be_bytes();
                for c in b {
                    ids.push(if c.is_ascii_graphic() || c == b' ' { c as char } else { '?' });
                }
                ids.push_str(&format!(" ×{n}"));
            }
            out.push(Warning {
                code: "unknown_control",
                count: total,
                message: format!("알 수 없는 개체 {total}개를 건너뛰었습니다 ({ids})."),
            });
        }
        out
    }

    /// Consecutive paragraphs at `level`, starting at `*i`, not past `end`.
    fn paras(&mut self, s: &Sec, i: &mut usize, level: u16, end: usize, depth: usize) -> Vec<Block> {
        let mut out = Vec::new();
        while *i < end && s.r[*i].level == level && s.r[*i].tag == rec::PARA_HEADER {
            let head = *i;
            *i += 1;
            let start = *i;
            while *i < end && s.r[*i].level > level {
                *i += 1;
            }
            self.paragraph(s, head, start..*i, depth, &mut out);
        }
        out
    }

    fn paragraph(&mut self, s: &Sec, head: usize, kids: Range<usize>, depth: usize, out: &mut Vec<Block>) {
        let level = s.r[head].level;
        let h = s.data(head);
        let ps_id = u16at(h, 8) as usize;
        let style_id = h.get(10).copied().unwrap_or(0) as usize;
        let ps = self.di.para_shapes.get(ps_id).copied().unwrap_or_default();

        // Direct children: text, character shapes, controls (with their subtrees).
        let mut text: &[u8] = &[];
        let mut shapes: Vec<(u32, u32)> = Vec::new();
        let mut ctrls: Vec<(u32, usize, Range<usize>)> = Vec::new();
        let mut j = kids.start;
        while j < kids.end {
            let r = s.r[j];
            if r.level != level + 1 {
                j += 1;
                continue;
            }
            match r.tag {
                rec::PARA_TEXT => text = s.data(j),
                rec::PARA_CHAR_SHAPE => {
                    let d = s.data(j);
                    shapes = (0..d.len() / 8).map(|k| (u32at(d, 8 * k), u32at(d, 8 * k + 4))).collect();
                }
                rec::CTRL_HEADER => {
                    let mut e = j + 1;
                    while e < kids.end && s.r[e].level > level + 1 {
                        e += 1;
                    }
                    ctrls.push((u32at(s.data(j), 0), j, j + 1..e));
                    j = e;
                    continue;
                }
                _ => {}
            }
            j += 1;
        }
        // The section definition sets the outline numbering before this paragraph's label.
        for &(id, at, ref sub) in &ctrls {
            if id == SECD {
                self.section_def(s, at, sub.clone());
            }
        }

        let label = self.label(&ps);
        let style_level = if ps.head() == 1 { ps.level() as u8 + 1 } else { 0 };
        let align = match ps.align() {
            1 => Align::Left,
            2 => Align::Right,
            3 => Align::Center,
            4 => Align::Distribute,
            5 => Align::Divide,
            _ => Align::Justify,
        };
        let style = self.di.styles.get(style_id).map(|st| st.name.clone()).unwrap_or_default();
        let mk = |b: Builder, label: &mut Option<String>| -> Block {
            Block::Para(Para {
                style_level,
                list_label: label.take().unwrap_or_default(),
                text: b.text,
                runs: b.runs,
                align,
                style: style.clone(),
            })
        };

        let mut label = Some(label);
        let mut cur = Builder::default();
        let mut split = false;
        let mut notes: Vec<Block> = Vec::new();
        // Controls appear in the text in the order of their CTRL_HEADER records; a
        // queue per id finds the next one in amortised constant time even when the
        // text and the records disagree.
        let mut queues: BTreeMap<u32, VecDeque<usize>> = BTreeMap::new();
        for (k, c) in ctrls.iter().enumerate() {
            queues.entry(c.0).or_default().push_back(k);
        }
        let mut next_ctrl = 0usize;
        let mut shape_at = 0usize;
        let n = text.len() / 2;
        let unit = |k: usize| u16at(text, 2 * k);
        let mut pos = 0usize;
        while pos < n {
            while shape_at + 1 < shapes.len() && shapes[shape_at + 1].0 as usize <= pos {
                shape_at += 1;
            }
            let shape = shapes.get(shape_at).map(|x| x.1).unwrap_or(0);
            let u = unit(pos);
            match u {
                0xD800..=0xDBFF if pos + 1 < n && (0xDC00..=0xDFFF).contains(&unit(pos + 1)) => {
                    let c = 0x10000 + (((u as u32) - 0xD800) << 10) + (unit(pos + 1) as u32 - 0xDC00);
                    self.push_char(&mut cur, char::from_u32(c).unwrap_or('\u{FFFD}'), shape);
                    pos += 2;
                }
                32.. => {
                    let c = char::from_u32(u as u32).unwrap_or('\u{FFFD}');
                    self.push_char(&mut cur, c, shape);
                    pos += 1;
                }
                4..=9 | 19 | 20 => {
                    if u == 9 {
                        self.push_char(&mut cur, '\t', shape);
                    }
                    pos += 8;
                }
                1..=3 | 11 | 12 | 14..=18 | 21..=23 => {
                    let id = (unit(pos + 1) as u32) | ((unit(pos + 2) as u32) << 16);
                    pos += 8;
                    let found = queues.get_mut(&id).and_then(|q| {
                        while q.front().is_some_and(|&k| k < next_ctrl) {
                            q.pop_front();
                        }
                        q.pop_front()
                    });
                    let Some(ci) = found else {
                        continue;
                    };
                    next_ctrl = ci + 1;
                    let (_, at, sub) = (ctrls[ci].0, ctrls[ci].1, ctrls[ci].2.clone());
                    match id {
                        SECD | COLD | PGHD | PGCT | PGNP | IDXM | BOKM => {}
                        TBL | GSO | HEAD | FOOT => {
                            if depth >= self.max_depth {
                                self.warn("deep_nesting", 1);
                                continue;
                            }
                            let mut made: Vec<Block> = Vec::new();
                            match id {
                                TBL => {
                                    let t = self.table(s, at, sub, depth + 1);
                                    made.push(Block::Table(t));
                                }
                                GSO => self.gso(s, at, sub, depth + 1, &mut made),
                                _ => {
                                    let d = s.data(at);
                                    let pages = match u32at(d, 4) & 3 {
                                        1 => Pages::Even,
                                        2 => Pages::Odd,
                                        _ => Pages::Both,
                                    };
                                    let kind = if id == HEAD { MarginKind::Header } else { MarginKind::Footer };
                                    let mut blocks = Vec::new();
                                    self.walk(s, sub, depth + 1, &mut blocks);
                                    self.stats.headers_footers += 1;
                                    made.push(Block::HeaderFooter(HeaderFooter { kind, pages, blocks }));
                                }
                            }
                            // A drawing with no picture or text (a line, a shape) leaves the paragraph whole.
                            if made.is_empty() {
                                continue;
                            }
                            split = true;
                            if !cur.text.trim().is_empty() {
                                out.push(mk(core::mem::take(&mut cur), &mut label));
                                self.stats.paragraphs += 1;
                            } else {
                                cur = Builder::default();
                            }
                            out.extend(made);
                        }
                        FN | EN => {
                            if depth >= self.max_depth {
                                self.warn("deep_nesting", 1);
                                continue;
                            }
                            let (kind, k) = if id == FN { (NoteKind::Footnote, 0) } else { (NoteKind::Endnote, 1) };
                            let counter = if id == FN { self.footnote } else { self.endnote };
                            let ns = self.note_shapes[k];
                            let mut label = String::new();
                            push_deco(&mut label, ns.prefix);
                            num::format(&mut label, counter, ns.shape);
                            push_deco(&mut label, ns.suffix);
                            if id == FN {
                                self.footnote = self.footnote.saturating_add(1);
                            } else {
                                self.endnote = self.endnote.saturating_add(1);
                            }
                            let mut blocks = Vec::new();
                            self.walk(s, sub, depth + 1, &mut blocks);
                            self.stats.notes += 1;
                            let text = blocks_text(&blocks);
                            notes.push(Block::Note(Note { kind, label, text, blocks }));
                        }
                        ATNO => {
                            let d = s.data(at);
                            let p = u32at(d, 4);
                            // 0 page, 1 footnote, 2 endnote: drawn by layout or by the note label.
                            if (p & 0xF) >= 3 {
                                let mut t = String::new();
                                push_deco(&mut t, u16at(d, 12));
                                num::format(&mut t, u16at(d, 8) as u32, ((p >> 4) & 0xFF) as u8);
                                push_deco(&mut t, u16at(d, 14));
                                for c in t.chars() {
                                    self.push_char(&mut cur, c, shape);
                                }
                            }
                        }
                        NWNO => {
                            let d = s.data(at);
                            let v = u16at(d, 8) as u32;
                            match u32at(d, 4) & 0xF {
                                1 => self.footnote = v,
                                2 => self.endnote = v,
                                _ => {}
                            }
                        }
                        TDUT | TCPS => {
                            // 덧말: the main text; 글자 겹침: the overlapping characters.
                            let (t, _) = wstr(s.data(at), 4);
                            for c in t.chars().filter(|c| !c.is_control()) {
                                self.push_char(&mut cur, c, shape);
                            }
                        }
                        EQED => {
                            self.warn("equation", 1);
                            self.stats.skipped += 1;
                        }
                        TCMT => {
                            self.warn("hidden_comment", 1);
                            self.stats.skipped += 1;
                        }
                        FORM => {
                            self.warn("form", 1);
                            self.stats.skipped += 1;
                        }
                        _ if (id >> 24) as u8 == b'%' => {} // field start (hyperlink, 누름틀, …)
                        _ => *self.unknown.entry(id).or_insert(0) += 1,
                    }
                }
                10 => {
                    self.push_char(&mut cur, '\n', shape);
                    pos += 1;
                }
                24 => {
                    self.push_char(&mut cur, '-', shape);
                    pos += 1;
                }
                30 | 31 => {
                    self.push_char(&mut cur, ' ', shape);
                    pos += 1;
                }
                _ => pos += 1, // 13 paragraph end, reserved one-unit controls
            }
        }
        if !split || !cur.text.trim().is_empty() {
            out.push(mk(cur, &mut label));
            self.stats.paragraphs += 1;
        }
        out.extend(notes);
    }

    fn push_char(&mut self, b: &mut Builder, c: char, shape: u32) {
        let mut buf = [0u8; 4];
        let mapped: Option<&str> = if ('\u{E000}'..='\u{F8FF}').contains(&c) {
            match self.opts.pua.as_ref().and_then(|t| t.get(c)) {
                Some(s) => {
                    self.pua_mapped += 1;
                    Some(s)
                }
                None => {
                    self.pua_kept += 1;
                    None
                }
            }
        } else {
            None
        };
        let s: &str = match mapped {
            Some(s) => s,
            None => c.encode_utf8(&mut buf),
        };
        if b.shape != Some(shape) || b.runs.is_empty() {
            b.shape = Some(shape);
            b.runs.push(self.run(shape));
        }
        b.text.push_str(s);
        if let Some(r) = b.runs.last_mut() {
            r.text.push_str(s);
        }
    }

    fn run(&self, shape: u32) -> Run {
        let Some(cs) = self.di.char_shapes.get(shape as usize) else {
            return Run::default();
        };
        let p = cs.prop;
        Run {
            text: String::new(),
            italic: p & 1 != 0,
            bold: p & 2 != 0,
            underline: underline(p),
            superscript: p & (1 << 15) != 0,
            subscript: p & (1 << 16) != 0,
            strike: strike(p),
            size: cs.size.max(0) as u32,
            font: self.di.hangul_fonts.get(cs.font as usize).cloned().unwrap_or_default(),
        }
    }

    /// Number or bullet 한글 draws before a paragraph of this shape, counting it.
    fn label(&mut self, ps: &docinfo::ParaShape) -> String {
        let (id, outline) = match ps.head() {
            1 => (self.outline_id, true),
            2 => (ps.numbering_id, false),
            3 => {
                let c = (ps.numbering_id as usize).checked_sub(1).and_then(|k| self.di.bullets.get(k));
                return c.map(|c| String::from(*c)).unwrap_or_default();
            }
            _ => return String::new(),
        };
        let Some(idx) = (id as usize).checked_sub(1) else {
            return String::new();
        };
        let Some(nb) = self.di.numberings.get(idx) else {
            return String::new();
        };
        let lvl = ps.level().min(6);
        let map = if outline { &mut self.outline } else { &mut self.numbers };
        let c = map.entry(idx).or_insert([0; 7]);
        let start = |k: usize| nb.levels.get(k).map(|l| l.start).unwrap_or(1);
        c[lvl] = if c[lvl] == 0 { start(lvl) } else { c[lvl].saturating_add(1) };
        for d in c.iter_mut().skip(lvl + 1) {
            *d = 0;
        }
        let mut counters = [0u32; 7];
        let mut shapes = [0u8; 7];
        for k in 0..7 {
            counters[k] = if c[k] == 0 { start(k) } else { c[k] };
            shapes[k] = nb.levels.get(k).map(|l| l.shape).unwrap_or(0);
        }
        let fmt = nb.levels.get(lvl).map(|l| l.format.as_str()).unwrap_or("");
        let fmt: String = fmt.chars().take(MAX_LABEL).collect();
        let mut s = num::expand(&fmt, &counters, &shapes);
        if s.chars().count() > MAX_LABEL {
            s = s.chars().take(MAX_LABEL).collect();
        }
        s
    }

    fn section_def(&mut self, s: &Sec, at: usize, sub: Range<usize>) {
        let d = s.data(at);
        let id = u16at(d, 18);
        if id != 0 {
            self.outline_id = id;
        }
        // FOOTNOTE_SHAPE children: the first for footnotes, the second for endnotes.
        let mut k = 0usize;
        for j in sub {
            if s.r[j].tag == 74 && s.r[j].level == s.r[at].level + 1 && k < 2 {
                let f = s.data(j);
                let p = u32at(f, 0);
                self.note_shapes[k] = NoteShape { shape: p as u8, prefix: u16at(f, 6), suffix: u16at(f, 8) };
                // Bits 8-9: 0 continue from the previous section, 1 restart here, 2 per page.
                if (p >> 8) & 3 == 1 {
                    let start = (u16at(f, 10) as u32).max(1);
                    if k == 0 {
                        self.footnote = start;
                    } else {
                        self.endnote = start;
                    }
                }
                k += 1;
            }
        }
    }

    /// Lists (paragraphs after a LIST_HEADER), pictures and skipped objects inside
    /// a control's subtree, in order.
    fn walk(&mut self, s: &Sec, sub: Range<usize>, depth: usize, out: &mut Vec<Block>) {
        let mut k = sub.start;
        while k < sub.end {
            let r = s.r[k];
            match r.tag {
                rec::LIST_HEADER => {
                    let mut i = k + 1;
                    let blocks = self.paras(s, &mut i, r.level, sub.end, depth);
                    out.extend(blocks);
                    k = i;
                }
                rec::PARA_HEADER => {
                    let mut i = k;
                    let blocks = self.paras(s, &mut i, r.level, sub.end, depth);
                    out.extend(blocks);
                    k = i.max(k + 1);
                }
                rec::SHAPE_COMPONENT_PICTURE => {
                    let d = s.data(k);
                    let bin_id = u16at(d, 71);
                    let item = (bin_id as usize).checked_sub(1).and_then(|x| self.di.bin.get(x));
                    out.push(Block::Image(Image {
                        bin_id,
                        name: item.map(|b| b.name()).unwrap_or_default(),
                        linked: item.is_some_and(|b| b.kind == 0),
                        ..Default::default()
                    }));
                    self.stats.images += 1;
                    k += 1;
                }
                rec::SHAPE_COMPONENT_OLE => {
                    self.warn("ole", 1);
                    self.stats.skipped += 1;
                    k += 1;
                }
                rec::CHART_DATA => {
                    self.warn("chart", 1);
                    self.stats.skipped += 1;
                    k += 1;
                }
                rec::SHAPE_COMPONENT_TEXTART => {
                    self.warn("text_art", 1);
                    self.stats.skipped += 1;
                    k += 1;
                }
                _ => k += 1,
            }
        }
    }

    /// Drawing object: pictures, text boxes (글상자), groups of them.
    fn gso(&mut self, s: &Sec, at: usize, sub: Range<usize>, depth: usize, out: &mut Vec<Block>) {
        let d = s.data(at);
        let (w, h) = (u32at(d, 16), u32at(d, 20));
        let alt = wstr(d, 44).0;
        let start = out.len();
        let base = s.r[at].level + 1;
        if sub.clone().any(|j| s.r[j].tag == rec::LIST_HEADER && s.r[j].level > base) {
            self.stats.text_boxes += 1;
        }
        self.walk(s, sub, depth, out);
        // A lone picture takes the object's size and description.
        let imgs: Vec<usize> = (start..out.len()).filter(|&k| matches!(out[k], Block::Image(_))).collect();
        if imgs.len() == 1 {
            if let Block::Image(im) = &mut out[imgs[0]] {
                im.width = w;
                im.height = h;
                im.alt = alt;
            }
        }
    }

    fn table(&mut self, s: &Sec, at: usize, sub: Range<usize>, depth: usize) -> Table {
        let base = s.r[at].level + 1;
        let mut t = Table::default();
        let (mut n_rows, mut n_cols) = (0usize, 0usize);
        let mut seen_table = false;
        let mut k = sub.start;
        while k < sub.end {
            let r = s.r[k];
            if r.level != base {
                k += 1;
                continue;
            }
            match r.tag {
                rec::TABLE => {
                    let d = s.data(k);
                    n_rows = u16at(d, 4) as usize;
                    n_cols = u16at(d, 6) as usize;
                    seen_table = true;
                    k += 1;
                }
                rec::LIST_HEADER => {
                    let d = s.data(k);
                    let mut i = k + 1;
                    let blocks = self.paras(s, &mut i, base, sub.end, depth);
                    if !seen_table {
                        t.caption_side = match u32at(d, 8) & 3 {
                            0 => Side::Left,
                            1 => Side::Right,
                            2 => Side::Top,
                            _ => Side::Bottom,
                        };
                        t.caption.extend(blocks);
                    } else {
                        t.cells.push(Cell {
                            col: u16at(d, 8),
                            row: u16at(d, 10),
                            col_span: u16at(d, 12).max(1),
                            row_span: u16at(d, 14).max(1),
                            blocks,
                        });
                    }
                    k = i.max(k + 1);
                }
                _ => k += 1,
            }
        }
        self.stats.tables += 1;
        // Grid of cell texts. Spans are clipped to the table; a grid far larger than
        // its cells (damaged spans) is replaced by one row per cell.
        let mut rows = n_rows;
        let mut cols = n_cols;
        for c in &t.cells {
            rows = rows.max(c.row as usize + 1);
            cols = cols.max(c.col as usize + 1);
        }
        let area = rows.saturating_mul(cols);
        let ok = area <= (1 << 20) && area <= 64 * (t.cells.len() + 1) + 4096;
        if !ok {
            self.warn("big_table", 1);
            t.rows = t.cells.iter().map(|c| alloc::vec![blocks_text(&c.blocks)]).collect();
            return t;
        }
        let mut grid: Vec<Vec<String>> = (0..rows).map(|_| (0..cols).map(|_| String::new()).collect()).collect();
        for c in &mut t.cells {
            let (r, col) = (c.row as usize, c.col as usize);
            c.row_span = c.row_span.min((rows - r) as u16).max(1);
            c.col_span = c.col_span.min((cols - col) as u16).max(1);
            grid[r][col] = blocks_text(&c.blocks);
        }
        t.rows = grid;
        t
    }
}

fn push_deco(s: &mut String, u: u16) {
    if u >= 32 {
        if let Some(c) = char::from_u32(u as u32) {
            s.push(c);
        }
    }
}

/// Line shape 15 in a char shape's underline or strikeout shape bits is what
/// 한글 itself writes for "no line": many documents carry underline kind 2 and
/// strikeout 1 with both shapes 15, and 한글 draws neither.
const NO_LINE: u32 = 15;

/// Underline below (kind 1) or above (kind 3) the text, bits 2-3, with a drawn
/// shape in bits 4-7.
pub(crate) fn underline(p: u32) -> bool {
    matches!((p >> 2) & 3, 1 | 3) && (p >> 4) & 15 != NO_LINE
}

/// Strikeout flag in bits 18-20, with a drawn shape in bits 26-29.
pub(crate) fn strike(p: u32) -> bool {
    (p >> 18) & 7 != 0 && (p >> 26) & 15 != NO_LINE
}
