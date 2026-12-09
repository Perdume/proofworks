//! The three forms (양식) and what each does to a document before it is written.
//!
//! - **기본** (`basic`): the answer as it looks; numbered lists `1.` at every
//!   depth, headings unnumbered.
//! - **보고서** (`report`): headings numbered `1.` `가.` `1)` `가)` `(1)` `(가)`
//!   by the writers' outline numbering; lists in the Korean order.
//! - **공문** (`gongmun`): an official letter's items. 공문서 items are not
//!   headings but one numbered hierarchy, `1.` → `가.` → `1)` → `가)` → `(1)`
//!   → `(가)` → `①` → `㉮` (행정업무운영 편람; the order the R2-09 checker
//!   enforces), so headings become items of a numbered list, the text under a
//!   heading becomes the item's indented paragraphs, and a list under a
//!   heading continues one level down (a list under `가.` is numbered `1)`).
//!   "끝." closes the body, two spaces after the last character.

use crate::model::{Block, Doc, Inline, List, ListItem, Style, plain};
use alloc::string::String;
use alloc::vec::Vec;

/// A form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Form {
    #[default]
    Basic,
    Report,
    Gongmun,
}

impl Form {
    /// `basic`, `report` or `gongmun`.
    pub fn from_name(s: &str) -> Option<Form> {
        match s {
            "basic" | "기본" => Some(Form::Basic),
            "report" | "보고서" => Some(Form::Report),
            "gongmun" | "공문" => Some(Form::Gongmun),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Form::Basic => "basic",
            Form::Report => "report",
            Form::Gongmun => "gongmun",
        }
    }
    /// Numbered lists in the Korean order (`1.` `가.` `1)` ...) rather than `1.` everywhere.
    pub fn korean_numbers(self) -> bool {
        self != Form::Basic
    }
    /// Headings carry numbers (report; gongmun has no headings left).
    pub fn heading_numbers(self) -> bool {
        self != Form::Basic
    }
}

/// What the form changed, for the page's summary.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Notes {
    /// Headings that skipped a level (`#` then `###`), brought one level below
    /// the previous heading when headings are numbered.
    pub levels_fixed: u32,
    /// 공문: headings turned into numbered items.
    pub headings_to_items: u32,
    /// 공문: items deeper than the eight official levels.
    pub too_deep: u32,
    /// 공문: "끝." added.
    pub end_mark: bool,
    /// A lone first `#` heading taken as the document's title (report, 공문).
    pub title_heading: bool,
    /// Numbers the answer wrote in front of headings, dropped (report, 공문).
    pub numbers_dropped: u32,
    /// 공문: lines the answer started with `가.`, `1)`, `(1)`, `①`, ...
    /// turned into numbered items, so their symbols follow the level.
    pub lines_to_items: u32,
    /// 공문: notation fixed by the `gongmun` engine (rule, before, after).
    pub fixes: Vec<Fix>,
}

/// One notation fix made in the text (공문).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    pub rule: &'static str,
    pub before: String,
    pub after: String,
}

/// How to shape.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shape {
    pub form: Form,
    /// 공문: close the body with "끝.".
    pub end_mark: bool,
    /// Write a link's address after its text.
    pub link_urls: bool,
    /// 공문: fix dates, times, amounts, spacing and spelling with the `gongmun` engine.
    pub fix_notation: bool,
}

/// Heading levels for numbering: the outline the levels describe, with gaps
/// closed. A heading is one level below the nearest earlier heading of a
/// smaller `#` count, and a sibling of the earlier ones of the same count:
/// `###` `###` `####` `##` → 1, 1, 2, 1. Answers often start at `###` and
/// skip levels; numbering the written levels would show invisible parents
/// (`가.` under no `1.`). Returns the levels and how many changed.
pub fn capped_levels(blocks: &[Block]) -> (Vec<u8>, u32) {
    let mut open: Vec<u8> = Vec::new();
    let mut out = Vec::new();
    let mut fixed = 0;
    // an answer whose headings start at `##` is shifted, not fixed
    let top = top_level(blocks).unwrap_or(1);
    for b in blocks {
        if let Block::Heading { level, .. } = b {
            let l = (*level).clamp(1, 6);
            while open.last().is_some_and(|&o| o >= l) {
                open.pop();
            }
            open.push(l);
            let e = open.len() as u8;
            if e != l + 1 - top.min(l) {
                fixed += 1;
            }
            out.push(e);
        }
    }
    (out, fixed)
}

/// The largest heading size the answer uses (`#` = 1).
fn top_level(blocks: &[Block]) -> Option<u8> {
    blocks
        .iter()
        .filter_map(|b| {
            if let Block::Heading { level, .. } = b {
                Some((*level).clamp(1, 6))
            } else {
                None
            }
        })
        .min()
}

/// A number the answer wrote at the start of a heading (`1) 개요`,
/// `2. 일정`, `가. 목적`, `Ⅰ. 서론`, `(1) 배경`, `① 준비`): dropped when the
/// form numbers headings itself, so `1. 1) 개요` does not happen.
pub fn strip_number(content: &mut [Inline]) -> bool {
    let Some(Inline::Text { text, .. }) = content
        .iter_mut()
        .find(|i| matches!(i, Inline::Text { text, .. } if !text.trim().is_empty()))
    else {
        return false;
    };
    let t = text.trim_start();
    let lead = text.len() - t.len();
    let chars: Vec<(usize, char)> = t.char_indices().collect();
    let mut k = 0;
    let open = chars.first().is_some_and(|&(_, c)| c == '(');
    if open {
        k = 1;
    }
    let start = k;
    let is_tok =
        |c: char| c.is_ascii_digit() || ('Ⅰ'..='Ⅻ').contains(&c) || matches!(c, 'I' | 'V' | 'X');
    while k < chars.len() && is_tok(chars[k].1) {
        k += 1;
    }
    if k == start && k < chars.len() && GANADA.contains(&chars[k].1) {
        k += 1;
    }
    let mut end = None;
    if k > start && k < chars.len() {
        let c = chars[k].1;
        if (open && c == ')') || (!open && (c == '.' || c == ')')) {
            end = Some(k + 1);
        }
    }
    if end.is_none()
        && !open
        && chars
            .first()
            .is_some_and(|&(_, c)| ('①'..='⑳').contains(&c) || ('㉮'..='㉻').contains(&c))
    {
        end = Some(1);
    }
    let Some(e) = end else { return false };
    // a space must follow (so `1.5배 확대` and `3.1절` stay)
    let Some(&(sp, c)) = chars.get(e) else {
        return false;
    };
    if !c.is_whitespace() {
        return false;
    }
    let rest = t[sp..].trim_start();
    if rest.is_empty() {
        return false;
    }
    let new = String::from(rest);
    let _ = lead;
    *text = new;
    true
}

/// Apply a form to a document read from an answer.
pub fn shape(mut doc: Doc, sh: Shape) -> (Doc, Notes) {
    let mut notes = Notes::default();
    if sh.link_urls {
        link_addresses(&mut doc.blocks, sh.form == Form::Gongmun);
    }
    if sh.form == Form::Basic {
        return (doc, notes);
    }
    notes.title_heading = title_heading(&mut doc.blocks);
    let (levels, fixed) = capped_levels(&doc.blocks);
    notes.levels_fixed = fixed;
    for b in doc.blocks.iter_mut() {
        if let Block::Heading { content, .. } = b {
            if strip_number(content) {
                notes.numbers_dropped += 1;
            }
        }
    }
    match sh.form {
        Form::Basic => {}
        Form::Report => {
            // write the levels the numbers follow, so every reader agrees
            let mut k = 0;
            for b in doc.blocks.iter_mut() {
                if let Block::Heading { level, .. } = b {
                    *level = levels[k];
                    k += 1;
                }
            }
        }
        Form::Gongmun => {
            if sh.fix_notation {
                notes.fixes = fix_notation(&mut doc.blocks);
            }
            notes.headings_to_items = levels.len() as u32;
            notes.lines_to_items = literal_items(&mut doc.blocks);
            doc.blocks = items(core::mem::take(&mut doc.blocks), &levels);
            promote_bullets(&mut doc.blocks);
            first_numbers(&mut doc.blocks);
            notes.too_deep = too_deep(&doc.blocks, 0);
            if sh.end_mark {
                notes.end_mark = add_end_mark(&mut doc.blocks);
            }
        }
    }
    (doc, notes)
}

/// An answer that opens with its largest heading and uses that size only
/// once (`# 제목` over `##` sections, or `## 제목` over `###` as Claude and
/// ChatGPT write) opens with its title, not section 1: a bold paragraph, so
/// the sections below are numbered `1.`.
fn title_heading(blocks: &mut [Block]) -> bool {
    let Some(top) = top_level(blocks) else {
        return false;
    };
    let n = blocks
        .iter()
        .filter(|b| matches!(b, Block::Heading { level, .. } if (*level).clamp(1, 6) == top))
        .count();
    if n != 1 {
        return false;
    }
    let Some(Block::Heading { level, content }) = blocks.first_mut() else {
        return false;
    };
    if (*level).clamp(1, 6) != top {
        return false;
    }
    let mut c = core::mem::take(content);
    for i in c.iter_mut() {
        if let Inline::Text { style, .. } = i {
            style.bold = true;
        }
    }
    blocks[0] = Block::Paragraph(c);
    true
}

/// Write each link's address after its text as plain text: " (주소)", or
/// "(주소)" against the word in 공문 (편람: no space before a bracket). Not
/// for `#` anchors, nor when the text already is the address (`www.a.kr` for
/// `http://www.a.kr` too). The writers then get no address to add.
pub fn link_addresses(blocks: &mut [Block], tight: bool) {
    for b in blocks.iter_mut() {
        match b {
            Block::Heading { content, .. }
            | Block::Paragraph(content)
            | Block::Aligned { content, .. } => link_inlines(content, tight),
            Block::List(l) => {
                for it in l.items.iter_mut() {
                    link_addresses(&mut it.blocks, tight);
                }
            }
            Block::Table(t) => {
                for r in t.header.iter_mut().chain(t.rows.iter_mut()) {
                    for c in r.iter_mut() {
                        link_inlines(c, tight);
                    }
                }
            }
            Block::Quote(bs) => link_addresses(bs, tight),
            Block::Code { .. } | Block::Rule | Block::PageBreak | Block::Image(_) => {}
        }
    }
}

fn link_inlines(v: &mut Vec<Inline>, tight: bool) {
    let mut k = 0;
    while k < v.len() {
        let url = match &v[k] {
            Inline::Text { style, .. } => style.link.clone(),
            Inline::Break => None,
        };
        let Some(url) = url else {
            k += 1;
            continue;
        };
        let mut j = k;
        let mut text = String::new();
        while let Some(Inline::Text { text: t, style }) = v.get(j) {
            if style.link.as_ref() != Some(&url) {
                break;
            }
            text.push_str(t);
            j += 1;
        }
        if let Some(sfx) = address_suffix(&text, &url, tight) {
            v.insert(
                j,
                Inline::Text {
                    text: sfx,
                    style: Style::default(),
                },
            );
            j += 1;
        }
        k = j;
    }
}

/// The text written after a link, if any.
pub fn address_suffix(text: &str, url: &str, tight: bool) -> Option<String> {
    let url = url.trim();
    if url.is_empty() || url.starts_with('#') {
        return None;
    }
    let bare = url
        .strip_prefix("mailto:")
        .or_else(|| url.strip_prefix("MAILTO:"))
        .unwrap_or(url);
    let t = text.trim();
    let schemeless = url
        .strip_prefix("http://")
        .or_else(|| url.strip_prefix("https://"))
        .unwrap_or(url);
    let same = |a: &str, b: &str| a.trim_end_matches('/') == b.trim_end_matches('/');
    if t.is_empty() || same(t, url) || same(t, bare) || same(t, schemeless) {
        return None;
    }
    Some(alloc::format!("{}({bare})", if tight { "" } else { " " }))
}

/// Rules of the `gongmun` engine applied to the text of each run: those that
/// fix a written form in place (dates, times, ranges, amounts, colons, commas,
/// a space before a bracket, spelling, spacing). Item, "끝." and 붙임 rules follow from the structure.
pub const FIX_RULES: [&str; 10] = [
    "date",
    "date-weekday",
    "time",
    "range",
    "amount",
    "colon",
    "comma",
    "paren-space",
    "spelling",
    "spacing",
];

fn fix_notation(blocks: &mut [Block]) -> Vec<Fix> {
    let mut fixes = Vec::new();
    let opts = gongmun::Options {
        require_end: false,
        ..gongmun::Options::default()
    };
    let mut runs: Vec<&mut Inline> = Vec::new();
    collect_runs(blocks, &mut runs);
    for i in runs {
        let Inline::Text { text, style } = i else {
            continue;
        };
        if style.code || style.link.is_some() || text.trim().is_empty() {
            continue;
        }
        let found = gongmun::check(text, &opts);
        let found: Vec<gongmun::Finding> = found
            .into_iter()
            .filter(|f| {
                f.level == gongmun::Level::Error
                    && f.fix.is_some()
                    && FIX_RULES.contains(&f.rule_id)
            })
            .collect();
        if found.is_empty() {
            continue;
        }
        for f in &found {
            if fixes.len() < 200 {
                // a few characters around the change, so a removed space shows
                let (s, e) = (f.span.start, f.span.end);
                let cs = text[..s].char_indices().rev().nth(5).map_or(0, |(k, _)| k);
                let ce = text[e..]
                    .char_indices()
                    .nth(6)
                    .map_or(text.len(), |(k, _)| e + k);
                let mut after = String::from(&text[cs..s]);
                after.push_str(f.fix.as_deref().unwrap_or(""));
                after.push_str(&text[e..ce]);
                fixes.push(Fix {
                    rule: f.rule_id,
                    before: String::from(&text[cs..ce]),
                    after,
                });
            }
        }
        *text = gongmun::fix_all_with(text, &FIX_RULES, &opts);
    }
    fixes
}

fn collect_runs<'a>(blocks: &'a mut [Block], out: &mut Vec<&'a mut Inline>) {
    for b in blocks.iter_mut() {
        match b {
            Block::Heading { content, .. }
            | Block::Paragraph(content)
            | Block::Aligned { content, .. } => out.extend(content.iter_mut()),
            Block::List(l) => {
                for it in l.items.iter_mut() {
                    collect_runs(&mut it.blocks, out);
                }
            }
            Block::Table(t) => {
                for r in t.header.iter_mut().chain(t.rows.iter_mut()) {
                    for c in r.iter_mut() {
                        out.extend(c.iter_mut());
                    }
                }
            }
            Block::Quote(bs) => collect_runs(bs, out),
            Block::Code { .. } | Block::Rule | Block::PageBreak | Block::Image(_) => {}
        }
    }
}

/// Whether a paragraph is the 붙임 line (attachments), which stands at the
/// left margin after the body.
fn is_attachment(b: &Block) -> bool {
    match b {
        Block::Paragraph(p) => {
            let t = plain(p);
            let t = t.trim_start();
            t.starts_with("붙임") && !t.starts_with("붙임으로") && !t.starts_with("붙임과")
        }
        _ => false,
    }
}

/// Headings into one numbered hierarchy (see the module notes).
fn items(blocks: Vec<Block>, levels: &[u8]) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    // stack[d] = the open list at depth d; its last item is open
    let mut stack: Vec<List> = Vec::new();
    let mut h = 0usize;
    fn close(stack: &mut Vec<List>, out: &mut Vec<Block>, keep: usize) {
        while stack.len() > keep {
            let Some(list) = stack.pop() else { break };
            let list = Block::List(list);
            match stack.last_mut().and_then(|s| s.items.last_mut()) {
                Some(parent) => parent.blocks.push(list),
                None => out.push(list),
            }
        }
    }
    let mut attachments = false;
    for b in blocks {
        if attachments || is_attachment(&b) {
            // 붙임 and whatever follows it: back at the left margin
            close(&mut stack, &mut out, 0);
            attachments = true;
            out.push(b);
            continue;
        }
        match b {
            Block::Heading { content, .. } => {
                let depth = (levels.get(h).copied().unwrap_or(1) as usize).saturating_sub(1);
                h += 1;
                close(&mut stack, &mut out, depth + 1);
                let item = ListItem {
                    checked: None,
                    blocks: alloc::vec![Block::Paragraph(content)],
                };
                if stack.len() == depth + 1 {
                    stack[depth].items.push(item);
                } else {
                    // a new level (capped levels never skip one): continue a
                    // numbered list written right before it at this level
                    // (`1. 관련` `2. …` then `## 교육 내용` is item 3)
                    let holder = match stack.last_mut().and_then(|s| s.items.last_mut()) {
                        Some(parent) => &mut parent.blocks,
                        None => &mut out,
                    };
                    let mut list = match holder.last() {
                        Some(Block::List(l)) if l.ordered => match holder.pop() {
                            Some(Block::List(l)) => l,
                            _ => List {
                                ordered: true,
                                start: 1,
                                items: Vec::new(),
                            },
                        },
                        _ => List {
                            ordered: true,
                            start: 1,
                            items: Vec::new(),
                        },
                    };
                    list.items.push(item);
                    stack.push(list);
                }
            }
            other => match stack.last_mut().and_then(|s| s.items.last_mut()) {
                Some(open) => open.blocks.push(other),
                None => out.push(other),
            },
        }
    }
    close(&mut stack, &mut out, 0);
    out
}

/// The rank of an item symbol at the start of a line in the official order
/// (`1.` 0, `가.` 1, `1)` 2, `가)` 3, `(1)` 4, `(가)` 5, `①` 6, `㉮` 7) and
/// the byte length of the symbol with the space after it.
pub fn item_symbol(line: &str) -> Option<(u8, usize)> {
    let t = line;
    let mut it = t.char_indices().peekable();
    let (_, c0) = *it.peek()?;
    let digits = |s: &str| s.chars().take_while(|c| c.is_ascii_digit()).count();
    let space_after = |k: usize| t[k..].starts_with(' ') || t[k..].starts_with('\u{a0}');
    if ('①'..='⑳').contains(&c0) || ('㉮'..='㉻').contains(&c0) {
        let rank = if ('①'..='⑳').contains(&c0) { 6 } else { 7 };
        let k = c0.len_utf8();
        return Some((rank, if space_after(k) { k + 1 } else { k }));
    }
    let (open, body) = if c0 == '(' {
        (true, &t[1..])
    } else {
        (false, t)
    };
    let base = if open { 1 } else { 0 };
    let n = digits(body);
    let (num, len) = if (1..=3).contains(&n) {
        (true, n)
    } else {
        match body.chars().next() {
            Some(c) if GANADA.contains(&c) => (false, c.len_utf8()),
            _ => return None,
        }
    };
    let close = body[len..].chars().next()?;
    let rank = match (open, close, num) {
        (false, '.', true) => 0,
        (false, '.', false) => 1,
        (false, ')', true) => 2,
        (false, ')', false) => 3,
        (true, ')', true) => 4,
        (true, ')', false) => 5,
        _ => return None,
    };
    let end = base + len + 1;
    if !space_after(end) {
        return None;
    }
    Some((rank, end + 1))
}

/// 공문: lines of a paragraph that start with an item symbol (`가. 일시`,
/// `1) 준비물`) become numbered items nested by the symbol's rank, so their
/// symbols follow the level they end up at (an AI draft writes `가.` lines
/// under a `1.` item; under a heading that `1.` moves down a level and the
/// lines must become `1)`). Returns how many lines were turned into items.
fn literal_items(blocks: &mut Vec<Block>) -> u32 {
    let mut n = 0;
    let mut k = 0;
    while k < blocks.len() {
        match &mut blocks[k] {
            Block::List(l) => {
                for it in l.items.iter_mut() {
                    n += literal_items(&mut it.blocks);
                }
            }
            Block::Quote(bs) => n += literal_items(bs),
            Block::Paragraph(p) => {
                if let Some((head, list, count)) = split_items(p) {
                    n += count;
                    let mut new = Vec::new();
                    if !head.is_empty() {
                        new.push(Block::Paragraph(head));
                    }
                    new.push(Block::List(list));
                    let len = new.len();
                    blocks.splice(k..k + 1, new);
                    k += len;
                    continue;
                }
            }
            _ => {}
        }
        k += 1;
    }
    n
}

/// Lines of inline content, split at line breaks.
fn lines(p: &[Inline]) -> Vec<Vec<Inline>> {
    let mut out: Vec<Vec<Inline>> = alloc::vec![Vec::new()];
    for i in p {
        match i {
            Inline::Break => out.push(Vec::new()),
            Inline::Text { text, style } => {
                let mut first = true;
                for part in text.split('\n') {
                    if !first {
                        out.push(Vec::new());
                    }
                    first = false;
                    if !part.is_empty() {
                        if let Some(last) = out.last_mut() {
                            last.push(Inline::Text {
                                text: String::from(part),
                                style: style.clone(),
                            });
                        }
                    }
                }
            }
        }
    }
    out
}

fn split_items(p: &[Inline]) -> Option<(Vec<Inline>, List, u32)> {
    let ls = lines(p);
    let rank_of = |l: &Vec<Inline>| -> Option<(u8, usize)> {
        match l.first() {
            Some(Inline::Text { text, style }) if !style.code => item_symbol(text.trim_start()),
            _ => None,
        }
    };
    let first_marked = ls.iter().position(|l| rank_of(l).is_some())?;
    // (rank, list) from the outside in
    let mut stack: Vec<(u8, List)> = Vec::new();
    let mut head: Vec<Inline> = Vec::new();
    let mut count = 0;
    let join = |dst: &mut Vec<Inline>, line: Vec<Inline>| {
        if !dst.is_empty() {
            dst.push(Inline::Break);
        }
        dst.extend(line);
    };
    /// Close the lists past `keep` (at least 1) into their parents' last items.
    fn fold(stack: &mut Vec<(u8, List)>, keep: usize) {
        while stack.len() > keep.max(1) {
            let Some((_, l)) = stack.pop() else { break };
            if let Some(it) = stack
                .last_mut()
                .and_then(|(_, parent)| parent.items.last_mut())
            {
                it.blocks.push(Block::List(l));
            }
        }
    }
    for (k, mut line) in ls.into_iter().enumerate() {
        if k < first_marked {
            join(&mut head, line);
            continue;
        }
        match rank_of(&line) {
            Some((rank, len)) => {
                count += 1;
                // drop the symbol
                if let Some(Inline::Text { text, .. }) = line.first_mut() {
                    let t = text.trim_start();
                    *text = String::from(t.get(len..).unwrap_or(""));
                }
                crate::model::trim_inlines(&mut line);
                let item = ListItem {
                    checked: None,
                    blocks: alloc::vec![Block::Paragraph(line)],
                };
                // close deeper ranks
                while stack.len() > 1 && stack.last().is_some_and(|(r, _)| *r > rank) {
                    let keep = stack.len() - 1;
                    fold(&mut stack, keep);
                }
                match stack.last_mut() {
                    Some((r, l)) if *r == rank => l.items.push(item),
                    Some((r, l)) if *r < rank && !l.items.is_empty() => {
                        stack.push((
                            rank,
                            List {
                                ordered: true,
                                start: 1,
                                items: alloc::vec![item],
                            },
                        ));
                    }
                    Some((_, l)) => l.items.push(item),
                    None => stack.push((
                        rank,
                        List {
                            ordered: true,
                            start: 1,
                            items: alloc::vec![item],
                        },
                    )),
                }
            }
            None => {
                // a line without a symbol continues the item above
                if let Some((_, l)) = stack.last_mut() {
                    if let Some(ListItem { blocks, .. }) = l.items.last_mut() {
                        if let Some(Block::Paragraph(pp)) = blocks.last_mut() {
                            join(pp, line);
                            continue;
                        }
                        blocks.push(Block::Paragraph(line));
                    }
                }
            }
        }
    }
    fold(&mut stack, 1);
    let (_, list) = stack.pop()?;
    Some((head, list, count))
}

/// A numbered task item (`1. [ ] 할 일`, or a task list the 공문 form
/// numbered) carries its box in the text, `☐ 할 일`: Hangul's numbered
/// paragraph has no place for a box (hwpxwrite draws boxes as bullets only),
/// so both files and the preview show the same thing. Returns the boxes moved.
pub fn boxes_in_numbered(blocks: &mut [Block]) -> u32 {
    let mut n = 0;
    for b in blocks.iter_mut() {
        match b {
            Block::List(l) => {
                for it in l.items.iter_mut() {
                    if l.ordered {
                        if let Some(c) = it.checked.take() {
                            let mark = Inline::text(if c { "☑ " } else { "☐ " });
                            match it.blocks.first_mut() {
                                Some(Block::Paragraph(p)) => p.insert(0, mark),
                                _ => it.blocks.insert(0, Block::Paragraph(vec![mark])),
                            }
                            n += 1;
                        }
                    }
                    n += boxes_in_numbered(&mut it.blocks);
                }
            }
            Block::Quote(bs) => n += boxes_in_numbered(bs),
            _ => {}
        }
    }
    n
}

/// 공문: a bullet list that holds a numbered list becomes numbered, so the
/// numbers below it keep the official order level by level. Returns whether
/// `blocks` hold a numbered list.
fn promote_bullets(blocks: &mut [Block]) -> bool {
    let mut any = false;
    for b in blocks.iter_mut() {
        match b {
            Block::List(l) => {
                let mut inner = false;
                for it in l.items.iter_mut() {
                    inner |= promote_bullets(&mut it.blocks);
                }
                if inner && !l.ordered {
                    l.ordered = true;
                    l.start = 1;
                }
                any |= l.ordered;
            }
            Block::Quote(bs) => any |= promote_bullets(bs),
            _ => {}
        }
    }
    any
}

/// 공문 items are numbered from the first symbol (`1.`, `가.`), and the
/// numbered lists in one place are one sequence: `1.` `2.`, a paragraph or
/// table, then `3.` (an answer's `7.` start or restart at `1.` does not count).
fn first_numbers(blocks: &mut [Block]) {
    // the next number at this level: lists in one place form one sequence
    let mut next = 1u32;
    for b in blocks.iter_mut() {
        match b {
            Block::List(l) => {
                if l.ordered {
                    l.start = next;
                    next = next.saturating_add(l.items.len() as u32);
                }
                for it in l.items.iter_mut() {
                    first_numbers(&mut it.blocks);
                }
            }
            Block::Quote(bs) => first_numbers(bs),
            _ => {}
        }
    }
}

/// Numbered items deeper than the eight official levels.
fn too_deep(blocks: &[Block], depth: usize) -> u32 {
    let mut n = 0;
    for b in blocks {
        match b {
            Block::List(l) => {
                if l.ordered && depth >= 8 {
                    n += l.items.len() as u32;
                }
                for it in &l.items {
                    n += too_deep(&it.blocks, depth + 1);
                }
            }
            Block::Quote(bs) => n += too_deep(bs, depth),
            _ => {}
        }
    }
    n
}

const END: &str = "끝.";

/// "  끝." after the last text of the body, or on a line of its own after a
/// table or code. `false` when the body is empty or already ends with it.
pub fn add_end_mark(blocks: &mut Vec<Block>) -> bool {
    // descend to the innermost last block
    let mut cur: &mut Vec<Block> = blocks;
    loop {
        let last_is_container = match cur.last() {
            None => return false,
            Some(Block::List(l)) => l.items.last().is_some_and(|i| !i.blocks.is_empty()),
            Some(Block::Quote(q)) => !q.is_empty(),
            _ => false,
        };
        if !last_is_container {
            break;
        }
        cur = match cur.last_mut() {
            Some(Block::List(l)) => match l.items.last_mut() {
                Some(it) => &mut it.blocks,
                None => return false,
            },
            Some(Block::Quote(q)) => q,
            _ => return false,
        };
    }
    match cur.last_mut() {
        Some(Block::Paragraph(p)) | Some(Block::Heading { content: p, .. }) => {
            let text = plain(p);
            if text.trim_end().ends_with(END) {
                return false;
            }
            while matches!(p.last(), Some(Inline::Break)) {
                p.pop();
            }
            if let Some(Inline::Text { text, .. }) = p.last_mut() {
                let t = String::from(text.trim_end());
                *text = t;
            }
            p.push(Inline::Text {
                text: String::from("  끝."),
                style: Style::default(),
            });
            true
        }
        _ => {
            cur.push(Block::Paragraph(alloc::vec![Inline::Text {
                text: String::from(END),
                style: Style::default()
            }]));
            true
        }
    }
}

/// Writer options for a form.
pub fn docx_options(form: Form, link_urls: bool) -> docxwrite::Options {
    let mut o = match form {
        Form::Basic => docxwrite::Options::basic(),
        Form::Report => docxwrite::Options::report(),
        Form::Gongmun => docxwrite::Options::gongmun(),
    };
    o.list_numbers = if form.korean_numbers() {
        docxwrite::ListNumbers::Korean
    } else {
        docxwrite::ListNumbers::Arabic
    };
    o.link_urls = link_urls;
    o
}

/// Writer options for a form.
pub fn hwpx_options(form: Form, link_urls: bool) -> hwpxwrite::Options {
    let mut o = match form {
        Form::Basic => hwpxwrite::Options::basic(),
        Form::Report => hwpxwrite::Options::report(),
        Form::Gongmun => hwpxwrite::Options::gongmun(),
    };
    o.list_numbers = if form.korean_numbers() {
        hwpxwrite::ListNumbers::Korean
    } else {
        hwpxwrite::ListNumbers::Arabic
    };
    o.link_urls = link_urls;
    o
}

// ---------------------------------------------------------------- labels

const GANADA: [char; 14] = [
    '가', '나', '다', '라', '마', '바', '사', '아', '자', '차', '카', '타', '파', '하',
];

fn ganada(n: u32) -> char {
    GANADA[((n.max(1) - 1) % 14) as usize]
}

fn circled(n: u32) -> String {
    let c = match n {
        1..=20 => char::from_u32(0x2460 + n - 1),
        21..=35 => char::from_u32(0x3251 + n - 21),
        36..=50 => char::from_u32(0x32B1 + n - 36),
        _ => None,
    };
    match c {
        Some(c) => String::from(c),
        None => alloc::format!("({n})"),
    }
}

/// The label of the `n`-th item (from `start`) of a numbered list at `depth`,
/// as the writers number it: `1.` `가.` `1)` `가)` `(1)` `(가)` `①` `㉮`
/// (official order) with Korean numbers, `1.` otherwise.
pub fn number_label(korean: bool, depth: usize, n: u32) -> String {
    if !korean {
        return alloc::format!("{n}.");
    }
    match depth {
        0 => alloc::format!("{n}."),
        1 => alloc::format!("{}.", ganada(n)),
        2 => alloc::format!("{n})"),
        3 => alloc::format!("{})", ganada(n)),
        4 => alloc::format!("({n})"),
        5 => alloc::format!("({})", ganada(n)),
        6 => circled(n),
        7 => String::from(char::from_u32(0x326E + (n.max(1) - 1) % 14).unwrap_or('㉮')),
        _ => alloc::format!("{n}."),
    }
}

/// Bullet by depth.
pub fn bullet(depth: usize) -> &'static str {
    ["•", "◦", "▪"][depth % 3]
}
