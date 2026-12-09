//! Phase 2: inlines (CommonMark 0.31.2 §6), a port of the algorithm of cmark's
//! `inlines.c` (delimiter stack with per-kind lower bounds, bracket stack, cached backtick
//! positions), plus GFM strikethrough, extended autolinks and footnote references from
//! cmark-gfm, math spans, and the CJK-friendly emphasis amendment.
//!
//! Every scan is bounded so the whole pass stays linear: unmatched `<!--`, `<?`, `<!X`,
//! `<![CDATA[`, `\(`, `\[` and `$$` disable further searches for their closer once a search
//! reached the end, backtick runs are cached by length, link destinations stop after 32
//! nested parentheses, labels after 999 bytes, and reference expansion is capped.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Options;
use crate::block::bytes_to_string;
use crate::entity::{unescape, unescape_entity, unescape_into};
use crate::node::*;
use crate::scan::*;
use crate::unicode::{case_fold_into, char_at, char_before, is_cjk, is_ivs, is_punct, is_punct_p, is_space, is_svs};

const MAX_BACKTICKS: usize = 1000;
const MAX_LINK_LABEL_LENGTH: usize = 999;

// ------------------------------------------------------------------ references

struct Ref {
    url: String,
    title: String,
    size: usize,
}

/// Link reference definitions by normalized label (first definition wins), with cmark's
/// cap on the total text that references may expand to.
pub(crate) struct RefMap {
    map: BTreeMap<Vec<u8>, Ref>,
    used: usize,
    max: usize,
}

impl RefMap {
    pub fn new(input_len: usize) -> RefMap {
        RefMap { map: BTreeMap::new(), used: 0, max: input_len.max(100_000) }
    }

    fn insert(&mut self, label: &[u8], url: &[u8], title: &[u8]) {
        let Some(key) = normalize_label(label) else { return };
        if self.map.contains_key(&key) {
            return;
        }
        let url = clean_url(url);
        let title = clean_title(title);
        let size = url.len() + title.len();
        self.map.insert(key, Ref { url: bytes_to_string(url), title: bytes_to_string(title), size });
    }

    fn lookup(&mut self, label: &[u8]) -> Option<(String, String)> {
        if label.is_empty() || label.len() > MAX_LINK_LABEL_LENGTH + 1 || self.map.is_empty() {
            return None;
        }
        let key = normalize_label(label)?;
        let r = self.map.get(&key)?;
        if r.size > self.max - self.used.min(self.max) {
            return None;
        }
        self.used += r.size;
        Some((r.url.clone(), r.title.clone()))
    }
}

/// Case fold, trim, and collapse internal whitespace; `None` if nothing is left.
pub(crate) fn normalize_label(label: &[u8]) -> Option<Vec<u8>> {
    let mut folded = Vec::with_capacity(label.len());
    case_fold_into(&mut folded, label);
    let mut out = Vec::with_capacity(folded.len());
    let mut space = false;
    for &c in &folded {
        if is_ws(c) {
            space = true;
        } else {
            if space && !out.is_empty() {
                out.push(b' ');
            }
            space = false;
            out.push(c);
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn trim_ws(s: &[u8]) -> &[u8] {
    let a = s.iter().position(|&c| !is_ws(c)).unwrap_or(s.len());
    let b = s.iter().rposition(|&c| !is_ws(c)).map_or(a, |e| e + 1);
    &s[a..b.max(a)]
}

fn clean_url(url: &[u8]) -> Vec<u8> {
    unescape(trim_ws(url), true)
}

fn clean_title(title: &[u8]) -> Vec<u8> {
    if title.is_empty() {
        return Vec::new();
    }
    let first = title[0];
    let last = title[title.len() - 1];
    if title.len() >= 2
        && ((first == b'\'' && last == b'\'') || (first == b'(' && last == b')') || (first == b'"' && last == b'"'))
    {
        unescape(&title[1..title.len() - 1], true)
    } else {
        unescape(title, true)
    }
}

/// Link label `[...]` at `pos`: returns (end position after `]`, raw label trimmed).
fn link_label(s: &[u8], pos: usize) -> Option<(usize, &[u8])> {
    if at(s, pos) != b'[' {
        return None;
    }
    let mut i = pos + 1;
    let mut length = 0usize;
    loop {
        let c = at(s, i);
        if i >= s.len() || c == b'[' || c == b']' {
            break;
        }
        if c == b'\\' {
            i += 1;
            length += 1;
            if at(s, i).is_ascii_punctuation() && i < s.len() {
                i += 1;
                length += 1;
            }
        } else {
            i += 1;
            length += 1;
        }
        if length > MAX_LINK_LABEL_LENGTH {
            return None;
        }
    }
    if at(s, i) == b']' && i < s.len() { Some((i + 1, trim_ws(&s[pos + 1..i]))) } else { None }
}

/// Link destination at `offset`: returns (bytes consumed, destination slice).
fn manual_scan_link_url(s: &[u8], offset: usize) -> Option<(usize, usize, usize)> {
    let mut i = offset;
    if at(s, i) == b'<' && i < s.len() {
        i += 1;
        loop {
            if i >= s.len() {
                return None;
            }
            match s[i] {
                b'>' => {
                    i += 1;
                    break;
                }
                b'\\' => {
                    if i + 1 < s.len() && s[i + 1] != b'\n' {
                        i += 2;
                    } else {
                        return None;
                    }
                }
                b'\n' | b'<' => return None,
                _ => i += 1,
            }
        }
        if i >= s.len() {
            return None;
        }
        Some((i - offset, offset + 1, i - 1))
    } else {
        let mut nb_p = 0usize;
        while i < s.len() {
            let c = s[i];
            if c == b'\\' && i + 1 < s.len() && s[i + 1].is_ascii_punctuation() {
                i += 2;
            } else if c == b'(' {
                nb_p += 1;
                i += 1;
                if nb_p > 32 {
                    return None;
                }
            } else if c == b')' {
                if nb_p == 0 {
                    break;
                }
                nb_p -= 1;
                i += 1;
            } else if is_ws(c) {
                if i == offset {
                    return None;
                }
                break;
            } else if c < 0x20 || c == 0x7F {
                // ASCII control characters end the destination like spaces do.
                if i == offset {
                    return None;
                }
                break;
            } else {
                i += 1;
            }
        }
        if i >= s.len() || nb_p != 0 {
            return None;
        }
        Some((i - offset, offset, i))
    }
}

fn skip_spaces(s: &[u8], mut i: usize) -> usize {
    while at(s, i) == b' ' || at(s, i) == b'\t' {
        i += 1;
    }
    i
}

/// Skip one line ending; returns (new position, whether a line end or the end was seen).
fn skip_line_end(s: &[u8], mut i: usize) -> (usize, bool) {
    let mut seen = false;
    if at(s, i) == b'\r' {
        i += 1;
        seen = true;
    }
    if at(s, i) == b'\n' {
        i += 1;
        seen = true;
    }
    (i, seen || i >= s.len())
}

fn spnl(s: &[u8], i: usize) -> usize {
    let i = skip_spaces(s, i);
    let (j, seen) = skip_line_end(s, i);
    if seen && j > i { skip_spaces(s, j) } else { i }
}

/// Parse one link reference definition at the start of `s`. Returns the bytes consumed
/// (0 if there is none) and records the definition.
pub(crate) fn parse_reference(s: &[u8], refmap: &mut RefMap) -> usize {
    let Some((mut pos, label)) = link_label(s, 0) else { return 0 };
    if label.is_empty() {
        return 0;
    }
    if at(s, pos) != b':' || pos >= s.len() {
        return 0;
    }
    pos += 1;
    pos = spnl(s, pos);
    let Some((n, ua, ub)) = manual_scan_link_url(s, pos) else { return 0 };
    pos += n;
    let beforetitle = pos;
    pos = spnl(s, pos);
    let matchlen = if pos == beforetitle { 0 } else { link_title(s, pos) };
    let mut title: &[u8] = &[];
    if matchlen > 0 {
        title = &s[pos..pos + matchlen];
        pos += matchlen;
    } else {
        pos = beforetitle;
    }
    pos = skip_spaces(s, pos);
    let (p2, seen) = skip_line_end(s, pos);
    if seen {
        pos = p2;
    } else if matchlen > 0 {
        pos = skip_spaces(s, beforetitle);
        let (p3, seen) = skip_line_end(s, pos);
        if !seen {
            return 0;
        }
        pos = p3;
        title = &[];
    } else {
        return 0;
    }
    refmap.insert(label, &s[ua..ub], title);
    pos
}

// ------------------------------------------------------------------ subject

#[derive(Clone, Copy)]
struct Delim {
    prev: u32,
    next: u32,
    node: u32,
    position: usize,
    length: usize,
    ch: u8,
    can_open: bool,
    can_close: bool,
}

#[derive(Clone, Copy)]
struct Bracket {
    node: u32,
    position: usize,
    image: bool,
    bracket_after: bool,
}

/// Shared state for every inline subject of one document.
pub(crate) struct InlineCtx<'a> {
    pub opts: &'a Options,
    pub refmap: &'a mut RefMap,
    /// cmark's per-subject `backticks` table (last position of a run of each length), kept
    /// for the whole document and reset entry by entry (`backticks_set`), so a paragraph
    /// with a code span does not pay for zeroing all 1,001 entries.
    backticks: Vec<usize>,
    backticks_set: Vec<u16>,
}

impl<'a> InlineCtx<'a> {
    pub fn new(opts: &'a Options, refmap: &'a mut RefMap) -> InlineCtx<'a> {
        InlineCtx { opts, refmap, backticks: Vec::new(), backticks_set: Vec::new() }
    }
}

struct Subject<'s, 'c, 'a> {
    input: &'s [u8],
    pos: usize,
    arena: &'s mut Arena,
    ctx: &'c mut InlineCtx<'a>,
    delims: Vec<Delim>,
    last_delim: u32,
    brackets: Vec<Bracket>,
    scanned_for_backticks: bool,
    no_link_openers: bool,
    skip_comment: bool,
    skip_pi: bool,
    skip_decl: bool,
    skip_cdata: bool,
    no_math_dd: bool,
    no_math_paren: bool,
    no_math_bracket: bool,
}

/// Parse `content` as inlines appended to `parent`.
pub(crate) fn parse_inlines(arena: &mut Arena, ctx: &mut InlineCtx<'_>, parent: u32, content: &[u8]) {
    let mut end = content.len();
    while end > 0 && is_ws(content[end - 1]) {
        end -= 1;
    }
    let mut subj = Subject {
        input: &content[..end],
        pos: 0,
        arena,
        ctx,
        delims: Vec::new(),
        last_delim: NIL,
        brackets: Vec::new(),
        scanned_for_backticks: false,
        no_link_openers: true,
        skip_comment: false,
        skip_pi: false,
        skip_decl: false,
        skip_cdata: false,
        no_math_dd: false,
        no_math_paren: false,
        no_math_bracket: false,
    };
    while subj.pos < subj.input.len() {
        subj.parse_inline(parent);
    }
    subj.process_emphasis(0);
    let ctx = &mut *subj.ctx;
    for &n in &ctx.backticks_set {
        ctx.backticks[n as usize] = 0;
    }
    ctx.backticks_set.clear();
    let autolinks = subj.ctx.opts.autolinks;
    postprocess(subj.arena, parent, autolinks);
}

impl Subject<'_, '_, '_> {
    #[inline]
    fn peek(&self) -> u8 {
        at(self.input, self.pos)
    }

    fn text(&mut self, bytes: &[u8]) -> u32 {
        self.arena.add(NodeKind::Text(bytes_to_string(bytes.to_vec())))
    }

    fn text_str(&mut self, s: &str) -> u32 {
        self.arena.add(NodeKind::Text(String::from(s)))
    }

    fn is_special(&self, i: usize) -> bool {
        let c = self.input[i];
        match c {
            b'\n' | b'\r' | b'\\' | b'`' | b'&' | b'_' | b'*' | b'[' | b']' | b'<' | b'!' => true,
            b'~' => self.ctx.opts.strikethrough,
            b'$' => self.ctx.opts.math,
            b':' => self.ctx.opts.autolinks && at(self.input, i + 1) == b'/' && at(self.input, i + 2) == b'/',
            b'w' => {
                self.ctx.opts.autolinks
                    && self.input[i..].starts_with(b"www.")
                    && (i == 0 || {
                        let p = self.input[i - 1];
                        b"*_~(".contains(&p) || is_ws(p)
                    })
            }
            _ => false,
        }
    }

    fn find_special_char(&self) -> usize {
        let mut n = self.pos + 1;
        while n < self.input.len() {
            if self.is_special(n) {
                return n;
            }
            n += 1;
        }
        self.input.len()
    }

    fn parse_inline(&mut self, parent: u32) {
        let c = self.peek();
        let new = match c {
            b'\r' | b'\n' => Some(self.handle_newline()),
            b'`' => Some(self.handle_backticks()),
            b'\\' => Some(self.handle_backslash()),
            b'&' => Some(self.handle_entity()),
            b'<' => Some(self.handle_pointy_brace()),
            b'*' | b'_' => Some(self.handle_delim(c)),
            b'~' if self.ctx.opts.strikethrough => Some(self.handle_tilde()),
            b'$' if self.ctx.opts.math => Some(self.handle_dollar()),
            b'[' => {
                self.pos += 1;
                let n = self.text_str("[");
                self.push_bracket(false, n);
                Some(n)
            }
            b']' => self.handle_close_bracket(parent),
            b'!' => {
                self.pos += 1;
                // cmark-gfm: `![^` opens no image, so `text![^1]` is a footnote reference.
                if self.peek() == b'[' && !(self.ctx.opts.footnotes && at(self.input, self.pos + 1) == b'^') {
                    self.pos += 1;
                    let n = self.text_str("![");
                    self.push_bracket(true, n);
                    Some(n)
                } else {
                    Some(self.text_str("!"))
                }
            }
            b':' if self.is_special(self.pos) && self.brackets.is_empty() => match self.url_match(parent) {
                Some(n) => Some(n),
                None => Some(self.text_run()),
            },
            b'w' if self.is_special(self.pos) && self.brackets.is_empty() => match self.www_match() {
                Some(n) => Some(n),
                None => Some(self.text_run()),
            },
            _ => Some(self.text_run()),
        };
        if let Some(n) = new {
            self.arena.append(parent, n);
        }
    }

    fn text_run(&mut self) -> u32 {
        let start = self.pos;
        let end = self.find_special_char();
        self.pos = end;
        let mut e = end;
        if is_line_end(self.peek()) {
            while e > start && is_ws(self.input[e - 1]) {
                e -= 1;
            }
        }
        let input = self.input;
        self.text(&input[start..e])
    }

    fn handle_newline(&mut self) -> u32 {
        let nlpos = self.pos;
        if self.peek() == b'\r' {
            self.pos += 1;
        }
        if self.peek() == b'\n' {
            self.pos += 1;
        }
        self.pos = skip_spaces(self.input, self.pos);
        if nlpos > 1 && self.input[nlpos - 1] == b' ' && self.input[nlpos - 2] == b' ' {
            self.arena.add(NodeKind::HardBreak)
        } else {
            self.arena.add(NodeKind::SoftBreak)
        }
    }

    fn scan_to_closing_backticks(&mut self, open_len: usize) -> Option<usize> {
        if open_len > MAX_BACKTICKS {
            return None;
        }
        if self.ctx.backticks.is_empty() {
            self.ctx.backticks.resize(MAX_BACKTICKS + 1, 0);
        }
        if self.scanned_for_backticks && self.ctx.backticks[open_len] <= self.pos {
            return None;
        }
        loop {
            while self.pos < self.input.len() && self.input[self.pos] != b'`' {
                self.pos += 1;
            }
            if self.pos >= self.input.len() {
                break;
            }
            let mut n = 0;
            while self.peek() == b'`' && self.pos < self.input.len() {
                self.pos += 1;
                n += 1;
            }
            if n <= MAX_BACKTICKS {
                if self.ctx.backticks[n] == 0 {
                    self.ctx.backticks_set.push(n as u16);
                }
                self.ctx.backticks[n] = self.pos - n;
            }
            if n == open_len {
                return Some(self.pos);
            }
        }
        self.scanned_for_backticks = true;
        None
    }

    fn handle_backticks(&mut self) -> u32 {
        let init = self.pos;
        while self.peek() == b'`' && self.pos < self.input.len() {
            self.pos += 1;
        }
        let open_len = self.pos - init;
        let start = self.pos;
        match self.scan_to_closing_backticks(open_len) {
            None => {
                self.pos = start;
                let input = self.input;
                self.text(&input[init..start])
            }
            Some(end) => {
                let raw = &self.input[start..end - open_len];
                let mut buf: Vec<u8> = Vec::with_capacity(raw.len());
                let mut nonspace = false;
                let mut r = 0;
                while r < raw.len() {
                    match raw[r] {
                        b'\r' => {
                            if at(raw, r + 1) != b'\n' {
                                buf.push(b' ');
                            }
                        }
                        b'\n' => buf.push(b' '),
                        c => buf.push(c),
                    }
                    if raw[r] != b' ' {
                        nonspace = true;
                    }
                    r += 1;
                }
                if nonspace && buf.len() >= 2 && buf[0] == b' ' && buf[buf.len() - 1] == b' ' {
                    buf.pop();
                    buf.remove(0);
                }
                self.arena.add(NodeKind::Code(bytes_to_string(buf)))
            }
        }
    }

    fn handle_backslash(&mut self) -> u32 {
        let next = at(self.input, self.pos + 1);
        if self.ctx.opts.math && (next == b'(' || next == b'[') {
            if let Some(n) = self.try_bracket_math(next) {
                return n;
            }
        }
        self.pos += 1;
        let c = self.peek();
        if c.is_ascii_punctuation() && self.pos < self.input.len() {
            self.pos += 1;
            let input = self.input;
            self.text(&input[self.pos - 1..self.pos])
        } else if self.pos < self.input.len() && is_line_end(c) {
            let (p, _) = skip_line_end(self.input, self.pos);
            self.pos = p;
            self.arena.add(NodeKind::HardBreak)
        } else {
            self.text_str("\\")
        }
    }

    fn handle_entity(&mut self) -> u32 {
        self.pos += 1;
        let mut out = Vec::new();
        let n = unescape_entity(&mut out, &self.input[self.pos..]);
        if n == 0 {
            return self.text_str("&");
        }
        self.pos += n;
        self.arena.add(NodeKind::Text(bytes_to_string(out)))
    }

    fn make_autolink(&mut self, url: &[u8], email: bool) -> u32 {
        let url = trim_ws(url);
        let mut dest = Vec::with_capacity(url.len() + 7);
        if email {
            dest.extend_from_slice(b"mailto:");
        }
        unescape_into(&mut dest, url, false);
        let link =
            self.arena.add(NodeKind::Link(Link { url: bytes_to_string(dest), title: String::new(), autolink: true }));
        let text = unescape(url, false);
        let t = self.arena.add(NodeKind::Text(bytes_to_string(text)));
        self.arena.append(link, t);
        link
    }

    fn handle_pointy_brace(&mut self) -> u32 {
        self.pos += 1; // past '<'
        let s = self.input;
        let p = self.pos;
        let n = autolink_uri(s, p);
        if n > 0 {
            self.pos += n;
            return self.make_autolink(&s[p..p + n - 1], false);
        }
        let n = autolink_email(s, p);
        if n > 0 {
            self.pos += n;
            return self.make_autolink(&s[p..p + n - 1], true);
        }
        let mut matchlen = 0usize;
        if p + 2 <= s.len() {
            let c = s[p];
            if c == b'!' {
                let r = &s[p..];
                if r.starts_with(b"!-->") {
                    matchlen = 4;
                } else if r.starts_with(b"!--->") {
                    matchlen = 5;
                } else if r.starts_with(b"!--") {
                    if !self.skip_comment {
                        match find_from(s, p + 3, b"-->") {
                            Some(q) => matchlen = q + 3 - p,
                            None => self.skip_comment = true,
                        }
                    }
                } else if r.starts_with(b"![CDATA[") {
                    if !self.skip_cdata {
                        match find_from(s, p + 8, b"]]>") {
                            Some(q) => matchlen = q + 3 - p,
                            None => self.skip_cdata = true,
                        }
                    }
                } else if at(r, 1).is_ascii_alphabetic() && !self.skip_decl {
                    match find_from(s, p + 2, b">") {
                        Some(q) => matchlen = q + 1 - p,
                        None => self.skip_decl = true,
                    }
                }
            } else if c == b'?' {
                if !self.skip_pi {
                    match find_from(s, p + 1, b"?>") {
                        Some(q) => matchlen = q + 2 - p,
                        None => self.skip_pi = true,
                    }
                }
            } else if c == b'/' {
                matchlen = close_tag(s, p);
            } else {
                matchlen = open_tag(s, p);
            }
        }
        if matchlen > 0 {
            self.pos += matchlen;
            let html = bytes_to_string(s[p - 1..p + matchlen].to_vec());
            return self.arena.add(NodeKind::HtmlInline(html));
        }
        self.text_str("<")
    }

    /// Classify the delimiter run at `self.pos` (not yet consumed) and consume it.
    fn scan_delims(&mut self, c: u8) -> (usize, bool, bool) {
        let s = self.input;
        let before = char_before(s, self.pos);
        let start = self.pos;
        while self.pos < s.len() && s[self.pos] == c {
            self.pos += 1;
        }
        let n = self.pos - start;
        let after = char_at(s, self.pos);
        let (left, right, punct_before, punct_after) = if self.ctx.opts.cjk_friendly {
            cjk_flanking(s, before, after)
        } else {
            let b = before.map_or('\n', |x| x.0);
            let a = after.unwrap_or('\n');
            let left = !is_space(a) && (!is_punct(a) || is_space(b) || is_punct(b));
            let right = !is_space(b) && (!is_punct(b) || is_space(a) || is_punct(a));
            (left, right, is_punct(b), is_punct(a))
        };
        if c == b'_' {
            (n, left && (!right || punct_before), right && (!left || punct_after))
        } else {
            (n, left, right)
        }
    }

    fn push_delim(&mut self, ch: u8, can_open: bool, can_close: bool, node: u32, length: usize) {
        let idx = self.delims.len() as u32;
        self.delims.push(Delim {
            prev: self.last_delim,
            next: NIL,
            node,
            position: self.pos,
            length,
            ch,
            can_open,
            can_close,
        });
        if self.last_delim != NIL {
            self.delims[self.last_delim as usize].next = idx;
        }
        self.last_delim = idx;
    }

    fn remove_delim(&mut self, d: u32) {
        let Delim { prev, next, .. } = self.delims[d as usize];
        if next == NIL {
            self.last_delim = prev;
        } else {
            self.delims[next as usize].prev = prev;
        }
        if prev != NIL {
            self.delims[prev as usize].next = next;
        }
    }

    fn handle_delim(&mut self, c: u8) -> u32 {
        let start = self.pos;
        let (n, can_open, can_close) = self.scan_delims(c);
        let input = self.input;
        let node = self.text(&input[start..start + n]);
        if can_open || can_close {
            self.push_delim(c, can_open, can_close, node, n);
        }
        node
    }

    fn handle_tilde(&mut self) -> u32 {
        let start = self.pos;
        let (n, left, right) = {
            let s = self.input;
            let before = char_before(s, self.pos);
            let mut p = self.pos;
            while p < s.len() && s[p] == b'~' {
                p += 1;
            }
            let after = char_at(s, p);
            let (l, r) = if self.ctx.opts.cjk_friendly {
                let (l, r, _, _) = cjk_flanking(s, before, after);
                (l, r)
            } else {
                let b = before.map_or('\n', |x| x.0);
                let a = after.unwrap_or('\n');
                (
                    !is_space(a) && (!is_punct(a) || is_space(b) || is_punct(b)),
                    !is_space(b) && (!is_punct(b) || is_space(a) || is_punct(a)),
                )
            };
            (p - self.pos, l, r)
        };
        self.pos += n;
        let input = self.input;
        let node = self.text(&input[start..start + n]);
        if (left || right) && (n == 2 || (n == 1 && !self.ctx.opts.strikethrough_double_tilde)) {
            self.push_delim(b'~', left, right, node, n);
        }
        node
    }

    fn push_bracket(&mut self, image: bool, node: u32) {
        if let Some(last) = self.brackets.last_mut() {
            last.bracket_after = true;
        }
        self.brackets.push(Bracket { node, position: self.pos, image, bracket_after: false });
        if !image {
            self.no_link_openers = false;
        }
    }

    fn delim_len(&self, d: u32) -> usize {
        match self.arena.kind(self.delims[d as usize].node) {
            NodeKind::Text(t) => t.len(),
            _ => 0,
        }
    }

    fn process_emphasis(&mut self, stack_bottom: usize) {
        let mut openers_bottom = [[stack_bottom; 6]; 3];
        let mut closer = NIL;
        let mut cand = self.last_delim;
        while cand != NIL && self.delims[cand as usize].position >= stack_bottom {
            closer = cand;
            cand = self.delims[cand as usize].prev;
        }
        while closer != NIL {
            let cl = self.delims[closer as usize];
            if cl.can_close {
                let ci = match cl.ch {
                    b'*' => 0,
                    b'_' => 1,
                    _ => 2,
                };
                let bi = if cl.can_open { 3 } else { 0 } + cl.length % 3;
                let mut opener = cl.prev;
                let mut found = false;
                while opener != NIL && self.delims[opener as usize].position >= openers_bottom[ci][bi] {
                    let op = self.delims[opener as usize];
                    if op.can_open
                        && op.ch == cl.ch
                        && (!(cl.can_open || op.can_close) || cl.length % 3 == 0 || (op.length + cl.length) % 3 != 0)
                    {
                        found = true;
                        break;
                    }
                    opener = op.prev;
                }
                let old_closer = closer;
                if found {
                    closer = if cl.ch == b'~' {
                        self.insert_strike(opener, closer)
                    } else {
                        self.insert_emph(opener, closer)
                    };
                } else {
                    closer = cl.next;
                    openers_bottom[ci][bi] = cl.position;
                    if !cl.can_open {
                        self.remove_delim(old_closer);
                    }
                }
            } else {
                closer = cl.next;
            }
        }
        while self.last_delim != NIL && self.delims[self.last_delim as usize].position >= stack_bottom {
            self.remove_delim(self.last_delim);
        }
    }

    fn remove_delims_between(&mut self, opener: u32, closer: u32) {
        let mut d = self.delims[closer as usize].prev;
        while d != NIL && d != opener {
            let p = self.delims[d as usize].prev;
            self.remove_delim(d);
            d = p;
        }
    }

    fn insert_emph(&mut self, opener: u32, closer: u32) -> u32 {
        let o_node = self.delims[opener as usize].node;
        let c_node = self.delims[closer as usize].node;
        let o_num = self.delim_len(opener);
        let c_num = self.delim_len(closer);
        let use_delims = if c_num >= 2 && o_num >= 2 { 2 } else { 1 };
        if let NodeKind::Text(t) = self.arena.kind_mut(o_node) {
            t.truncate(o_num - use_delims);
        }
        if let NodeKind::Text(t) = self.arena.kind_mut(c_node) {
            t.truncate(c_num - use_delims);
        }
        self.remove_delims_between(opener, closer);
        let emph = self.arena.add(if use_delims == 1 { NodeKind::Emph } else { NodeKind::Strong });
        let mut tmp = self.arena.next(o_node);
        while tmp != NIL && tmp != c_node {
            let nx = self.arena.next(tmp);
            self.arena.unlink(tmp);
            self.arena.append(emph, tmp);
            tmp = nx;
        }
        self.arena.insert_after(o_node, emph);
        if o_num - use_delims == 0 {
            self.arena.unlink(o_node);
            self.remove_delim(opener);
        }
        let mut closer = closer;
        if c_num - use_delims == 0 {
            self.arena.unlink(c_node);
            let nx = self.delims[closer as usize].next;
            self.remove_delim(closer);
            closer = nx;
        }
        closer
    }

    fn insert_strike(&mut self, opener: u32, closer: u32) -> u32 {
        let res = self.delims[closer as usize].next;
        let o_node = self.delims[opener as usize].node;
        let c_node = self.delims[closer as usize].node;
        if self.delim_len(opener) == self.delim_len(closer) {
            let strike = self.arena.add(NodeKind::Strikethrough);
            let mut tmp = self.arena.next(o_node);
            while tmp != NIL && tmp != c_node {
                let nx = self.arena.next(tmp);
                self.arena.unlink(tmp);
                self.arena.append(strike, tmp);
                tmp = nx;
            }
            self.arena.insert_after(o_node, strike);
            self.arena.unlink(o_node);
            self.arena.unlink(c_node);
        }
        let mut d = closer;
        while d != NIL && d != opener {
            let p = self.delims[d as usize].prev;
            self.remove_delim(d);
            d = p;
        }
        self.remove_delim(opener);
        res
    }

    fn handle_close_bracket(&mut self, _parent: u32) -> Option<u32> {
        self.pos += 1;
        let initial_pos = self.pos;
        let Some(&opener) = self.brackets.last() else {
            return Some(self.text_str("]"));
        };
        if !opener.image && self.no_link_openers {
            self.brackets.pop();
            return Some(self.text_str("]"));
        }
        let s = self.input;
        let after_link_text_pos = self.pos;
        let mut found: Option<(String, String)> = None;

        // Inline link
        if self.peek() == b'(' {
            let sps = spacechars(s, self.pos + 1);
            if let Some((n, ua, ub)) = manual_scan_link_url(s, self.pos + 1 + sps) {
                let endurl = self.pos + 1 + sps + n;
                let starttitle = endurl + spacechars(s, endurl);
                let endtitle = if starttitle == endurl { starttitle } else { starttitle + link_title(s, starttitle) };
                let endall = endtitle + spacechars(s, endtitle);
                if at(s, endall) == b')' && endall < s.len() {
                    self.pos = endall + 1;
                    let url = clean_url(&s[ua..ub]);
                    let title = clean_title(&s[starttitle..endtitle]);
                    found = Some((bytes_to_string(url), bytes_to_string(title)));
                } else {
                    self.pos = after_link_text_pos;
                }
            }
        }

        // Reference link
        if found.is_none() {
            let mut label: Option<&[u8]> = None;
            match link_label(s, self.pos) {
                Some((end, raw)) => {
                    label = Some(raw);
                    self.pos = end;
                }
                None => self.pos = initial_pos,
            }
            if label.is_none_or(|l| l.is_empty()) && !opener.bracket_after {
                label = Some(&s[opener.position..initial_pos - 1]);
            }
            if let Some(l) = label {
                found = self.ctx.refmap.lookup(l);
            }
        }

        let Some((url, title)) = found else {
            // Footnote reference? As cmark-gfm: the text right after `[` starts with `^` and
            // something follows it. The label is the source between `[^` and `]` (as earlier
            // cmark-gfm releases did, and as its extensions.txt still expects), so
            // `[^a&amp;b]` finds `[^a&amp;b]:` and `[^"><b>]` keeps its whole label. A `^`
            // written as `\^` or `&#94;` does not start a reference. References without a
            // definition become text again when footnotes are numbered.
            if self.ctx.opts.footnotes && !opener.image && at(s, opener.position) == b'^' {
                let next = self.arena.next(opener.node);
                let is_ref = next != NIL
                    && matches!(self.arena.kind(next), NodeKind::Text(t)
                        if t.starts_with('^') && (t.len() > 1 || self.arena.next(next) != NIL));
                if is_ref {
                    self.pos = initial_pos;
                    let label = bytes_to_string(s[opener.position + 1..initial_pos - 1].to_vec());
                    let fnref =
                        self.arena.add(NodeKind::FootnoteReference(FootnoteReference { label, number: 0, index: 0 }));
                    self.arena.insert_before(opener.node, fnref);
                    self.process_emphasis(opener.position);
                    let mut tmp = self.arena.next(opener.node);
                    while tmp != NIL {
                        let nx = self.arena.next(tmp);
                        self.arena.unlink(tmp);
                        tmp = nx;
                    }
                    self.arena.unlink(opener.node);
                    self.brackets.pop();
                    return None;
                }
            }
            self.brackets.pop();
            self.pos = initial_pos;
            return Some(self.text_str("]"));
        };

        let kind = if opener.image {
            NodeKind::Image(Link { url, title, autolink: false })
        } else {
            NodeKind::Link(Link { url, title, autolink: false })
        };
        let inl = self.arena.add(kind);
        self.arena.insert_before(opener.node, inl);
        let mut tmp = self.arena.next(opener.node);
        while tmp != NIL {
            let nx = self.arena.next(tmp);
            self.arena.unlink(tmp);
            self.arena.append(inl, tmp);
            tmp = nx;
        }
        self.arena.unlink(opener.node);
        self.process_emphasis(opener.position);
        self.brackets.pop();
        if !opener.image {
            self.no_link_openers = true;
        }
        None
    }

    // -------------------------------------------------------------- math

    fn make_math(&mut self, display: bool, delimiter: MathDelimiter, tex: &[u8]) -> u32 {
        self.arena.add(NodeKind::Math(Math { display, delimiter, tex: bytes_to_string(tex.to_vec()) }))
    }

    fn handle_dollar(&mut self) -> u32 {
        let s = self.input;
        let p = self.pos;
        if at(s, p + 1) == b'$' {
            // $$ ... $$
            if !self.no_math_dd {
                match find_from(s, p + 2, b"$$") {
                    Some(q) if trim_ws(&s[p + 2..q]).is_empty() => {}
                    Some(q) => {
                        self.pos = q + 2;
                        return self.make_math(true, MathDelimiter::DoubleDollar, &s[p + 2..q]);
                    }
                    None => self.no_math_dd = true,
                }
            }
            self.pos += 2;
            return self.text_str("$$");
        }
        // $ ... $ on one line: no space after the opener, none before the closer, and no digit
        // after the closer (so "$5 and $6" stays text).
        let first = at(s, p + 1);
        if p + 1 < s.len() && !matches!(first, b' ' | b'\t' | b'\n' | b'\r') {
            let mut q = p + 1;
            while q < s.len() && s[q] != b'$' && s[q] != b'\n' && s[q] != b'\r' {
                if s[q] == b'\\' && q + 1 < s.len() && s[q + 1] != b'\n' {
                    q += 2;
                    continue;
                }
                q += 1;
            }
            if q < s.len() && s[q] == b'$' && !matches!(s[q - 1], b' ' | b'\t') && !at(s, q + 1).is_ascii_digit() {
                self.pos = q + 1;
                return self.make_math(false, MathDelimiter::Dollar, &s[p + 1..q]);
            }
        }
        self.pos += 1;
        self.text_str("$")
    }

    fn try_bracket_math(&mut self, kind: u8) -> Option<u32> {
        let s = self.input;
        let p = self.pos;
        let (close, flag): (&[u8], bool) =
            if kind == b'(' { (b"\\)", self.no_math_paren) } else { (b"\\]", self.no_math_bracket) };
        if flag {
            return None;
        }
        match find_from(s, p + 2, close) {
            Some(q) => {
                if trim_ws(&s[p + 2..q]).is_empty() {
                    return None;
                }
                self.pos = q + 2;
                let (display, d) =
                    if kind == b'(' { (false, MathDelimiter::Paren) } else { (true, MathDelimiter::Bracket) };
                Some(self.make_math(display, d, &s[p + 2..q]))
            }
            None => {
                if kind == b'(' {
                    self.no_math_paren = true;
                } else {
                    self.no_math_bracket = true;
                }
                None
            }
        }
    }

    // -------------------------------------------------------------- GFM autolinks

    fn www_match(&mut self) -> Option<u32> {
        let s = self.input;
        let mut data = &s[self.pos..];
        let mut link_end = check_domain(data, false);
        if link_end == 0 {
            return None;
        }
        if self.ctx.opts.cjk_autolinks {
            data = &data[..cjk_link_limit(data)];
            link_end = check_domain(data, false);
            if link_end == 0 {
                return None;
            }
        }
        while link_end < data.len() && !is_ws(data[link_end]) && data[link_end] != b'<' {
            link_end += 1;
        }
        let link_end = autolink_delim(data, link_end);
        if link_end == 0 {
            return None;
        }
        let mut url = Vec::with_capacity(link_end + 7);
        url.extend_from_slice(b"http://");
        url.extend_from_slice(&data[..link_end]);
        let link =
            self.arena.add(NodeKind::Link(Link { url: bytes_to_string(url), title: String::new(), autolink: true }));
        let t = self.text(&data[..link_end]);
        self.arena.append(link, t);
        self.pos += link_end;
        Some(link)
    }

    fn url_match(&mut self, parent: u32) -> Option<u32> {
        let s = self.input;
        let p = self.pos;
        let mut rewind = 0;
        while rewind < p && s[p - rewind - 1].is_ascii_alphabetic() {
            rewind += 1;
        }
        let start = p - rewind;
        let link = &s[start..];
        let safe = [&b"http://"[..], b"https://", b"ftp://"].iter().any(|scheme| {
            link.len() > scheme.len()
                && link[..scheme.len()].eq_ignore_ascii_case(scheme)
                && is_valid_hostchar(link, scheme.len())
        });
        if !safe {
            return None;
        }
        let mut data = &s[p..];
        let mut link_end = 3;
        let mut domain_len = check_domain(&data[3..], true);
        if domain_len == 0 {
            return None;
        }
        if self.ctx.opts.cjk_autolinks {
            data = &data[..cjk_link_limit(data)];
            domain_len = check_domain(&data[3..], true);
            if domain_len == 0 {
                return None;
            }
        }
        link_end += domain_len;
        while link_end < data.len() && !is_ws(data[link_end]) && data[link_end] != b'<' {
            link_end += 1;
        }
        let link_end = autolink_delim(data, link_end);
        if link_end == 0 {
            return None;
        }
        // Take the scheme letters back from the preceding text node.
        if rewind > 0 {
            let last = self.arena.last(parent);
            let ok = last != NIL
                && matches!(self.arena.kind(last), NodeKind::Text(t) if t.as_bytes().ends_with(&s[start..p]));
            if !ok {
                return None;
            }
            if let NodeKind::Text(t) = self.arena.kind_mut(last) {
                let l = t.len() - rewind;
                t.truncate(l);
            }
        }
        let url = &s[start..p + link_end];
        let node = self.arena.add(NodeKind::Link(Link {
            url: bytes_to_string(url.to_vec()),
            title: String::new(),
            autolink: true,
        }));
        let t = self.text(url);
        self.arena.append(node, t);
        self.pos = p + link_end;
        Some(node)
    }
}

/// CJK-friendly flanking (tats-u/markdown-cjk-friendly specification, §6.2).
/// Returns (left-flanking, right-flanking, preceded by punctuation sequence, followed by
/// punctuation).
fn cjk_flanking(s: &[u8], before: Option<(char, usize)>, after: Option<char>) -> (bool, bool, bool, bool) {
    let b1 = before.map(|x| x.0);
    // The main character before the run: skip one non-emoji variation selector.
    let mut main = b1;
    let mut ambiguous_quote = false;
    if let Some((c, start)) = before {
        if is_svs(c) {
            if let Some((c2, _)) = char_before(s, start) {
                if !is_space(c2) {
                    main = Some(c2);
                    ambiguous_quote =
                        c == '\u{FE01}' && matches!(c2, '\u{2018}' | '\u{2019}' | '\u{201C}' | '\u{201D}');
                }
            }
        }
    }
    let prev_ws = main.is_none_or(is_space);
    let prev_punct = main.is_some_and(is_punct);
    let prev_cjk = main.is_some_and(is_cjk) || ambiguous_quote;
    let prev_noncjk_punct = prev_punct && !prev_cjk;
    let prev_ivs = b1.is_some_and(is_ivs);
    let next_ws = after.is_none_or(is_space);
    let next_punct = after.is_some_and(is_punct);
    let next_cjk = after.is_some_and(is_cjk);
    let next_noncjk_punct = next_punct && !next_cjk;
    let left = !next_ws && (!next_noncjk_punct || prev_ws || prev_noncjk_punct || prev_cjk || prev_ivs);
    let right = !prev_ws && (!prev_noncjk_punct || next_ws || next_noncjk_punct || next_cjk);
    (left, right, prev_punct, next_punct)
}

fn is_valid_hostchar(s: &[u8], i: usize) -> bool {
    let b = at(s, i);
    if b == 0 || (b & 0xC0) == 0x80 {
        return false;
    }
    match char_at(s, i) {
        Some(c) => !is_space(c) && !is_punct_p(c),
        None => false,
    }
}

/// With `cjk_autolinks`: how much of `data` a bare link may use. It ends before a CJK
/// character that directly follows an ASCII character other than `/ ? = & # % + - _ .`
/// (the particle in `www.example.com에서`, `(https://example.com)을`); the scan stops at the
/// whitespace or `<` that ends every bare link anyway.
fn cjk_link_limit(data: &[u8]) -> usize {
    let mut prev = 0u8; // the previous ASCII byte, or 0 after a non-ASCII character
    let mut i = 0;
    while i < data.len() {
        let b = data[i];
        if b < 0x80 {
            if is_ws(b) || b == b'<' {
                break;
            }
            prev = b;
            i += 1;
            continue;
        }
        let Some(c) = char_at(data, i) else { break };
        if prev != 0 && is_cjk(c) && !b"/?=&#%+-_.".contains(&prev) {
            return i;
        }
        prev = 0;
        i += c.len_utf8();
    }
    data.len()
}

/// cmark-gfm `check_domain`.
fn check_domain(data: &[u8], allow_short: bool) -> usize {
    let size = data.len();
    if size < 2 {
        return 0;
    }
    let (mut np, mut uscore1, mut uscore2) = (0usize, 0usize, 0usize);
    let mut i = 1;
    while i < size - 1 {
        if data[i] == b'\\' && i < size - 2 {
            i += 1;
        }
        if data[i] == b'_' {
            uscore2 += 1;
        } else if data[i] == b'.' {
            uscore1 = uscore2;
            uscore2 = 0;
            np += 1;
        } else if !is_valid_hostchar(data, i) && data[i] != b'-' {
            break;
        }
        i += 1;
    }
    if (uscore1 > 0 || uscore2 > 0) && np <= 10 {
        return 0;
    }
    if allow_short || np > 0 { i } else { 0 }
}

/// cmark-gfm `autolink_delim`: trim trailing punctuation and unbalanced `)` from a link.
fn autolink_delim(data: &[u8], mut link_end: usize) -> usize {
    let (mut opening, mut closing) = (0usize, 0usize);
    for (i, &c) in data[..link_end].iter().enumerate() {
        if c == b'<' {
            link_end = i;
            break;
        } else if c == b'(' {
            opening += 1;
        } else if c == b')' {
            closing += 1;
        }
    }
    while link_end > 0 {
        match data[link_end - 1] {
            b')' => {
                if closing <= opening {
                    return link_end;
                }
                closing -= 1;
                link_end -= 1;
            }
            b'?' | b'!' | b'.' | b',' | b':' | b'*' | b'_' | b'~' | b'\'' | b'"' => link_end -= 1,
            b';' => {
                if link_end >= 2 {
                    let mut new_end = link_end - 2;
                    while new_end > 0 && data[new_end].is_ascii_alphabetic() {
                        new_end -= 1;
                    }
                    if new_end < link_end - 2 && data[new_end] == b'&' {
                        link_end = new_end;
                    } else {
                        link_end -= 1;
                    }
                } else {
                    link_end -= 1;
                }
            }
            _ => return link_end,
        }
    }
    link_end
}

// ------------------------------------------------------------------ postprocess

/// Merge adjacent text nodes under `root` (dropping empty ones) and, with GFM autolinks,
/// link bare email addresses in text outside links. Iterative: no recursion.
fn postprocess(arena: &mut Arena, root: u32, autolinks: bool) {
    let mut node = arena.first(root);
    if node == NIL {
        return;
    }
    let mut in_link_depth: Vec<u32> = Vec::new();
    loop {
        // Visit `node` on entry.
        if let NodeKind::Text(_) = arena.kind(node) {
            // Merge following text siblings.
            loop {
                let nx = arena.next(node);
                if nx == NIL {
                    break;
                }
                let NodeKind::Text(t2) = arena.kind(nx) else { break };
                let t2 = t2.clone();
                arena.unlink(nx);
                if let NodeKind::Text(t) = arena.kind_mut(node) {
                    t.push_str(&t2);
                }
            }
            if autolinks && in_link_depth.is_empty() {
                node = email_autolinks(arena, node);
            }
            let empty = matches!(arena.kind(node), NodeKind::Text(t) if t.is_empty());
            if empty {
                let nx = arena.next(node);
                let parent = arena.parent(node);
                arena.unlink(node);
                if nx != NIL {
                    node = nx;
                    continue;
                }
                // climb
                node = parent;
                if !climb(arena, root, &mut node, &mut in_link_depth) {
                    return;
                }
                continue;
            }
        }
        let first = arena.first(node);
        if first != NIL {
            if matches!(arena.kind(node), NodeKind::Link(_)) {
                in_link_depth.push(node);
            }
            node = first;
            continue;
        }
        if !climb_from(arena, root, &mut node, &mut in_link_depth) {
            return;
        }
    }
}

/// Move to the next sibling of `node`, or of the nearest ancestor below `root`.
fn climb_from(arena: &Arena, root: u32, node: &mut u32, links: &mut Vec<u32>) -> bool {
    loop {
        let nx = arena.next(*node);
        if nx != NIL {
            *node = nx;
            return true;
        }
        let p = arena.parent(*node);
        if p == root || p == NIL {
            return false;
        }
        if links.last() == Some(&p) {
            links.pop();
        }
        *node = p;
    }
}

/// `node` is a parent whose remaining children are done: continue after it.
fn climb(arena: &Arena, root: u32, node: &mut u32, links: &mut Vec<u32>) -> bool {
    if *node == root || *node == NIL {
        return false;
    }
    if links.last() == Some(node) {
        links.pop();
    }
    climb_from(arena, root, node, links)
}

/// cmark-gfm `postprocess_text`: split a text node around email addresses (and `mailto:` /
/// `xmpp:` links). Returns the last text node of the split.
fn email_autolinks(arena: &mut Arena, text_node: u32) -> u32 {
    let NodeKind::Text(t) = arena.kind(text_node) else { return text_node };
    let data: Vec<u8> = t.as_bytes().to_vec();
    if !data.contains(&b'@') {
        return text_node;
    }
    let mut found: Vec<(usize, usize, bool)> = Vec::new();
    let mut start = 0usize;
    let mut offset = 0usize;
    let mut remaining = data.len();
    loop {
        if offset >= remaining {
            break;
        }
        let Some(at_rel) = data[start + offset..start + remaining].iter().position(|&c| c == b'@') else { break };
        let mut max_rewind = at_rel;
        // As in cmark-gfm, `auto_mailto`, `is_xmpp` and `np` are not reset when another `@`
        // restarts the scan (`goto found_at`).
        let mut auto_mailto = true;
        let mut is_xmpp = false;
        let mut np = 0usize;
        let mut rewind;
        let mut link_end = 0usize;
        'found_at: loop {
            rewind = 0usize;
            while rewind < max_rewind {
                let c = data[start + offset + max_rewind - rewind - 1];
                if c.is_ascii_alphanumeric() || b".+-_".contains(&c) {
                    rewind += 1;
                    continue;
                }
                if c == b':' {
                    let base = start + offset + max_rewind;
                    if validate_protocol(b"mailto:", &data, base, rewind, max_rewind) {
                        auto_mailto = false;
                        rewind += 1;
                        continue;
                    }
                    if validate_protocol(b"xmpp:", &data, base, rewind, max_rewind) {
                        auto_mailto = false;
                        is_xmpp = true;
                        rewind += 1;
                        continue;
                    }
                }
                break;
            }
            if rewind == 0 {
                break 'found_at;
            }
            link_end = 1;
            while link_end < remaining - offset - max_rewind {
                let c = data[start + offset + max_rewind + link_end];
                if c.is_ascii_alphanumeric() {
                    link_end += 1;
                    continue;
                }
                if c == b'@' {
                    offset += max_rewind + 1;
                    max_rewind = link_end - 1;
                    continue 'found_at;
                } else if c == b'.'
                    && link_end < remaining - offset - max_rewind - 1
                    && at(&data, start + offset + max_rewind + link_end + 1).is_ascii_alphanumeric()
                {
                    np += 1;
                } else if c == b'/' && is_xmpp {
                    link_end += 1;
                    continue;
                } else if c != b'-' && c != b'_' {
                    break;
                }
                link_end += 1;
            }
            break 'found_at;
        }
        if rewind == 0 {
            offset += max_rewind + 1;
            continue;
        }
        let last_c = data[start + offset + max_rewind + link_end - 1];
        if link_end < 2 || np == 0 || (!last_c.is_ascii_alphabetic() && last_c != b'.') {
            offset += max_rewind + link_end;
            continue;
        }
        let le = autolink_delim(&data[start + offset + max_rewind..], link_end);
        if le == 0 {
            offset += max_rewind + 1;
            continue;
        }
        let link_end = le;
        let ls = start + offset + max_rewind - rewind;
        let lend = start + offset + max_rewind + link_end;
        found.push((ls, lend, auto_mailto));
        let consumed = offset + max_rewind + link_end;
        start += consumed;
        remaining -= consumed;
        offset = 0;
    }
    if found.is_empty() {
        return text_node;
    }
    // Build the nodes once at the end, so each byte is copied once (cmark-gfm shares one
    // buffer; copying the rest of the text at every link would be quadratic).
    let piece = |a: usize, b: usize| bytes_to_string(data[a..b].to_vec());
    if let NodeKind::Text(t) = arena.kind_mut(text_node) {
        *t = piece(0, found[0].0);
    }
    let mut last = text_node;
    for (i, &(ls, lend, mailto)) in found.iter().enumerate() {
        let mut url = Vec::with_capacity(lend - ls + 7);
        if mailto {
            url.extend_from_slice(b"mailto:");
        }
        url.extend_from_slice(&data[ls..lend]);
        let link = arena.add(NodeKind::Link(Link { url: bytes_to_string(url), title: String::new(), autolink: true }));
        let lt = arena.add(NodeKind::Text(piece(ls, lend)));
        arena.append(link, lt);
        arena.insert_after(last, link);
        let end = found.get(i + 1).map_or(data.len(), |n| n.0);
        if end > lend || i + 1 == found.len() {
            // (An empty last piece is removed by the caller.)
            let post = arena.add(NodeKind::Text(piece(lend, end)));
            arena.insert_after(link, post);
            last = post;
        } else {
            last = link;
        }
    }
    if found[0].0 == 0 {
        arena.unlink(text_node);
    }
    last
}

fn validate_protocol(protocol: &[u8], data: &[u8], base: usize, rewind: usize, max_rewind: usize) -> bool {
    let len = protocol.len();
    if len > max_rewind - rewind {
        return false;
    }
    // data[base - rewind - len .. base - rewind] must be the protocol
    let st = base - rewind - len;
    if &data[st..base - rewind] != protocol {
        return false;
    }
    if len == max_rewind - rewind {
        return true;
    }
    !data[st - 1].is_ascii_alphanumeric()
}
