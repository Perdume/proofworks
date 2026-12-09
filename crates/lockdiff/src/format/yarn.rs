//! Yarn `yarn.lock`, read the way `yarn install` reads it with a frozen
//! lockfile: a Yarn 1 file (`# yarn lockfile v1`) as Yarn 1.22.22 does, a
//! Yarn 2+ file (`__metadata`, "Berry") as Yarn 4.19.0 does.
//!
//! Which reader applies is decided the way the two Yarns decide it. Yarn 2+
//! claims a file whose YAML has a truthy `__metadata` (unless the file opens
//! with the Yarn 1 header, which Yarn 2+ reads with its own legacy grammar;
//! such a file is refused). Everything else is a Yarn 1 file; one that Yarn 1
//! reads as having `__metadata` (Yarn 1 then ignores the whole lockfile) is
//! refused, since the Yarn that claims it cannot read it.
//!
//! **Yarn 1.** A port of `src/lockfile/parse.js`: CRLF normalized, BOM
//! stripped, the v1 tokenizer and parser (quoted keys and values read with
//! `JSON.parse`, bare numbers and `true`/`false` typed, `a, b:` sharing one
//! entry, later duplicates winning, the parser stopping at the first line
//! indented deeper than expected), a `# yarn lockfile vN` comment above 1
//! refused, and the fallback to js-yaml 3 (FAILSAFE schema) when the v1
//! parser fails. Then `Lockfile#getLocked` for every key: string values are
//! aliases followed to their entry, and `explodeEntry` names an entry without
//! `name` after the first pattern that reaches it. One [`Package`] per
//! distinct entry, its id the entry's patterns joined with `, `; `integrity`
//! is the `integrity` field or, without one, the sha1 Yarn checks from the
//! `#<40 hex>` fragment of a non-git `resolved` URL (as SRI). A file with git
//! conflict markers, which Yarn merges (or ignores) on the fly, is refused.
//!
//! **Yarn 2+.** A port of `Project#setupResolutions` with the parts of
//! `Manifest#load`, `structUtils` and `Configuration#normalizeDependency` it
//! uses: every entry needs a string `resolution` that parses as a locator and
//! a string `linkType`; checksums get the `cacheKey` prefix; descriptors of
//! lockfile versions up to 6 are normalized; package identity is Yarn's
//! own, so two entries Yarn takes for one package are one package here, the
//! later one winning. One [`Package`] per package except the root workspace
//! (`workspace:.`), its id the locator (`ms@npm:2.1.3`), its name the
//! locator's ident (for an `http(s):` tarball reference, the package a
//! registry-form URL names), `resolved` the reference, or the `__archiveUrl`
//! an `npm:` reference carries. Workspaces declare their `dependencies` (optional ones per
//! `dependenciesMeta`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use super::js;
use super::yaml::{self, Flavor, Yaml};
use crate::{Declared, DepKind, Format, Hazard, HazardKind, Lockfile, Package, ParseError};

fn err(msg: String) -> ParseError {
    ParseError {
        offset: None,
        message: msg,
    }
}

fn unsupported(what: &str) -> ParseError {
    err(format!("yarn.lock: {what} is not supported"))
}

/// Parse `yarn.lock`.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let text = String::from_utf8_lossy(bytes).into_owned();
    let mut berry_unsupported = None;
    if !legacy_header(&text) {
        match yaml::parse(&text, Flavor::Berry) {
            Ok(doc) => {
                if matches!(doc.root, Yaml::Map(_)) && js::truthy(doc.root.get("__metadata")) {
                    return berry(&doc);
                }
            }
            Err(e) if e.message.contains("not supported") => berry_unsupported = Some(e),
            Err(_) => {}
        }
    }
    // a file whose YAML lockdiff does not model may be Yarn 2+'s
    match v1(&text, berry_unsupported.clone()) {
        Err(e) => Err(berry_unsupported.unwrap_or(e)),
        ok => ok,
    }
}

/// JavaScript line terminators (what `.` in a regular expression excludes).
fn is_line_terminator(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}

/// JavaScript `\s` and `String.prototype.trim` whitespace.
fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

fn js_trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// Yarn 2+'s test for a Yarn 1 file,
/// `/^(#.*(\r?\n))*?#\s+yarn\s+lockfile\s+v1\r?\n/i`.
fn legacy_header(s: &str) -> bool {
    let mut pos = 0;
    loop {
        if header_at(&s[pos..]) {
            return true;
        }
        // one more `#.*\r?\n` comment line
        let rest = &s[pos..];
        if !rest.starts_with('#') {
            return false;
        }
        let end = rest.find(is_line_terminator).unwrap_or(rest.len());
        let after = &rest[end..];
        let nl = if after.starts_with("\r\n") {
            2
        } else if after.starts_with('\n') {
            1
        } else {
            return false;
        };
        pos += end + nl;
    }
}

fn header_at(s: &str) -> bool {
    let Some(mut r) = s.strip_prefix('#') else {
        return false;
    };
    for (i, word) in ["yarn", "lockfile", "v1"].iter().enumerate() {
        let t = r.trim_start_matches(is_js_space);
        if t.len() == r.len() {
            return false; // `\s+` needs one
        }
        if t.len() < word.len() || !t.as_bytes()[..word.len()].eq_ignore_ascii_case(word.as_bytes())
        {
            return false;
        }
        r = &t[word.len()..];
        if i == 2 {
            return r.starts_with("\r\n") || r.starts_with('\n');
        }
    }
    false
}

// --- Yarn 1 ------------------------------------------------------------------------

/// A Yarn 1 value: the v1 parser's, or js-yaml's in the fallback.
#[derive(Clone, Debug)]
enum V {
    Str(String),
    Num(f64),
    Bool(bool),
    Null,
    /// An object in [`Arena::objs`] (the v1 parser shares one between keys).
    Obj(usize),
    /// A js-yaml sequence (its items never matter).
    Arr,
}

impl V {
    fn truthy(&self) -> bool {
        match self {
            V::Str(s) => !s.is_empty(),
            V::Num(n) => *n != 0.0 && !n.is_nan(),
            V::Bool(b) => *b,
            V::Null => false,
            V::Obj(_) | V::Arr => true,
        }
    }
}

#[derive(Default)]
struct Obj {
    /// (key, value) in insertion order; a repeated key replaces the value in
    /// place, as a property assignment does.
    entries: Vec<(String, V)>,
    /// key -> position, kept once the object is large
    index: Option<BTreeMap<String, usize>>,
}

impl Obj {
    fn position(&self, key: &str) -> Option<usize> {
        match &self.index {
            Some(ix) => ix.get(key).copied(),
            None => self.entries.iter().position(|(k, _)| k == key),
        }
    }
}

#[derive(Default)]
struct Arena {
    objs: Vec<Obj>,
    /// Objects inherit from `Object.prototype` (js-yaml) rather than `null`
    /// (the v1 parser).
    proto: bool,
}

impl Arena {
    fn new_obj(&mut self) -> usize {
        self.objs.push(Obj::default());
        self.objs.len() - 1
    }
    /// `obj[key] = v`; true when the key was already there.
    fn set(&mut self, obj: usize, key: &str, v: V) -> bool {
        let o = &mut self.objs[obj];
        if let Some(i) = o.position(key) {
            o.entries[i].1 = v;
            return true;
        }
        o.entries.push((key.to_string(), v));
        let n = o.entries.len();
        match &mut o.index {
            Some(ix) => {
                ix.insert(key.to_string(), n - 1);
            }
            None if n > 32 => {
                o.index = Some(
                    o.entries
                        .iter()
                        .enumerate()
                        .map(|(i, (k, _))| (k.clone(), i))
                        .collect(),
                );
            }
            None => {}
        }
        false
    }
    fn get(&self, obj: usize, key: &str) -> Option<&V> {
        let o = &self.objs[obj];
        o.position(key).map(|i| &o.entries[i].1)
    }
    /// `Object.keys`: integer-like keys ascending, then insertion order.
    fn keys(&self, obj: usize) -> Vec<String> {
        let mut ints: Vec<(usize, String)> = Vec::new();
        let mut rest = Vec::new();
        for (k, _) in &self.objs[obj].entries {
            match js::array_index(k) {
                Some(i) => ints.push((i, k.clone())),
                None => rest.push(k.clone()),
            }
        }
        ints.sort();
        ints.into_iter().map(|(_, k)| k).chain(rest).collect()
    }
    fn import(&mut self, y: &Yaml) -> V {
        match y {
            Yaml::Null => V::Null,
            Yaml::Bool(b) => V::Bool(*b),
            Yaml::Num(s) => V::Num(js::number(s)),
            Yaml::Str(s) => V::Str(s.clone()),
            Yaml::Seq(_) => V::Arr,
            Yaml::Map(m) => {
                let id = self.new_obj();
                for (k, v) in m {
                    let v = self.import(v);
                    self.set(id, k, v);
                }
                V::Obj(id)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Bool(bool),
    Str(String),
    Eof,
    Colon,
    Newline,
    Comment(String),
    Indent(usize),
    Invalid,
    Num(f64),
    Comma,
}

/// The v1 tokenizer (a generator in Yarn: tokens are made as the parser
/// asks for them, so text after the point where the parser stops is never
/// looked at).
struct Tokens<'a> {
    input: &'a str,
    last_newline: bool,
    queue: Vec<Tok>,
    eof: bool,
    line: usize,
}

impl<'a> Tokens<'a> {
    fn next(&mut self) -> Result<Option<Tok>, String> {
        loop {
            if !self.queue.is_empty() {
                return Ok(Some(self.queue.remove(0)));
            }
            if self.input.is_empty() {
                if self.eof {
                    return Ok(None);
                }
                self.eof = true;
                return Ok(Some(Tok::Eof));
            }
            self.step()?;
        }
    }

    fn step(&mut self) -> Result<(), String> {
        let input = self.input;
        let b = input.as_bytes();
        let mut chop = 0;
        let c0 = b[0];
        if c0 == b'\n' || c0 == b'\r' {
            chop = 1;
            if b.get(1) == Some(&b'\n') {
                chop = 2;
            }
            self.line += 1;
            self.queue.push(Tok::Newline);
        } else if c0 == b'#' {
            let nl = input[1..].find('\n').map(|i| i + 1).unwrap_or(input.len());
            self.queue.push(Tok::Comment(input[1..nl].to_string()));
            chop = nl;
        } else if c0 == b' ' {
            if self.last_newline {
                let n = b.iter().take_while(|&&c| c == b' ').count();
                if n % 2 == 1 {
                    return Err(String::from("Invalid number of spaces"));
                }
                chop = n;
                self.queue.push(Tok::Indent(n / 2));
            } else {
                chop = 1;
            }
        } else if c0 == b'"' {
            let mut i = 1;
            while i < b.len() {
                if b[i] == b'"' {
                    let escaped = b[i - 1] == b'\\' && (i < 2 || b[i - 2] != b'\\');
                    if !escaped {
                        i += 1;
                        break;
                    }
                }
                i += 1;
            }
            let val = &input[..i];
            chop = i;
            match json_string(val)? {
                Some(s) => self.queue.push(Tok::Str(s)),
                None => self.queue.push(Tok::Invalid),
            }
        } else if c0.is_ascii_digit() {
            let n = b.iter().take_while(|c| c.is_ascii_digit()).count();
            chop = n;
            self.queue.push(Tok::Num(js::number(&input[..n])));
        } else if input.starts_with("true") {
            self.queue.push(Tok::Bool(true));
            chop = 4;
        } else if input.starts_with("false") {
            self.queue.push(Tok::Bool(false));
            chop = 5;
        } else if c0 == b':' {
            self.queue.push(Tok::Colon);
            chop = 1;
        } else if c0 == b',' {
            self.queue.push(Tok::Comma);
            chop = 1;
        } else if c0.is_ascii_alphabetic() || c0 == b'/' || c0 == b'.' || c0 == b'-' {
            let n = input
                .find([':', ' ', '\n', '\r', ','])
                .unwrap_or(input.len());
            self.queue.push(Tok::Str(input[..n].to_string()));
            chop = n;
        } else {
            self.queue.push(Tok::Invalid);
        }
        if chop == 0 {
            // Yarn yields another invalid token and does not advance; the
            // parser throws on the first one
            self.queue.push(Tok::Invalid);
        }
        self.last_newline = c0 == b'\n' || (c0 == b'\r' && b.get(1) == Some(&b'\n'));
        self.input = &input[chop..];
        Ok(())
    }
}

/// `JSON.parse` of a quoted token: `Ok(None)` for a SyntaxError.
fn json_string(val: &str) -> Result<Option<String>, String> {
    let Some(inner) = val.strip_prefix('"').and_then(|v| v.strip_suffix('"')) else {
        return Ok(None);
    };
    if val.len() < 2 {
        return Ok(None);
    }
    let mut out = String::new();
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => return Ok(None),
            '\u{0}'..='\u{1f}' => return Ok(None),
            '\\' => match it.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('/') => out.push('/'),
                Some('b') => out.push('\u{8}'),
                Some('f') => out.push('\u{c}'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('t') => out.push('\t'),
                Some('u') => {
                    let hex = |it: &mut core::str::Chars| -> Option<u32> {
                        let mut v = 0;
                        for _ in 0..4 {
                            v = v * 16 + it.next()?.to_digit(16)?;
                        }
                        Some(v)
                    };
                    let Some(u) = hex(&mut it) else {
                        return Ok(None);
                    };
                    if (0xd800..0xdc00).contains(&u) {
                        // a surrogate pair written as two escapes
                        let save = it.clone();
                        if it.next() == Some('\\') && it.next() == Some('u') {
                            if let Some(lo) = hex(&mut it) {
                                if (0xdc00..0xe000).contains(&lo) {
                                    let cp = 0x10000 + ((u - 0xd800) << 10) + (lo - 0xdc00);
                                    out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                                    continue;
                                }
                            }
                        }
                        let _ = save;
                        return Err(String::from("a lone surrogate escape in a quoted string"));
                    }
                    match char::from_u32(u) {
                        Some(ch) => out.push(ch),
                        None => {
                            return Err(String::from("a lone surrogate escape in a quoted string"));
                        }
                    }
                }
                _ => return Ok(None),
            },
            c => out.push(c),
        }
    }
    Ok(Some(out))
}

/// Why the v1 parser stopped.
enum Stop {
    /// Thrown before parsing began (Yarn does not fall back to YAML).
    Fatal(String),
    /// Thrown while parsing: Yarn tries js-yaml.
    Fallback(String),
    /// Something lockdiff does not model.
    Unsupported(&'static str),
}

const MAX_DEPTH: usize = 256;

struct V1Parser<'a, 'b> {
    tokens: Tokens<'a>,
    token: Tok,
    arena: &'b mut Arena,
    /// the keys of each line above the one being parsed, joined with ", "
    path: Vec<String>,
    /// the first key of the top-level line being parsed
    top: String,
    /// (path, keys of the line that were set before, top-level first key)
    duplicates: Vec<(Vec<String>, String, String)>,
}

impl V1Parser<'_, '_> {
    fn next(&mut self) -> Result<(), Stop> {
        loop {
            match self.tokens.next() {
                Err(e) => return Err(Stop::Fallback(e)),
                Ok(None) => return Err(Stop::Fallback(String::from("No more tokens"))),
                Ok(Some(Tok::Comment(c))) => {
                    let c = js_trim(&c);
                    if let Some(d) = c.strip_prefix("yarn lockfile v") {
                        if !d.is_empty()
                            && d.bytes().all(|b| b.is_ascii_digit())
                            && js::number(d) > 1.0
                        {
                            return Err(Stop::Fallback(format!(
                                "Can't install from a lockfile of version {} as you're on an old yarn version that only supports versions up to 1",
                                yaml::js_number(js::number(d))
                            )));
                        }
                    }
                }
                Ok(Some(t)) => {
                    self.token = t;
                    return Ok(());
                }
            }
        }
    }

    fn unexpected(&self, msg: &str) -> Stop {
        Stop::Fallback(format!("{msg} {}:0 in yarn.lock", self.tokens.line))
    }

    fn parse(&mut self, indent: usize) -> Result<usize, Stop> {
        if indent > MAX_DEPTH {
            return Err(Stop::Unsupported("nesting this deep"));
        }
        let obj = self.arena.new_obj();
        loop {
            match self.token.clone() {
                Tok::Newline => {
                    self.next()?;
                    if indent == 0 {
                        continue;
                    }
                    match self.token {
                        Tok::Indent(n) if n == indent => self.next()?,
                        _ => break,
                    }
                }
                Tok::Indent(n) => {
                    if n == indent {
                        self.next()?;
                    } else {
                        break;
                    }
                }
                Tok::Eof => break,
                Tok::Str(key) => {
                    if key.is_empty() {
                        return Err(Stop::Fallback(String::from(
                            "Invariant Violation: Expected a key",
                        )));
                    }
                    let mut keys = vec![key];
                    self.next()?;
                    while self.token == Tok::Comma {
                        self.next()?;
                        match self.token.clone() {
                            Tok::Str(k) => {
                                if k.is_empty() {
                                    return Err(Stop::Fallback(String::from(
                                        "Invariant Violation: Expected a key",
                                    )));
                                }
                                keys.push(k);
                                self.next()?;
                            }
                            _ => return Err(self.unexpected("Expected string")),
                        }
                    }
                    let was_colon = self.token == Tok::Colon;
                    if was_colon {
                        self.next()?;
                    }
                    let plain = match &self.token {
                        Tok::Bool(b) => Some(V::Bool(*b)),
                        Tok::Str(s) => Some(V::Str(s.clone())),
                        Tok::Num(n) => Some(V::Num(*n)),
                        _ => None,
                    };
                    if indent == 0 {
                        self.top = keys[0].clone();
                    }
                    let nested = plain.is_none();
                    let set = if let Some(v) = plain {
                        let set: Vec<bool> = keys
                            .iter()
                            .map(|k| self.arena.set(obj, k, v.clone()))
                            .collect();
                        self.next()?;
                        set
                    } else if was_colon {
                        self.path.push(keys.join(", "));
                        let child = self.parse(indent + 1)?;
                        self.path.pop();
                        keys.iter()
                            .map(|k| self.arena.set(obj, k, V::Obj(child)))
                            .collect()
                    } else {
                        return Err(self.unexpected("Invalid value type"));
                    };
                    let dup: Vec<&str> = keys
                        .iter()
                        .zip(&set)
                        .filter(|(_, d)| **d)
                        .map(|(k, _)| k.as_str())
                        .collect();
                    if !dup.is_empty() && self.duplicates.len() < 200 {
                        self.duplicates
                            .push((self.path.clone(), dup.join(", "), self.top.clone()));
                    }
                    if nested && indent > 0 && !matches!(self.token, Tok::Indent(_)) {
                        break;
                    }
                }
                _ => return Err(self.unexpected("Unknown token")),
            }
        }
        Ok(obj)
    }
}

/// Properties every js-yaml object inherits from `Object.prototype`; an
/// alias naming one would reach a function, not an entry.
const PROTO_NAMES: [&str; 12] = [
    "constructor",
    "__defineGetter__",
    "__defineSetter__",
    "hasOwnProperty",
    "__lookupGetter__",
    "__lookupSetter__",
    "isPrototypeOf",
    "propertyIsEnumerable",
    "toString",
    "valueOf",
    "__proto__",
    "toLocaleString",
];

fn conflict() -> ParseError {
    err(String::from(
        "yarn.lock has git conflict markers; yarn would merge both sides on install, which is not supported: resolve the conflict first",
    ))
}

fn v1(raw: &str, berry_unsupported: Option<ParseError>) -> Result<Lockfile, ParseError> {
    let s = raw.replace("\r\n", "\n");
    let s = s.strip_prefix('\u{feff}').unwrap_or(&s);
    if s.contains("<<<<<<<") && s.contains("=======") && s.contains(">>>>>>>") {
        return Err(conflict());
    }
    let mut arena = Arena::default();
    let mut duplicates: Vec<(Vec<String>, String, String)>;
    let parsed = {
        let mut p = V1Parser {
            tokens: Tokens {
                input: s,
                last_newline: false,
                queue: Vec::new(),
                eof: false,
                line: 1,
            },
            token: Tok::Eof,
            arena: &mut arena,
            path: Vec::new(),
            top: String::new(),
            duplicates: Vec::new(),
        };
        let r = match p.next() {
            Err(Stop::Fallback(m)) | Err(Stop::Fatal(m)) => Err(Stop::Fatal(m)),
            Err(e) => Err(e),
            Ok(()) => p.parse(0),
        };
        duplicates = core::mem::take(&mut p.duplicates);
        r
    };
    let root = match parsed {
        Ok(id) => V::Obj(id),
        Err(Stop::Fatal(m)) => return Err(err(format!("yarn.lock: {m}"))),
        Err(Stop::Unsupported(what)) => return Err(unsupported(what)),
        Err(Stop::Fallback(m)) => {
            arena = Arena {
                proto: true,
                ..Arena::default()
            };
            duplicates.clear();
            match yaml::parse(s, Flavor::Yarn1) {
                Ok(doc) => arena.import(&doc.root),
                Err(e) if e.message.contains("not supported") => return Err(e),
                Err(_) => return Err(err(format!("yarn.lock: {m}"))),
            }
        }
    };
    let root = match root {
        V::Obj(id) => Some(id),
        V::Null => None,
        V::Str(ref x) if x.is_empty() => None,
        _ => return Err(err(String::from("yarn.lock is not a mapping of entries"))),
    };
    if let Some(r) = root {
        if arena.get(r, "__metadata").is_some_and(V::truthy) {
            if let Some(e) = berry_unsupported {
                return Err(e);
            }
            return Err(err(String::from(
                "yarn.lock has __metadata (a Yarn 2+ lockfile) but is not one Yarn 2+ reads: Yarn 1 would ignore it",
            )));
        }
    }
    if let Some(e) = berry_unsupported {
        // Yarn 2+ might have claimed it
        return Err(e);
    }
    let mut lock = Lockfile {
        format: Format::Yarn,
        schema: 1,
        packages: Vec::new(),
        declared: Vec::new(),
        records_direct: false,
        records_install_scripts: false,
        records_integrity: true,
        hazards: Vec::new(),
        notes: Vec::new(),
    };
    let Some(root) = root else {
        return Ok(lock);
    };
    for (path, keys, top) in &duplicates {
        let mut p = String::new();
        for seg in path.iter().chain([keys]) {
            p.push_str(&format!("[{seg:?}]"));
        }
        // the package the duplicated entry (or the entry holding the field) reaches
        let (name, version) = match get_locked(&arena, root, top) {
            Ok(Some((term, obj))) => {
                let name = match arena.get(obj, "name") {
                    Some(V::Str(n)) if !n.is_empty() => n.clone(),
                    _ => normalize_pattern(&term).0,
                };
                let version = match arena.get(obj, "version") {
                    Some(V::Str(v)) => v.clone(),
                    _ => String::new(),
                };
                (name, version)
            }
            _ => (String::new(), String::new()),
        };
        let what = if path.is_empty() { "entry" } else { "value" };
        lock.hazards.push(Hazard {
            kind: HazardKind::DuplicateKey,
            path: p,
            name,
            version,
            detail: format!("{keys:?} appears more than once; yarn uses the last {what}"),
        });
    }
    // getLocked for every key, grouping keys by the entry they reach
    let mut groups: Vec<(usize, Vec<String>, V)> = Vec::new();
    let mut group_of: BTreeMap<usize, usize> = BTreeMap::new();
    for key in arena.keys(root) {
        let Some((term, obj)) = get_locked(&arena, root, &key)? else {
            continue;
        };
        let i = *group_of.entry(obj).or_insert_with(|| {
            let name = arena.get(obj, "name").cloned().unwrap_or(V::Null);
            groups.push((obj, Vec::new(), name));
            groups.len() - 1
        });
        // explodeEntry: obj.name = obj.name || getName(pattern)
        if !groups[i].2.truthy() {
            groups[i].2 = V::Str(normalize_pattern(&term).0);
        }
        groups[i].1.push(key);
    }
    for (obj, keys, name) in groups {
        let id = keys.join(", ");
        let field = |f: &str| -> Result<String, ParseError> { to_str(arena.get(obj, f), &id, f) };
        let version = field("version")?;
        let resolved = field("resolved")?;
        let integrity = match arena.get(obj, "integrity") {
            Some(V::Str(x)) if !x.is_empty() => x.clone(),
            Some(V::Obj(_)) | Some(V::Arr) => {
                return Err(err(format!(
                    "yarn.lock entry {id:?}: integrity is not a string"
                )));
            }
            _ => sha1_sri(&resolved),
        };
        let name = lockdiff_name(&arena, &keys, obj, &name, &id)?;
        lock.packages.push(Package {
            id,
            name,
            version,
            resolved: if resolved.is_empty() {
                None
            } else {
                Some(resolved)
            },
            integrity: if integrity.is_empty() {
                None
            } else {
                Some(integrity)
            },
            ..Package::default()
        });
    }
    lock.packages.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(lock)
}

/// `Lockfile#getLocked(pattern)`: the entry a key reaches through string
/// aliases, with the pattern that finally names it.
fn get_locked(
    arena: &Arena,
    root: usize,
    key: &str,
) -> Result<Option<(String, usize)>, ParseError> {
    let mut pattern = key.to_string();
    let mut seen: Vec<String> = Vec::new();
    loop {
        let v = match arena.get(root, &pattern) {
            Some(v) => v,
            None if arena.proto && PROTO_NAMES.contains(&pattern.as_str()) => {
                return Err(unsupported("an alias to an Object.prototype property"));
            }
            None => return Ok(None),
        };
        match v {
            V::Str(s) => {
                if seen.contains(&pattern) {
                    return Err(err(format!(
                        "yarn.lock: the alias {key:?} loops (Maximum call stack size exceeded)"
                    )));
                }
                seen.push(pattern);
                pattern = s.clone();
            }
            V::Obj(id) => return Ok(Some((pattern, *id))),
            V::Arr => return Err(err(format!("yarn.lock entry {pattern:?} is a list"))),
            v if v.truthy() => {
                return Err(err(format!(
                    "yarn.lock entry {pattern:?} is not an object (Cannot create property 'optionalDependencies')"
                )));
            }
            _ => return Ok(None),
        }
    }
}

/// `String(v)` for an entry field, `""` when absent; an object is an error.
fn to_str(v: Option<&V>, id: &str, field: &str) -> Result<String, ParseError> {
    Ok(match v {
        None | Some(V::Null) => String::new(),
        Some(V::Str(s)) => s.clone(),
        Some(V::Num(n)) => yaml::js_number(*n),
        Some(V::Bool(b)) => String::from(if *b { "true" } else { "false" }),
        Some(V::Obj(_)) | Some(V::Arr) => {
            return Err(err(format!(
                "yarn.lock entry {id:?}: {field} is not a string"
            )));
        }
    })
}

/// Yarn 1's `normalizePattern`: (name, range).
pub(crate) fn normalize_pattern(pattern: &str) -> (String, String) {
    let (scoped, body) = match pattern.strip_prefix('@') {
        Some(b) => (true, b),
        None => (false, pattern),
    };
    let (name, range) = match body.split_once('@') {
        Some((n, r)) => (
            n,
            if r.is_empty() {
                String::from("*")
            } else {
                r.to_string()
            },
        ),
        None => (body, String::from("latest")),
    };
    let name = if scoped {
        format!("@{name}")
    } else {
        name.to_string()
    };
    (name, range)
}

/// The sha1 Yarn 1 verifies a tarball with when the entry has no
/// `integrity`: the `#<40 hex>` fragment of a non-git `resolved` URL.
fn sha1_sri(resolved: &str) -> String {
    if resolved.is_empty()
        || resolved.starts_with("git+")
        || resolved.starts_with("git:")
        || resolved.starts_with("git@")
        || ["github:", "gitlab:", "bitbucket:"]
            .iter()
            .any(|p| resolved.starts_with(p))
    {
        return String::new();
    }
    let b = resolved.as_bytes();
    if b.len() < 41
        || b[b.len() - 41] != b'#'
        || !b[b.len() - 40..].iter().all(u8::is_ascii_hexdigit)
    {
        return String::new();
    }
    let hex = &resolved[resolved.len() - 40..];
    let bytes: Vec<u8> = (0..20)
        .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap_or(0))
        .collect();
    format!("sha1-{}", base64(&bytes))
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The real package of an entry: the aliased package of an `npm:` alias
/// pattern, the package a registry-form tarball URL names when a pattern's
/// range is that URL, else Yarn's own name.
fn lockdiff_name(
    arena: &Arena,
    keys: &[String],
    obj: usize,
    name: &V,
    id: &str,
) -> Result<String, ParseError> {
    for k in keys {
        let (_, range) = normalize_pattern(k);
        if let Some(rest) = range.strip_prefix("npm:") {
            return Ok(normalize_pattern(rest).0);
        }
    }
    let resolved = match arena.get(obj, "resolved") {
        Some(V::Str(r)) => strip_fragment(r).to_string(),
        _ => String::new(),
    };
    if !resolved.is_empty() {
        for k in keys {
            if normalize_pattern(k).1 == resolved {
                if let Some(n) = tarball_name(&resolved) {
                    return Ok(n);
                }
            }
        }
    }
    to_str(Some(name), id, "name")
}

/// `s.replace(/#.*$/, "")`
fn strip_fragment(s: &str) -> &str {
    let tail_start = s.rfind(is_line_terminator).map(|i| i + 1).unwrap_or(0);
    match s[tail_start..].find('#') {
        Some(i) => &s[..tail_start + i],
        None => s,
    }
}

/// The package a registry-form tarball URL names (`/<name>/-/<name>-<v>.tgz`,
/// scoped forms included), without checking the version.
fn tarball_name(url: &str) -> Option<String> {
    let u = urlguard::Url::parse(url).ok()?;
    let proto = u.protocol();
    if proto != "http:" && proto != "https:" {
        return None;
    }
    let path = u.pathname();
    let p = path.strip_prefix('/').unwrap_or(&path);
    let base = p.rsplit('/').next().unwrap_or("");
    if !base.ends_with(".tgz") {
        return None;
    }
    let parts: Vec<&str> = p.split("/-/").collect();
    if parts.len() < 2 {
        return None;
    }
    let after = parts[parts.len() - 1];
    let pre = parts[parts.len() - 2];
    let tail: Vec<&str> = after.split('/').skip(1).collect();
    if after != base && !(after.starts_with('@') && tail.join("/") == base) {
        return None;
    }
    let segs = split_slash_or_2f(pre);
    let project = *segs.last()?;
    let scope = if segs.len() >= 2 {
        Some(segs[segs.len() - 2])
    } else {
        None
    };
    if !base.starts_with(&format!("{project}-")) {
        return None;
    }
    Some(match scope {
        Some(s) if s.starts_with('@') => format!("{s}/{project}"),
        _ => project.to_string(),
    })
}

fn split_slash_or_2f(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let (mut start, mut i) = (0, 0);
    while i < b.len() {
        if b[i] == b'/' {
            out.push(&s[start..i]);
            i += 1;
            start = i;
        } else if b[i] == b'%' && i + 2 < b.len() && b[i + 1] == b'2' && (b[i + 2] | 0x20) == b'f' {
            out.push(&s[start..i]);
            i += 3;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&s[start..]);
    out
}

// --- Yarn 2+ -----------------------------------------------------------------------

/// An ident, descriptor or locator: scope, name and range or reference.
#[derive(Clone, Debug)]
struct Ident {
    scope: Option<String>,
    name: String,
    range: String,
}

impl Ident {
    /// The key Yarn's `identHash` is computed from.
    fn hash_key(&self) -> String {
        format!("{}{}", self.scope.as_deref().unwrap_or(""), self.name)
    }
    /// `stringifyIdent`
    fn ident(&self) -> String {
        match &self.scope {
            Some(s) => format!("@{s}/{}", self.name),
            None => self.name.clone(),
        }
    }
    /// `stringifyLocator` / `stringifyDescriptor`
    fn full(&self) -> String {
        format!("{}@{}", self.ident(), self.range)
    }
}

/// `^(?:@([^/]+?)\/)?([^@/]+?)(?:@(.+))?$` (the range required when
/// `strict`): (scope, name, range).
fn split_descriptor(s: &str, strict: bool) -> Option<(Option<&str>, &str, Option<&str>)> {
    let rest = |r: &str| -> Option<(usize, Option<usize>)> {
        let a = r.find(['@', '/']).unwrap_or(r.len());
        if a == 0 {
            return None;
        }
        if a == r.len() {
            return if strict { None } else { Some((a, None)) };
        }
        if r.as_bytes()[a] != b'@' {
            return None;
        }
        let range = &r[a + 1..];
        if range.is_empty() || range.contains(is_line_terminator) {
            return None;
        }
        Some((a, Some(a + 1)))
    };
    if let Some(body) = s.strip_prefix('@') {
        if let Some(j) = body.find('/') {
            if j >= 1 {
                let r = &body[j + 1..];
                if let Some((a, at)) = rest(r) {
                    return Some((Some(&body[..j]), &r[..a], at.map(|i| &r[i..])));
                }
            }
        }
    }
    rest(s).map(|(a, at)| (None, &s[..a], at.map(|i| &s[i..])))
}

/// `makeIdent`'s scope check.
fn checked_scope(scope: Option<&str>) -> Result<Option<String>, String> {
    match scope {
        Some(s) if s.starts_with('@') => {
            Err(String::from("Invalid scope: don't prefix it with '@'"))
        }
        s => Ok(s.map(String::from)),
    }
}

/// `structUtils.parseDescriptor(s, strict)`
fn parse_descriptor(s: &str, strict: bool) -> Result<Ident, String> {
    let (scope, name, range) =
        split_descriptor(s, strict).ok_or_else(|| format!("Invalid descriptor ({s})"))?;
    if range == Some("unknown") {
        return Err(format!("Invalid range ({s})"));
    }
    Ok(Ident {
        scope: checked_scope(scope)?,
        name: name.to_string(),
        range: range.unwrap_or("unknown").to_string(),
    })
}

/// `structUtils.parseLocator(s, true)`
fn parse_locator(s: &str) -> Result<Ident, String> {
    let (scope, name, range) =
        split_descriptor(s, true).ok_or_else(|| format!("Invalid locator ({s})"))?;
    if range == Some("unknown") {
        return Err(format!("Invalid reference ({s})"));
    }
    Ok(Ident {
        scope: checked_scope(scope)?,
        name: name.to_string(),
        range: range.unwrap_or("unknown").to_string(),
    })
}

/// `structUtils.parseIdent`: `^(?:@([^/]+?)\/)?([^@/]+)$`
fn parse_ident(s: &str) -> Result<Ident, String> {
    let ok = |n: &str| !n.is_empty() && !n.contains(['@', '/']);
    let (scope, name) = match s.strip_prefix('@') {
        Some(body) => match body.find('/') {
            Some(j) if j >= 1 && ok(&body[j + 1..]) => (Some(&body[..j]), &body[j + 1..]),
            _ => return Err(format!("Invalid ident ({s})")),
        },
        None if ok(s) => (None, s),
        None => return Err(format!("Invalid ident ({s})")),
    };
    Ok(Ident {
        scope: checked_scope(scope)?,
        name: name.to_string(),
        range: String::from("unknown"),
    })
}

/// `Configuration#normalizeDependency`: a semver range or a tag gets the
/// default protocol `npm:`.
fn normalize_dependency(mut d: Ident) -> Ident {
    let r = &d.range;
    let range_ok = !r.contains(':') && semverreq::valid_range(r);
    let tag = !r.is_empty()
        && !r.starts_with(['v', 'V'])
        && r.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    if range_ok || tag {
        d.range = format!("npm:{}", d.range);
    }
    d
}

/// `range.replace(/^patch:[^@]+@(?!npm(:|%3A))/, "$1npm%3A")` (`$1` is
/// always empty there).
fn patch_fix(range: &str) -> String {
    if let Some(rest) = range.strip_prefix("patch:") {
        if let Some(i) = rest.find('@') {
            let after = &rest[i + 1..];
            if i >= 1 && !(after.starts_with("npm:") || after.starts_with("npm%3A")) {
                return format!("npm%3A{after}");
            }
        }
    }
    range.to_string()
}

/// `yamlCompatibilityMode` booleans: `Ok(None)` for undefined, `Err` where
/// Yarn records an error and skips the field.
fn yaml_bool(v: Option<&Yaml>) -> Result<Option<bool>, ()> {
    match v {
        None => Ok(None),
        Some(Yaml::Str(s)) if s == "true" || s == "1" => Ok(Some(true)),
        Some(Yaml::Str(s)) if s == "false" || s == "0" => Ok(Some(false)),
        Some(Yaml::Bool(b)) => Ok(Some(*b)),
        _ => Err(()),
    }
}

fn is_object(v: Option<&Yaml>) -> bool {
    matches!(v, Some(Yaml::Map(_)) | Some(Yaml::Seq(_)))
}

/// What `Manifest#load` keeps of a lockfile entry for lockdiff, and where it
/// throws.
struct Manifest {
    version: Option<String>,
    /// identHash key -> descriptor, in insertion order
    dependencies: Vec<(String, Ident)>,
    /// `dependenciesMeta.get(ident).get(null).optional`
    optional: BTreeMap<String, bool>,
}

fn manifest_load(e: &Yaml) -> Result<Manifest, String> {
    let e = Some(e);
    let version = js::str(js::prop(e, "version")).map(String::from);
    let bin = js::prop(e, "bin");
    if is_object(bin) {
        for (n, c) in js::entries(bin.unwrap()) {
            match &c {
                Yaml::Str(s) if !js_trim(s).is_empty() => {
                    parse_ident(&n)?;
                }
                _ => {}
            }
        }
    }
    let mut dependencies: Vec<(String, Ident)> = Vec::new();
    let set_dep = |deps: &mut Vec<(String, Ident)>, d: Ident| {
        let k = d.hash_key();
        match deps.iter_mut().find(|(x, _)| *x == k) {
            Some(slot) => slot.1 = d,
            None => deps.push((k, d)),
        }
    };
    let deps = js::prop(e, "dependencies");
    if is_object(deps) {
        for (n, c) in js::entries(deps.unwrap()) {
            let Yaml::Str(range) = c else { continue };
            let Ok(mut d) = parse_ident(&n) else { continue };
            d.range = range;
            set_dep(&mut dependencies, d);
        }
    }
    let mut optional: BTreeMap<String, bool> = BTreeMap::new();
    let meta = js::prop(e, "dependenciesMeta");
    if is_object(meta) {
        for (n, c) in js::entries(meta.unwrap()) {
            if !is_object(Some(&c)) {
                continue;
            }
            let f = parse_descriptor(&n, false)?;
            if f.range != "unknown" && !js::semver_valid(&f.range) {
                return Err(format!("Invalid meta field range for '{}'", f.full()));
            }
            let built = yaml_bool(js::prop(Some(&c), "built"));
            let opt = yaml_bool(js::prop(Some(&c), "optional"));
            let unplugged = yaml_bool(js::prop(Some(&c), "unplugged"));
            if f.range == "unknown" {
                optional.entry(f.ident()).or_insert(false);
            }
            if let (Ok(_), Ok(o), Ok(_)) = (built, opt, unplugged) {
                if f.range == "unknown" {
                    optional.insert(f.ident(), o == Some(true));
                }
            }
        }
    }
    let peer_meta = js::prop(e, "peerDependenciesMeta");
    if is_object(peer_meta) {
        for (n, c) in js::entries(peer_meta.unwrap()) {
            if !is_object(Some(&c)) {
                continue;
            }
            let f = parse_descriptor(&n, false)?;
            if f.range != "unknown" {
                return Err(format!("Invalid meta field range for '{}'", f.full()));
            }
        }
    }
    let opt_deps = js::prop(e, "optionalDependencies");
    if is_object(opt_deps) {
        for (n, c) in js::entries(opt_deps.unwrap()) {
            let Yaml::Str(range) = c else { continue };
            let Ok(mut d) = parse_ident(&n) else { continue };
            d.range = range;
            optional.insert(d.ident(), true);
            set_dep(&mut dependencies, d);
        }
    }
    Ok(Manifest {
        version,
        dependencies,
        optional,
    })
}

/// `decodeURIComponent`
fn decode_uri_component(s: &str) -> Result<String, String> {
    if !s.contains('%') {
        return Ok(s.to_string());
    }
    let b = s.as_bytes();
    let hex = |i: usize| -> Option<u8> {
        if b.get(i) != Some(&b'%') {
            return None;
        }
        let h = (*b.get(i + 1)? as char).to_digit(16)?;
        let l = (*b.get(i + 2)? as char).to_digit(16)?;
        Some((h * 16 + l) as u8)
    };
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        if b[i] != b'%' {
            let ch = s[i..].chars().next().unwrap();
            out.push(ch);
            i += ch.len_utf8();
            continue;
        }
        let first = hex(i).ok_or_else(|| String::from("URI malformed"))?;
        i += 3;
        if first < 0x80 {
            out.push(first as char);
            continue;
        }
        let n = if first & 0xe0 == 0xc0 {
            2
        } else if first & 0xf0 == 0xe0 {
            3
        } else if first & 0xf8 == 0xf0 {
            4
        } else {
            return Err(String::from("URI malformed"));
        };
        let mut bytes = vec![first];
        for _ in 1..n {
            let c = hex(i).ok_or_else(|| String::from("URI malformed"))?;
            if c & 0xc0 != 0x80 {
                return Err(String::from("URI malformed"));
            }
            bytes.push(c);
            i += 3;
        }
        out.push_str(core::str::from_utf8(&bytes).map_err(|_| String::from("URI malformed"))?);
    }
    Ok(out)
}

/// Node's `querystring.unescape` for a value `decodeURIComponent` rejects:
/// the valid `%XX` escapes decoded byte-wise, every other UTF-16 unit kept
/// as its low byte, then read as UTF-8.
fn unescape_buffer(s: &str) -> String {
    let u: Vec<u16> = s.encode_utf16().collect();
    let hexv = |c: u16| -> Option<u8> { char::from_u32(c as u32)?.to_digit(16).map(|d| d as u8) };
    let mut out: Vec<u8> = Vec::new();
    let max = u.len().saturating_sub(2);
    let mut i = 0;
    while i < u.len() {
        let mut c = u[i];
        if c == 37 && i < max {
            i += 1;
            match hexv(u[i]) {
                None => {
                    out.push(b'%');
                    continue;
                }
                Some(hi) => {
                    i += 1;
                    match hexv(u[i]) {
                        None => {
                            out.push(b'%');
                            i -= 1;
                            c = u[i];
                        }
                        Some(lo) => c = (hi * 16 + lo) as u16,
                    }
                }
            }
        }
        out.push(c as u8);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Node's `querystring.parse(qs)[key]` when it is a single string.
fn query_param(qs: &str, want: &str) -> Option<String> {
    let decode = |s: &str| decode_uri_component(s).unwrap_or_else(|_| unescape_buffer(s));
    let is_hex = |c: u8| c.is_ascii_hexdigit();
    let mut found: Vec<String> = Vec::new();
    let mut pairs = 1000;
    for piece in qs.split('&') {
        if piece.is_empty() {
            pairs -= 1;
            if pairs == 0 {
                break;
            }
            continue;
        }
        let (k, v) = match piece.find('=') {
            Some(i) => (&piece[..i], &piece[i + 1..]),
            None => (piece, ""),
        };
        let encoded = |s: &str| {
            let b = s.as_bytes();
            (0..b.len())
                .any(|i| b[i] == b'%' && i + 2 < b.len() && is_hex(b[i + 1]) && is_hex(b[i + 2]))
        };
        let k2 = k.replace('+', " ");
        let v2 = v.replace('+', " ");
        let key = if !k2.is_empty() && encoded(k) {
            decode(&k2)
        } else {
            k2
        };
        let val = if !v2.is_empty() && encoded(v) {
            decode(&v2)
        } else {
            v2
        };
        if key == want {
            found.push(val);
        }
        pairs -= 1;
        if pairs == 0 {
            break;
        }
    }
    if found.len() == 1 { found.pop() } else { None }
}

/// `structUtils.parseRange(ref).params?.__archiveUrl` for an `npm:`
/// reference, with the regular expression and the `decodeURIComponent`
/// calls that can throw.
fn archive_url(reference: &str) -> Result<Option<String>, String> {
    // ^([^#:]*:)?((?:(?!::)[^#])*)(?:#((?:(?!::).)*))?(?:::(.*))?$
    let lt = is_line_terminator;
    // (end of the reference, the `#` part, the start of the `::` params)
    type Groups = (usize, Option<(usize, usize)>, Option<usize>);
    let attempt = |start: usize| -> Option<Groups> {
        let s = reference;
        let mut p = start;
        while p < s.len() && !s[p..].starts_with('#') && !s[p..].starts_with("::") {
            p += s[p..].chars().next().unwrap().len_utf8();
        }
        let g2_end = p;
        let mut g3 = None;
        if s[p..].starts_with('#') {
            let q0 = p + 1;
            let mut q = q0;
            while q < s.len() && !s[q..].starts_with("::") {
                let ch = s[q..].chars().next().unwrap();
                if lt(ch) {
                    break;
                }
                q += ch.len_utf8();
            }
            g3 = Some((q0, q));
            p = q;
        }
        let mut g4 = None;
        if p < s.len() {
            if !s[p..].starts_with("::") || s[p + 2..].contains(lt) {
                return None;
            }
            g4 = Some(p + 2);
        }
        Some((g2_end, g3, g4))
    };
    let proto_end = reference
        .find(['#', ':'])
        .filter(|&i| reference.as_bytes()[i] == b':')
        .map(|i| i + 1);
    let (g2_start, m) = match proto_end.and_then(|e| attempt(e).map(|m| (e, m))) {
        Some(x) => x,
        None => match attempt(0) {
            Some(m) => (0, m),
            None => return Err(format!("Invalid range ({reference})")),
        },
    };
    let (g2_end, g3, g4) = m;
    let g2 = &reference[g2_start..g2_end];
    match g3 {
        Some((a, b)) => {
            decode_uri_component(g2)?;
            decode_uri_component(&reference[a..b])?;
        }
        None => {
            decode_uri_component(g2)?;
        }
    }
    Ok(g4.and_then(|i| query_param(&reference[i..], "__archiveUrl")))
}

struct BerryPackage {
    locator: Ident,
    version: Option<String>,
    manifest: Manifest,
    conditional: bool,
}

fn berry(doc: &yaml::Doc) -> Result<Lockfile, ParseError> {
    let fail = |m: String| err(format!("yarn.lock: {m}"));
    let root = &doc.root;
    let meta = root.get("__metadata");
    let version = js::prop(meta, "version");
    let cache_key = js::prop(meta, "cacheKey");
    // `version <= 6`, JavaScript's comparison
    let le6 = match version {
        None => false,
        Some(Yaml::Null) => true,
        Some(v) => js::number(&js::string(Some(v))) <= 6.0,
    };
    let schema = match version {
        Some(v) => {
            let n = js::number(&js::string(Some(v)));
            if n >= 0.0 && n <= u32::MAX as f64 && (n as u32) as f64 == n {
                n as u32
            } else {
                0
            }
        }
        None => 0,
    };
    let mut packages: Vec<(String, BerryPackage)> = Vec::new();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    let mut keys_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut checksums: BTreeMap<String, String> = BTreeMap::new();
    let mut resolutions: BTreeMap<(String, String), String> = BTreeMap::new();
    for (f, a) in js::entries(root) {
        if f == "__metadata" {
            continue;
        }
        let entry = Some(&a);
        let resolution = match &a {
            Yaml::Null => {
                return Err(fail(String::from(
                    "Cannot read properties of null (reading 'resolution')",
                )));
            }
            _ => js::prop(entry, "resolution"),
        };
        let resolution = match resolution {
            None => {
                return Err(fail(format!(
                    "Assertion failed: Expected the lockfile entry to have a resolution field ({f})"
                )));
            }
            Some(Yaml::Str(s)) => s,
            Some(Yaml::Null) => {
                return Err(fail(String::from(
                    "Cannot read properties of null (reading 'match')",
                )));
            }
            Some(_) => return Err(fail(String::from("t.match is not a function"))),
        };
        let locator = parse_locator(resolution).map_err(fail)?;
        let manifest = manifest_load(&a).map_err(fail)?;
        match js::prop(entry, "linkType") {
            Some(Yaml::Str(_)) => {}
            None => {
                return Err(fail(String::from(
                    "Cannot read properties of undefined (reading 'toUpperCase')",
                )));
            }
            Some(Yaml::Null) => {
                return Err(fail(String::from(
                    "Cannot read properties of null (reading 'toUpperCase')",
                )));
            }
            Some(_) => {
                return Err(fail(String::from(
                    "A.linkType.toUpperCase is not a function",
                )));
            }
        }
        let key = format!("{}\u{0}{}", locator.hash_key(), locator.range);
        let checksum = js::prop(entry, "checksum");
        if !js::nullish(checksum) {
            // `typeof cacheKey !== "undefined" && !checksum.includes("/")`
            let prefix = cache_key.is_some()
                && !match checksum {
                    Some(Yaml::Str(s)) => s.contains('/'),
                    Some(Yaml::Seq(items)) => {
                        items.iter().any(|i| matches!(i, Yaml::Str(x) if x == "/"))
                    }
                    _ => return Err(fail(String::from("A.checksum.includes is not a function"))),
                };
            let value = if prefix {
                format!("{}/{}", js::string(cache_key), js::string(checksum))
            } else {
                js::string(checksum)
            };
            checksums.insert(key.clone(), value);
        }
        let version = manifest.version.clone();
        let pkg = BerryPackage {
            locator,
            version,
            manifest,
            // `conditions ?? null`, used when truthy
            conditional: js::truthy(js::prop(entry, "conditions")),
        };
        match index.get(&key) {
            Some(&i) => packages[i].1 = pkg,
            None => {
                index.insert(key.clone(), packages.len());
                packages.push((key.clone(), pkg));
            }
        }
        keys_of.entry(key.clone()).or_default().push(f.clone());
        for piece in split_keys(&f) {
            let mut d = parse_descriptor(piece, false).map_err(fail)?;
            if le6 {
                d = normalize_dependency(d);
                d.range = patch_fix(&d.range);
            }
            resolutions.insert((d.hash_key(), d.range.clone()), key.clone());
        }
    }
    let mut lock = Lockfile {
        format: Format::Yarn,
        schema,
        packages: Vec::new(),
        declared: Vec::new(),
        records_direct: true,
        records_install_scripts: false,
        records_integrity: true,
        hazards: Vec::new(),
        notes: Vec::new(),
    };
    let mut entry_package: BTreeMap<&str, &BerryPackage> = BTreeMap::new();
    for (key, fs) in &keys_of {
        for f in fs {
            entry_package.insert(f.as_str(), &packages[index[key]].1);
        }
    }
    for (path, k) in doc.duplicates.iter().take(200) {
        let mut p = String::new();
        for seg in path {
            p.push_str(&format!("[{seg:?}]"));
        }
        p.push_str(&format!("[{k:?}]"));
        // the entry the duplicate is (or is in), as Yarn keeps it
        let entry = entry_package.get(path.first().unwrap_or(k).as_str());
        lock.hazards.push(Hazard {
            kind: HazardKind::DuplicateKey,
            path: p,
            name: entry.map(|e| e.locator.ident()).unwrap_or_default(),
            version: entry.and_then(|e| e.version.clone()).unwrap_or_default(),
            detail: format!("key {k:?} appears more than once; yarn uses the last value"),
        });
    }
    for (key, ks) in &keys_of {
        if ks.len() > 1 && lock.hazards.len() < 400 {
            let p = &packages[index[key]].1;
            lock.hazards.push(Hazard {
                kind: HazardKind::DuplicateKey,
                path: p.locator.full(),
                name: p.locator.ident(),
                version: p.version.clone().unwrap_or_default(),
                detail: format!(
                    "entries {} resolve to one package for yarn; it keeps the last",
                    ks.iter()
                        .map(|k| format!("{k:?}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
            });
        }
    }
    for (key, p) in &packages {
        let reference = &p.locator.range;
        if reference != "workspace:." {
            let mut resolved = reference.clone();
            if reference.starts_with("npm:") {
                if let Some(url) = archive_url(reference).map_err(fail)? {
                    resolved = url;
                }
            }
            // a tarball URL dependency is keyed by the dependency name; name
            // it after the package its registry-form URL serves, as for Yarn 1
            let name = if reference.starts_with("http:") || reference.starts_with("https:") {
                tarball_name(reference).unwrap_or_else(|| p.locator.ident())
            } else {
                p.locator.ident()
            };
            // a workspace's entry holds the placeholder 0.0.0-use.local
            let version = if reference.starts_with("workspace:") {
                String::new()
            } else {
                p.version.clone().unwrap_or_default()
            };
            lock.packages.push(Package {
                id: p.locator.full(),
                name,
                version,
                resolved: if resolved.is_empty() {
                    None
                } else {
                    Some(resolved)
                },
                integrity: checksums.get(key).cloned().filter(|c| !c.is_empty()),
                conditional: p.conditional,
                ..Package::default()
            });
        }
        if !reference.starts_with("workspace:") {
            continue;
        }
        let from = if reference == "workspace:." {
            String::new()
        } else {
            p.locator.full()
        };
        for (_, d) in &p.manifest.dependencies {
            let norm = normalize_dependency(d.clone());
            let target = resolutions
                .get(&(norm.hash_key(), norm.range.clone()))
                .map(|k| &packages[index[k]].1);
            let resolved_id = target
                .filter(|t| {
                    t.version.as_deref().is_some_and(|v| !v.is_empty())
                        && !t.locator.range.starts_with("workspace:")
                })
                .map(|t| t.locator.full());
            let name = d.ident();
            let optional = p.manifest.optional.get(&name).copied().unwrap_or(false);
            lock.declared.push(Declared {
                from: from.clone(),
                name,
                spec: d.range.clone(),
                kind: if optional {
                    DepKind::Optional
                } else {
                    DepKind::Prod
                },
                resolved_id,
            });
        }
    }
    lock.packages.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(lock)
}

/// `key.split(/ *, */g)`
fn split_keys(key: &str) -> Vec<&str> {
    key.split(',')
        .map(|p| p.trim_matches(' '))
        .collect::<Vec<_>>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy() {
        assert!(legacy_header("# yarn lockfile v1\n"));
        assert!(legacy_header(
            "# THIS IS AN AUTOGENERATED FILE.\n# yarn lockfile v1\n\n"
        ));
        assert!(legacy_header("#\tYARN  Lockfile v1\r\n"));
        assert!(!legacy_header("# yarn lockfile v1"));
        assert!(!legacy_header("\n# yarn lockfile v1\n"));
        assert!(!legacy_header("# This file is generated\n\n__metadata:\n"));
    }

    #[test]
    fn descriptors() {
        let d = parse_descriptor("@a/b@npm:^1.0.0", false).unwrap();
        assert_eq!(
            (d.scope.as_deref(), d.name.as_str(), d.range.as_str()),
            (Some("a"), "b", "npm:^1.0.0")
        );
        assert!(parse_descriptor("@a/b@unknown", false).is_err());
        assert!(parse_locator("ms").is_err());
        assert_eq!(
            parse_locator("ms@npm:2.1.3").unwrap().full(),
            "ms@npm:2.1.3"
        );
        assert!(parse_ident("@@a/b").is_err());
        assert_eq!(split_keys("a@^1 , b@^2,c"), ["a@^1", "b@^2", "c"]);
        assert_eq!(patch_fix("patch:ms@2.1.3#x"), "npm%3A2.1.3#x");
        assert_eq!(
            patch_fix("patch:ms@npm%3A2.1.3#x"),
            "patch:ms@npm%3A2.1.3#x"
        );
    }

    #[test]
    fn sha1() {
        assert_eq!(
            sha1_sri(
                "https://registry.yarnpkg.com/ms/-/ms-2.1.2.tgz#5f2c3bd6c9a17b0ef3fbf9ef2c7e3ff7ad8f1b9a"
            ),
            "sha1-Xyw71smhew7z+/nvLH4/962PG5o="
        );
        assert_eq!(
            sha1_sri("git+https://x/y.git#5f2c3bd6c9a17b0ef3fbf9ef2c7e3ff7ad8f1b9a"),
            ""
        );
    }

    #[test]
    fn archive() {
        assert_eq!(
            archive_url("npm:1.0.0::__archiveUrl=https%3A%2F%2Fr.example%2Fa-1.0.0.tgz")
                .unwrap()
                .as_deref(),
            Some("https://r.example/a-1.0.0.tgz")
        );
        assert_eq!(archive_url("npm:1.0.0").unwrap(), None);
        assert!(archive_url("npm:%E0").is_err());
    }
}
