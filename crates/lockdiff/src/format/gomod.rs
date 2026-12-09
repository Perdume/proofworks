//! Go `go.mod`, read the way `go mod edit -json` reads it (Go 1.24's
//! vendored `golang.org/x/mod/modfile`: `Parse` with no version fixer, i.e.
//! strict mode with `module.CanonicalVersion`).
//!
//! * The lexer: `//` comments (a comment after tokens on the same line is
//!   that line's suffix, which is where `// indirect` lives), `/* */`
//!   refused, `"…"` strings with Go escapes, identifiers made of printable
//!   non-space runes other than `( ) [ ] { } ,`. Blocks are `verb (` … `)`.
//! * The directives: `module`, `go` (must match `1.23` / `1.23.0` /
//!   `1.23rc1`), `toolchain` (`go1…` or `default`), `godebug`, `require`,
//!   `exclude`, `replace`, `retract`, `tool`; anything else is an error, as
//!   are repeated `module`, `go` and `toolchain` lines.
//! * Versions are canonicalized (`v1.2` is `v1.2.0`, build metadata other
//!   than `+incompatible` dropped), must be SemVer, and must match the major
//!   version the module path ends in (`/v2`, `gopkg.in/x.v3`).
//!
//! Packages: one per `require` (the module path; with replacements applied:
//! a version-specific `replace` wins over a path-wide one, a directory
//! replacement is a local source, a module replacement is a replaced
//! source), plus `go` and `toolchain` for the Go version and toolchain the
//! module asks for (Go downloads and runs that toolchain). A requirement
//! without `// indirect` is direct.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::gounicode::is_print;
use super::python::err;
use crate::{Declared, DepKind, Format, Lockfile, Package, ParseError, Source};

// --- lexer -------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Eof,
    EolComment,
    Comment,
    Ident,
    Str,
    Punct(u8),
}

impl Kind {
    fn is_eol(self) -> bool {
        matches!(self, Kind::Eof | Kind::EolComment | Kind::Punct(b'\n'))
    }
}

#[derive(Clone, Debug)]
struct Tok {
    kind: Kind,
    text: String,
    line: usize,
}

/// `utf8.DecodeRune`: an invalid byte is U+FFFD of width 1.
fn decode(p: &[u8]) -> (u32, usize) {
    let Some(&b0) = p.first() else {
        return (0xFFFD, 0);
    };
    if b0 < 0x80 {
        return (b0 as u32, 1);
    }
    let (need, lo, hi) = match b0 {
        0xC2..=0xDF => (2, 0x80, 0xBF),
        0xE0 => (3, 0xA0, 0xBF),
        0xE1..=0xEC | 0xEE..=0xEF => (3, 0x80, 0xBF),
        0xED => (3, 0x80, 0x9F),
        0xF0 => (4, 0x90, 0xBF),
        0xF1..=0xF3 => (4, 0x80, 0xBF),
        0xF4 => (4, 0x80, 0x8F),
        _ => return (0xFFFD, 1),
    };
    if p.len() < need || !(lo..=hi).contains(&p[1]) {
        return (0xFFFD, 1);
    }
    for &b in &p[2..need] {
        if !(0x80..=0xBF).contains(&b) {
            return (0xFFFD, 1);
        }
    }
    let mut r = (b0 as u32) & (0x7F >> need);
    for &b in &p[1..need] {
        r = (r << 6) | (b as u32 & 0x3F);
    }
    (r, need)
}

/// Go's `unicode.IsSpace`.
fn is_space(r: u32) -> bool {
    matches!(r, 0x09..=0x0D | 0x20 | 0x85 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000)
}

fn is_ident(r: u32) -> bool {
    match r {
        0x20 | 0x28 | 0x29 | 0x5B | 0x5D | 0x7B | 0x7D | 0x2C => false,
        _ => !is_space(r) && is_print(r),
    }
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
    line: usize,
}

impl<'a> Lexer<'a> {
    fn fail(&self, msg: &str) -> ParseError {
        ParseError {
            offset: Some(self.pos),
            message: format!("go.mod:{}: {msg}", self.line),
        }
    }
    fn peek(&self) -> u32 {
        decode(&self.src[self.pos..]).0
    }
    fn prefix(&self, p: &[u8]) -> bool {
        self.src[self.pos..].starts_with(p)
    }
    fn read(&mut self) -> u32 {
        let (r, n) = decode(&self.src[self.pos..]);
        self.pos += n;
        if r == b'\n' as u32 {
            self.line += 1;
        }
        r
    }
    fn text(&self, start: usize) -> String {
        String::from_utf8_lossy(&self.src[start..self.pos]).into_owned()
    }

    fn next(&mut self) -> Result<Tok, ParseError> {
        while self.pos < self.src.len() {
            let c = self.peek();
            if c == b' ' as u32 || c == b'\t' as u32 || c == b'\r' as u32 {
                self.read();
                continue;
            }
            if self.prefix(b"//") {
                let start = self.pos;
                let line = self.line;
                let line_start = self.src[..start]
                    .iter()
                    .rposition(|&b| b == b'\n')
                    .map(|i| i + 1)
                    .unwrap_or(0);
                let suffix = self.src[line_start..start]
                    .iter()
                    .any(|b| !b" \t\r\n\x0b\x0c".contains(b));
                self.read();
                self.read();
                while self.pos < self.src.len() && self.read() != b'\n' as u32 {}
                let mut t = self.text(start);
                if t.ends_with("\r\n") {
                    t.truncate(t.len() - 2);
                } else if t.ends_with('\n') {
                    t.pop();
                }
                return Ok(Tok {
                    kind: if suffix {
                        Kind::EolComment
                    } else {
                        Kind::Comment
                    },
                    text: t,
                    line,
                });
            }
            if self.prefix(b"/*") {
                return Err(self.fail("mod files must use // comments (not /* */ comments)"));
            }
            break;
        }
        let start = self.pos;
        let line = self.line;
        if self.pos >= self.src.len() {
            return Ok(Tok {
                kind: Kind::Eof,
                text: String::new(),
                line,
            });
        }
        let c = self.peek();
        if let Some(&b) = b"\n()[]{},".iter().find(|&&b| b as u32 == c) {
            self.read();
            return Ok(Tok {
                kind: Kind::Punct(b),
                text: self.text(start),
                line,
            });
        }
        if c == b'"' as u32 || c == b'`' as u32 {
            let quote = c;
            self.read();
            loop {
                if self.pos >= self.src.len() {
                    return Err(self.fail("unexpected EOF in string"));
                }
                if self.peek() == b'\n' as u32 {
                    return Err(self.fail("unexpected newline in string"));
                }
                let r = self.read();
                if r == quote {
                    break;
                }
                if r == b'\\' as u32 && quote != b'`' as u32 {
                    if self.pos >= self.src.len() {
                        return Err(self.fail("unexpected EOF in string"));
                    }
                    self.read();
                }
            }
            return Ok(Tok {
                kind: Kind::Str,
                text: self.text(start),
                line,
            });
        }
        if !is_ident(c) {
            return Err(self.fail(&format!(
                "unexpected input character {:?}",
                char::from_u32(c).unwrap_or('\u{FFFD}')
            )));
        }
        while is_ident(self.peek()) && self.pos < self.src.len() {
            if self.prefix(b"//") {
                break;
            }
            if self.prefix(b"/*") {
                return Err(self.fail("mod files must use // comments (not /* */ comments)"));
            }
            self.read();
        }
        Ok(Tok {
            kind: Kind::Ident,
            text: self.text(start),
            line,
        })
    }
}

/// One statement line: its tokens, the suffix comment, its line number.
struct Line {
    tokens: Vec<String>,
    suffix: Option<String>,
    line: usize,
}

enum Stmt {
    Line(Line),
    Block(Vec<String>, Vec<Line>, usize),
}

fn parse_syntax(src: &[u8]) -> Result<Vec<Stmt>, ParseError> {
    let mut lx = Lexer {
        src,
        pos: 0,
        line: 1,
    };
    let mut toks = Vec::new();
    loop {
        let t = lx.next()?;
        let eof = t.kind == Kind::Eof;
        toks.push(t);
        if eof {
            break;
        }
    }
    // the lexer keeps answering EOF, as Go's does: reading past the last
    // token (an EOF that ended a line) sees EOF again
    let last = toks.len() - 1;
    let at = |i: usize| -> &Tok { &toks[i.min(last)] };
    let mut i = 0;
    let mut out = Vec::new();
    let fail = |line: usize, msg: &str| ParseError {
        offset: None,
        message: format!("go.mod:{line}: {msg}"),
    };
    // a line: tokens up to an end-of-line token, which may be a suffix comment
    let read_line = |i: &mut usize, first: &Tok| -> Line {
        let mut tokens = alloc::vec![first.text.clone()];
        loop {
            let t = at(*i);
            *i += 1;
            if t.kind.is_eol() {
                return Line {
                    tokens,
                    suffix: if t.kind == Kind::EolComment {
                        Some(t.text.clone())
                    } else {
                        None
                    },
                    line: first.line,
                };
            }
            tokens.push(t.text.clone());
        }
    };
    loop {
        let t = at(i);
        match t.kind {
            Kind::Eof => break,
            Kind::Punct(b'\n') | Kind::Comment | Kind::EolComment => {
                i += 1;
            }
            _ => {
                // parseStmt
                let first = t.clone();
                i += 1;
                let mut tokens = alloc::vec![first.text.clone()];
                loop {
                    let t = at(i).clone();
                    i += 1;
                    if t.kind.is_eol() {
                        out.push(Stmt::Line(Line {
                            tokens,
                            suffix: if t.kind == Kind::EolComment {
                                Some(t.text)
                            } else {
                                None
                            },
                            line: first.line,
                        }));
                        break;
                    }
                    if t.kind == Kind::Punct(b'(') {
                        let next = at(i).kind;
                        if next.is_eol() {
                            // parseLineBlock
                            let mut lines = Vec::new();
                            loop {
                                let t = at(i).clone();
                                match t.kind {
                                    Kind::EolComment | Kind::Comment | Kind::Punct(b'\n') => i += 1,
                                    Kind::Eof => {
                                        return Err(fail(
                                            t.line,
                                            &format!(
                                                "syntax error (unterminated block started at go.mod:{})",
                                                first.line
                                            ),
                                        ));
                                    }
                                    Kind::Punct(b')') => {
                                        i += 1;
                                        if !at(i).kind.is_eol() {
                                            return Err(fail(
                                                at(i).line,
                                                "syntax error (expected newline after closing paren)",
                                            ));
                                        }
                                        i += 1;
                                        break;
                                    }
                                    _ => {
                                        i += 1;
                                        lines.push(read_line(&mut i, &t));
                                    }
                                }
                            }
                            out.push(Stmt::Block(tokens, lines, first.line));
                            break;
                        } else if next == Kind::Punct(b')') {
                            let rparen = at(i).clone();
                            i += 1;
                            if at(i).kind.is_eol() {
                                i += 1;
                                out.push(Stmt::Block(tokens, Vec::new(), first.line));
                                break;
                            }
                            tokens.push(t.text);
                            tokens.push(rparen.text);
                        } else {
                            tokens.push(t.text);
                        }
                        continue;
                    }
                    tokens.push(t.text);
                }
            }
        }
    }
    Ok(out)
}

// --- semver / module rules ---------------------------------------------------

struct Parsed<'a> {
    major: &'a str,
    short: &'static str,
    build: &'a str,
}

fn parse_int(v: &str) -> Option<(&str, &str)> {
    let b = v.as_bytes();
    if b.is_empty() || !b[0].is_ascii_digit() {
        return None;
    }
    let mut i = 1;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if b[0] == b'0' && i != 1 {
        return None;
    }
    Some((&v[..i], &v[i..]))
}

fn ident_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'-'
}

fn bad_num(v: &str) -> bool {
    !v.is_empty() && v.len() > 1 && v.bytes().all(|b| b.is_ascii_digit()) && v.starts_with('0')
}

fn semver_parse(v: &str) -> Option<Parsed<'_>> {
    let rest = v.strip_prefix('v')?;
    let (major, v) = parse_int(rest)?;
    if v.is_empty() {
        return Some(Parsed {
            major,
            short: ".0.0",
            build: "",
        });
    }
    let v = v.strip_prefix('.')?;
    let (_, v) = parse_int(v)?;
    if v.is_empty() {
        return Some(Parsed {
            major,
            short: ".0",
            build: "",
        });
    }
    let v = v.strip_prefix('.')?;
    let (_, mut v) = parse_int(v)?;
    if v.starts_with('-') {
        let end = v.find('+').unwrap_or(v.len());
        let pre = &v[1..end];
        if pre.is_empty()
            || !pre.bytes().all(|c| ident_char(c) || c == b'.')
            || pre.split('.').any(|id| id.is_empty() || bad_num(id))
        {
            return None;
        }
        v = &v[end..];
    }
    let mut build = "";
    if v.starts_with('+') {
        let b = &v[1..];
        if b.is_empty()
            || !b.bytes().all(|c| ident_char(c) || c == b'.')
            || b.split('.').any(str::is_empty)
        {
            return None;
        }
        build = v;
        v = "";
    }
    if !v.is_empty() {
        return None;
    }
    Some(Parsed {
        major,
        short: "",
        build,
    })
}

/// `module.CanonicalVersion`.
fn canonical_version(v: &str) -> Option<String> {
    let p = semver_parse(v)?;
    let mut cv = if !p.build.is_empty() {
        v[..v.len() - p.build.len()].to_string()
    } else {
        format!("{v}{}", p.short)
    };
    if p.build == "+incompatible" {
        cv.push_str("+incompatible");
    }
    Some(cv)
}

/// `module.SplitPathVersion`: the path's major version suffix, or `None`
/// when the path is invalid.
fn path_major(path: &str) -> Option<String> {
    let b = path.as_bytes();
    if path.starts_with("gopkg.in/") {
        let mut i = b.len();
        if path.ends_with("-unstable") {
            i -= "-unstable".len();
        }
        while i > 0 && b[i - 1].is_ascii_digit() {
            i -= 1;
        }
        if i <= 1 || b[i - 1] != b'v' || b[i - 2] != b'.' {
            return None;
        }
        let pm = &path[i - 2..];
        if pm.len() <= 2 || (pm.as_bytes()[2] == b'0' && pm != ".v0") {
            return None;
        }
        return Some(pm.to_string());
    }
    let mut i = b.len();
    let mut dot = false;
    while i > 0 && (b[i - 1].is_ascii_digit() || b[i - 1] == b'.') {
        if b[i - 1] == b'.' {
            dot = true;
        }
        i -= 1;
    }
    if i <= 1 || i == b.len() || b[i - 1] != b'v' || b[i - 2] != b'/' {
        return Some(String::new());
    }
    let pm = &path[i - 2..];
    if dot || pm.len() <= 2 || pm.as_bytes()[2] == b'0' || pm == "/v1" {
        return None;
    }
    Some(pm.to_string())
}

/// `module.CheckPathMajor`.
fn check_path_major(v: &str, pm: &str) -> Result<(), String> {
    let mut pm = pm;
    if pm.starts_with(".v") {
        pm = pm.strip_suffix("-unstable").unwrap_or(pm);
    }
    if v.starts_with("v0.0.0-") && pm == ".v1" {
        return Ok(());
    }
    let p = semver_parse(v);
    let m = p
        .as_ref()
        .map(|p| format!("v{}", p.major))
        .unwrap_or_default();
    let build = p.map(|p| p.build).unwrap_or("");
    let want = if pm.is_empty() {
        if m == "v0" || m == "v1" || build == "+incompatible" {
            return Ok(());
        }
        String::from("v0 or v1")
    } else {
        if m == pm[1..] {
            return Ok(());
        }
        pm[1..].to_string()
    };
    Err(format!("{v}: invalid version: should be {want}, not {m}"))
}

/// Go's `strconv.Unquote` for a `"…"` string.
fn unquote(t: &str) -> Result<String, String> {
    let inner = t
        .strip_prefix('"')
        .and_then(|x| x.strip_suffix('"'))
        .filter(|_| t.len() >= 2)
        .ok_or_else(|| String::from("invalid syntax"))?;
    let mut out: Vec<u8> = Vec::with_capacity(inner.len());
    let b = inner.as_bytes();
    let mut i = 0;
    let hex = |s: &[u8]| -> Option<u32> {
        let mut v = 0u32;
        for &c in s {
            v = v * 16 + (c as char).to_digit(16)?;
        }
        Some(v)
    };
    while i < b.len() {
        let c = b[i];
        if c == b'"' || c == b'\n' {
            return Err(String::from("invalid syntax"));
        }
        if c != b'\\' {
            out.push(c);
            i += 1;
            continue;
        }
        let Some(&e) = b.get(i + 1) else {
            return Err(String::from("invalid syntax"));
        };
        i += 2;
        match e {
            b'a' => out.push(7),
            b'b' => out.push(8),
            b'f' => out.push(12),
            b'n' => out.push(b'\n'),
            b'r' => out.push(b'\r'),
            b't' => out.push(b'\t'),
            b'v' => out.push(11),
            b'\\' => out.push(b'\\'),
            b'"' => out.push(b'"'),
            b'x' => {
                let v = b.get(i..i + 2).and_then(hex).ok_or("invalid syntax")?;
                out.push(v as u8);
                i += 2;
            }
            b'0'..=b'7' => {
                let s = b.get(i - 1..i + 2).ok_or("invalid syntax")?;
                let mut v = 0u32;
                for &d in s {
                    if !(b'0'..=b'7').contains(&d) {
                        return Err(String::from("invalid syntax"));
                    }
                    v = v * 8 + (d - b'0') as u32;
                }
                if v > 255 {
                    return Err(String::from("invalid syntax"));
                }
                out.push(v as u8);
                i += 2;
            }
            b'u' | b'U' => {
                let n = if e == b'u' { 4 } else { 8 };
                let v = b.get(i..i + n).and_then(hex).ok_or("invalid syntax")?;
                let ch = char::from_u32(v).ok_or("invalid syntax")?;
                let mut buf = [0u8; 4];
                out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                i += n;
            }
            _ => return Err(String::from("invalid syntax")),
        }
    }
    String::from_utf8(out).map_err(|_| String::from("not UTF-8"))
}

/// `parseString`.
fn parse_string(t: &str) -> Result<String, String> {
    if t.starts_with('"') {
        return unquote(t);
    }
    if t.contains(['"', '\'', '`']) {
        return Err(String::from("unquoted string cannot contain quote"));
    }
    Ok(t.to_string())
}

/// `parseVersion` with no fixer.
fn parse_version(verb: &str, path: &str, t: &str) -> Result<String, String> {
    let s = parse_string(t).map_err(|e| format!("{verb} {path}: invalid version {t:?}: {e}"))?;
    canonical_version(&s)
        .ok_or_else(|| format!("{verb} {path}: invalid version {s:?}: must be of the form v1.2.3"))
}

fn is_directory_path(ns: &str) -> bool {
    let b = ns.as_bytes();
    ns == "."
        || ns.starts_with("./")
        || ns.starts_with(".\\")
        || ns == ".."
        || ns.starts_with("../")
        || ns.starts_with("..\\")
        || ns.starts_with('/')
        || ns.starts_with('\\')
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
}

fn go_version_ok(v: &str) -> bool {
    // ^([1-9][0-9]*)\.(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*))?([a-z]+[0-9]+)?$
    let num = |s: &str| -> bool {
        !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) && (s == "0" || !s.starts_with('0'))
    };
    let (core, pre) = match v.find(|c: char| c.is_ascii_lowercase()) {
        Some(i) => (&v[..i], Some(&v[i..])),
        None => (v, None),
    };
    let parts: Vec<&str> = core.split('.').collect();
    if !(parts.len() == 2 || parts.len() == 3) || !parts.iter().all(|p| num(p)) || parts[0] == "0" {
        return false;
    }
    match pre {
        None => true,
        Some(p) => {
            let letters = p.bytes().take_while(|b| b.is_ascii_lowercase()).count();
            let rest = &p[letters..];
            letters > 0 && !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit())
        }
    }
}

struct Require {
    path: String,
    version: String,
    indirect: bool,
}

struct Replace {
    old_path: String,
    old_version: String,
    new_path: String,
    new_version: String,
}

/// Read a `go.mod`.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let text = String::from_utf8_lossy(bytes);
    super::python::reject_conflict_markers(&text)?;
    let stmts = parse_syntax(bytes)?;
    let mut errors: Vec<String> = Vec::new();
    let mut module: Option<String> = None;
    let mut go: Option<String> = None;
    let mut toolchain: Option<String> = None;
    let mut requires: Vec<Require> = Vec::new();
    let mut replaces: Vec<Replace> = Vec::new();

    let mut add = |verb: &str,
                   args: &[String],
                   suffix: Option<&str>,
                   line: usize,
                   errors: &mut Vec<String>| {
        let mut errorf = |m: String| errors.push(format!("go.mod:{line}: {m}"));
        match verb {
            "go" => {
                if go.is_some() {
                    return errorf(String::from("repeated go statement"));
                }
                if args.len() != 1 {
                    return errorf(String::from("go directive expects exactly one argument"));
                }
                if !go_version_ok(&args[0]) {
                    return errorf(format!(
                        "invalid go version '{}': must match format 1.23.0",
                        args[0]
                    ));
                }
                go = Some(args[0].clone());
            }
            "toolchain" => {
                if toolchain.is_some() {
                    return errorf(String::from("repeated toolchain statement"));
                }
                if args.len() != 1 {
                    return errorf(String::from(
                        "toolchain directive expects exactly one argument",
                    ));
                }
                let a = &args[0];
                if !(a == "default" || a == "go1" || a.starts_with("go1.")) {
                    return errorf(format!(
                        "invalid toolchain version '{a}': must match format go1.23.0 or default"
                    ));
                }
                toolchain = Some(a.clone());
            }
            "module" => {
                if module.is_some() {
                    return errorf(String::from("repeated module statement"));
                }
                if args.len() != 1 {
                    module = Some(String::new());
                    return errorf(String::from("usage: module module/path"));
                }
                match parse_string(&args[0]) {
                    Ok(s) => module = Some(s),
                    Err(e) => {
                        module = Some(String::new());
                        errorf(format!("invalid quoted string: {e}"))
                    }
                }
            }
            "godebug" => {
                if args.len() != 1
                    || args[0].contains(['"', '`', '\'', ','])
                    || !args[0].contains('=')
                {
                    errorf(String::from("usage: godebug key=value"));
                }
            }
            "require" | "exclude" => {
                if args.len() != 2 {
                    return errorf(format!("usage: {verb} module/path v1.2.3"));
                }
                let s = match parse_string(&args[0]) {
                    Ok(s) => s,
                    Err(e) => return errorf(format!("invalid quoted string: {e}")),
                };
                let v = match parse_version(verb, &s, &args[1]) {
                    Ok(v) => v,
                    Err(e) => return errorf(e),
                };
                let Some(pm) = path_major(&s) else {
                    return errorf(String::from("invalid module path"));
                };
                if let Err(e) = check_path_major(&v, &pm) {
                    return errorf(format!("{verb} {s}: {e}"));
                }
                if verb == "require" {
                    let indirect = suffix.is_some_and(|c| {
                        let body = c.strip_prefix("//").unwrap_or(c);
                        let f: Vec<&str> = body
                            .split(|ch: char| ch.is_whitespace())
                            .filter(|x| !x.is_empty())
                            .collect();
                        (f.len() == 1 && f[0] == "indirect") || (f.len() > 1 && f[0] == "indirect;")
                    });
                    requires.push(Require {
                        path: s,
                        version: v,
                        indirect,
                    });
                }
            }
            "replace" => {
                let arrow = if args.len() >= 2 && args[1] == "=>" {
                    1
                } else {
                    2
                };
                if args.len() < arrow + 2 || args.len() > arrow + 3 || args[arrow] != "=>" {
                    return errorf(format!(
                        "usage: {verb} module/path [v1.2.3] => other/module v1.4\n\t or {verb} module/path [v1.2.3] => ../local/directory"
                    ));
                }
                let s = match parse_string(&args[0]) {
                    Ok(s) => s,
                    Err(e) => return errorf(format!("invalid quoted string: {e}")),
                };
                let Some(pm) = path_major(&s) else {
                    return errorf(format!("{verb} {s}: invalid module path"));
                };
                let mut v = String::new();
                if arrow == 2 {
                    v = match parse_version(verb, &s, &args[1]) {
                        Ok(v) => v,
                        Err(e) => return errorf(e),
                    };
                    if let Err(e) = check_path_major(&v, &pm) {
                        return errorf(format!("{verb} {s}: {e}"));
                    }
                }
                let ns = match parse_string(&args[arrow + 1]) {
                    Ok(s) => s,
                    Err(e) => return errorf(format!("invalid quoted string: {e}")),
                };
                let mut nv = String::new();
                if args.len() == arrow + 2 {
                    if !is_directory_path(&ns) {
                        if ns.contains('@') {
                            return errorf(String::from(
                                "replacement module must match format 'path version', not 'path@version'",
                            ));
                        }
                        return errorf(String::from(
                            "replacement module without version must be directory path (rooted or starting with . or ..)",
                        ));
                    }
                    if ns.contains('\\') {
                        return errorf(String::from(
                            "replacement directory appears to be Windows path (on a non-windows system)",
                        ));
                    }
                }
                if args.len() == arrow + 3 {
                    nv = match parse_version(verb, &ns, &args[arrow + 2]) {
                        Ok(v) => v,
                        Err(e) => return errorf(e),
                    };
                    if is_directory_path(&ns) {
                        return errorf(format!(
                            "replacement module directory path {ns:?} cannot have version"
                        ));
                    }
                }
                replaces.push(Replace {
                    old_path: s,
                    old_version: v,
                    new_path: ns,
                    new_version: nv,
                });
            }
            "retract" => {
                let mut toks: &[String] = args;
                let path = String::new();
                if toks.is_empty() || toks[0] == "(" {
                    return errorf(String::from("expected '[' or version"));
                }
                if toks[0] != "[" {
                    if let Err(e) = parse_version(verb, &path, &toks[0]) {
                        return errorf(e);
                    }
                    toks = &toks[1..];
                } else {
                    toks = &toks[1..];
                    let steps: [(&str, bool); 4] = [
                        ("version after '['", true),
                        ("','", false),
                        ("version after ','", true),
                        ("']'", false),
                    ];
                    for (what, is_version) in steps {
                        let Some(t) = toks.first() else {
                            return errorf(format!("expected {what}"));
                        };
                        if is_version {
                            if let Err(e) = parse_version(verb, &path, t) {
                                return errorf(e);
                            }
                        } else if *t != what[1..2] {
                            return errorf(format!("expected {what} after version"));
                        }
                        toks = &toks[1..];
                    }
                }
                if let Some(t) = toks.first() {
                    errorf(format!("unexpected token after version: {t:?}"));
                }
            }
            "tool" => {
                if args.len() != 1 {
                    return errorf(String::from("tool directive expects exactly one argument"));
                }
                if let Err(e) = parse_string(&args[0]) {
                    errorf(format!("invalid quoted string: {e}"));
                }
            }
            other => errorf(format!("unknown directive: {other}")),
        }
    };

    for st in &stmts {
        match st {
            Stmt::Line(l) => add(
                &l.tokens[0],
                &l.tokens[1..],
                l.suffix.as_deref(),
                l.line,
                &mut errors,
            ),
            Stmt::Block(head, lines, line) => {
                if head.len() > 1 {
                    errors.push(format!(
                        "go.mod:{line}: unknown block type: {}",
                        head.join(" ")
                    ));
                    continue;
                }
                match head[0].as_str() {
                    "module" | "godebug" | "require" | "exclude" | "replace" | "retract"
                    | "tool" => {
                        for l in lines {
                            add(
                                &head[0],
                                &l.tokens,
                                l.suffix.as_deref(),
                                l.line,
                                &mut errors,
                            );
                        }
                    }
                    _ => errors.push(format!(
                        "go.mod:{line}: unknown block type: {}",
                        head.join(" ")
                    )),
                }
            }
        }
    }
    if !errors.is_empty() {
        return Err(err(errors.join("\n")));
    }

    // replacements: version-specific first, then path-wide
    let replacement = |path: &str, version: &str| -> Option<&Replace> {
        replaces
            .iter()
            .rev()
            .find(|r| r.old_path == path && r.old_version == version)
            .or_else(|| {
                replaces
                    .iter()
                    .rev()
                    .find(|r| r.old_path == path && r.old_version.is_empty())
            })
    };
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for r in &requires {
        *count.entry(&r.path).or_default() += 1;
    }
    let mut packages = Vec::new();
    let mut declared = Vec::new();
    let mut used = alloc::vec![false; replaces.len()];
    for r in &requires {
        let id = if count[r.path.as_str()] > 1 {
            format!("{}@{}", r.path, r.version)
        } else {
            r.path.clone()
        };
        let (origin, resolved) = match replacement(&r.path, &r.version) {
            Some(rep) => {
                if let Some(k) = replaces.iter().position(|x| core::ptr::eq(x, rep)) {
                    used[k] = true;
                }
                if rep.new_version.is_empty() {
                    (Source::Local, Some(rep.new_path.clone()))
                } else {
                    (
                        Source::Replaced,
                        Some(format!("{}@{}", rep.new_path, rep.new_version)),
                    )
                }
            }
            None => (Source::Registry, None),
        };
        packages.push(Package {
            id: id.clone(),
            name: r.path.clone(),
            version: r.version.clone(),
            resolved,
            origin: Some(origin),
            ..Package::default()
        });
        if !r.indirect {
            declared.push(Declared {
                from: String::new(),
                name: r.path.clone(),
                spec: String::new(),
                kind: DepKind::Prod,
                resolved_id: Some(id),
            });
        }
    }
    for (name, v) in [("go", &go), ("toolchain", &toolchain)] {
        if let Some(v) = v {
            packages.push(Package {
                id: name.to_string(),
                name: name.to_string(),
                version: v.clone(),
                origin: Some(Source::Registry),
                ..Package::default()
            });
            declared.push(Declared {
                from: String::new(),
                name: name.to_string(),
                spec: String::new(),
                kind: DepKind::Prod,
                resolved_id: Some(name.to_string()),
            });
        }
    }
    let mut notes = Vec::new();
    for (k, r) in replaces.iter().enumerate() {
        if !used[k] {
            notes.push(format!(
                "replace {}{} => {}{} matches no requirement in this file",
                r.old_path,
                if r.old_version.is_empty() {
                    String::new()
                } else {
                    format!(" {}", r.old_version)
                },
                r.new_path,
                if r.new_version.is_empty() {
                    String::new()
                } else {
                    format!(" {}", r.new_version)
                },
            ));
        }
    }
    if module.is_none() {
        notes.push(String::from(
            "no module directive (Go refuses to build such a main module)",
        ));
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(Lockfile {
        format: Format::GoMod,
        schema: 1,
        packages,
        declared,
        records_direct: true,
        records_install_scripts: false,
        hazards: Vec::new(),
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canonical() {
        assert_eq!(canonical_version("v1.2").as_deref(), Some("v1.2.0"));
        assert_eq!(canonical_version("v1").as_deref(), Some("v1.0.0"));
        assert_eq!(
            canonical_version("v2.0.0+incompatible").as_deref(),
            Some("v2.0.0+incompatible")
        );
        assert_eq!(canonical_version("v1.2.3+meta").as_deref(), Some("v1.2.3"));
        assert_eq!(canonical_version("1.2.3"), None);
        assert_eq!(canonical_version("v1.2-pre"), None);
        assert_eq!(path_major("example.com/m/v2").as_deref(), Some("/v2"));
        assert_eq!(path_major("example.com/m/v1"), None);
        assert_eq!(path_major("gopkg.in/yaml.v3").as_deref(), Some(".v3"));
        assert!(check_path_major("v2.0.0", "").is_err());
        assert!(check_path_major("v2.0.0+incompatible", "").is_ok());
    }

    #[test]
    fn reads() {
        let src = b"module example.com/m\n\ngo 1.22\n\ntoolchain go1.22.4\n\nrequire (\n\tgolang.org/x/text v0.14.0 // indirect\n\tgithub.com/a/b v1.2 // a comment\n)\n\nreplace github.com/a/b => ../b\n";
        let l = parse(src).unwrap();
        let p: Vec<String> = l
            .packages
            .iter()
            .map(|p| alloc::format!("{} {} {:?} {:?}", p.id, p.version, p.source(), p.resolved))
            .collect();
        assert_eq!(
            p,
            [
                "github.com/a/b v1.2.0 Local Some(\"../b\")",
                "go 1.22 Registry None",
                "golang.org/x/text v0.14.0 Registry None",
                "toolchain go1.22.4 Registry None",
            ]
        );
        assert_eq!(l.declared.len(), 3);
        assert!(parse(b"module m\nfoo bar\n").is_err());
        assert!(parse(b"module m\nrequire x.com/y/v2 v1.0.0\n").is_err());
    }
}
