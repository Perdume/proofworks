//! Port of npm `minimatch` 9.0.9 and 10.2.6, the `minimatch(path, pattern,
//! options)` call with the options `dot`, `nocase` and `matchBase` on POSIX.
//!
//! The two releases share their matcher; they differ in the brace expander
//! (brace-expansion 2.1.8 and 5.1.4, see [`super::braces`]) and in one
//! condition of the extglob AST (`noEmpty`, below). The port keeps the
//! library's data model: a pattern part becomes either a literal string or
//! a JavaScript regular expression, run by [`crate::jsre`], and a
//! `SyntaxError` from `new RegExp` is reported as
//! [`PatternError::Rejected`], since the library throws it to the caller.

use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::braces;
use crate::js::{self, u, JsStr};
use crate::jsre::{self, Flags, Regex};
use crate::{Options, PatternError};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Version {
    V9,
    V10,
}

pub fn matches_9(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    minimatch(Version::V9, &js::w(pattern), &js::w(path), o)
}

pub fn matches_10(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    minimatch(Version::V10, &js::w(pattern), &js::w(path), o)
}

pub(super) fn thrown(msg: &str) -> PatternError {
    PatternError::Rejected(msg.to_string())
}

pub(super) fn regex_error(e: jsre::Error) -> PatternError {
    match e {
        jsre::Error::Syntax(m) => PatternError::Rejected(alloc::format!("Invalid regular expression: {m}")),
        jsre::Error::TooLarge => PatternError::Unsupported("regular expression too large for this engine".into()),
        jsre::Error::Budget => PatternError::Unsupported("regular expression step budget exceeded".into()),
    }
}

// ---------------------------------------------------------------------------
// ast.js
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Part {
    S(JsStr),
    N(usize),
}

struct Node {
    ty: Option<u16>,
    /// Index into `Ast::lists`: `#usurp` makes two nodes share one array.
    list: usize,
    parent: Option<usize>,
    parent_index: usize,
    has_magic: Option<bool>,
    uflag: bool,
    to_string: Option<JsStr>,
    empty_ext: bool,
}

struct Ast {
    nodes: Vec<Node>,
    lists: Vec<Vec<Part>>,
    negs: Vec<usize>,
    filled_negs: bool,
    dot: bool,
    nocase: bool,
    v10: bool,
}

const ROOT: usize = 0;
const MAX_EXTGLOB_DEPTH: usize = 2;

fn is_ext_type(c: u16) -> bool {
    [u('!'), u('?'), u('+'), u('*'), u('@')].contains(&c)
}

fn adoption(ty: u16) -> &'static [char] {
    match ty as u8 {
        b'!' => &['@'],
        b'?' => &['?', '@'],
        b'@' => &['@'],
        b'*' => &['*', '+', '?', '@'],
        b'+' => &['+', '@'],
        _ => &[],
    }
}

fn adoption_with_space(ty: u16) -> &'static [char] {
    match ty as u8 {
        b'!' => &['?'],
        b'@' => &['?'],
        b'+' => &['?', '*'],
        _ => &[],
    }
}

fn adoption_any(ty: u16) -> &'static [char] {
    match ty as u8 {
        b'!' => &['?', '@'],
        b'?' => &['?', '@'],
        b'@' => &['?', '@'],
        b'*' => &['*', '+', '?', '@'],
        b'+' => &['+', '@', '?', '*'],
        _ => &[],
    }
}

fn usurp_to(parent: u16, child: u16) -> Option<u16> {
    let r = match (parent as u8, child as u8) {
        (b'!', b'!') => '@',
        (b'?', b'*') | (b'?', b'+') => '*',
        (b'@', b'!') => '!',
        (b'@', b'?') => '?',
        (b'@', b'@') => '@',
        (b'@', b'*') => '*',
        (b'@', b'+') => '+',
        (b'+', b'?') | (b'+', b'*') => '*',
        _ => return None,
    };
    Some(u(r))
}

fn in_map(map: &[char], c: u16) -> bool {
    map.iter().any(|&m| u(m) == c)
}

const START_NO_TRAVERSAL: &str = "(?!(?:^|/)\\.\\.?(?:$|/))";
const START_NO_DOT: &str = "(?!\\.)";
const QMARK: &str = "[^/]";
const STAR: &str = "[^/]*?";
const STAR_NO_EMPTY: &str = "[^/]+?";

fn is_re_special(c: u16) -> bool {
    "().*{}+?[]^$\\!".encode_utf16().any(|x| x == c)
}

/// `s.replace(/[-[\]{}()*+?.,\\^$|#\s]/g, '\\$&')`
fn regexp_escape(s: &[u16]) -> JsStr {
    let mut out = Vec::with_capacity(s.len());
    for &c in s {
        if "-[]{}()*+?.,\\^$|#".encode_utf16().any(|x| x == c) || js::is_js_space(c) {
            out.push(u('\\'));
        }
        out.push(c);
    }
    out
}

fn is_line_terminator(c: u16) -> bool {
    matches!(c, 0x0a | 0x0d | 0x2028 | 0x2029)
}

/// unescape.js with the default options.
fn unescape(s: &[u16]) -> JsStr {
    // .replace(/((?!\\).|^)\[([^/\\])\]/g, '$1$2')
    let mut a = Vec::with_capacity(s.len());
    let mut p = 0;
    let not_sep = |c: u16| c != u('/') && c != u('\\');
    while p < s.len() {
        let c0 = s[p];
        if c0 != u('\\')
            && !is_line_terminator(c0)
            && s.get(p + 1) == Some(&u('['))
            && s.get(p + 2).is_some_and(|&c| not_sep(c))
            && s.get(p + 3) == Some(&u(']'))
        {
            a.push(c0);
            a.push(s[p + 2]);
            p += 4;
            continue;
        }
        if p == 0 && c0 == u('[') && s.get(1).is_some_and(|&c| not_sep(c)) && s.get(2) == Some(&u(']')) {
            a.push(s[1]);
            p = 3;
            continue;
        }
        a.push(c0);
        p += 1;
    }
    // .replace(/\\([^/])/g, '$1')
    let mut b = Vec::with_capacity(a.len());
    let mut p = 0;
    while p < a.len() {
        if a[p] == u('\\') && a.get(p + 1).is_some_and(|&c| c != u('/')) {
            b.push(a[p + 1]);
            p += 2;
        } else {
            b.push(a[p]);
            p += 1;
        }
    }
    b
}

const POSIX_CLASSES: [(&str, &str, bool, bool); 14] = [
    ("[:alnum:]", "\\p{L}\\p{Nl}\\p{Nd}", true, false),
    ("[:alpha:]", "\\p{L}\\p{Nl}", true, false),
    ("[:ascii:]", "\\x00-\\x7f", false, false),
    ("[:blank:]", "\\p{Zs}\\t", true, false),
    ("[:cntrl:]", "\\p{Cc}", true, false),
    ("[:digit:]", "\\p{Nd}", true, false),
    ("[:graph:]", "\\p{Z}\\p{C}", true, true),
    ("[:lower:]", "\\p{Ll}", true, false),
    ("[:print:]", "\\p{C}", true, false),
    ("[:punct:]", "\\p{P}", true, false),
    ("[:space:]", "\\p{Z}\\t\\r\\n\\v\\f", true, false),
    ("[:upper:]", "\\p{Lu}", true, false),
    ("[:word:]", "\\p{L}\\p{Nl}\\p{Nd}\\p{Pc}", true, false),
    ("[:xdigit:]", "A-Fa-f0-9", false, false),
];

/// `s.replace(/[[\]\\-]/g, '\\$&')`
fn brace_escape(s: &[u16]) -> JsStr {
    let mut out = Vec::new();
    for &c in s {
        if c == u('[') || c == u(']') || c == u('\\') || c == u('-') {
            out.push(u('\\'));
        }
        out.push(c);
    }
    out
}

fn starts_with_at(s: &[u16], t: &str, i: usize) -> bool {
    let t: JsStr = js::w(t);
    i <= s.len() && s[i..].starts_with(&t)
}

/// brace-expressions.js `parseClass`: (source, needs u flag, consumed, magic).
fn parse_class(glob: &[u16], pos: usize) -> (JsStr, bool, usize, bool) {
    let mut ranges: Vec<JsStr> = Vec::new();
    let mut negs: Vec<JsStr> = Vec::new();
    let mut i = pos + 1;
    let mut saw_start = false;
    let mut uflag = false;
    let mut escaping = false;
    let mut negate = false;
    let mut end_pos = pos;
    let mut range_start: Option<u16> = None;
    'outer: while i < glob.len() {
        let c = glob[i];
        if (c == u('!') || c == u('^')) && i == pos + 1 {
            negate = true;
            i += 1;
            continue;
        }
        if c == u(']') && saw_start && !escaping {
            end_pos = i + 1;
            break;
        }
        saw_start = true;
        if c == u('\\') && !escaping {
            escaping = true;
            i += 1;
            continue;
        }
        if c == u('[') && !escaping {
            for (cls, unip, uf, neg) in POSIX_CLASSES {
                if starts_with_at(glob, cls, i) {
                    if range_start.is_some() {
                        return (js::w("$."), false, glob.len() - pos, true);
                    }
                    i += cls.len();
                    if neg {
                        negs.push(js::w(unip));
                    } else {
                        ranges.push(js::w(unip));
                    }
                    uflag = uflag || uf;
                    continue 'outer;
                }
            }
        }
        escaping = false;
        if let Some(rs) = range_start {
            if c > rs {
                ranges.push(js::cat(&[&brace_escape(&[rs]), &[u('-')], &brace_escape(&[c])]));
            } else if c == rs {
                ranges.push(brace_escape(&[c]));
            }
            range_start = None;
            i += 1;
            continue;
        }
        if starts_with_at(glob, "-]", i + 1) {
            ranges.push(brace_escape(&[c, u('-')]));
            i += 2;
            continue;
        }
        if starts_with_at(glob, "-", i + 1) {
            range_start = Some(c);
            i += 2;
            continue;
        }
        ranges.push(brace_escape(&[c]));
        i += 1;
    }
    if end_pos < i {
        return (Vec::new(), false, 0, false);
    }
    if ranges.is_empty() && negs.is_empty() {
        return (js::w("$."), false, glob.len() - pos, true);
    }
    if negs.is_empty() && ranges.len() == 1 && !negate {
        let r = &ranges[0];
        // /^\\?.$/
        let single = match r.len() {
            1 => !is_line_terminator(r[0]),
            2 => r[0] == u('\\') && !is_line_terminator(r[1]),
            _ => false,
        };
        if single {
            let r = if r.len() == 2 { vec![r[1]] } else { r.clone() };
            return (regexp_escape(&r), false, end_pos - pos, false);
        }
    }
    let joined = |v: &[JsStr]| -> JsStr { v.concat() };
    const CARET: [u16; 1] = [u('^')];
    let (rneg, nneg): (&[u16], &[u16]) = if negate { (&CARET, &[]) } else { (&[], &CARET) };
    let sranges = js::cat(&[&[u('[')], rneg, &joined(&ranges), &[u(']')]]);
    let snegs = js::cat(&[&[u('[')], nneg, &joined(&negs), &[u(']')]]);
    let comb = if !ranges.is_empty() && !negs.is_empty() {
        js::cat(&[&[u('(')], &sranges, &[u('|')], &snegs, &[u(')')]])
    } else if !ranges.is_empty() {
        sranges
    } else {
        snegs
    };
    (comb, uflag, end_pos - pos, true)
}

/// `AST.#parseGlob`: (source, hasMagic, uflag).
fn parse_glob(glob: &[u16], has_magic: Option<bool>, no_empty: bool) -> (JsStr, bool, bool) {
    let mut escaping = false;
    let mut re: JsStr = Vec::new();
    let mut uflag = false;
    let mut hm = has_magic.unwrap_or(false);
    let mut in_star = false;
    let all_stars = !glob.is_empty() && glob.iter().all(|&c| c == u('*'));
    let mut i = 0;
    while i < glob.len() {
        let c = glob[i];
        if escaping {
            escaping = false;
            if is_re_special(c) {
                re.push(u('\\'));
            }
            re.push(c);
            i += 1;
            continue;
        }
        if c == u('*') {
            if !in_star {
                in_star = true;
                re.extend(js::w(if no_empty && all_stars { STAR_NO_EMPTY } else { STAR }));
                hm = true;
            }
            i += 1;
            continue;
        }
        in_star = false;
        if c == u('\\') {
            if i == glob.len() - 1 {
                re.extend(js::w("\\\\"));
            } else {
                escaping = true;
            }
            i += 1;
            continue;
        }
        if c == u('[') {
            let (src, need_u, consumed, magic) = parse_class(glob, i);
            if consumed > 0 {
                re.extend(src);
                uflag = uflag || need_u;
                i += consumed;
                hm = hm || magic;
                continue;
            }
        }
        if c == u('?') {
            re.extend(js::w(QMARK));
            hm = true;
            i += 1;
            continue;
        }
        re.extend(regexp_escape(&[c]));
        i += 1;
    }
    (re, hm, uflag)
}

struct Src {
    re: JsStr,
    body: JsStr,
    has_magic: bool,
    uflag: bool,
}

impl Ast {
    fn new_node(&mut self, ty: Option<u16>, parent: Option<usize>) -> usize {
        let id = self.nodes.len();
        let parent_index = parent.map_or(0, |p| self.parts(p).len());
        self.lists.push(Vec::new());
        self.nodes.push(Node {
            ty,
            list: self.lists.len() - 1,
            parent,
            parent_index,
            has_magic: if ty.is_some() { Some(true) } else { None },
            uflag: false,
            to_string: None,
            empty_ext: false,
        });
        if ty == Some(u('!')) && !self.filled_negs {
            self.negs.push(id);
        }
        id
    }

    fn parts(&self, id: usize) -> &Vec<Part> {
        &self.lists[self.nodes[id].list]
    }

    fn parts_mut(&mut self, id: usize) -> &mut Vec<Part> {
        let l = self.nodes[id].list;
        &mut self.lists[l]
    }

    fn push(&mut self, id: usize, p: Part) {
        if let Part::S(s) = &p {
            if s.is_empty() {
                return;
            }
        }
        self.parts_mut(id).push(p);
    }

    fn to_string(&mut self, id: usize) -> JsStr {
        if let Some(s) = &self.nodes[id].to_string {
            return s.clone();
        }
        let parts = self.parts(id).clone();
        let strs: Vec<JsStr> = parts
            .iter()
            .map(|p| match p {
                Part::S(s) => s.clone(),
                Part::N(c) => self.to_string(*c),
            })
            .collect();
        let s = match self.nodes[id].ty {
            None => strs.concat(),
            Some(t) => js::cat(&[&[t, u('(')], &strs.join(&u('|')), &[u(')')]]),
        };
        self.nodes[id].to_string = Some(s.clone());
        s
    }

    fn fill_negs(&mut self) {
        if self.filled_negs {
            return;
        }
        self.to_string(ROOT);
        self.filled_negs = true;
        while let Some(n) = self.negs.pop() {
            if self.nodes[n].ty != Some(u('!')) {
                continue;
            }
            let mut p = n;
            let mut pp = self.nodes[p].parent;
            while let Some(ppid) = pp {
                let mut i = self.nodes[p].parent_index + 1;
                while self.nodes[ppid].ty.is_none() && i < self.parts(ppid).len() {
                    let src = self.parts(ppid)[i].clone();
                    let nparts = self.parts(n).clone();
                    for part in nparts {
                        if let Part::N(pid) = part {
                            self.copy_in(pid, &src);
                        }
                    }
                    i += 1;
                }
                p = ppid;
                pp = self.nodes[p].parent;
            }
        }
    }

    fn copy_in(&mut self, id: usize, part: &Part) {
        match part {
            Part::S(s) => self.push(id, Part::S(s.clone())),
            Part::N(c) => {
                let k = self.clone_node(*c, id);
                self.push(id, Part::N(k));
            }
        }
    }

    fn clone_node(&mut self, id: usize, parent: usize) -> usize {
        let c = self.new_node(self.nodes[id].ty, Some(parent));
        let parts = self.parts(id).clone();
        for p in parts {
            self.copy_in(c, &p);
        }
        c
    }

    fn is_start(&self, id: usize) -> bool {
        if id == ROOT {
            return true;
        }
        let Some(p) = self.nodes[id].parent else { return false };
        if !self.is_start(p) {
            return false;
        }
        let pi = self.nodes[id].parent_index;
        if pi == 0 {
            return true;
        }
        let parts = self.parts(p);
        for i in 0..pi {
            match parts.get(i) {
                Some(Part::N(x)) if self.nodes[*x].ty == Some(u('!')) => {}
                _ => return false,
            }
        }
        true
    }

    fn is_end(&self, id: usize) -> bool {
        if id == ROOT {
            return true;
        }
        let Some(p) = self.nodes[id].parent else { return false };
        if self.nodes[p].ty == Some(u('!')) {
            return true;
        }
        if !self.is_end(p) {
            return false;
        }
        if self.nodes[id].ty.is_none() {
            return true;
        }
        let pl = self.parts(p).len() as isize;
        self.nodes[id].parent_index as isize == pl - 1
    }

    fn parse_ast(&mut self, s: &[u16], ast: usize, pos: usize, ext_depth: usize) -> usize {
        let mut escaping = false;
        let mut in_brace = false;
        let mut brace_start = 0usize;
        let mut brace_neg = false;
        if self.nodes[ast].ty.is_none() {
            let mut i = pos;
            let mut acc: JsStr = Vec::new();
            while i < s.len() {
                let c = s[i];
                i += 1;
                if escaping || c == u('\\') {
                    escaping = !escaping;
                    acc.push(c);
                    continue;
                }
                if in_brace {
                    if i == brace_start + 1 {
                        if c == u('^') || c == u('!') {
                            brace_neg = true;
                        }
                    } else if c == u(']') && !(i == brace_start + 2 && brace_neg) {
                        in_brace = false;
                    }
                    acc.push(c);
                    continue;
                } else if c == u('[') {
                    in_brace = true;
                    brace_start = i;
                    brace_neg = false;
                    acc.push(c);
                    continue;
                }
                if is_ext_type(c) && s.get(i) == Some(&u('(')) && ext_depth <= MAX_EXTGLOB_DEPTH {
                    self.push(ast, Part::S(core::mem::take(&mut acc)));
                    let ext = self.new_node(Some(c), Some(ast));
                    i = self.parse_ast(s, ext, i, ext_depth + 1);
                    self.push(ast, Part::N(ext));
                    continue;
                }
                acc.push(c);
            }
            self.push(ast, Part::S(acc));
            return i;
        }
        let mut i = pos + 1;
        let mut part = self.new_node(None, Some(ast));
        let mut parts: Vec<usize> = Vec::new();
        let mut acc: JsStr = Vec::new();
        while i < s.len() {
            let c = s[i];
            i += 1;
            if escaping || c == u('\\') {
                escaping = !escaping;
                acc.push(c);
                continue;
            }
            if in_brace {
                if i == brace_start + 1 {
                    if c == u('^') || c == u('!') {
                        brace_neg = true;
                    }
                } else if c == u(']') && !(i == brace_start + 2 && brace_neg) {
                    in_brace = false;
                }
                acc.push(c);
                continue;
            } else if c == u('[') {
                in_brace = true;
                brace_start = i;
                brace_neg = false;
                acc.push(c);
                continue;
            }
            let ty = self.nodes[ast].ty.unwrap_or(0);
            let can_adopt = in_map(adoption_any(ty), c);
            if is_ext_type(c) && s.get(i) == Some(&u('(')) && (ext_depth <= MAX_EXTGLOB_DEPTH || can_adopt) {
                let depth_add = if can_adopt { 0 } else { 1 };
                self.push(part, Part::S(core::mem::take(&mut acc)));
                let ext = self.new_node(Some(c), Some(part));
                self.push(part, Part::N(ext));
                i = self.parse_ast(s, ext, i, ext_depth + depth_add);
                continue;
            }
            if c == u('|') {
                self.push(part, Part::S(core::mem::take(&mut acc)));
                parts.push(part);
                part = self.new_node(None, Some(ast));
                continue;
            }
            if c == u(')') {
                if acc.is_empty() && self.parts(ast).is_empty() {
                    self.nodes[ast].empty_ext = true;
                }
                self.push(part, Part::S(core::mem::take(&mut acc)));
                for p in parts {
                    self.push(ast, Part::N(p));
                }
                self.push(ast, Part::N(part));
                return i;
            }
            acc.push(c);
        }
        // unfinished extglob: not an extglob after all
        self.nodes[ast].ty = None;
        self.nodes[ast].has_magic = None;
        self.lists.push(vec![Part::S(s[pos - 1..].to_vec())]);
        self.nodes[ast].list = self.lists.len() - 1;
        i
    }

    /// The only part of `child`, if it is an extglob, for adopt / usurp.
    fn sole_ext_child(&self, child: usize) -> Option<usize> {
        if self.nodes[child].ty.is_some() || self.parts(child).len() != 1 {
            return None;
        }
        match self.parts(child)[0] {
            Part::N(gc) if self.nodes[gc].ty.is_some() => Some(gc),
            _ => None,
        }
    }

    fn can_adopt(&self, id: usize, child: usize, map: fn(u16) -> &'static [char]) -> bool {
        let Some(ty) = self.nodes[id].ty else { return false };
        match self.sole_ext_child(child) {
            Some(gc) => in_map(map(ty), self.nodes[gc].ty.unwrap_or(0)),
            None => false,
        }
    }

    fn adopt(&mut self, id: usize, child: usize, index: usize) {
        let Part::N(gc) = self.parts(child)[0] else { return };
        let gc_parts = self.parts(gc).clone();
        self.parts_mut(id).splice(index..index + 1, gc_parts.iter().cloned());
        for p in gc_parts {
            if let Part::N(x) = p {
                self.nodes[x].parent = Some(id);
            }
        }
        self.nodes[id].to_string = None;
    }

    fn adopt_with_space(&mut self, id: usize, child: usize, index: usize) {
        let Part::N(gc) = self.parts(child)[0] else { return };
        let blank = self.new_node(None, Some(gc));
        self.parts_mut(blank).push(Part::S(Vec::new()));
        self.push(gc, Part::N(blank));
        self.adopt(id, child, index);
    }

    fn can_usurp(&self, id: usize, child: usize) -> bool {
        let Some(ty) = self.nodes[id].ty else { return false };
        if self.parts(id).len() != 1 {
            return false;
        }
        match self.sole_ext_child(child) {
            Some(gc) => usurp_to(ty, self.nodes[gc].ty.unwrap_or(0)).is_some(),
            None => false,
        }
    }

    fn usurp(&mut self, id: usize, child: usize) {
        let Part::N(gc) = self.parts(child)[0] else { return };
        let Some(nt) = usurp_to(self.nodes[id].ty.unwrap_or(0), self.nodes[gc].ty.unwrap_or(0)) else { return };
        self.nodes[id].list = self.nodes[gc].list;
        let parts = self.parts(id).clone();
        for p in parts {
            if let Part::N(x) = p {
                self.nodes[x].parent = Some(id);
            }
        }
        self.nodes[id].ty = Some(nt);
        self.nodes[id].to_string = None;
        self.nodes[id].empty_ext = false;
    }

    fn flatten(&mut self, id: usize) {
        if self.nodes[id].ty.is_none() {
            let parts = self.parts(id).clone();
            for p in parts {
                if let Part::N(c) = p {
                    self.flatten(c);
                }
            }
        } else {
            let mut iterations = 0;
            loop {
                let mut done = true;
                let mut i = 0;
                while i < self.parts(id).len() {
                    if let Part::N(c) = self.parts(id)[i] {
                        self.flatten(c);
                        if self.can_adopt(id, c, adoption) {
                            done = false;
                            self.adopt(id, c, i);
                        } else if self.can_adopt(id, c, adoption_with_space) {
                            done = false;
                            self.adopt_with_space(id, c, i);
                        } else if self.can_usurp(id, c) {
                            done = false;
                            self.usurp(id, c);
                        }
                    }
                    i += 1;
                }
                iterations += 1;
                if done || iterations >= 10 {
                    break;
                }
            }
        }
        self.nodes[id].to_string = None;
    }

    fn parts_to_regexp(&mut self, id: usize, dot: bool) -> Result<JsStr, PatternError> {
        let parts = self.parts(id).clone();
        let mut res = Vec::new();
        for p in parts {
            let Part::N(c) = p else {
                return Err(thrown("string type in extglob ast??"));
            };
            let r = self.to_regexp_source(c, Some(dot))?;
            self.nodes[id].uflag = self.nodes[id].uflag || r.uflag;
            res.push(r.re);
        }
        let whole = self.is_start(id) && self.is_end(id);
        let kept: Vec<JsStr> = res.into_iter().filter(|p| !whole || !p.is_empty()).collect();
        Ok(kept.join(&u('|')))
    }

    fn to_regexp_source(&mut self, id: usize, allow_dot: Option<bool>) -> Result<Src, PatternError> {
        let dot = allow_dot.unwrap_or(self.dot);
        if id == ROOT {
            self.flatten(ROOT);
            self.fill_negs();
        }
        let Some(ty) = self.nodes[id].ty else {
            let parts = self.parts(id).clone();
            let no_empty = self.is_start(id)
                && self.is_end(id)
                && (!self.v10 || parts.iter().all(|p| matches!(p, Part::S(_))));
            let mut src: JsStr = Vec::new();
            for p in &parts {
                let (re, hm, uf) = match p {
                    Part::S(s) => parse_glob(s, self.nodes[id].has_magic, no_empty),
                    Part::N(c) => {
                        let r = self.to_regexp_source(*c, allow_dot)?;
                        (r.re, r.has_magic, r.uflag)
                    }
                };
                let cur = self.nodes[id].has_magic.unwrap_or(false);
                self.nodes[id].has_magic = Some(cur || hm);
                self.nodes[id].uflag = self.nodes[id].uflag || uf;
                src.extend(re);
            }
            let mut start: &str = "";
            if self.is_start(id) {
                if let Some(Part::S(p0)) = parts.first() {
                    let dot_trav_allowed = parts.len() == 1 && (js::eq(p0, ".") || js::eq(p0, ".."));
                    if !dot_trav_allowed {
                        let aps = |i: usize| src.get(i).is_some_and(|&c| c == u('[') || c == u('.'));
                        let need_no_trav = (dot && aps(0))
                            || (js::starts_with(&src, "\\.") && aps(2))
                            || (js::starts_with(&src, "\\.\\.") && aps(4));
                        let need_no_dot = !dot && !allow_dot.unwrap_or(false) && aps(0);
                        start = if need_no_trav {
                            START_NO_TRAVERSAL
                        } else if need_no_dot {
                            START_NO_DOT
                        } else {
                            ""
                        };
                    }
                }
            }
            let mut end: &str = "";
            if self.is_end(id)
                && self.filled_negs
                && self.nodes[id].parent.is_some_and(|p| self.nodes[p].ty == Some(u('!')))
            {
                end = "(?:$|\\/)";
            }
            let hm = self.nodes[id].has_magic.unwrap_or(false);
            self.nodes[id].has_magic = Some(hm);
            return Ok(Src {
                re: js::cat(&[&js::w(start), &src, &js::w(end)]),
                body: unescape(&src),
                has_magic: hm,
                uflag: self.nodes[id].uflag,
            });
        };
        let repeated = ty == u('*') || ty == u('+');
        let start = if ty == u('!') { "(?:(?!(?:" } else { "(?:" };
        let mut body = self.parts_to_regexp(id, dot)?;
        if self.is_start(id) && self.is_end(id) && body.is_empty() && ty != u('!') {
            let s = self.to_string(id);
            self.lists.push(vec![Part::S(s.clone())]);
            self.nodes[id].list = self.lists.len() - 1;
            self.nodes[id].ty = None;
            self.nodes[id].has_magic = None;
            let again = self.to_string(id);
            return Ok(Src { re: s, body: unescape(&again), has_magic: false, uflag: false });
        }
        let mut body_dot_allowed: JsStr = if !repeated || allow_dot == Some(true) || dot {
            Vec::new()
        } else {
            self.parts_to_regexp(id, true)?
        };
        if body_dot_allowed == body {
            body_dot_allowed = Vec::new();
        }
        if !body_dot_allowed.is_empty() {
            body = js::cat(&[&js::w("(?:"), &body, &js::w(")(?:"), &body_dot_allowed, &js::w(")*?")]);
        }
        let fin = if ty == u('!') && self.nodes[id].empty_ext {
            let sd = if self.is_start(id) && !dot { START_NO_DOT } else { "" };
            js::w(&(String::from(sd) + STAR_NO_EMPTY))
        } else {
            let close: JsStr = if ty == u('!') {
                let sd = if self.is_start(id) && !dot && allow_dot != Some(true) { START_NO_DOT } else { "" };
                js::w(&(String::from("))") + sd + STAR + ")"))
            } else if ty == u('@') {
                js::w(")")
            } else if ty == u('?') {
                js::w(")?")
            } else if ty == u('+') && !body_dot_allowed.is_empty() {
                js::w(")")
            } else if ty == u('*') && !body_dot_allowed.is_empty() {
                js::w(")?")
            } else {
                vec![u(')'), ty]
            };
            js::cat(&[&js::w(start), &body, &close])
        };
        let hm = self.nodes[id].has_magic.unwrap_or(false);
        self.nodes[id].has_magic = Some(hm);
        Ok(Src { re: fin, body: unescape(&body), has_magic: hm, uflag: self.nodes[id].uflag })
    }
}

/// `AST.fromGlob(pattern, options).toMMPattern()`.
fn to_mm_pattern(v: Version, glob: &[u16], o: &Options) -> Result<Pat, PatternError> {
    let mut ast = Ast {
        nodes: Vec::new(),
        lists: Vec::new(),
        negs: Vec::new(),
        filled_negs: false,
        dot: o.dot,
        nocase: o.nocase,
        v10: v == Version::V10,
    };
    let root = ast.new_node(None, None);
    ast.parse_ast(glob, root, 0, 0);
    let g = ast.to_string(ROOT);
    let src = ast.to_regexp_source(ROOT, None)?;
    let any_magic = src.has_magic
        || ast.nodes[ROOT].has_magic == Some(true)
        || (ast.nocase && js::to_upper(&g) != js::to_lower(&g));
    if !any_magic {
        return Ok(Pat::Str(src.body));
    }
    let flags = Flags { ignore_case: ast.nocase, unicode: src.uflag };
    let full = js::cat(&[&[u('^')], &src.re, &[u('$')]]);
    let re = Regex::from_utf16(&full, flags).map_err(regex_error)?;
    Ok(Pat::Re(re, None))
}

// ---------------------------------------------------------------------------
// index.js
// ---------------------------------------------------------------------------

enum Fast {
    Star { dot: bool },
    StarDotExt { ext: JsStr, dot: bool, nocase: bool },
    Qmarks { len: usize, ext: JsStr, dot: bool, nocase: bool },
    StarDotStar { dot: bool },
    DotStar,
}

enum Pat {
    Str(JsStr),
    Re(Regex, Option<Fast>),
    Globstar,
}

fn not_ext_char(c: u16) -> bool {
    !"+@!?*[(".encode_utf16().any(|x| x == c)
}

impl Fast {
    fn detect(p: &[u16], o: &Options) -> Option<Fast> {
        let stars = p.iter().take_while(|&&c| c == u('*')).count();
        // starRE = /^\*+$/
        if stars > 0 && stars == p.len() {
            return Some(Fast::Star { dot: o.dot });
        }
        // starDotExtRE = /^\*+([^+@!?*[(]*)$/
        if stars > 0 && p[stars..].iter().all(|&c| not_ext_char(c)) {
            return Some(Fast::StarDotExt { ext: p[stars..].to_vec(), dot: o.dot, nocase: o.nocase });
        }
        // qmarksRE = /^\?+([^+@!?*[(]*)?$/
        let q = p.iter().take_while(|&&c| c == u('?')).count();
        if q > 0 && p[q..].iter().all(|&c| not_ext_char(c)) {
            return Some(Fast::Qmarks { len: p.len(), ext: p[q..].to_vec(), dot: o.dot, nocase: o.nocase });
        }
        // starDotStarRE = /^\*+\.\*+$/
        if stars > 0 && p.get(stars) == Some(&u('.')) && p.len() > stars + 1 && p[stars + 1..].iter().all(|&c| c == u('*'))
        {
            return Some(Fast::StarDotStar { dot: o.dot });
        }
        // dotStarRE = /^\.\*+$/
        if p.len() > 1 && p[0] == u('.') && p[1..].iter().all(|&c| c == u('*')) {
            return Some(Fast::DotStar);
        }
        None
    }

    fn test(&self, f: &[u16]) -> bool {
        let starts_dot = f.first() == Some(&u('.'));
        let dots = js::eq(f, ".") || js::eq(f, "..");
        match self {
            Fast::Star { dot: false } => !f.is_empty() && !starts_dot,
            Fast::Star { dot: true } => !f.is_empty() && !dots,
            Fast::StarDotExt { ext, dot, nocase } => {
                let ok = if *nocase { js::to_lower(f).ends_with(&js::to_lower(ext)) } else { f.ends_with(ext) };
                ok && (*dot || !starts_dot)
            }
            Fast::Qmarks { len, ext, dot, nocase } => {
                let noext = f.len() == *len && if *dot { !dots } else { !starts_dot };
                if ext.is_empty() {
                    return noext;
                }
                noext && if *nocase { js::to_lower(f).ends_with(&js::to_lower(ext)) } else { f.ends_with(ext) }
            }
            Fast::StarDotStar { dot: false } => !starts_dot && f.contains(&u('.')),
            Fast::StarDotStar { dot: true } => !dots && f.contains(&u('.')),
            Fast::DotStar => !dots && starts_dot,
        }
    }
}

impl Pat {
    fn test(&self, f: &[u16]) -> Result<bool, PatternError> {
        match self {
            Pat::Str(s) => Ok(f == &s[..]),
            Pat::Re(_, Some(fast)) => Ok(fast.test(f)),
            Pat::Re(re, None) => re.test_utf16(f).map_err(regex_error),
            Pat::Globstar => Ok(false),
        }
    }
}

/// `p.split(/\/+/)`
pub(super) fn slash_split(p: &[u16]) -> Vec<JsStr> {
    let mut out = Vec::new();
    let mut cur = Vec::new();
    let mut i = 0;
    while i < p.len() {
        if p[i] == u('/') {
            out.push(core::mem::take(&mut cur));
            while i < p.len() && p[i] == u('/') {
                i += 1;
            }
        } else {
            cur.push(p[i]);
            i += 1;
        }
    }
    out.push(cur);
    out
}

/// `/\{(?:(?!\{).)*\}/.test(pattern)`
pub(super) fn has_brace_set(p: &[u16]) -> bool {
    for (i, &c) in p.iter().enumerate() {
        if c != u('{') {
            continue;
        }
        for &d in &p[i + 1..] {
            if d == u('}') {
                return true;
            }
            if d == u('{') || is_line_terminator(d) {
                break;
            }
        }
    }
    false
}

pub(super) fn level_one_optimize(parts: Vec<JsStr>) -> Vec<JsStr> {
    let mut set: Vec<JsStr> = Vec::new();
    for part in parts {
        let prev = set.last();
        if js::eq(&part, "**") && prev.is_some_and(|p| js::eq(p, "**")) {
            continue;
        }
        if js::eq(&part, "..") {
            if let Some(p) = prev {
                if !p.is_empty() && !js::eq(p, "..") && !js::eq(p, ".") && !js::eq(p, "**") {
                    set.pop();
                    continue;
                }
            }
        }
        set.push(part);
    }
    if set.is_empty() {
        vec![Vec::new()]
    } else {
        set
    }
}

fn parse(v: Version, pattern: &[u16], o: &Options) -> Result<Pat, PatternError> {
    if js::eq(pattern, "**") {
        return Ok(Pat::Globstar);
    }
    if pattern.is_empty() {
        return Ok(Pat::Str(Vec::new()));
    }
    let fast = Fast::detect(pattern, o);
    let re = to_mm_pattern(v, pattern, o)?;
    Ok(match (re, fast) {
        (Pat::Re(r, _), Some(f)) => Pat::Re(r, Some(f)),
        (re, _) => re,
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tri {
    True,
    False,
    Null,
}

struct Mm {
    set: Vec<Vec<Pat>>,
    negate: bool,
    dot: bool,
    match_base: bool,
}

const MAX_GLOBSTAR_RECURSION: usize = 200;

fn dotty(f: &[u16], dot: bool) -> bool {
    js::eq(f, ".") || js::eq(f, "..") || (!dot && f.first() == Some(&u('.')))
}

impl Mm {
    fn match_one(&self, file: &[JsStr], pattern: &[Pat]) -> Result<bool, PatternError> {
        if pattern.iter().any(|p| matches!(p, Pat::Globstar)) {
            return self.match_globstar(file, pattern, 0, 0);
        }
        self.match_one_(file, pattern, 0, 0)
    }

    fn match_one_(&self, file: &[JsStr], pattern: &[Pat], fi0: usize, pi0: usize) -> Result<bool, PatternError> {
        let (mut fi, mut pi) = (fi0, pi0);
        let (fl, pl) = (file.len(), pattern.len());
        while fi < fl && pi < pl {
            let p = &pattern[pi];
            if matches!(p, Pat::Globstar) {
                return Ok(false);
            }
            if !p.test(&file[fi])? {
                return Ok(false);
            }
            fi += 1;
            pi += 1;
        }
        Ok(if fi == fl && pi == pl {
            true
        } else if fi == fl {
            false
        } else if pi == pl {
            fi == fl - 1 && file[fi].is_empty()
        } else {
            return Err(thrown("wtf?"));
        })
    }

    fn match_globstar(&self, file: &[JsStr], pattern: &[Pat], mut fi: usize, pi: usize) -> Result<bool, PatternError> {
        let firstgs = pattern[pi..].iter().position(|p| matches!(p, Pat::Globstar)).map(|x| x + pi).unwrap_or(0);
        let lastgs = pattern.iter().rposition(|p| matches!(p, Pat::Globstar)).unwrap_or(0);
        let head = &pattern[pi..firstgs];
        let body = if lastgs > firstgs { &pattern[firstgs + 1..lastgs] } else { &pattern[0..0] };
        let tail = &pattern[lastgs + 1..];
        if !head.is_empty() {
            let end = (fi + head.len()).min(file.len());
            let file_head = &file[fi.min(file.len())..end];
            if !self.match_one_(file_head, head, 0, 0)? {
                return Ok(false);
            }
            fi += head.len();
        }
        let mut file_tail_match = 0;
        if !tail.is_empty() {
            if tail.len() + fi > file.len() {
                return Ok(false);
            }
            let mut tail_start = file.len() - tail.len();
            if self.match_one_(file, tail, tail_start, 0)? {
                file_tail_match = tail.len();
            } else {
                if !file[file.len() - 1].is_empty() || fi + tail.len() == file.len() {
                    return Ok(false);
                }
                tail_start -= 1;
                if !self.match_one_(file, tail, tail_start, 0)? {
                    return Ok(false);
                }
                file_tail_match = tail.len() + 1;
            }
        }
        if body.is_empty() {
            let mut saw_some = file_tail_match != 0;
            let upto = file.len().saturating_sub(file_tail_match);
            for f in file.iter().take(upto).skip(fi) {
                saw_some = true;
                if dotty(f, self.dot) {
                    return Ok(false);
                }
            }
            return Ok(saw_some);
        }
        let mut segments: Vec<(Vec<&Pat>, isize)> = vec![(Vec::new(), 0)];
        let mut non_gs = 0usize;
        let mut sums = vec![0usize];
        for b in body {
            if matches!(b, Pat::Globstar) {
                sums.push(non_gs);
                segments.push((Vec::new(), 0));
            } else {
                segments.last_mut().map(|s| s.0.push(b));
                non_gs += 1;
            }
        }
        let file_length = (file.len() - file_tail_match) as isize;
        let n = segments.len();
        for (k, seg) in segments.iter_mut().enumerate() {
            seg.1 = file_length - (sums[n - 1 - k] + seg.0.len()) as isize;
        }
        let r = self.body_sections(file, &segments, fi, 0, 0, file_tail_match != 0)?;
        Ok(r == Tri::True)
    }

    fn body_sections(
        &self,
        file: &[JsStr],
        segments: &[(Vec<&Pat>, isize)],
        mut fi: usize,
        bi: usize,
        depth: usize,
        mut saw_tail: bool,
    ) -> Result<Tri, PatternError> {
        let Some((body, after)) = segments.get(bi) else {
            for f in file.iter().skip(fi) {
                saw_tail = true;
                if dotty(f, self.dot) {
                    return Ok(Tri::False);
                }
            }
            return Ok(if saw_tail { Tri::True } else { Tri::False });
        };
        while fi as isize <= *after {
            let end = (fi + body.len()).min(file.len());
            let m = self.match_refs(&file[..end], body, fi)?;
            if m && depth < MAX_GLOBSTAR_RECURSION {
                let sub = self.body_sections(file, segments, fi + body.len(), bi + 1, depth + 1, saw_tail)?;
                if sub != Tri::False {
                    return Ok(sub);
                }
            }
            let Some(f) = file.get(fi) else {
                return Err(thrown("Cannot read properties of undefined (reading 'startsWith')"));
            };
            if dotty(f, self.dot) {
                return Ok(Tri::False);
            }
            fi += 1;
        }
        Ok(Tri::Null)
    }

    /// `#matchOne(file, body, partial, fileIndex, 0)` for a body segment.
    fn match_refs(&self, file: &[JsStr], pattern: &[&Pat], fi0: usize) -> Result<bool, PatternError> {
        let (mut fi, mut pi) = (fi0, 0);
        let (fl, pl) = (file.len(), pattern.len());
        while fi < fl && pi < pl {
            if !pattern[pi].test(&file[fi])? {
                return Ok(false);
            }
            fi += 1;
            pi += 1;
        }
        Ok(if fi == fl && pi == pl {
            true
        } else if fi == fl {
            false
        } else if pi == pl {
            fi == fl - 1 && file[fi].is_empty()
        } else {
            return Err(thrown("wtf?"));
        })
    }

    fn matches(&self, f: &[u16]) -> Result<bool, PatternError> {
        let ff = slash_split(f);
        let mut filename: &[u16] = &ff[ff.len() - 1];
        if filename.is_empty() {
            let mut i = ff.len() as isize - 2;
            while filename.is_empty() && i >= 0 {
                filename = &ff[i as usize];
                i -= 1;
            }
        }
        let base = [filename.to_vec()];
        for pattern in &self.set {
            let file: &[JsStr] = if self.match_base && pattern.len() == 1 { &base } else { &ff };
            if self.match_one(file, pattern)? {
                return Ok(!self.negate);
            }
        }
        Ok(self.negate)
    }
}

const MAX_PATTERN_LENGTH: usize = 1024 * 64;

fn minimatch(v: Version, pattern: &[u16], path: &[u16], o: &Options) -> Result<bool, PatternError> {
    if pattern.len() > MAX_PATTERN_LENGTH {
        return Err(thrown("pattern is too long"));
    }
    if pattern.first() == Some(&u('#')) {
        return Ok(false);
    }
    if pattern.is_empty() {
        return Ok(path.is_empty());
    }
    // parseNegate
    let neg_count = pattern.iter().take_while(|&&c| c == u('!')).count();
    let negate = neg_count % 2 == 1;
    let pattern = &pattern[neg_count..];
    // braceExpand, then the Set dedupe
    let expanded = if has_brace_set(pattern) {
        braces::expand_top(if v == Version::V9 { braces::Version::V2 } else { braces::Version::V5 }, pattern)
    } else {
        vec![pattern.to_vec()]
    };
    let mut glob_set: Vec<JsStr> = Vec::new();
    for g in expanded {
        if !glob_set.contains(&g) {
            glob_set.push(g);
        }
    }
    let mut set = Vec::new();
    for g in &glob_set {
        let parts = level_one_optimize(slash_split(g));
        let mut pats = Vec::with_capacity(parts.len());
        for p in &parts {
            pats.push(parse(v, p, o)?);
        }
        set.push(pats);
    }
    let mm = Mm { set, negate, dot: o.dot, match_base: o.match_base };
    mm.matches(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn src(v: Version, p: &str, dot: bool) -> String {
        let o = Options { dot, ..Options::default() };
        let mut ast = Ast {
            nodes: Vec::new(),
            lists: Vec::new(),
            negs: Vec::new(),
            filled_negs: false,
            dot: o.dot,
            nocase: false,
            v10: v == Version::V10,
        };
        let root = ast.new_node(None, None);
        ast.parse_ast(&js::w(p), root, 0, 0);
        js::to_string(&ast.to_regexp_source(ROOT, None).unwrap().re)
    }

    #[test]
    fn sources() {
        assert_eq!(src(Version::V10, "*.js", false), "(?!\\.)[^/]*?\\.js");
        let cases = [
            ("!(a)", "(?:(?!(?:a(?:$|\\/)))(?!\\.)[^/]*?)"),
            ("x!(a|b)y", "x(?:(?!(?:ay(?:$|\\/)|by(?:$|\\/)))[^/]*?)y"),
            ("@(a|*(b))", "(?:a|(?:b)*)"),
            ("+(a|?(b))", "(?:a|b)+"),
            ("*(a|+(b))", "(?:a|b)*"),
            ("@()", "@()"),
            ("!(a|)", "(?!\\.)[^/]+?"),
            ("*(@())", "*()"),
        ];
        for (p, want) in cases {
            assert_eq!(src(Version::V10, p, false), want, "{p}");
        }
    }

    #[test]
    fn answers() {
        let o = Options::default();
        assert_eq!(matches_10("**/*.js", "a.js", &o), Ok(true));
        assert_eq!(matches_10("*.js", ".a.js", &o), Ok(false));
        assert_eq!(matches_10("a/**", "a", &o), Ok(false));
        assert_eq!(matches_10("{a,b}/c", "b/c", &o), Ok(true));
        assert_eq!(matches_10("!a", "b", &o), Ok(true));
        assert_eq!(matches_10("#a", "#a", &o), Ok(false));
        assert!(matches_10("[[:alpha:]]#", "a#", &o).is_err());
    }
}
