//! Python's standard library on POSIX, ported from CPython's sources and
//! checked against CPython 3.11.15, 3.12.13 and 3.13.18 (3.14.6 and
//! 3.15.0b4 answer every recorded case like 3.13):
//!
//! - `fnmatch.fnmatchcase(path, pattern)` (also `fnmatch.fnmatch` and
//!   `fnmatch.filter`, which are the same on POSIX): the pattern becomes a
//!   regular expression; `*` and `?` match `/` and dot files.
//! - `PurePosixPath(path).match(pattern)` in three versions. 3.11 matches
//!   each component with `fnmatchcase`, from the right. 3.12 compiles the
//!   whole pattern into one regular expression on the path with `/` and
//!   newline swapped, so a negated class such as `[!a]` can match the `/`
//!   between two components and `*` is atomic inside a component. 3.13 to
//!   3.15 go back to one component at a time, but a lone `*` no longer
//!   matches the root `/`.
//! - `PurePosixPath(path).full_match(pattern)` (3.13+): the whole path, with
//!   `**` for any number of components.
//! - `glob.glob(pattern, root_dir=..., recursive=True)`: the files and
//!   directories a tree walk returns, so `*` skips dot files (unless
//!   `include_hidden`, the `dot` option) and `pattern/` returns directories.
//!
//! `nocase` is `case_sensitive=False` (3.12+), which compiles with
//! `re.IGNORECASE`: `re`'s own case rules (simple lowercase plus the
//! `re._casefix` equivalences such as `s`/`ſ`), on the Unicode tables of the
//! Rust toolchain.

use crate::{Options, PatternError};
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

// ---------------------------------------------------------------- re: case rules

fn single(mut it: impl Iterator<Item = char>) -> Option<char> {
    let a = it.next()?;
    if it.next().is_some() { None } else { Some(a) }
}

/// `_sre.unicode_tolower`: the simple lowercase mapping.
fn lower(c: char) -> char {
    if c == '\u{130}' {
        return 'i';
    }
    single(c.to_lowercase()).unwrap_or(c)
}

/// The simple uppercase mapping (`Py_UNICODE_TOUPPER`).
fn upper(c: char) -> char {
    if let Some(u) = single(c.to_uppercase()) {
        return u;
    }
    match c as u32 {
        // Greek letters with ypogegrammeni: the full mapping expands, the
        // simple one is the titlecase letter.
        0x1F80..=0x1F87 | 0x1F90..=0x1F97 | 0x1FA0..=0x1FA7 => char::from_u32(c as u32 + 8).unwrap_or(c),
        0x1FB3 => '\u{1FBC}',
        0x1FC3 => '\u{1FCC}',
        0x1FF3 => '\u{1FFC}',
        _ => c,
    }
}

fn iscased(c: char) -> bool {
    lower(c) != c || upper(c) != c
}

/// `re._casefix._EXTRA_CASES`: lowercase letters that match each other
/// under IGNORECASE besides their case partners.
static EXTRA: &[(u32, &[u32])] = &[
    (0x0069, &[0x0131]),
    (0x0073, &[0x017f]),
    (0x00b5, &[0x03bc]),
    (0x0131, &[0x0069]),
    (0x017f, &[0x0073]),
    (0x0345, &[0x03b9, 0x1fbe]),
    (0x0390, &[0x1fd3]),
    (0x03b0, &[0x1fe3]),
    (0x03b2, &[0x03d0]),
    (0x03b5, &[0x03f5]),
    (0x03b8, &[0x03d1]),
    (0x03b9, &[0x0345, 0x1fbe]),
    (0x03ba, &[0x03f0]),
    (0x03bc, &[0x00b5]),
    (0x03c0, &[0x03d6]),
    (0x03c1, &[0x03f1]),
    (0x03c2, &[0x03c3]),
    (0x03c3, &[0x03c2]),
    (0x03c6, &[0x03d5]),
    (0x03d0, &[0x03b2]),
    (0x03d1, &[0x03b8]),
    (0x03d5, &[0x03c6]),
    (0x03d6, &[0x03c0]),
    (0x03f0, &[0x03ba]),
    (0x03f1, &[0x03c1]),
    (0x03f5, &[0x03b5]),
    (0x0432, &[0x1c80]),
    (0x0434, &[0x1c81]),
    (0x043e, &[0x1c82]),
    (0x0441, &[0x1c83]),
    (0x0442, &[0x1c84, 0x1c85]),
    (0x044a, &[0x1c86]),
    (0x0463, &[0x1c87]),
    (0x1c80, &[0x0432]),
    (0x1c81, &[0x0434]),
    (0x1c82, &[0x043e]),
    (0x1c83, &[0x0441]),
    (0x1c84, &[0x0442, 0x1c85]),
    (0x1c85, &[0x0442, 0x1c84]),
    (0x1c86, &[0x044a]),
    (0x1c87, &[0x0463]),
    (0x1c88, &[0xa64b]),
    (0x1e61, &[0x1e9b]),
    (0x1e9b, &[0x1e61]),
    (0x1fbe, &[0x0345, 0x03b9]),
    (0x1fd3, &[0x0390]),
    (0x1fe3, &[0x03b0]),
    (0xa64b, &[0x1c88]),
    (0xfb05, &[0xfb06]),
    (0xfb06, &[0xfb05]),
];

fn extra(l: char) -> &'static [u32] {
    match EXTRA.binary_search_by_key(&(l as u32), |&(k, _)| k) {
        Ok(i) => EXTRA[i].1,
        Err(_) => &[],
    }
}

/// Characters whose lowercase is not reached back by [`upper`].
static PRE_LOWER: &[(u32, u32)] = &[
    (0x0130, 0x0069),
    (0x01c5, 0x01c6),
    (0x01c8, 0x01c9),
    (0x01cb, 0x01cc),
    (0x01f2, 0x01f3),
    (0x03f4, 0x03b8),
    (0x1e9e, 0x00df),
    (0x2126, 0x03c9),
    (0x212a, 0x006b),
    (0x212b, 0x00e5),
];

/// Is there a `c` in `lo..=hi` with `lower(c) == x`?
fn range_has_lower(lo: char, hi: char, x: char) -> bool {
    let inr = |c: char| lo <= c && c <= hi;
    (lower(x) == x && inr(x))
        || {
            let u = upper(x);
            u != x && lower(u) == x && inr(u)
        }
        || PRE_LOWER.iter().any(|&(c, l)| l == x as u32 && char::from_u32(c).is_some_and(inr))
}

// ---------------------------------------------------------------- re: character sets

#[derive(Clone, Debug)]
enum Item {
    Ch(char),
    Range(char, char),
}

#[derive(Clone, Debug)]
struct Set {
    neg: bool,
    items: Vec<Item>,
}

impl Set {
    /// `IN` / `IN_UNI_IGNORE` of `_sre`, as `re._compiler` builds them.
    fn has(&self, ch: char, icase: bool) -> bool {
        let hit = if icase && self.cased() {
            let l = lower(ch);
            self.items.iter().any(|it| match *it {
                Item::Ch(c) => {
                    let lc = lower(c);
                    lc == l || extra(lc).contains(&(l as u32))
                }
                Item::Range(lo, hi) => {
                    // The BMP part goes through a charmap of lowercased
                    // members and their equivalences...
                    let bmp_hi = if (hi as u32) > 0xFFFF { '\u{FFFF}' } else { hi };
                    let in_bmp = lo <= bmp_hi
                        && (range_has_lower(lo, bmp_hi, l)
                            || extra(l).iter().any(|&e| char::from_u32(e).is_some_and(|e| range_has_lower(lo, bmp_hi, e))));
                    // ...and a range reaching past it stays as RANGE_UNI_IGNORE.
                    in_bmp || ((hi as u32) > 0xFFFF && ((lo <= l && l <= hi) || (lo <= upper(l) && upper(l) <= hi)))
                }
            })
        } else {
            self.items.iter().any(|it| match *it {
                Item::Ch(c) => c == ch,
                Item::Range(lo, hi) => lo <= ch && ch <= hi,
            })
        };
        hit != self.neg
    }

    /// `_optimize_charset`'s `hascased`.
    fn cased(&self) -> bool {
        self.items.iter().any(|it| match *it {
            Item::Ch(c) => iscased(lower(c)),
            Item::Range(lo, hi) => {
                (hi as u32) > 0xFFFF || (lo as u32..=hi as u32).any(|c| char::from_u32(c).is_some_and(iscased))
            }
        })
    }
}

/// The body of a `[...]` that fnmatch builds, read the way `re._parser`
/// reads a character class. `None` when the class would end before the
/// body does (not modelled); `Err` when `re` raises.
fn parse_class(body: &[char]) -> Result<Option<Set>, PatternError> {
    let src: Vec<char> = body.iter().copied().chain(core::iter::once(']')).collect();
    let mut pos = 0;
    // sourceget: one character, or a backslash and the next one
    let get = |pos: &mut usize| -> Result<Option<(char, bool)>, PatternError> {
        match src.get(*pos) {
            None => Ok(None),
            Some('\\') => match src.get(*pos + 1) {
                None => Err(PatternError::Rejected("re: bad escape (end of pattern)".into())),
                Some(&c) => {
                    *pos += 2;
                    if c.is_ascii_alphanumeric() {
                        // fnmatch only ever escapes punctuation here
                        return Err(PatternError::Unsupported("python: a regex escape in a class".into()));
                    }
                    Ok(Some((c, true)))
                }
            },
            Some(&c) => {
                *pos += 1;
                Ok(Some((c, false)))
            }
        }
    };
    let unterminated = || PatternError::Rejected("re: unterminated character set".into());
    let neg = src.first() == Some(&'^');
    if neg {
        pos = 1;
    }
    let mut items = Vec::new();
    loop {
        let (this, escaped) = get(&mut pos)?.ok_or_else(unterminated)?;
        if this == ']' && !escaped && !items.is_empty() {
            break;
        }
        if src.get(pos) == Some(&'-') {
            pos += 1;
            let (that, that_esc) = get(&mut pos)?.ok_or_else(unterminated)?;
            if that == ']' && !that_esc {
                items.push(Item::Ch(this));
                items.push(Item::Ch('-'));
                break;
            }
            if that < this {
                return Err(PatternError::Rejected(alloc::format!("re: bad character range {this}-{that}")));
            }
            items.push(Item::Range(this, that));
        } else {
            items.push(Item::Ch(this));
        }
    }
    if pos != src.len() {
        return Ok(None);
    }
    Ok(Some(Set { neg, items }))
}

// ---------------------------------------------------------------- re: matcher

#[derive(Clone, Debug)]
enum Node {
    Lit(char),
    Set(Set),
    /// `.`; `true` with DOTALL (then it also matches a newline).
    Dot(bool),
    /// `[^/]`
    NotSep,
    /// `x*`, `x+` (`min` 1), `x*?` (`lazy`) over a one-character node.
    Rep { one: Box<Node>, min: usize, lazy: bool },
    /// `(?:...)?`
    Opt(Vec<Node>),
    /// `(?>...)`
    Atomic(Vec<Node>),
    /// `^` with MULTILINE.
    Bol,
    /// `\Z`
    Eos,
    /// `(?!)`
    Never,
}

struct Re<'a> {
    s: &'a [char],
    icase: bool,
}

impl Re<'_> {
    fn one(&self, n: &Node, c: char) -> bool {
        match n {
            Node::Lit(p) => {
                if !self.icase || !iscased(*p) {
                    *p == c
                } else {
                    let lo = lower(*p);
                    let l = lower(c);
                    l == lo || extra(lo).contains(&(l as u32))
                }
            }
            Node::Set(s) => s.has(c, self.icase),
            Node::Dot(all) => *all || c != '\n',
            Node::NotSep => c != '/',
            _ => false,
        }
    }

    /// Backtracking match of `ns` at `pos`; `k` is the rest of the
    /// pattern (it returns true to accept an end position).
    fn run(&self, ns: &[Node], pos: usize, k: &mut dyn FnMut(usize) -> bool) -> bool {
        let Some((n, rest)) = ns.split_first() else {
            return k(pos);
        };
        match n {
            Node::Lit(_) | Node::Set(_) | Node::Dot(_) | Node::NotSep => {
                pos < self.s.len() && self.one(n, self.s[pos]) && self.run(rest, pos + 1, k)
            }
            Node::Rep { one, min, lazy } => {
                let mut r = 0;
                while pos + r < self.s.len() && self.one(one, self.s[pos + r]) {
                    r += 1;
                }
                if r < *min {
                    return false;
                }
                if *lazy {
                    (*min..=r).any(|j| self.run(rest, pos + j, k))
                } else {
                    (*min..=r).rev().any(|j| self.run(rest, pos + j, k))
                }
            }
            Node::Opt(inner) => {
                let hit = {
                    let mut then = |p: usize| self.run(rest, p, k);
                    self.run(inner, pos, &mut then)
                };
                hit || self.run(rest, pos, k)
            }
            Node::Atomic(inner) => {
                let mut end = None;
                {
                    let mut first = |p: usize| {
                        end = Some(p);
                        true
                    };
                    self.run(inner, pos, &mut first);
                }
                match end {
                    Some(p) => self.run(rest, p, k),
                    None => false,
                }
            }
            Node::Bol => (pos == 0 || self.s[pos - 1] == '\n') && self.run(rest, pos, k),
            Node::Eos => pos == self.s.len() && self.run(rest, pos, k),
            Node::Never => false,
        }
    }

    /// `re.match`: anchored at the start.
    fn matches(ns: &[Node], s: &[char], icase: bool) -> bool {
        Re { s, icase }.run(ns, 0, &mut |_| true)
    }

    /// `re.search`: any start.
    fn search(ns: &[Node], s: &[char], icase: bool) -> bool {
        let re = Re { s, icase };
        (0..=s.len()).any(|i| re.run(ns, i, &mut |_| true))
    }
}

// ---------------------------------------------------------------- fnmatch

#[derive(Clone, Debug)]
enum Tok {
    Star,
    Quest,
    Lit(char),
    Set(Set),
    /// An empty class: `(?!)`.
    Never,
    /// A class that is only `!`: `.`
    AnyChar,
}

/// `fnmatch._translate`: the pattern's pieces before the stars are joined.
fn fn_translate(pat: &str) -> Result<Vec<Tok>, PatternError> {
    let p: Vec<char> = pat.chars().collect();
    let n = p.len();
    let mut res = Vec::new();
    let mut i = 0;
    while i < n {
        let c = p[i];
        i += 1;
        match c {
            '*' => {
                if !matches!(res.last(), Some(Tok::Star)) {
                    res.push(Tok::Star);
                }
            }
            '?' => res.push(Tok::Quest),
            '[' => {
                let mut j = i;
                if j < n && p[j] == '!' {
                    j += 1;
                }
                if j < n && p[j] == ']' {
                    j += 1;
                }
                while j < n && p[j] != ']' {
                    j += 1;
                }
                if j >= n {
                    res.push(Tok::Lit('['));
                    continue;
                }
                let esc = |s: &[char], hyphen: bool| -> Vec<char> {
                    let mut o = Vec::new();
                    for &c in s {
                        if c == '\\' || (hyphen && c == '-') {
                            o.push('\\');
                        }
                        o.push(c);
                    }
                    o
                };
                let mut stuff: Vec<char> = if !p[i..j].contains(&'-') {
                    esc(&p[i..j], false)
                } else {
                    let mut chunks: Vec<Vec<char>> = Vec::new();
                    let mut k = if p[i] == '!' { i + 2 } else { i + 1 };
                    loop {
                        match (k..j).find(|&x| p[x] == '-') {
                            None => break,
                            Some(x) => {
                                chunks.push(p[i..x].to_vec());
                                i = x + 1;
                                k = x + 3;
                            }
                        }
                    }
                    let chunk = &p[i..j];
                    if !chunk.is_empty() {
                        chunks.push(chunk.to_vec());
                    } else if let Some(last) = chunks.last_mut() {
                        last.push('-');
                    }
                    // Remove empty ranges -- invalid in RE.
                    let mut k = chunks.len().saturating_sub(1);
                    while k > 0 {
                        let (Some(&a), Some(&b)) = (chunks[k - 1].last(), chunks[k].first()) else {
                            return Err(PatternError::Rejected("fnmatch: IndexError (empty range chunk)".into()));
                        };
                        if a > b {
                            let mut m = chunks[k - 1][..chunks[k - 1].len() - 1].to_vec();
                            m.extend_from_slice(&chunks[k][1..]);
                            chunks[k - 1] = m;
                            chunks.remove(k);
                        }
                        k -= 1;
                    }
                    let mut s = Vec::new();
                    for (x, c) in chunks.iter().enumerate() {
                        if x > 0 {
                            s.push('-');
                        }
                        s.extend(esc(c, true));
                    }
                    s
                };
                // Escape set operations (&&, ~~ and ||).
                let mut ops = Vec::new();
                for c in stuff {
                    if matches!(c, '&' | '~' | '|') {
                        ops.push('\\');
                    }
                    ops.push(c);
                }
                stuff = ops;
                i = j + 1;
                if stuff.is_empty() {
                    res.push(Tok::Never);
                } else if stuff == ['!'] {
                    res.push(Tok::AnyChar);
                } else {
                    if stuff[0] == '!' {
                        stuff[0] = '^';
                    } else if stuff[0] == '^' || stuff[0] == '[' {
                        stuff.insert(0, '\\');
                    }
                    match parse_class(&stuff)? {
                        Some(s) => res.push(Tok::Set(s)),
                        None => {
                            return Err(PatternError::Unsupported(
                                "python: fnmatch builds a character class that `re` closes early".into(),
                            ))
                        }
                    }
                }
            }
            c => res.push(Tok::Lit(c)),
        }
    }
    Ok(res)
}

/// One non-star token as a node; `dotall` says what `.` means.
fn tok_node(t: &Tok, quest: &Node, dotall: bool) -> Node {
    match t {
        Tok::Quest => quest.clone(),
        Tok::Lit(c) => Node::Lit(*c),
        Tok::Set(s) => Node::Set(s.clone()),
        Tok::Never => Node::Never,
        Tok::AnyChar => Node::Dot(dotall),
        Tok::Star => unreachable!(),
    }
}

/// `fnmatch._join_translated_parts` (without its `(?s:` ... `)\Z`): an
/// interior `*fixed` is `(?>.*?fixed)`.
fn fn_join(toks: &[Tok], dotall: bool) -> Vec<Node> {
    let dot = Node::Dot(dotall);
    let star = |lazy| Node::Rep { one: Box::new(Node::Dot(dotall)), min: 0, lazy };
    let mut out = Vec::new();
    let mut i = 0;
    while i < toks.len() && !matches!(toks[i], Tok::Star) {
        out.push(tok_node(&toks[i], &dot, dotall));
        i += 1;
    }
    while i < toks.len() {
        i += 1; // the star
        if i == toks.len() {
            out.push(star(false));
            break;
        }
        let mut fixed = Vec::new();
        while i < toks.len() && !matches!(toks[i], Tok::Star) {
            fixed.push(tok_node(&toks[i], &dot, dotall));
            i += 1;
        }
        if i == toks.len() {
            out.push(star(false));
            out.extend(fixed);
        } else {
            let mut inner = vec![star(true)];
            inner.extend(fixed);
            out.push(Node::Atomic(inner));
        }
    }
    out
}

fn fnmatch_nodes(pattern: &str) -> Result<Vec<Node>, PatternError> {
    let mut ns = fn_join(&fn_translate(pattern)?, true);
    ns.push(Node::Eos);
    Ok(ns)
}

fn chars(s: &str) -> Vec<char> {
    s.chars().collect()
}

/// `fnmatch.fnmatchcase(path, pattern)`.
pub fn fnmatch(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    Ok(Re::matches(&fnmatch_nodes(pattern)?, &chars(path), false))
}

// ---------------------------------------------------------------- pathlib

/// `PurePosixPath(s)`: (root, components without empty ones and `.`).
fn pure_path(s: &str) -> (&str, Vec<&str>) {
    let (root, rel) = if !s.starts_with('/') {
        ("", s)
    } else if !s[1..].starts_with('/') || s[2..].starts_with('/') {
        ("/", &s[1..])
    } else {
        ("//", &s[2..])
    };
    (root, rel.split('/').filter(|c| !c.is_empty() && *c != ".").collect())
}

/// `str(PurePosixPath(s))`, with `.` given as the empty string (what the
/// matchers use).
fn pure_str(s: &str) -> alloc::string::String {
    let (root, tail) = pure_path(s);
    let mut o = alloc::string::String::from(root);
    o.push_str(&tail.join("/"));
    o
}

fn pure_parts(s: &str) -> Vec<&str> {
    let (root, tail) = pure_path(s);
    let mut parts = Vec::new();
    if !root.is_empty() {
        parts.push(root);
    }
    parts.extend(tail);
    parts
}

fn empty_pattern() -> PatternError {
    PatternError::Rejected("pathlib: ValueError: empty pattern".into())
}

/// `PurePosixPath(path).match(pattern)` of Python 3.11 and earlier: each
/// component with `fnmatchcase`, from the right.
pub fn pathlib311(pattern: &str, path: &str, _o: &Options) -> Result<bool, PatternError> {
    let (proot, ptail) = pure_path(pattern);
    if proot.is_empty() && ptail.is_empty() {
        return Err(empty_pattern());
    }
    let (root, _) = pure_path(path);
    if !proot.is_empty() && proot != root {
        return Ok(false);
    }
    let parts = pure_parts(path);
    let pat_parts = pure_parts(pattern);
    let pat_parts: &[&str] = if !proot.is_empty() {
        if pat_parts.len() != parts.len() {
            return Ok(false);
        }
        &pat_parts[1..]
    } else {
        if pat_parts.len() > parts.len() {
            return Ok(false);
        }
        &pat_parts
    };
    for (part, pat) in parts.iter().rev().zip(pat_parts.iter().rev()) {
        if !Re::matches(&fnmatch_nodes(pat)?, &chars(part), false) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `str.splitlines(keepends=True)`.
fn split_lines(s: &[char]) -> Vec<&[char]> {
    let mut out = Vec::new();
    let mut a = 0;
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if matches!(c, '\n' | '\r' | '\x0b' | '\x0c' | '\x1c' | '\x1d' | '\x1e' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            if c == '\r' && s.get(i + 1) == Some(&'\n') {
                i += 1;
            }
            out.push(&s[a..=i]);
            a = i + 1;
        }
        i += 1;
    }
    if a < s.len() {
        out.push(&s[a..]);
    }
    out
}

/// The path as `pathlib` 3.12 matches it: `/` and newline swapped.
fn swapped(s: &str) -> Vec<char> {
    pure_str(s)
        .chars()
        .map(|c| match c {
            '/' => '\n',
            '\n' => '/',
            c => c,
        })
        .collect()
}

/// `PurePosixPath(path).match(pattern)` of Python 3.12
/// (`_compile_pattern_lines`).
pub fn pathlib312(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    let (proot, ptail) = pure_path(pattern);
    if proot.is_empty() && ptail.is_empty() {
        return Err(empty_pattern());
    }
    let lines = swapped(pattern);
    let mut ns = vec![Node::Bol];
    for part in split_lines(&lines) {
        if part == ['*', '\n'] {
            ns.push(Node::Rep { one: Box::new(Node::Dot(false)), min: 1, lazy: false });
            ns.push(Node::Lit('\n'));
        } else if part == ['*'] {
            ns.push(Node::Rep { one: Box::new(Node::Dot(false)), min: 1, lazy: false });
        } else {
            let s: alloc::string::String = part.iter().collect();
            ns.extend(fn_join(&fn_translate(&s)?, false));
        }
    }
    ns.push(Node::Eos);
    let subject = swapped(path);
    Ok(if !proot.is_empty() {
        Re::matches(&ns, &subject, o.nocase)
    } else {
        Re::search(&ns, &subject, o.nocase)
    })
}

/// `glob.translate(pat, recursive=..., include_hidden=True, seps='/')`.
fn glob_translate(pat: &str, recursive: bool) -> Result<Vec<Node>, PatternError> {
    let not_sep = || Box::new(Node::NotSep);
    let parts: Vec<&str> = pat.split('/').collect();
    let last = parts.len() - 1;
    let mut out = Vec::new();
    for (idx, part) in parts.iter().enumerate() {
        if *part == "*" {
            out.push(Node::Rep { one: not_sep(), min: 1, lazy: false });
            if idx < last {
                out.push(Node::Lit('/'));
            }
        } else if recursive && *part == "**" {
            if idx < last {
                if parts[idx + 1] != "**" {
                    out.push(Node::Opt(vec![
                        Node::Rep { one: Box::new(Node::Dot(true)), min: 1, lazy: false },
                        Node::Lit('/'),
                    ]));
                }
            } else {
                out.push(Node::Rep { one: Box::new(Node::Dot(true)), min: 0, lazy: false });
            }
        } else {
            for t in fn_translate(part)? {
                out.push(match t {
                    Tok::Star => Node::Rep { one: not_sep(), min: 0, lazy: false },
                    t => tok_node(&t, &Node::NotSep, true),
                });
            }
            if idx < last {
                out.push(Node::Lit('/'));
            }
        }
    }
    out.push(Node::Eos);
    Ok(out)
}

/// `PurePosixPath(path).match(pattern)` of Python 3.13 to 3.15.
pub fn pathlib313(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    let pat_parts = pure_parts(pattern);
    if pat_parts.is_empty() {
        return Err(empty_pattern());
    }
    let parts = pure_parts(path);
    if parts.len() < pat_parts.len() {
        return Ok(false);
    }
    if parts.len() > pat_parts.len() && pattern.starts_with('/') {
        return Ok(false);
    }
    for (part, pat) in parts.iter().rev().zip(pat_parts.iter().rev()) {
        if !Re::matches(&glob_translate(pat, false)?, &chars(part), o.nocase) {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `PurePosixPath(path).full_match(pattern)` (Python 3.13+).
pub fn full_match(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    let ns = glob_translate(&pure_str(pattern), true)?;
    Ok(Re::matches(&ns, &chars(&pure_str(path)), o.nocase))
}

// ---------------------------------------------------------------- glob

/// The components that name something: not empty, not `.`.
fn real<'a>(cs: &[&'a str]) -> Vec<&'a str> {
    cs.iter().copied().filter(|c| !c.is_empty() && *c != ".").collect()
}

fn has_magic(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

/// `glob.glob(pattern, root_dir=TREE, recursive=True,
/// include_hidden=dot)`: is `path` (relative to TREE, with its ancestors
/// directories and `is_dir` for itself) one of the results? A result
/// names the path when it does after dropping `.` and empty components.
pub fn glob(pattern: &str, path: &str, o: &Options) -> Result<bool, PatternError> {
    let (path, is_dir) = match path.strip_suffix('/') {
        Some(s) => (s, true),
        None => (path, o.is_dir),
    };
    if path.is_empty() || path.starts_with('/') || path.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return Err(PatternError::Unsupported(
            "pyglob: give the path relative to root_dir, without ., .. or empty components".into(),
        ));
    }
    if pattern.is_empty() {
        return Ok(false);
    }
    if pattern.starts_with('/') || pattern.split('/').any(|c| c == "..") || pattern.contains('\0') {
        return Err(PatternError::Unsupported(
            "pyglob: an absolute pattern or a `..` component leaves root_dir".into(),
        ));
    }
    let p: Vec<&str> = path.split('/').collect();
    let n = p.len();
    let comps: Vec<&str> = pattern.split('/').collect();
    if !has_magic(pattern) {
        // os.path.lexists(pattern), or isdir() for `dir/`
        let want = real(&comps);
        if want != p {
            return Ok(false);
        }
        let k = comps.iter().rposition(|c| !c.is_empty() && *c != ".").unwrap_or(0);
        return Ok(is_dir || k + 1 == comps.len());
    }
    // fnmatch raises for these when glob lists a directory with them
    for c in comps.iter().filter(|c| has_magic(c)) {
        fnmatch_nodes(c)?;
    }
    let f = comps.iter().position(|c| has_magic(c)).unwrap_or(0);
    let base = real(&comps[..f]);
    if base.len() > n || base[..] != p[..base.len()] {
        return Ok(false);
    }
    // the components after the literal directory: empty ones dropped,
    // except a trailing one (`pattern/` keeps directories only)
    let mut tail: Vec<&str> = comps[f..].iter().copied().filter(|c| !c.is_empty()).collect();
    if pattern.ends_with('/') {
        tail.push("");
    }
    let g = Glob { p: &p, is_dir, dot: o.dot, tail: &tail };
    Ok(g.walk(0, base.len()))
}

struct Glob<'a> {
    p: &'a [&'a str],
    is_dir: bool,
    dot: bool,
    tail: &'a [&'a str],
}

impl Glob<'_> {
    /// The tree node after `pi` path components is a directory.
    fn dir(&self, pi: usize) -> bool {
        pi < self.p.len() || self.is_dir
    }

    fn hidden(&self, name: &str) -> bool {
        !self.dot && name.starts_with('.')
    }

    fn walk(&self, ti: usize, pi: usize) -> bool {
        let n = self.p.len();
        if ti == self.tail.len() {
            return pi == n;
        }
        let c = self.tail[ti];
        let last = ti + 1 == self.tail.len();
        match c {
            "" => pi == n && self.dir(pi),
            "." => self.dir(pi) && self.walk(ti + 1, pi),
            "**" => {
                // _glob2: the directory itself, then _rlistdir (no hidden
                // names; directories only when more components follow)
                if self.dir(pi) && self.walk(ti + 1, pi) {
                    return true;
                }
                let mut j = pi;
                while j < n && !self.hidden(self.p[j]) {
                    j += 1;
                    if !last && !self.dir(j) {
                        break;
                    }
                    if self.walk(ti + 1, j) {
                        return true;
                    }
                }
                false
            }
            c if !has_magic(c) => pi < n && self.p[pi] == c && self.walk(ti + 1, pi + 1),
            c => {
                // _glob1: listdir (directories only when more components
                // follow), hidden names only for a pattern starting with `.`
                pi < n
                    && !(self.hidden(self.p[pi]) && !c.starts_with('.'))
                    && (last || self.dir(pi + 1))
                    && fnmatch_nodes(c).is_ok_and(|ns| Re::matches(&ns, &chars(self.p[pi]), false))
                    && self.walk(ti + 1, pi + 1)
            }
        }
    }
}
