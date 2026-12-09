//! Word `.docx` (WordprocessingML).

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use crate::build::{Carry, DEL, HID, INS, MAX_CELLS, NOTEREF, ParaBuf, Sink, cell_text, expand, visible};
use crate::numfmt::{Fmt, bullet};
use crate::parts::{self, Parts};
use crate::xml::{Dom, NodeId, Ns};
use crate::{Block, Doc, Error, Hidden, Note, NoteKind, Options, Revisions, Table};

const MAX_NEST: usize = 64;

struct Rel {
    id: String,
    kind: String,
    target: String,
}

fn rels_part(part: &str) -> String {
    match part.rfind('/') {
        Some(i) => alloc::format!("{}_rels/{}.rels", &part[..=i], &part[i + 1..]),
        None => alloc::format!("_rels/{part}.rels"),
    }
}

/// Relationships of `part` (empty when the `.rels` part is missing).
fn rels(parts: &Parts, part: &str) -> Result<Vec<Rel>, Error> {
    let name = rels_part(part);
    let Some(bytes) = parts.get(&name) else { return Ok(Vec::new()) };
    let src = parts::text(&name, bytes)?;
    let dom = parts::parse(&name, &src)?;
    let mut out = Vec::new();
    for c in dom.children(dom.root()) {
        if dom.node(c).local != "Relationship" {
            continue;
        }
        if dom.attr(c, Ns::None, "TargetMode").is_some_and(|m| m.eq_ignore_ascii_case("External")) {
            continue;
        }
        let (Some(id), Some(kind), Some(target)) =
            (dom.attr(c, Ns::None, "Id"), dom.attr(c, Ns::None, "Type"), dom.attr(c, Ns::None, "Target"))
        else {
            continue;
        };
        let kind = kind.rsplit('/').next().unwrap_or("").into();
        out.push(Rel { id: id.into(), kind, target: parts::resolve(part, &parts::unpercent(target)) });
    }
    Ok(out)
}

/// The main document part named by `_rels/.rels`.
pub(crate) fn main_part(parts: &Parts) -> Option<String> {
    let rs = rels(parts, "").ok()?;
    rs.into_iter().find(|r| r.kind == "officeDocument").map(|r| r.target).filter(|t| parts.get(t).is_some())
}

fn truthy(v: Option<&str>) -> bool {
    !matches!(v, Some("false" | "0" | "off"))
}

/// `w:val` of a boolean property element: present means on unless val says off.
fn on_off(dom: &Dom, el: Option<NodeId>) -> Option<bool> {
    el.map(|e| truthy(dom.attr(e, Ns::W, "val")))
}

fn wval<'d>(dom: &'d Dom, parent: NodeId, local: &str) -> Option<&'d str> {
    dom.child(parent, Ns::W, local).and_then(|e| dom.attr(e, Ns::W, "val"))
}

#[derive(Default)]
struct Style {
    id: String,
    name: String,
    based_on: Option<String>,
    paragraph: bool,
    outline: Option<u8>,
    num_id: Option<u32>,
    ilvl: Option<u8>,
    vanish: Option<bool>,
}

#[derive(Default)]
struct Styles {
    list: Vec<Style>,
    default_para: Option<usize>,
    default_vanish: bool,
}

impl Styles {
    fn parse(dom: &Dom) -> Styles {
        let mut s = Styles::default();
        for c in dom.children(dom.root()) {
            if dom.is(c, Ns::W, "docDefaults") {
                let v = dom
                    .child(c, Ns::W, "rPrDefault")
                    .and_then(|d| dom.child(d, Ns::W, "rPr"))
                    .and_then(|r| on_off(dom, dom.child(r, Ns::W, "vanish")));
                s.default_vanish = v.unwrap_or(false);
            }
            if !dom.is(c, Ns::W, "style") {
                continue;
            }
            let mut st = Style {
                id: dom.attr(c, Ns::W, "styleId").unwrap_or("").into(),
                paragraph: dom.attr(c, Ns::W, "type").is_none_or(|t| t == "paragraph"),
                name: wval(dom, c, "name").unwrap_or("").to_ascii_lowercase(),
                based_on: wval(dom, c, "basedOn").map(Into::into),
                ..Style::default()
            };
            if let Some(ppr) = dom.child(c, Ns::W, "pPr") {
                st.outline = wval(dom, ppr, "outlineLvl").and_then(|v| v.parse().ok());
                if let Some(np) = dom.child(ppr, Ns::W, "numPr") {
                    st.num_id = wval(dom, np, "numId").and_then(|v| v.parse().ok());
                    st.ilvl = wval(dom, np, "ilvl").and_then(|v| v.parse().ok());
                }
            }
            if let Some(rpr) = dom.child(c, Ns::W, "rPr") {
                st.vanish = on_off(dom, dom.child(rpr, Ns::W, "vanish"));
            }
            if st.paragraph && truthy(dom.attr(c, Ns::W, "default")) && dom.attr(c, Ns::W, "default").is_some() {
                s.default_para = Some(s.list.len());
            }
            s.list.push(st);
        }
        s
    }

    fn find(&self, id: &str) -> Option<&Style> {
        self.list.iter().find(|s| s.id == id)
    }

    /// Walks the basedOn chain of a style (at most 16 steps).
    fn chain<'s>(&'s self, id: Option<&str>) -> impl Iterator<Item = &'s Style> + 's {
        let mut cur = match id {
            Some(id) => self.find(id),
            None => self.default_para.map(|i| &self.list[i]),
        };
        let mut n = 0;
        core::iter::from_fn(move || {
            let s = cur?;
            n += 1;
            cur = if n < 16 { s.based_on.as_deref().and_then(|b| self.find(b)) } else { None };
            Some(s)
        })
    }
}

#[derive(Clone, Default)]
struct Lvl {
    start: i64,
    fmt: Option<Fmt>,
    text: Option<String>,
    legal: bool,
    pstyle: Option<String>,
    font: Option<String>,
}

#[derive(Default)]
struct Numbering {
    /// (abstractNumId, levels)
    abstracts: Vec<(u32, [Lvl; 9])>,
    /// (numId, abstractNumId, overrides: (ilvl, start override, level override))
    nums: Vec<(u32, u32, Vec<Override>)>,
    counters: Vec<(u32, crate::build::Counters)>,
    started: Vec<u32>,
}

/// A `w:lvlOverride`: level, start override, replacement level.
type Override = (usize, Option<i64>, Option<Lvl>);

fn parse_lvl(dom: &Dom, l: NodeId) -> Lvl {
    Lvl {
        start: wval(dom, l, "start").and_then(|v| v.parse().ok()).unwrap_or(1),
        fmt: wval(dom, l, "numFmt").map(Fmt::word),
        text: wval(dom, l, "lvlText").map(Into::into),
        legal: on_off(dom, dom.child(l, Ns::W, "isLgl")).unwrap_or(false),
        pstyle: wval(dom, l, "pStyle").map(Into::into),
        font: dom
            .child(l, Ns::W, "rPr")
            .and_then(|r| dom.child(r, Ns::W, "rFonts"))
            .and_then(|f| dom.attr(f, Ns::W, "ascii").or_else(|| dom.attr(f, Ns::W, "hAnsi")))
            .map(Into::into),
    }
}

impl Numbering {
    fn parse(dom: &Dom) -> Numbering {
        let mut n = Numbering::default();
        let mut links: Vec<(u32, String)> = Vec::new();
        for c in dom.children(dom.root()) {
            if dom.is(c, Ns::W, "abstractNum") {
                let Some(id) = dom.attr(c, Ns::W, "abstractNumId").and_then(|v| v.parse().ok()) else { continue };
                let mut levels: [Lvl; 9] = Default::default();
                for l in dom.children(c) {
                    if dom.is(l, Ns::W, "lvl") {
                        let i: usize = dom.attr(l, Ns::W, "ilvl").and_then(|v| v.parse().ok()).unwrap_or(0);
                        if i < 9 {
                            levels[i] = parse_lvl(dom, l);
                        }
                    }
                }
                if let Some(link) = wval(dom, c, "numStyleLink") {
                    links.push((id, link.into()));
                }
                n.abstracts.push((id, levels));
            } else if dom.is(c, Ns::W, "num") {
                let Some(id) = dom.attr(c, Ns::W, "numId").and_then(|v| v.parse().ok()) else { continue };
                let Some(abs) = wval(dom, c, "abstractNumId").and_then(|v| v.parse().ok()) else { continue };
                let mut ov = Vec::new();
                for o in dom.children(c) {
                    if dom.is(o, Ns::W, "lvlOverride") {
                        let i: usize = dom.attr(o, Ns::W, "ilvl").and_then(|v| v.parse().ok()).unwrap_or(0);
                        let start = wval(dom, o, "startOverride").and_then(|v| v.parse().ok());
                        let lvl = dom.child(o, Ns::W, "lvl").map(|l| parse_lvl(dom, l));
                        if i < 9 {
                            ov.push((i, start, lvl));
                        }
                    }
                }
                n.nums.push((id, abs, ov));
            }
        }
        // numStyleLink: an abstractNum that defers to a numbering style's list.
        // Resolved later through styles (kept simple: left as is).
        let _ = links;
        n
    }

    fn abstract_of(&self, num_id: u32) -> Option<u32> {
        self.nums.iter().find(|n| n.0 == num_id).map(|n| n.1)
    }

    fn level(&self, num_id: u32, ilvl: usize) -> Option<Lvl> {
        let (_, abs, ov) = self.nums.iter().find(|n| n.0 == num_id)?;
        if let Some((_, _, Some(l))) = ov.iter().find(|o| o.0 == ilvl) {
            return Some(l.clone());
        }
        let levels = &self.abstracts.iter().find(|a| a.0 == *abs)?.1;
        levels.get(ilvl).cloned()
    }

    /// The level whose `w:pStyle` is this style.
    fn level_for_style(&self, num_id: u32, style: &str) -> Option<usize> {
        let abs = self.abstract_of(num_id)?;
        let levels = &self.abstracts.iter().find(|a| a.0 == abs)?.1;
        levels.iter().position(|l| l.pstyle.as_deref() == Some(style))
    }

    /// Counts a paragraph of list `num_id` at `ilvl` and returns its label.
    fn label(&mut self, num_id: u32, ilvl: usize) -> String {
        let Some(abs) = self.abstract_of(num_id) else { return String::new() };
        let Some(lvl) = self.level(num_id, ilvl) else { return String::new() };
        let ci = match self.counters.iter().position(|c| c.0 == abs) {
            Some(i) => i,
            None => {
                self.counters.push((abs, crate::build::Counters::default()));
                self.counters.len() - 1
            }
        };
        if !self.started.contains(&num_id) {
            self.started.push(num_id);
            let restarts: Vec<usize> = self
                .nums
                .iter()
                .find(|n| n.0 == num_id)
                .map(|n| n.2.iter().filter(|o| o.1.is_some()).map(|o| o.0).collect())
                .unwrap_or_default();
            for l in restarts {
                self.counters[ci].1.restart(l);
            }
        }
        let start_of = |s: &Self, l: usize| -> i64 {
            if let Some((_, _, ov)) = s.nums.iter().find(|n| n.0 == num_id) {
                if let Some((_, Some(st), _)) = ov.iter().find(|o| o.0 == l) {
                    return *st;
                }
            }
            s.level(num_id, l).map_or(1, |l| l.start)
        };
        let fmt = lvl.fmt.unwrap_or(Fmt::Decimal);
        if fmt == Fmt::None && lvl.text.as_deref().is_none_or(|t| !t.contains('%')) {
            // no number at all: the counter does not move
            return lvl.text.unwrap_or_default().trim().into();
        }
        let start = start_of(self, ilvl);
        let starts: Vec<i64> = (0..9).map(|l| start_of(self, l)).collect();
        self.counters[ci].1.bump(ilvl, start, |l| starts[l]);
        let Some(text) = lvl.text.clone() else { return String::new() };
        if fmt == Fmt::Bullet {
            return bullet(&text, lvl.font.as_deref());
        }
        let counters = self.counters[ci].1.clone();
        let label = expand(&text, '%', None, |n| {
            let l = n - 1;
            let lf = self.level(num_id, l).and_then(|x| x.fmt).unwrap_or(Fmt::Decimal);
            let lf = if lvl.legal && lf != Fmt::None { Fmt::Decimal } else { lf };
            let mut s = String::new();
            lf.format(counters.get(l, start_of(self, l)), &mut s);
            s
        });
        label.trim().into()
    }
}

struct NoteFmt {
    fmt: Fmt,
    start: i64,
}

fn note_fmt(dom: &Dom, pr: Option<NodeId>, fallback: NoteFmt) -> NoteFmt {
    let Some(pr) = pr else { return fallback };
    NoteFmt {
        fmt: wval(dom, pr, "numFmt").map(Fmt::word).unwrap_or(fallback.fmt),
        start: wval(dom, pr, "numStart").and_then(|v| v.parse().ok()).unwrap_or(fallback.start),
    }
}

struct Walker<'d, 's> {
    opts: Options,
    parts: &'d Parts<'d>,
    main: String,
    rels: Vec<Rel>,
    styles: Styles,
    num: Numbering,
    footnotes: Option<&'d Dom<'s>>,
    endnotes: Option<&'d Dom<'s>>,
    fn_fmt: NoteFmt,
    en_fmt: NoteFmt,
    fn_count: i64,
    en_count: i64,
    has_revisions: bool,
    has_hidden: bool,
    emitted: Vec<String>,
    section_start: usize,
    /// Field nesting: true once a field reaches its result part.
    fields: Vec<bool>,
    /// Character style vanish of the paragraph style, for runs without their own.
    para_vanish: bool,
}

fn load<'a>(parts: &Parts<'a>, name: &str) -> Result<Option<Cow<'a, str>>, Error> {
    match parts.get(name) {
        Some(b) => parts::text(name, b).map(Some),
        None => Ok(None),
    }
}

pub(crate) fn extract(parts: &Parts, opts: &Options) -> Result<Doc, Error> {
    let main = main_part(parts).unwrap_or_else(|| "word/document.xml".into());
    let src = load(parts, &main)?.ok_or_else(|| Error::Missing(main.clone()))?;
    let dom = parts::parse(&main, &src)?;
    let rels = rels(parts, &main)?;
    let by_kind = |k: &str| -> String {
        rels.iter().find(|r| r.kind == k).map(|r| r.target.clone()).unwrap_or_else(|| {
            let dir = main.rfind('/').map_or("", |i| &main[..=i]);
            alloc::format!("{dir}{k}.xml")
        })
    };
    let (styles_name, num_name, fn_name, en_name, settings_name) =
        (by_kind("styles"), by_kind("numbering"), by_kind("footnotes"), by_kind("endnotes"), by_kind("settings"));
    let styles_src = load(parts, &styles_name)?;
    let num_src = load(parts, &num_name)?;
    let fn_src = load(parts, &fn_name)?;
    let en_src = load(parts, &en_name)?;
    let set_src = load(parts, &settings_name)?;
    let styles = match &styles_src {
        Some(s) => Styles::parse(&parts::parse(&styles_name, s)?),
        None => Styles::default(),
    };
    let num = match &num_src {
        Some(s) => Numbering::parse(&parts::parse(&num_name, s)?),
        None => Numbering::default(),
    };
    let fn_dom = fn_src.as_deref().map(|s| parts::parse(&fn_name, s)).transpose()?;
    let en_dom = en_src.as_deref().map(|s| parts::parse(&en_name, s)).transpose()?;
    let set_dom = set_src.as_deref().map(|s| parts::parse(&settings_name, s)).transpose()?;
    let body = dom.child(dom.root(), Ns::W, "body").ok_or_else(|| Error::Missing(alloc::format!("{main}: w:body")))?;

    let mut fn_fmt = NoteFmt { fmt: Fmt::Decimal, start: 1 };
    let mut en_fmt = NoteFmt { fmt: Fmt::LowerRoman, start: 1 };
    if let Some(sd) = &set_dom {
        fn_fmt = note_fmt(sd, sd.child(sd.root(), Ns::W, "footnotePr"), fn_fmt);
        en_fmt = note_fmt(sd, sd.child(sd.root(), Ns::W, "endnotePr"), en_fmt);
    }
    if let Some(sp) = dom.child(body, Ns::W, "sectPr") {
        fn_fmt = note_fmt(&dom, dom.child(sp, Ns::W, "footnotePr"), fn_fmt);
        en_fmt = note_fmt(&dom, dom.child(sp, Ns::W, "endnotePr"), en_fmt);
    }

    let mut w = Walker {
        opts: *opts,
        parts,
        main,
        rels,
        styles,
        num,
        footnotes: fn_dom.as_ref(),
        endnotes: en_dom.as_ref(),
        fn_count: fn_fmt.start - 1,
        en_count: en_fmt.start - 1,
        fn_fmt,
        en_fmt,
        has_revisions: false,
        has_hidden: false,
        emitted: Vec::new(),
        section_start: 0,
        fields: Vec::new(),
        para_vanish: false,
    };
    let mut sink = Sink::default();
    w.blocks(&dom, body, &mut sink, true, 0)?;
    Ok(Doc { blocks: sink.finish(), has_revisions: w.has_revisions, has_hidden: w.has_hidden })
}

/// The branch of `mc:AlternateContent` to read: the first `mc:Choice`, else `mc:Fallback`.
fn alternate(dom: &Dom, id: NodeId) -> Option<NodeId> {
    dom.child(id, Ns::Mc, "Choice").or_else(|| dom.child(id, Ns::Mc, "Fallback"))
}

impl<'d, 's> Walker<'d, 's> {
    fn blocks(&mut self, dom: &Dom, id: NodeId, sink: &mut Sink, body: bool, nest: usize) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        let mut carry: Option<Carry> = None;
        for c in dom.children(id) {
            let n = dom.node(c);
            if n.ns == Ns::Mc && n.local == "AlternateContent" {
                if let Some(b) = alternate(dom, c) {
                    self.flush_carry(&mut carry, sink);
                    self.blocks(dom, b, sink, body, nest + 1)?;
                }
                continue;
            }
            if n.ns != Ns::W {
                continue;
            }
            match n.local {
                "p" => {
                    let sect = self.para(dom, c, sink, &mut carry, nest)?;
                    if let (true, Some(sp)) = (body, sect) {
                        self.flush_carry(&mut carry, sink);
                        self.section_end(dom, sp, sink, nest)?;
                    }
                }
                "tbl" => {
                    self.flush_carry(&mut carry, sink);
                    self.table(dom, c, sink, nest)?;
                }
                "sdt" => {
                    if let Some(sc) = dom.child(c, Ns::W, "sdtContent") {
                        self.flush_carry(&mut carry, sink);
                        self.blocks(dom, sc, sink, body, nest + 1)?;
                    }
                }
                "customXml" | "ins" | "del" | "moveTo" | "moveFrom" => {
                    self.flush_carry(&mut carry, sink);
                    self.blocks(dom, c, sink, body, nest + 1)?;
                }
                "sectPr" if body => {
                    self.flush_carry(&mut carry, sink);
                    self.section_end(dom, c, sink, nest)?;
                }
                _ => {}
            }
        }
        self.flush_carry(&mut carry, sink);
        Ok(())
    }

    fn flush_carry(&mut self, carry: &mut Option<Carry>, sink: &mut Sink) {
        if let Some(c) = carry.take() {
            let (s, l, label) = c.look.unwrap_or_default();
            sink.push(Block::Para(c.buf.into_para(s, l, label)));
        }
    }

    /// Headers and footers of the section that ends here go to its start.
    fn section_end(&mut self, dom: &Dom, sect: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        if !self.opts.headers {
            self.section_start = sink.blocks.len();
            return Ok(());
        }
        let mut notes: Vec<(u8, Block)> = Vec::new();
        for c in dom.children(sect) {
            let kind = if dom.is(c, Ns::W, "headerReference") {
                NoteKind::Header
            } else if dom.is(c, Ns::W, "footerReference") {
                NoteKind::Footer
            } else {
                continue;
            };
            let Some(rid) = dom.attr(c, Ns::R, "id") else { continue };
            let Some(target) = self.rels.iter().find(|r| r.id == rid).map(|r| r.target.clone()) else { continue };
            if self.emitted.contains(&target) {
                continue;
            }
            self.emitted.push(target.clone());
            let (order, label) = match dom.attr(c, Ns::W, "type") {
                Some("first") => (1, "first"),
                Some("even") => (2, "even"),
                _ => (0, ""),
            };
            let Some(src) = load(self.parts, &target)? else { continue };
            let hdom = parts::parse(&target, &src)?;
            let mut sub = Sink::default();
            let saved = core::mem::take(&mut self.fields);
            self.blocks(&hdom, hdom.root(), &mut sub, false, nest + 1)?;
            self.fields = saved;
            let blocks = sub.finish();
            if blocks.iter().all(empty_block) {
                continue;
            }
            let rank = if kind == NoteKind::Header { order } else { 3 + order };
            notes.push((rank, Block::Note(Note { kind, label: label.into(), blocks })));
        }
        notes.sort_by_key(|n| n.0);
        let at = self.section_start.min(sink.blocks.len());
        let n = notes.len();
        for (i, (_, b)) in notes.into_iter().enumerate() {
            sink.blocks.insert(at + i, b);
        }
        self.section_start = sink.blocks.len();
        let _ = n;
        let _ = &self.main;
        Ok(())
    }

    /// One paragraph. Returns its `w:sectPr` when it ends a section.
    fn para(
        &mut self,
        dom: &Dom,
        id: NodeId,
        sink: &mut Sink,
        carry: &mut Option<Carry>,
        nest: usize,
    ) -> Result<Option<NodeId>, Error> {
        let ppr = dom.child(id, Ns::W, "pPr");
        let mut pstyle: Option<&str> = None;
        let mut num: Option<(Option<u32>, Option<u8>)> = None;
        let mut outline: Option<u8> = None;
        let mut sect = None;
        let (mut mark_del, mut mark_ins, mut mark_hidden) = (false, false, None);
        if let Some(p) = ppr {
            pstyle = wval(dom, p, "pStyle");
            if let Some(np) = dom.child(p, Ns::W, "numPr") {
                num = Some((
                    wval(dom, np, "numId").and_then(|v| v.parse().ok()),
                    wval(dom, np, "ilvl").and_then(|v| v.parse().ok()),
                ));
            }
            outline = wval(dom, p, "outlineLvl").and_then(|v| v.parse().ok());
            sect = dom.child(p, Ns::W, "sectPr");
            if let Some(r) = dom.child(p, Ns::W, "rPr") {
                mark_del = dom.child(r, Ns::W, "del").is_some() || dom.child(r, Ns::W, "moveFrom").is_some();
                mark_ins = dom.child(r, Ns::W, "ins").is_some() || dom.child(r, Ns::W, "moveTo").is_some();
                mark_hidden = on_off(dom, dom.child(r, Ns::W, "vanish"));
            }
        }
        if mark_del || mark_ins {
            self.has_revisions = true;
        }
        self.para_vanish = self.styles.chain(pstyle).find_map(|s| s.vanish).unwrap_or(self.styles.default_vanish);
        let mut buf = ParaBuf::default();
        self.inline(dom, id, 0, &mut buf, sink, nest)?;
        let mark_hidden = mark_hidden.unwrap_or(self.para_vanish);
        let mut look = None;
        if let Some(prev) = carry.take() {
            let mut b = prev.buf;
            b.append(buf);
            buf = b;
            look = prev.look;
        }
        let merge = match self.opts.revisions {
            Revisions::Accept => mark_del,
            Revisions::Reject => mark_ins,
            Revisions::Show => false,
        };
        if merge && sect.is_none() {
            if look.is_none() && !buf.text.is_empty() {
                look = Some(self.look(pstyle, num, outline));
            }
            *carry = Some(Carry { buf, look });
            return Ok(None);
        }
        if mark_hidden && buf.text.is_empty() && self.opts.hidden == Hidden::Drop {
            sink.blocks.append(&mut sink.pending);
            return Ok(sect);
        }
        let (style_level, list_level, label) = match look {
            Some(l) => l,
            None => self.look(pstyle, num, outline),
        };
        sink.push(Block::Para(buf.into_para(style_level, list_level, label)));
        Ok(sect)
    }

    /// Heading level, list level and list label of a paragraph (counting it in its list).
    fn look(
        &mut self,
        pstyle: Option<&str>,
        num: Option<(Option<u32>, Option<u8>)>,
        outline: Option<u8>,
    ) -> (u8, u8, String) {
        // heading level
        let level = outline.or_else(|| self.styles.chain(pstyle).find_map(|s| s.outline)).or_else(|| {
            self.styles.chain(pstyle).find_map(|s| {
                s.name
                    .strip_prefix("heading ")
                    .and_then(|n| n.parse::<u8>().ok())
                    .filter(|n| (1..=9).contains(n))
                    .map(|n| n - 1)
            })
        });
        let style_level = match level {
            Some(l) if l < 9 => l + 1,
            _ => 0,
        };
        // numbering: direct, else from the style chain
        let (mut num_id, mut ilvl) = num.unwrap_or((None, None));
        let mut from_style = None;
        if num_id.is_none() {
            for s in self.styles.chain(pstyle) {
                if let Some(n) = s.num_id {
                    num_id = Some(n);
                    if ilvl.is_none() {
                        ilvl = s.ilvl;
                    }
                    from_style = Some(s.id.clone());
                    break;
                }
            }
        }
        let mut label = String::new();
        let mut list_level = 0;
        if let Some(n) = num_id.filter(|&n| n != 0) {
            let l = match (ilvl, &from_style) {
                (Some(l), _) => l as usize,
                (None, Some(st)) => self.num.level_for_style(n, st).unwrap_or(0),
                (None, None) => pstyle.and_then(|st| self.num.level_for_style(n, st)).unwrap_or(0),
            };
            let l = l.min(8);
            label = self.num.label(n, l);
            if style_level == 0 {
                list_level = l as u8 + 1;
            }
        }
        (style_level, list_level, label)
    }

    fn inline(
        &mut self,
        dom: &Dom,
        id: NodeId,
        flags: u8,
        buf: &mut ParaBuf,
        sink: &mut Sink,
        nest: usize,
    ) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        for c in dom.children(id) {
            let n = dom.node(c);
            match (n.ns, n.local) {
                (Ns::W, "r") => self.run(dom, c, flags, buf, sink, nest)?,
                (Ns::W, "ins" | "moveTo") => {
                    self.has_revisions = true;
                    self.inline(dom, c, flags | INS, buf, sink, nest + 1)?;
                }
                (Ns::W, "del" | "moveFrom") => {
                    self.has_revisions = true;
                    self.inline(dom, c, flags | DEL, buf, sink, nest + 1)?;
                }
                (Ns::W, "sdt") => {
                    if let Some(sc) = dom.child(c, Ns::W, "sdtContent") {
                        self.inline(dom, sc, flags, buf, sink, nest + 1)?;
                    }
                }
                (
                    Ns::W,
                    "pPr" | "rPr" | "sdtPr" | "sdtEndPr" | "customXmlPr" | "smartTagPr" | "proofErr" | "bookmarkStart"
                    | "bookmarkEnd" | "commentRangeStart" | "commentRangeEnd" | "permStart" | "permEnd",
                ) => {}
                (Ns::W, _) => self.inline(dom, c, flags, buf, sink, nest + 1)?,
                (Ns::M, "oMathPara" | "oMath") => {
                    let mut s = String::new();
                    math_text(dom, c, &mut s, 0);
                    if self.fields.iter().all(|r| *r) {
                        buf.push(&s, flags, &self.opts);
                    }
                }
                (Ns::Mc, "AlternateContent") => {
                    if let Some(b) = alternate(dom, c) {
                        self.inline(dom, b, flags, buf, sink, nest + 1)?;
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn run(
        &mut self,
        dom: &Dom,
        id: NodeId,
        flags: u8,
        buf: &mut ParaBuf,
        sink: &mut Sink,
        nest: usize,
    ) -> Result<(), Error> {
        let mut flags = flags;
        let rpr = dom.child(id, Ns::W, "rPr");
        let direct = rpr.and_then(|r| on_off(dom, dom.child(r, Ns::W, "vanish")));
        let hidden = direct.unwrap_or_else(|| {
            let rs = rpr.and_then(|r| wval(dom, r, "rStyle"));
            rs.and_then(|rs| self.styles.chain(Some(rs)).find_map(|s| s.vanish)).unwrap_or(self.para_vanish)
        });
        if hidden {
            flags |= HID;
        }
        let shown = |w: &Self| w.fields.iter().all(|r| *r);
        for c in dom.children(id) {
            let n = dom.node(c);
            if n.ns == Ns::Mc && n.local == "AlternateContent" {
                if let Some(b) = alternate(dom, c) {
                    self.textboxes(dom, b, sink, nest + 1)?;
                }
                continue;
            }
            if n.ns != Ns::W {
                continue;
            }
            let text: Option<Cow<str>> = match n.local {
                "t" | "delText" => {
                    // without xml:space="preserve", Word and LibreOffice drop the
                    // white space at both ends
                    let t = dom.text(c);
                    if dom.attr(c, Ns::Xml, "space") == Some("preserve") {
                        Some(Cow::Owned(t))
                    } else {
                        Some(Cow::Owned(t.trim_matches([' ', '\t', '\n', '\r']).into()))
                    }
                }
                "tab" | "ptab" => Some(Cow::Borrowed("\t")),
                "br" => match dom.attr(c, Ns::W, "type") {
                    Some("page" | "column") => None,
                    _ => Some(Cow::Borrowed("\n")),
                },
                "cr" => Some(Cow::Borrowed("\n")),
                "noBreakHyphen" => Some(Cow::Borrowed("\u{2011}")),
                "softHyphen" => Some(Cow::Borrowed("\u{AD}")),
                "sym" => dom
                    .attr(c, Ns::W, "char")
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
                    .and_then(char::from_u32)
                    .map(|ch| {
                        let s: String = ch.into();
                        Cow::Owned(bullet(&s, dom.attr(c, Ns::W, "font")).chars().filter(|c| !c.is_control()).collect())
                    }),
                "fldChar" => {
                    match dom.attr(c, Ns::W, "fldCharType") {
                        Some("begin") => self.fields.push(false),
                        Some("separate") => {
                            if let Some(l) = self.fields.last_mut() {
                                *l = true;
                            }
                        }
                        Some("end") => {
                            self.fields.pop();
                        }
                        _ => {}
                    }
                    None
                }
                "footnoteReference" | "endnoteReference" => {
                    if shown(self) {
                        self.note_ref(dom, c, flags, buf, sink, nest)?;
                    }
                    None
                }
                "drawing" | "pict" | "object" => {
                    self.textboxes(dom, c, sink, nest + 1)?;
                    None
                }
                "ruby" => {
                    if let Some(base) = dom.child(c, Ns::W, "rubyBase") {
                        self.inline(dom, base, flags, buf, sink, nest + 1)?;
                    }
                    None
                }
                _ => None,
            };
            if let Some(t) = text {
                if !shown(self) {
                    continue;
                }
                if flags & HID != 0 && !t.is_empty() {
                    self.has_hidden = true;
                }
                buf.push(&t, flags, &self.opts);
            }
        }
        Ok(())
    }

    fn note_ref(
        &mut self,
        dom: &Dom,
        c: NodeId,
        flags: u8,
        buf: &mut ParaBuf,
        sink: &mut Sink,
        nest: usize,
    ) -> Result<(), Error> {
        let endnote = dom.node(c).local == "endnoteReference";
        if !visible(flags, &self.opts) {
            return Ok(());
        }
        let custom = dom.attr(c, Ns::W, "customMarkFollows").is_some_and(|v| truthy(Some(v)));
        let mut label = String::new();
        if !custom {
            let (count, fmt) = if endnote {
                self.en_count += 1;
                (self.en_count, self.en_fmt.fmt)
            } else {
                self.fn_count += 1;
                (self.fn_count, self.fn_fmt.fmt)
            };
            fmt.format(count, &mut label);
            buf.push(&label, flags | NOTEREF, &self.opts);
        }
        if !self.opts.notes {
            return Ok(());
        }
        let Some(id) = dom.attr(c, Ns::W, "id") else { return Ok(()) };
        let src = if endnote { self.endnotes } else { self.footnotes };
        let Some(ndom) = src else { return Ok(()) };
        let want = if endnote { "endnote" } else { "footnote" };
        let Some(note) =
            ndom.children(ndom.root()).find(|&n| ndom.is(n, Ns::W, want) && ndom.attr(n, Ns::W, "id") == Some(id))
        else {
            return Ok(());
        };
        let mut sub = Sink::default();
        let saved = core::mem::take(&mut self.fields);
        let saved_vanish = self.para_vanish;
        self.blocks(ndom, note, &mut sub, false, nest + 1)?;
        self.fields = saved;
        self.para_vanish = saved_vanish;
        let mut blocks = sub.finish();
        if let Some(Block::Para(p)) = blocks.first_mut() {
            let mut pb = ParaBuf { text: core::mem::take(&mut p.text), marks: core::mem::take(&mut p.marks) };
            pb.trim_start();
            p.text = pb.text;
            p.marks = pb.marks;
        }
        let kind = if endnote { NoteKind::Endnote } else { NoteKind::Footnote };
        sink.pending.push(Block::Note(Note { kind, label, blocks }));
        Ok(())
    }

    /// Text boxes inside a drawing: their paragraphs follow the anchoring paragraph.
    fn textboxes(&mut self, dom: &Dom, id: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        for c in dom.children(id) {
            if dom.is(c, Ns::W, "txbxContent") {
                let mut sub = Sink::default();
                let saved = core::mem::take(&mut self.fields);
                let saved_vanish = self.para_vanish;
                self.blocks(dom, c, &mut sub, false, nest + 1)?;
                self.fields = saved;
                self.para_vanish = saved_vanish;
                sink.pending.extend(sub.finish());
            } else if dom.is(c, Ns::Mc, "AlternateContent") {
                if let Some(b) = alternate(dom, c) {
                    self.textboxes(dom, b, sink, nest + 1)?;
                }
            } else if !dom.is_text(c) {
                self.textboxes(dom, c, sink, nest + 1)?;
            }
        }
        Ok(())
    }

    fn table(&mut self, dom: &Dom, id: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut notes: Vec<Block> = Vec::new();
        let mut row_ids = Vec::new();
        collect(dom, id, "tr", &mut row_ids, 0);
        // empty cells added for spans and grid gaps, across the table
        let mut pad = MAX_CELLS;
        for tr in row_ids {
            let mut flags = 0;
            let mut before = 0usize;
            let mut after = 0usize;
            if let Some(trpr) = dom.child(tr, Ns::W, "trPr") {
                if dom.child(trpr, Ns::W, "ins").is_some() {
                    flags |= INS;
                }
                if dom.child(trpr, Ns::W, "del").is_some() {
                    flags |= DEL;
                }
                before = wval(dom, trpr, "gridBefore").and_then(|v| v.parse().ok()).unwrap_or(0).min(1000);
                after = wval(dom, trpr, "gridAfter").and_then(|v| v.parse().ok()).unwrap_or(0).min(1000);
            }
            if flags != 0 {
                self.has_revisions = true;
            }
            if !visible(flags, &self.opts) {
                continue;
            }
            let mut row: Vec<String> = Vec::new();
            let before = before.min(pad);
            pad -= before;
            row.resize(before, String::new());
            let mut cells = Vec::new();
            collect(dom, tr, "tc", &mut cells, 0);
            for tc in cells {
                let span: usize = dom
                    .child(tc, Ns::W, "tcPr")
                    .and_then(|p| wval(dom, p, "gridSpan"))
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(1)
                    .clamp(1, 1000);
                let mut cs = Sink::default();
                let saved_vanish = self.para_vanish;
                self.blocks(dom, tc, &mut cs, false, nest + 1)?;
                self.para_vanish = saved_vanish;
                let (n, other): (Vec<Block>, Vec<Block>) =
                    cs.finish().into_iter().partition(|b| matches!(b, Block::Note(_)));
                notes.extend(n);
                row.push(cell_text(&other));
                for _ in 1..span.min(pad + 1) {
                    row.push(String::new());
                    pad -= 1;
                }
            }
            for _ in 0..after.min(pad) {
                row.push(String::new());
                pad -= 1;
            }
            rows.push(row);
        }
        sink.pending.extend(notes);
        sink.push(Block::Table(Table { rows }));
        Ok(())
    }
}

/// Elements `w:<local>` directly below `id`, looking through `w:sdt`/`w:sdtContent` and `w:customXml` wrappers.
fn collect(dom: &Dom, id: NodeId, local: &str, out: &mut Vec<NodeId>, depth: usize) {
    if depth > 8 {
        return;
    }
    for c in dom.children(id) {
        let n = dom.node(c);
        if n.ns != Ns::W {
            continue;
        }
        if n.local == local {
            out.push(c);
        } else if matches!(n.local, "sdt" | "sdtContent" | "customXml") {
            collect(dom, c, local, out, depth + 1);
        }
    }
}

fn math_text(dom: &Dom, id: NodeId, out: &mut String, depth: usize) {
    if depth > MAX_NEST {
        return;
    }
    for c in dom.children(id) {
        if dom.is(c, Ns::M, "t") {
            out.push_str(&dom.text(c));
        } else if !dom.is_text(c) {
            math_text(dom, c, out, depth + 1);
        }
    }
}

pub(crate) fn empty_block(b: &Block) -> bool {
    match b {
        Block::Para(p) => p.text.trim().is_empty() && p.list_label.is_empty(),
        Block::Table(t) => t.rows.iter().all(|r| r.iter().all(|c| c.trim().is_empty())),
        Block::Note(n) => n.blocks.iter().all(empty_block),
    }
}
