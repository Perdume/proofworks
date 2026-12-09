//! OpenDocument text `.odt`.

use alloc::borrow::Cow;
use alloc::string::String;
use alloc::vec::Vec;

use crate::build::{Carry, Counters, DEL, HID, INS, MAX_CELLS, NOTEREF, ParaBuf, Sink, cell_text, expand, visible};
use crate::numfmt::{Fmt, bullet};
use crate::parts::{self, Parts};
use crate::xml::{Dom, NodeId, Ns};
use crate::{Block, Doc, Error, Note, NoteKind, Options, Revisions, Table};

const MAX_NEST: usize = 64;
const MAX_COLS: usize = 1024;
const MAX_ROWS: usize = 100_000;

#[derive(Clone, Default)]
struct LevelStyle {
    bullet: Option<String>,
    fmt: Option<Fmt>,
    prefix: String,
    suffix: String,
    display: usize,
    start: i64,
    list_format: Option<String>,
}

#[derive(Default)]
struct ListStyle {
    name: String,
    levels: [Option<LevelStyle>; 10],
}

struct Style {
    name: String,
    parent: Option<String>,
    hidden: Option<bool>,
}

#[derive(Default)]
struct Styles {
    styles: Vec<Style>,
    lists: Vec<ListStyle>,
    outline: ListStyle,
}

fn level_style(dom: &Dom, e: NodeId) -> (usize, LevelStyle) {
    let lvl: usize = dom.attr(e, Ns::Text, "level").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, 10);
    let mut s = LevelStyle {
        prefix: dom.attr(e, Ns::Style, "num-prefix").unwrap_or("").into(),
        suffix: dom.attr(e, Ns::Style, "num-suffix").unwrap_or("").into(),
        display: dom.attr(e, Ns::Text, "display-levels").and_then(|v| v.parse().ok()).unwrap_or(1),
        start: dom.attr(e, Ns::Text, "start-value").and_then(|v| v.parse().ok()).unwrap_or(1),
        list_format: dom.attr(e, Ns::Loext, "num-list-format").map(Into::into),
        ..LevelStyle::default()
    };
    let local = dom.node(e).local;
    if local == "list-level-style-bullet" {
        s.bullet = Some(bullet(dom.attr(e, Ns::Text, "bullet-char").unwrap_or("•"), None));
    } else if local == "list-level-style-image" {
        s.bullet = Some("•".into());
    } else {
        let sync = dom.attr(e, Ns::Style, "num-letter-sync") == Some("true");
        s.fmt = Some(Fmt::odf(dom.attr(e, Ns::Style, "num-format").unwrap_or(""), sync));
    }
    (lvl - 1, s)
}

fn list_style(dom: &Dom, e: NodeId) -> ListStyle {
    let mut ls = ListStyle { name: dom.attr(e, Ns::Style, "name").unwrap_or("").into(), ..ListStyle::default() };
    for c in dom.children(e) {
        let n = dom.node(c);
        if n.ns == Ns::Text && n.local.starts_with("list-level-style-")
            || n.ns == Ns::Text && n.local == "outline-level-style"
        {
            let (i, s) = level_style(dom, c);
            ls.levels[i] = Some(s);
        }
    }
    ls
}

impl Styles {
    fn add(&mut self, dom: &Dom, id: NodeId, depth: usize) {
        if depth > 6 {
            return;
        }
        for c in dom.children(id) {
            let n = dom.node(c);
            match (n.ns, n.local) {
                (Ns::Office, "styles" | "automatic-styles" | "master-styles") => self.add(dom, c, depth + 1),
                (Ns::Style, "style") => {
                    let hidden = dom
                        .child(c, Ns::Style, "text-properties")
                        .and_then(|tp| dom.attr(tp, Ns::Text, "display"))
                        .map(|d| d == "none");
                    self.styles.push(Style {
                        name: dom.attr(c, Ns::Style, "name").unwrap_or("").into(),
                        parent: dom.attr(c, Ns::Style, "parent-style-name").map(Into::into),
                        hidden,
                    });
                }
                (Ns::Text, "list-style") => self.lists.push(list_style(dom, c)),
                (Ns::Text, "outline-style") => self.outline = list_style(dom, c),
                _ => {}
            }
        }
    }

    fn hidden(&self, name: &str) -> bool {
        let mut cur = Some(name);
        for _ in 0..16 {
            let Some(n) = cur else { break };
            let Some(s) = self.styles.iter().rev().find(|s| s.name == n) else { break };
            if let Some(h) = s.hidden {
                return h;
            }
            cur = s.parent.as_deref();
        }
        false
    }

    fn list(&self, name: &str) -> Option<&ListStyle> {
        self.lists.iter().rev().find(|l| l.name == name)
    }
}

/// The label of an item at `level` (0-based) of a list style with these counters.
fn label(ls: &ListStyle, c: &Counters, level: usize) -> String {
    let Some(st) = ls.levels.get(level).and_then(|l| l.as_ref()) else { return String::new() };
    if let Some(b) = &st.bullet {
        return b.clone();
    }
    let fmt_of = |l: usize| ls.levels.get(l).and_then(|x| x.as_ref()).and_then(|x| x.fmt).unwrap_or(Fmt::Decimal);
    let start_of = |l: usize| ls.levels.get(l).and_then(|x| x.as_ref()).map_or(1, |x| x.start);
    let num = |l: usize| {
        let mut s = String::new();
        fmt_of(l).format(c.get(l, start_of(l)), &mut s);
        s
    };
    if st.fmt == Some(Fmt::None) {
        return (String::new() + &st.prefix + &st.suffix).trim().into();
    }
    if let Some(f) = &st.list_format {
        return expand(f, '%', Some('%'), |n| num(n - 1)).trim().into();
    }
    let mut s = st.prefix.clone();
    let first = (level + 1).saturating_sub(st.display.max(1));
    for l in first..=level {
        if l > first {
            s.push('.');
        }
        s.push_str(&num(l));
    }
    s.push_str(&st.suffix);
    s.trim().into()
}

struct ListInst {
    ids: Vec<String>,
    style: String,
    counters: Counters,
}

struct Walker<'s> {
    opts: Options,
    styles: &'s Styles,
    changes: Vec<(String, bool, Option<NodeId>)>,
    outline: Counters,
    lists: Vec<ListInst>,
    ins: u32,
    /// Text of paragraphs whose paragraph mark this reading drops (an inserted
    /// mark in the rejected reading): it joins the next paragraph.
    carry: Option<Carry>,
    /// Paragraphs finished inside the current one, where restored deleted
    /// content holds paragraph breaks; they go before it.
    split: Vec<Block>,
    has_revisions: bool,
    has_hidden: bool,
}

pub(crate) fn extract(parts: &Parts, opts: &Options) -> Result<Doc, Error> {
    let cname = "content.xml";
    let csrc = parts.get(cname).ok_or_else(|| Error::Missing(cname.into()))?;
    let csrc = parts::text(cname, csrc)?;
    let dom = parts::parse(cname, &csrc)?;
    let sname = "styles.xml";
    let ssrc: Option<Cow<str>> = parts.get(sname).map(|b| parts::text(sname, b)).transpose()?;
    let sdom = ssrc.as_deref().map(|s| parts::parse(sname, s)).transpose()?;
    let mut styles = Styles::default();
    if let Some(sd) = &sdom {
        styles.add(sd, sd.root(), 0);
    }
    styles.add(&dom, dom.root(), 0);
    let body = dom.child(dom.root(), Ns::Office, "body").and_then(|b| dom.child(b, Ns::Office, "text"));
    let Some(body) = body else { return Err(Error::Missing("content.xml: office:body/office:text".into())) };

    let mut w = Walker {
        opts: *opts,
        styles: &styles,
        changes: Vec::new(),
        outline: Counters::default(),
        lists: Vec::new(),
        ins: 0,
        carry: None,
        split: Vec::new(),
        has_revisions: false,
        has_hidden: false,
    };
    if let Some(tc) = dom.child(body, Ns::Text, "tracked-changes") {
        for r in dom.children(tc) {
            if !dom.is(r, Ns::Text, "changed-region") {
                continue;
            }
            let id = dom.attr(r, Ns::Text, "id").or_else(|| dom.attr(r, Ns::Xml, "id")).unwrap_or("");
            let del = dom.child(r, Ns::Text, "deletion");
            let ins = dom.child(r, Ns::Text, "insertion").is_some();
            if del.is_some() || ins {
                w.changes.push((id.into(), ins, del));
            }
        }
    }
    let mut sink = Sink::default();
    if opts.headers {
        if let Some(sd) = &sdom {
            w.master_pages(sd, &mut sink)?;
        }
    }
    w.blocks(&dom, body, &mut sink, None, 0)?;
    w.flush_carry(&mut sink);
    Ok(Doc { blocks: sink.finish(), has_revisions: w.has_revisions, has_hidden: w.has_hidden })
}

/// The list an item belongs to: instance index and nesting level (0-based).
#[derive(Clone, Copy)]
struct ListPos {
    inst: usize,
    level: usize,
}

impl Walker<'_> {
    fn master_pages(&mut self, sd: &Dom, sink: &mut Sink) -> Result<(), Error> {
        let Some(ms) = sd.child(sd.root(), Ns::Office, "master-styles") else { return Ok(()) };
        let mut seen: Vec<String> = Vec::new();
        let mut headers = Vec::new();
        let mut footers = Vec::new();
        for mp in sd.children(ms) {
            if !sd.is(mp, Ns::Style, "master-page") {
                continue;
            }
            for c in sd.children(mp) {
                let n = sd.node(c);
                if n.ns != Ns::Style && n.ns != Ns::Loext {
                    continue;
                }
                let (kind, label) = match n.local {
                    "header" => (NoteKind::Header, ""),
                    "header-left" => (NoteKind::Header, "even"),
                    "header-first" => (NoteKind::Header, "first"),
                    "footer" => (NoteKind::Footer, ""),
                    "footer-left" => (NoteKind::Footer, "even"),
                    "footer-first" => (NoteKind::Footer, "first"),
                    _ => continue,
                };
                if sd.attr(c, Ns::Style, "display") == Some("false") {
                    continue;
                }
                let mut sub = Sink::default();
                self.blocks(sd, c, &mut sub, None, 1)?;
                let blocks = sub.finish();
                if blocks.iter().all(crate::docx::empty_block) {
                    continue;
                }
                let key = alloc::format!(
                    "{}{label}{:?}",
                    kind.name(),
                    crate::plain(&Doc { blocks: blocks.clone(), ..Doc::default() })
                );
                if seen.contains(&key) {
                    continue;
                }
                seen.push(key);
                let note = Block::Note(Note { kind, label: label.into(), blocks });
                if kind == NoteKind::Header { headers.push(note) } else { footers.push(note) }
            }
        }
        sink.blocks.extend(headers);
        sink.blocks.extend(footers);
        Ok(())
    }

    fn blocks(
        &mut self,
        dom: &Dom,
        id: NodeId,
        sink: &mut Sink,
        list: Option<ListPos>,
        nest: usize,
    ) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        for c in dom.children(id) {
            let n = dom.node(c);
            match (n.ns, n.local) {
                (Ns::Text, "p") => self.para(dom, c, sink, None, list, false, nest)?,
                (Ns::Text, "h") => self.para(dom, c, sink, None, list, true, nest)?,
                (Ns::Text, "list") => self.list(dom, c, sink, list, nest)?,
                (Ns::Table, "table") => {
                    self.flush_carry(sink);
                    self.table(dom, c, sink, nest)?
                }
                (Ns::Text, "section" | "index-body" | "index-title")
                | (
                    Ns::Text,
                    "table-of-content" | "illustration-index" | "table-index" | "object-index" | "user-index",
                )
                | (Ns::Text, "alphabetical-index" | "bibliography") => self.blocks(dom, c, sink, list, nest + 1)?,
                (Ns::Text, "change-start") => self.change(dom, c, true),
                (Ns::Text, "change-end") => self.change(dom, c, false),
                (Ns::Text, "change") => {
                    // a deleted paragraph (or more) at block level
                    if let Some(del) = self.deletion(dom, c) {
                        if self.opts.revisions != Revisions::Accept {
                            let mut sub = Sink::default();
                            let saved = self.ins;
                            self.ins = 0;
                            self.blocks_flagged(dom, del, &mut sub, nest)?;
                            self.ins = saved;
                            for b in sub.finish() {
                                sink.push(b);
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// Deleted paragraphs, marked deleted.
    fn blocks_flagged(&mut self, dom: &Dom, del: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        for c in dom.children(del) {
            let n = dom.node(c);
            match (n.ns, n.local) {
                (Ns::Text, "p" | "h") => {
                    let mut buf = ParaBuf::default();
                    let mut ws = true;
                    self.inline(dom, c, DEL, &mut buf, sink, &mut ws, nest + 1)?;
                    sink.push(Block::Para(buf.into_para(0, 0, String::new())));
                }
                (Ns::Table, "table") => self.table(dom, c, sink, nest)?,
                (Ns::Text, "list") => {
                    let mut sub = Sink::default();
                    self.blocks(dom, c, &mut sub, None, nest + 1)?;
                    for b in sub.finish() {
                        sink.push(b);
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn deletion(&mut self, dom: &Dom, c: NodeId) -> Option<NodeId> {
        let id = dom.attr(c, Ns::Text, "change-id")?;
        let ch = self.changes.iter().find(|x| x.0 == id)?;
        self.has_revisions = true;
        ch.2
    }

    /// A paragraph left waiting for the next one (none came): on its own.
    fn flush_carry(&mut self, sink: &mut Sink) {
        if let Some(c) = self.carry.take() {
            if !c.buf.text.is_empty() {
                let (s, l, label) = c.look.unwrap_or_default();
                sink.push(Block::Para(c.buf.into_para(s, l, label)));
            }
        }
    }

    /// A separate text flow (a note, a cell, a text box): paragraphs do not join
    /// across its edges.
    fn flow(&mut self, dom: &Dom, id: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        let carry = self.carry.take();
        let split = core::mem::take(&mut self.split);
        self.blocks(dom, id, sink, None, nest)?;
        self.flush_carry(sink);
        self.carry = carry;
        self.split = split;
        Ok(())
    }

    /// Heading level and outline label of `p` (a `text:h` outside lists), counting it.
    fn heading(&mut self, dom: &Dom, p: NodeId) -> (u8, String) {
        let style_level =
            dom.attr(p, Ns::Text, "outline-level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1).clamp(1, 10);
        if dom.attr(p, Ns::Text, "is-list-header") == Some("true") {
            return (style_level, String::new());
        }
        let l = style_level as usize - 1;
        if dom.attr(p, Ns::Text, "restart-numbering") == Some("true") {
            let v = dom.attr(p, Ns::Text, "start-value").and_then(|v| v.parse::<i64>().ok());
            self.outline.restart(l);
            if let Some(v) = v {
                self.outline.restart_to(l, v.saturating_sub(1));
            }
        }
        let ol = &self.styles.outline;
        let start_of = |l: usize| ol.levels[l].as_ref().map_or(1, |s| s.start);
        self.outline.bump(l, start_of(l), start_of);
        (style_level, label_for(&self.styles.outline, &self.outline, l))
    }

    fn change(&mut self, dom: &Dom, c: NodeId, start: bool) {
        let Some(id) = dom.attr(c, Ns::Text, "change-id") else { return };
        let Some(ch) = self.changes.iter().find(|x| x.0 == id) else { return };
        if !ch.1 {
            return;
        }
        self.has_revisions = true;
        if start {
            self.ins += 1;
        } else {
            self.ins = self.ins.saturating_sub(1);
        }
    }

    fn list(
        &mut self,
        dom: &Dom,
        id: NodeId,
        sink: &mut Sink,
        outer: Option<ListPos>,
        nest: usize,
    ) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        let pos = match outer {
            Some(o) => ListPos { inst: o.inst, level: (o.level + 1).min(9) },
            None => {
                let style = String::from(dom.attr(id, Ns::Text, "style-name").unwrap_or(""));
                let xml_id = dom.attr(id, Ns::Xml, "id").map(String::from);
                let cont_list = dom.attr(id, Ns::Text, "continue-list");
                let cont = dom.attr(id, Ns::Text, "continue-numbering") == Some("true");
                let prev = if let Some(cl) = cont_list {
                    self.lists.iter().rposition(|l| l.ids.iter().any(|i| i == cl))
                } else if cont {
                    self.lists.iter().rposition(|l| l.style == style).or(self.lists.len().checked_sub(1))
                } else {
                    None
                };
                // a continued list is the same list: it shares the counters
                let inst = match prev {
                    Some(i) => {
                        let l = &mut self.lists[i];
                        l.ids.extend(xml_id);
                        if !style.is_empty() {
                            l.style = style;
                        }
                        i
                    }
                    None => {
                        self.lists.push(ListInst {
                            ids: xml_id.into_iter().collect(),
                            style,
                            counters: Counters::default(),
                        });
                        self.lists.len() - 1
                    }
                };
                ListPos { inst, level: 0 }
            }
        };
        for item in dom.children(id) {
            let header = dom.is(item, Ns::Text, "list-header");
            if !header && !dom.is(item, Ns::Text, "list-item") {
                continue;
            }
            if let Some(v) = dom.attr(item, Ns::Text, "start-value").and_then(|v| v.parse::<i64>().ok()) {
                self.lists[pos.inst].counters.restart_to(pos.level, v.saturating_sub(1));
            }
            let mut first = !header;
            for c in dom.children(item) {
                let n = dom.node(c);
                match (n.ns, n.local) {
                    (Ns::Text, "p" | "h") => {
                        self.para(dom, c, sink, Some((pos, first)), None, n.local == "h", nest)?;
                        first = false;
                    }
                    (Ns::Text, "list") => {
                        first = false;
                        self.list(dom, c, sink, Some(pos), nest + 1)?;
                    }
                    (Ns::Table, "table") => self.table(dom, c, sink, nest)?,
                    (Ns::Text, "change-start") => self.change(dom, c, true),
                    (Ns::Text, "change-end") => self.change(dom, c, false),
                    _ => {}
                }
            }
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn para(
        &mut self,
        dom: &Dom,
        p: NodeId,
        sink: &mut Sink,
        item: Option<(ListPos, bool)>,
        _outer: Option<ListPos>,
        heading: bool,
        nest: usize,
    ) -> Result<(), Error> {
        // Inserted and deleted text is flagged run by run (change-start/end can
        // sit anywhere); the paragraph itself only carries hidden.
        let mut flags = 0;
        if let Some(st) = dom.attr(p, Ns::Text, "style-name") {
            if self.styles.hidden(st) {
                flags |= HID;
            }
        }
        let outer_split = core::mem::take(&mut self.split);
        let (mut buf, mut look) = match self.carry.take() {
            Some(c) => (c.buf, c.look),
            None => (ParaBuf::default(), None),
        };
        let mut ws = true;
        let mut after = Sink::default();
        self.inline(dom, p, flags, &mut buf, &mut after, &mut ws, nest)?;
        let splits = core::mem::replace(&mut self.split, outer_split);
        for b in splits {
            sink.push(b);
        }
        let pending = core::mem::take(&mut after.blocks);
        sink.pending.extend(after.pending);
        sink.pending.extend(pending);
        // An insertion still open at the paragraph's end holds its paragraph mark:
        // rejected, the paragraph joins the next one.
        if self.ins > 0 {
            self.has_revisions = true;
            if self.opts.revisions == Revisions::Reject {
                if look.is_none() && !buf.text.is_empty() {
                    look = Some(self.look(dom, p, item, heading));
                }
                self.carry = Some(Carry { buf, look });
                return Ok(());
            }
        }
        let (style_level, list_level, label) = match look {
            Some(l) => l,
            None => self.look(dom, p, item, heading),
        };
        if flags & HID != 0 && !buf.text.is_empty() {
            self.has_hidden = true;
        }
        if flags & HID != 0 && self.opts.hidden == crate::Hidden::Drop && buf.text.is_empty() {
            sink.blocks.append(&mut sink.pending);
            return Ok(());
        }
        sink.push(Block::Para(buf.into_para(style_level, list_level, label)));
        Ok(())
    }

    /// Heading level, list level and label of paragraph `p` (counting it).
    fn look(&mut self, dom: &Dom, p: NodeId, item: Option<(ListPos, bool)>, heading: bool) -> (u8, u8, String) {
        let (mut style_level, mut list_level, mut label) = (0u8, 0u8, String::new());
        if heading {
            if item.is_none() {
                (style_level, label) = self.heading(dom, p);
            } else {
                style_level =
                    dom.attr(p, Ns::Text, "outline-level").and_then(|v| v.parse::<u8>().ok()).unwrap_or(1).clamp(1, 10);
            }
        }
        if let Some((pos, first)) = item {
            if style_level == 0 {
                list_level = pos.level as u8 + 1;
            }
            let style = self.lists[pos.inst].style.clone();
            if let Some(ls) = self.styles.list(&style) {
                if first {
                    let start_of = |l: usize| ls.levels[l].as_ref().map_or(1, |s| s.start);
                    self.lists[pos.inst].counters.bump(pos.level, start_of(pos.level), start_of);
                    label = label_for(ls, &self.lists[pos.inst].counters, pos.level);
                }
            }
        }
        (style_level, list_level, label)
    }

    /// Paragraph content. `ws`: the last character was white space (or the paragraph start).
    #[allow(clippy::too_many_arguments)]
    fn inline(
        &mut self,
        dom: &Dom,
        id: NodeId,
        flags: u8,
        buf: &mut ParaBuf,
        sink: &mut Sink,
        ws: &mut bool,
        nest: usize,
    ) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        for c in dom.children(id) {
            let n = dom.node(c);
            let f = flags | if self.ins > 0 { INS } else { 0 };
            if n.local.is_empty() {
                let mut s = String::with_capacity(n.text.len());
                for ch in n.text.chars() {
                    if matches!(ch, ' ' | '\t' | '\n' | '\r') {
                        if !*ws {
                            s.push(' ');
                            *ws = true;
                        }
                    } else {
                        s.push(ch);
                        *ws = false;
                    }
                }
                self.push(buf, &s, f);
                continue;
            }
            match (n.ns, n.local) {
                (Ns::Text, "s") => {
                    let k: usize = dom.attr(c, Ns::Text, "c").and_then(|v| v.parse().ok()).unwrap_or(1).clamp(1, 1000);
                    self.push(buf, &" ".repeat(k), f);
                    *ws = false;
                }
                (Ns::Text, "tab") => {
                    self.push(buf, "\t", f);
                    *ws = false;
                }
                (Ns::Text, "line-break") => {
                    self.push(buf, "\n", f);
                    *ws = false;
                }
                (Ns::Text, "note") => {
                    if !visible(f, &self.opts) {
                        continue;
                    }
                    let label = dom.child(c, Ns::Text, "note-citation").map(|nc| dom.text(nc)).unwrap_or_default();
                    self.push(buf, &label, f | NOTEREF);
                    *ws = false;
                    if self.opts.notes {
                        let endnote = dom.attr(c, Ns::Text, "note-class") == Some("endnote");
                        let mut sub = Sink::default();
                        if let Some(nb) = dom.child(c, Ns::Text, "note-body") {
                            let saved = self.ins;
                            self.ins = 0;
                            self.flow(dom, nb, &mut sub, nest + 1)?;
                            self.ins = saved;
                        }
                        let kind = if endnote { NoteKind::Endnote } else { NoteKind::Footnote };
                        sink.pending.push(Block::Note(Note { kind, label, blocks: sub.finish() }));
                    }
                }
                (Ns::Text, "change-start") => self.change(dom, c, true),
                (Ns::Text, "change-end") => self.change(dom, c, false),
                (Ns::Text, "change") => {
                    // Deleted content restored at this point. Its paragraphs are
                    // paragraphs: the text so far ends with the first one (in its
                    // look), the middle ones stand alone, the last one goes on
                    // with the rest of this paragraph.
                    if let Some(del) = self.deletion(dom, c) {
                        if self.opts.revisions != Revisions::Accept {
                            let saved = self.ins;
                            self.ins = 0;
                            let dps: Vec<NodeId> = dom
                                .children(del)
                                .filter(|&d| dom.is(d, Ns::Text, "p") || dom.is(d, Ns::Text, "h"))
                                .collect();
                            for (i, &dp) in dps.iter().enumerate() {
                                let mut dws = *ws;
                                self.inline(dom, dp, flags | DEL, buf, sink, &mut dws, nest + 1)?;
                                *ws = dws;
                                if i + 1 < dps.len() {
                                    let (level, label) = if dom.is(dp, Ns::Text, "h") {
                                        self.heading(dom, dp)
                                    } else {
                                        (0, String::new())
                                    };
                                    let done = core::mem::take(buf);
                                    self.split.push(Block::Para(done.into_para(level, 0, label)));
                                    *ws = true;
                                }
                            }
                            self.ins = saved;
                        }
                    }
                }
                (Ns::Text, "span") => {
                    let mut f2 = flags;
                    if dom.attr(c, Ns::Text, "style-name").is_some_and(|s| self.styles.hidden(s)) {
                        f2 |= HID;
                    }
                    self.inline(dom, c, f2, buf, sink, ws, nest + 1)?;
                }
                (Ns::Text, "ruby") => {
                    if let Some(b) = dom.child(c, Ns::Text, "ruby-base") {
                        self.inline(dom, b, flags, buf, sink, ws, nest + 1)?;
                    }
                }
                (Ns::Text, "hidden-text" | "hidden-paragraph") => {
                    // conditional text that is hidden when the condition holds: kept as hidden text
                    let v = dom.attr(c, Ns::Text, "string-value").map(Into::into).unwrap_or_else(|| dom.text(c));
                    self.push(buf, &v, f | HID);
                }
                (
                    Ns::Text,
                    "bookmark"
                    | "bookmark-start"
                    | "bookmark-end"
                    | "reference-mark"
                    | "reference-mark-start"
                    | "reference-mark-end"
                    | "soft-page-break"
                    | "alphabetical-index-mark"
                    | "alphabetical-index-mark-start"
                    | "alphabetical-index-mark-end"
                    | "toc-mark"
                    | "toc-mark-start"
                    | "toc-mark-end"
                    | "user-index-mark"
                    | "user-index-mark-start"
                    | "user-index-mark-end"
                    | "bibliography-mark",
                ) => {}
                (Ns::Office, "annotation" | "annotation-end") => {}
                (Ns::Text, _) => self.inline(dom, c, flags, buf, sink, ws, nest + 1)?,
                (Ns::Draw, _) => self.frames(dom, c, sink, nest + 1)?,
                _ => {}
            }
        }
        Ok(())
    }

    fn push(&mut self, buf: &mut ParaBuf, s: &str, f: u8) {
        if f & HID != 0 && !s.is_empty() {
            self.has_hidden = true;
        }
        buf.push(s, f, &self.opts);
    }

    /// Frames, text boxes and shapes: their paragraphs follow the anchoring paragraph.
    fn frames(&mut self, dom: &Dom, id: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        let n = dom.node(id);
        if n.ns == Ns::Draw && matches!(n.local, "image" | "object" | "object-ole" | "plugin" | "applet") {
            return Ok(());
        }
        let has_text = dom.children(id).any(|c| {
            let m = dom.node(c);
            m.ns == Ns::Text && matches!(m.local, "p" | "h" | "list") || m.ns == Ns::Table && m.local == "table"
        });
        if has_text {
            let mut sub = Sink::default();
            self.flow(dom, id, &mut sub, nest + 1)?;
            sink.pending.extend(sub.finish());
        }
        for c in dom.children(id) {
            if dom.node(c).ns == Ns::Draw {
                self.frames(dom, c, sink, nest + 1)?;
            }
        }
        Ok(())
    }

    fn table(&mut self, dom: &Dom, id: NodeId, sink: &mut Sink, nest: usize) -> Result<(), Error> {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut notes = Vec::new();
        self.rows(dom, id, &mut rows, &mut notes, &mut 0, nest)?;
        sink.pending.extend(notes);
        sink.push(Block::Table(Table { rows }));
        Ok(())
    }

    /// Rows of a table (`cells` counts the cells so far, for the [`MAX_CELLS`] cap).
    fn rows(
        &mut self,
        dom: &Dom,
        id: NodeId,
        rows: &mut Vec<Vec<String>>,
        notes: &mut Vec<Block>,
        cells: &mut usize,
        nest: usize,
    ) -> Result<(), Error> {
        if nest > MAX_NEST {
            return Ok(());
        }
        for c in dom.children(id) {
            let n = dom.node(c);
            if n.ns != Ns::Table {
                continue;
            }
            match n.local {
                "table-header-rows" | "table-rows" | "table-row-group" => {
                    self.rows(dom, c, rows, notes, cells, nest + 1)?
                }
                "table-row" => {
                    let rep: usize =
                        dom.attr(c, Ns::Table, "number-rows-repeated").and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
                    let mut row: Vec<String> = Vec::new();
                    for cell in dom.children(c) {
                        let cn = dom.node(cell);
                        if cn.ns != Ns::Table || !matches!(cn.local, "table-cell" | "covered-table-cell") {
                            continue;
                        }
                        let crep: usize = dom
                            .attr(cell, Ns::Table, "number-columns-repeated")
                            .and_then(|v| v.parse().ok())
                            .unwrap_or(1)
                            .max(1);
                        let text = if cn.local == "table-cell" {
                            let mut sub = Sink::default();
                            self.flow(dom, cell, &mut sub, nest + 1)?;
                            let (nn, other): (Vec<Block>, Vec<Block>) =
                                sub.finish().into_iter().partition(|b| matches!(b, Block::Note(_)));
                            notes.extend(nn);
                            cell_text(&other)
                        } else {
                            String::new()
                        };
                        for _ in 0..crep {
                            if row.len() >= MAX_COLS {
                                break;
                            }
                            row.push(text.clone());
                        }
                    }
                    for _ in 0..rep {
                        if rows.len() >= MAX_ROWS || (!rows.is_empty() && *cells + row.len() > MAX_CELLS) {
                            break;
                        }
                        *cells += row.len();
                        rows.push(row.clone());
                    }
                }
                _ => {}
            }
        }
        Ok(())
    }
}

fn label_for(ls: &ListStyle, c: &Counters, level: usize) -> String {
    label(ls, c, level)
}
