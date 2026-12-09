//! Hangul `.hwpx` (OWPML, KS X 6101).

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use crate::build::{Counters, DEL, INS, MAX_CELLS, NOTEREF, ParaBuf, Sink, cell_text, expand};
use crate::numfmt::{Fmt, bullet};
use crate::parts::{self, Parts};
use crate::xml::{Dom, NodeId, Ns};
use crate::{Block, Doc, Error, Note, NoteKind, Options, Table};

const MAX_NEST: usize = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Head {
    None,
    Outline,
    Number,
    Bullet,
}

struct ParaPr {
    id: String,
    head: Head,
    id_ref: String,
    level: u8,
}

struct ParaHead {
    level: u8,
    start: i64,
    fmt: Fmt,
    text: String,
}

struct Numbering {
    id: String,
    heads: Vec<ParaHead>,
}

#[derive(Default)]
struct Header {
    para_prs: Vec<ParaPr>,
    styles: Vec<(String, String)>,
    numberings: Vec<Numbering>,
    bullets: Vec<(String, String)>,
}

fn find_desc(dom: &Dom, id: NodeId, ns: Ns, local: &str, depth: usize) -> Option<NodeId> {
    if depth > 4 {
        return None;
    }
    for c in dom.children(id) {
        if dom.is(c, ns, local) {
            return Some(c);
        }
        if !dom.is_text(c) {
            if let Some(f) = find_desc(dom, c, ns, local, depth + 1) {
                return Some(f);
            }
        }
    }
    None
}

impl Header {
    fn parse(dom: &Dom) -> Header {
        let mut h = Header::default();
        h.walk(dom, dom.root(), 0);
        h
    }

    fn walk(&mut self, dom: &Dom, id: NodeId, depth: usize) {
        if depth > 8 {
            return;
        }
        for c in dom.children(id) {
            let n = dom.node(c);
            if n.ns != Ns::Hh {
                continue;
            }
            match n.local {
                "paraPr" => {
                    let hd = dom.child(c, Ns::Hh, "heading").or_else(|| find_desc(dom, c, Ns::Hh, "heading", 0));
                    let (head, id_ref, level) = match hd {
                        Some(e) => (
                            match dom.attr(e, Ns::None, "type") {
                                Some("OUTLINE") => Head::Outline,
                                Some("NUMBER") => Head::Number,
                                Some("BULLET") => Head::Bullet,
                                _ => Head::None,
                            },
                            dom.attr(e, Ns::None, "idRef").unwrap_or("").into(),
                            dom.attr(e, Ns::None, "level").and_then(|v| v.parse().ok()).unwrap_or(0),
                        ),
                        None => (Head::None, String::new(), 0),
                    };
                    self.para_prs.push(ParaPr {
                        id: dom.attr(c, Ns::None, "id").unwrap_or("").into(),
                        head,
                        id_ref,
                        level,
                    });
                }
                "style" => {
                    if let (Some(i), Some(p)) = (dom.attr(c, Ns::None, "id"), dom.attr(c, Ns::None, "paraPrIDRef")) {
                        self.styles.push((i.into(), p.into()));
                    }
                }
                "numbering" => {
                    let mut heads = Vec::new();
                    for ph in dom.children(c) {
                        if dom.is(ph, Ns::Hh, "paraHead") {
                            heads.push(ParaHead {
                                level: dom.attr(ph, Ns::None, "level").and_then(|v| v.parse().ok()).unwrap_or(1),
                                start: dom.attr(ph, Ns::None, "start").and_then(|v| v.parse().ok()).unwrap_or(1),
                                fmt: Fmt::hwp(dom.attr(ph, Ns::None, "numFormat").unwrap_or("DIGIT")),
                                text: dom.text(ph),
                            });
                        }
                    }
                    self.numberings.push(Numbering { id: dom.attr(c, Ns::None, "id").unwrap_or("").into(), heads });
                }
                "bullet" => {
                    if let (Some(i), Some(ch)) = (dom.attr(c, Ns::None, "id"), dom.attr(c, Ns::None, "char")) {
                        self.bullets.push((i.into(), bullet(ch, None)));
                    }
                }
                _ => self.walk(dom, c, depth + 1),
            }
        }
    }

    fn para_pr(&self, id: &str) -> Option<&ParaPr> {
        self.para_prs.iter().find(|p| p.id == id)
    }
}

struct NoteFmt {
    fmt: Fmt,
    prefix: String,
    suffix: String,
    user: String,
}

impl NoteFmt {
    fn default_note() -> NoteFmt {
        NoteFmt { fmt: Fmt::Decimal, prefix: String::new(), suffix: ")".into(), user: String::new() }
    }

    fn parse(dom: &Dom, pr: NodeId) -> Option<NoteFmt> {
        let f = dom.child(pr, Ns::Hp, "autoNumFormat")?;
        let ty = dom.attr(f, Ns::None, "type").unwrap_or("DIGIT");
        Some(NoteFmt {
            fmt: if ty == "USER_CHAR" { Fmt::None } else { Fmt::hwp(ty) },
            prefix: dom.attr(f, Ns::None, "prefixChar").unwrap_or("").into(),
            suffix: dom.attr(f, Ns::None, "suffixChar").unwrap_or("").into(),
            user: dom.attr(f, Ns::None, "userChar").unwrap_or("").into(),
        })
    }

    fn label(&self, n: i64) -> String {
        let mut s = self.prefix.clone();
        if self.fmt == Fmt::None {
            s.push_str(&self.user);
        } else {
            self.fmt.format(n, &mut s);
        }
        s.push_str(&self.suffix);
        s
    }
}

struct Walker<'h> {
    opts: Options,
    header: &'h Header,
    outline_id: String,
    counters: Vec<(String, Counters)>,
    fn_fmt: NoteFmt,
    en_fmt: NoteFmt,
    fn_count: i64,
    en_count: i64,
    ins: u32,
    del: u32,
    has_revisions: bool,
}

/// Section parts in reading order: the `content.hpf` spine, else `Contents/section<N>.xml` by N.
fn sections(parts: &Parts) -> Result<Vec<String>, Error> {
    let hpf = "Contents/content.hpf";
    let mut out = Vec::new();
    if let Some(b) = parts.get(hpf) {
        let src = parts::text(hpf, b)?;
        let dom = parts::parse(hpf, &src)?;
        let mut items: Vec<(String, String)> = Vec::new();
        let mut spine: Vec<String> = Vec::new();
        for c in dom.children(dom.root()) {
            if dom.is(c, Ns::Opf, "manifest") {
                for it in dom.children(c) {
                    if let (Some(i), Some(h)) = (dom.attr(it, Ns::None, "id"), dom.attr(it, Ns::None, "href")) {
                        items.push((i.into(), h.into()));
                    }
                }
            } else if dom.is(c, Ns::Opf, "spine") {
                for it in dom.children(c) {
                    if let Some(r) = dom.attr(it, Ns::None, "idref") {
                        spine.push(r.into());
                    }
                }
            }
        }
        for r in spine {
            if let Some((_, href)) = items.iter().find(|(i, _)| *i == r) {
                let name = parts::resolve("", &parts::unpercent(href));
                let file = name.rsplit('/').next().unwrap_or("");
                if file.starts_with("section") && parts.get(&name).is_some() && !out.contains(&name) {
                    out.push(name);
                }
            }
        }
    }
    if out.is_empty() {
        let mut found: Vec<(u32, String)> = parts
            .names()
            .filter_map(|n| {
                let rest = n.strip_prefix("Contents/")?.strip_prefix("section")?.strip_suffix(".xml")?;
                Some((rest.parse().ok()?, n.into()))
            })
            .collect();
        found.sort();
        out = found.into_iter().map(|f| f.1).collect();
    }
    Ok(out)
}

pub(crate) fn extract(parts: &Parts, opts: &Options) -> Result<Doc, Error> {
    let secs = sections(parts)?;
    if secs.is_empty() {
        return Err(Error::Missing("Contents/section0.xml".into()));
    }
    let hname = "Contents/header.xml";
    let header = match parts.get(hname) {
        Some(b) => {
            let src = parts::text(hname, b)?;
            Header::parse(&parts::parse(hname, &src)?)
        }
        None => Header::default(),
    };
    let mut w = Walker {
        opts: *opts,
        header: &header,
        outline_id: "1".into(),
        counters: Vec::new(),
        fn_fmt: NoteFmt::default_note(),
        en_fmt: NoteFmt::default_note(),
        fn_count: 0,
        en_count: 0,
        ins: 0,
        del: 0,
        has_revisions: false,
    };
    let mut sink = Sink::default();
    for name in &secs {
        let Some(b) = parts.get(name) else { continue };
        let src: Cow<str> = parts::text(name, b)?;
        let dom = parts::parse(name, &src)?;
        w.blocks(&dom, dom.root(), &mut sink, 0)?;
    }
    Ok(Doc { blocks: sink.finish(), has_revisions: w.has_revisions, has_hidden: false })
}

impl Walker<'_> {
    fn counters(&mut self, id: &str) -> &mut Counters {
        let i = match self.counters.iter().position(|c| c.0 == id) {
            Some(i) => i,
            None => {
                self.counters.push((id.into(), Counters::default()));
                self.counters.len() - 1
            }
        };
        &mut self.counters[i].1
    }

    /// Label of a numbered paragraph: numbering `num_id`, level 0-based.
    fn number_label(&mut self, key: &str, num_id: &str, level: u8) -> String {
        let header = self.header;
        let Some(num) = header.numberings.iter().find(|n| n.id == num_id) else { return String::new() };
        let lv = level as usize;
        let head = |l: usize| num.heads.iter().find(|h| h.level as usize == l + 1);
        let Some(h) = head(lv) else { return String::new() };
        let start_of = |l: usize| head(l).map_or(1, |h| h.start);
        let c = self.counters(key);
        c.bump(lv, h.start, start_of);
        let c = c.clone();
        let label = expand(&h.text, '^', None, |n| {
            let l = n - 1;
            let mut s = String::new();
            head(l).map_or(Fmt::Decimal, |h| h.fmt).format(c.get(l, start_of(l)), &mut s);
            s
        });
        label.trim().into()
    }

    fn blocks(&mut self, dom: &Dom, id: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        for c in dom.children(id) {
            if dom.is(c, Ns::Hp, "p") {
                self.para(dom, c, sink, nest)?;
            }
        }
        Ok(())
    }

    fn sublist(&mut self, dom: &Dom, owner: NodeId, nest: usize) -> Result<Vec<Block>, Error> {
        let mut sub = Sink::default();
        if let Some(sl) = dom.child(owner, Ns::Hp, "subList") {
            self.blocks(dom, sl, &mut sub, nest + 1)?;
        }
        Ok(sub.finish())
    }

    fn para(&mut self, dom: &Dom, p: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        let mut buf = ParaBuf::default();
        let mut after: Vec<Block> = Vec::new();
        for run in dom.children(p) {
            if !dom.is(run, Ns::Hp, "run") {
                continue;
            }
            for c in dom.children(run) {
                let n = dom.node(c);
                if n.ns != Ns::Hp {
                    continue;
                }
                match n.local {
                    "t" => self.text(dom, c, &mut buf),
                    "ctrl" => self.ctrl(dom, c, &mut buf, sink, nest)?,
                    "secPr" => self.sec_pr(dom, c),
                    "tbl" => {
                        let mut ts = Sink::default();
                        self.table(dom, c, &mut ts, nest)?;
                        after.extend(ts.finish());
                    }
                    "pic" | "equation" | "ole" | "video" | "chart" => {}
                    _ => self.shapes(dom, c, &mut after, nest + 1)?,
                }
            }
        }
        let anchor_only = buf.text.is_empty() && !after.is_empty();
        let (style_level, list_level, label) = self.heading(dom, p);
        if !(anchor_only && label.is_empty()) {
            sink.push(Block::Para(buf.into_para(style_level, list_level, label)));
        }
        for b in after {
            sink.push(b);
        }
        Ok(())
    }

    fn heading(&mut self, dom: &Dom, p: NodeId) -> (u8, u8, String) {
        let header = self.header;
        let pr_id = dom.attr(p, Ns::None, "paraPrIDRef").map(Cow::Borrowed).or_else(|| {
            let st = dom.attr(p, Ns::None, "styleIDRef")?;
            header.styles.iter().find(|s| s.0 == st).map(|s| Cow::Owned(s.1.clone()))
        });
        let Some(pr) = pr_id.as_deref().and_then(|i| header.para_pr(i)) else { return (0, 0, String::new()) };
        let level = pr.level.min(9);
        match pr.head {
            Head::None => (0, 0, String::new()),
            Head::Outline => {
                let oid = self.outline_id.clone();
                let key = alloc::format!("outline:{oid}");
                let label = self.number_label(&key, &oid, level);
                (level + 1, 0, label)
            }
            Head::Number => {
                let id = pr.id_ref.clone();
                let key = alloc::format!("number:{id}");
                let label = self.number_label(&key, &id, level);
                (0, level + 1, label)
            }
            Head::Bullet => {
                let label = header.bullets.iter().find(|b| b.0 == pr.id_ref).map(|b| b.1.clone()).unwrap_or_default();
                (0, level + 1, label)
            }
        }
    }

    fn flags(&self) -> u8 {
        (if self.ins > 0 { INS } else { 0 }) | (if self.del > 0 { DEL } else { 0 })
    }

    fn text(&mut self, dom: &Dom, t: NodeId, buf: &mut ParaBuf) {
        for c in dom.children(t) {
            let n = dom.node(c);
            if n.local.is_empty() {
                let f = self.flags();
                buf.push(&n.text, f, &self.opts);
                continue;
            }
            if n.ns != Ns::Hp {
                continue;
            }
            let s = match n.local {
                "tab" => "\t",
                "lineBreak" => "\n",
                "hyphen" => "-",
                "nbSpace" => "\u{a0}",
                "fwSpace" => " ",
                "insertBegin" => {
                    self.ins += 1;
                    self.has_revisions = true;
                    continue;
                }
                "insertEnd" => {
                    self.ins = self.ins.saturating_sub(1);
                    continue;
                }
                "deleteBegin" => {
                    self.del += 1;
                    self.has_revisions = true;
                    continue;
                }
                "deleteEnd" => {
                    self.del = self.del.saturating_sub(1);
                    continue;
                }
                _ => continue,
            };
            let f = self.flags();
            buf.push(s, f, &self.opts);
        }
    }

    fn sec_pr(&mut self, dom: &Dom, sp: NodeId) {
        if let Some(o) = dom.attr(sp, Ns::None, "outlineShapeIDRef") {
            self.outline_id = o.into();
        }
        if let Some(f) = dom.child(sp, Ns::Hp, "footNotePr").and_then(|pr| NoteFmt::parse(dom, pr)) {
            self.fn_fmt = f;
        }
        if let Some(f) = dom.child(sp, Ns::Hp, "endNotePr").and_then(|pr| NoteFmt::parse(dom, pr)) {
            self.en_fmt = f;
        }
    }

    fn ctrl(&mut self, dom: &Dom, ctrl: NodeId, buf: &mut ParaBuf, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        for c in dom.children(ctrl) {
            let n = dom.node(c);
            if n.ns != Ns::Hp {
                continue;
            }
            match n.local {
                "header" | "footer" => {
                    if !self.opts.headers {
                        continue;
                    }
                    let kind = if n.local == "header" { NoteKind::Header } else { NoteKind::Footer };
                    let label = match dom.attr(c, Ns::None, "applyPageType") {
                        Some("EVEN") => "even",
                        Some("ODD") => "odd",
                        _ => "",
                    };
                    let (si, sd) = (self.ins, self.del);
                    self.ins = 0;
                    self.del = 0;
                    let blocks = self.sublist(dom, c, nest)?;
                    self.ins = si;
                    self.del = sd;
                    if !blocks.iter().all(crate::docx::empty_block) {
                        // headers and footers come before the paragraph that holds them
                        sink.blocks.push(Block::Note(Note { kind, label: label.into(), blocks }));
                    }
                }
                "footNote" | "endNote" => {
                    let flags = self.flags();
                    if !crate::build::visible(flags, &self.opts) {
                        continue;
                    }
                    let end = n.local == "endNote";
                    let label = if end {
                        self.en_count += 1;
                        self.en_fmt.label(self.en_count)
                    } else {
                        self.fn_count += 1;
                        self.fn_fmt.label(self.fn_count)
                    };
                    buf.push(&label, flags | NOTEREF, &self.opts);
                    if self.opts.notes {
                        let (si, sd) = (self.ins, self.del);
                        self.ins = 0;
                        self.del = 0;
                        let mut blocks = self.sublist(dom, c, nest)?;
                        self.ins = si;
                        self.del = sd;
                        if let Some(Block::Para(p)) = blocks.first_mut() {
                            let mut pb =
                                ParaBuf { text: core::mem::take(&mut p.text), marks: core::mem::take(&mut p.marks) };
                            pb.trim_start();
                            p.text = pb.text;
                            p.marks = pb.marks;
                        }
                        let kind = if end { NoteKind::Endnote } else { NoteKind::Footnote };
                        sink.pending.push(Block::Note(Note { kind, label, blocks }));
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Drawing objects: text in `hp:drawText/hp:subList` follows the paragraph.
    fn shapes(&mut self, dom: &Dom, id: NodeId, after: &mut Vec<Block>, nest: usize) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        for c in dom.children(id) {
            if dom.is(c, Ns::Hp, "drawText") {
                after.extend(self.sublist(dom, c, nest)?);
            } else if !dom.is_text(c) && !dom.is(c, Ns::Hp, "tbl") {
                self.shapes(dom, c, after, nest + 1)?;
            }
        }
        Ok(())
    }

    fn table(&mut self, dom: &Dom, tbl: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        let attr_n = |k: &str| dom.attr(tbl, Ns::None, k).and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
        let (mut nrows, mut ncols) = (attr_n("rowCnt").min(10_000), attr_n("colCnt").min(1_000));
        let mut cells: Vec<(usize, usize, String)> = Vec::new();
        let mut notes: Vec<Block> = Vec::new();
        let mut r = 0usize;
        for tr in dom.children(tbl) {
            if !dom.is(tr, Ns::Hp, "tr") {
                continue;
            }
            let mut col = 0usize;
            for tc in dom.children(tr) {
                if !dom.is(tc, Ns::Hp, "tc") {
                    continue;
                }
                let addr = dom.child(tc, Ns::Hp, "cellAddr");
                let get = |k: &str| addr.and_then(|a| dom.attr(a, Ns::None, k)).and_then(|v| v.parse::<usize>().ok());
                let (row, cc) = (get("rowAddr").unwrap_or(r), get("colAddr").unwrap_or(col));
                let span = dom
                    .child(tc, Ns::Hp, "cellSpan")
                    .and_then(|s| dom.attr(s, Ns::None, "colSpan"))
                    .and_then(|v| v.parse::<usize>().ok())
                    .unwrap_or(1)
                    .max(1);
                col = cc.saturating_add(span);
                let blocks = self.sublist(dom, tc, nest)?;
                let (n, other): (Vec<Block>, Vec<Block>) =
                    blocks.into_iter().partition(|b| matches!(b, Block::Note(_)));
                notes.extend(n);
                if row < 10_000 && cc < 1_000 {
                    nrows = nrows.max(row + 1);
                    ncols = ncols.max(cc + 1);
                    cells.push((row, cc, cell_text(&other)));
                }
            }
            r += 1;
        }
        if nrows.saturating_mul(ncols) > MAX_CELLS {
            nrows = (MAX_CELLS / ncols.max(1)).max(1);
        }
        let mut rows = alloc::vec![alloc::vec![String::new(); ncols]; nrows];
        for (row, c, text) in cells {
            if row < nrows && c < ncols {
                rows[row][c] = text;
            }
        }
        sink.pending.extend(notes);
        sink.push(Block::Table(Table { rows }));
        Ok(())
    }
}
