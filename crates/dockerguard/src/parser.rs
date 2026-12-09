//! A line-for-line port of moby/buildkit `frontend/dockerfile/parser`
//! (v0.35.1): `Parse`, the directive parser, `splitCommand`,
//! `extractBuilderFlags`, every line parser and heredoc collection.
//!
//! The goal is identical output, not a cleaner grammar: the same instruction
//! list, arguments, flags, heredoc bodies, line numbers, comments, warnings
//! and error messages that `docker build` sees. Every quirk below is kept on
//! purpose and is pinned by the differential corpus in `tests/`.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gojson::{self, JsonArray};
use crate::gostr::{self, is_space, trim_left_space, trim_space};
use crate::shlex::Lex;

/// `bufio.MaxScanTokenSize`: the longest physical line buildkit reads.
pub const MAX_LINE: usize = 64 * 1024;

/// One instruction, or (inside `ONBUILD`) a sub-instruction.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Node {
    /// The instruction word exactly as written (`run`, `RUN`, `ENTRYPO\u{130}NT`).
    pub value: Vec<u8>,
    /// The logical line after continuation joining and comment removal.
    pub original: Vec<u8>,
    /// Builder flags (`--from=x`), quotes and escapes removed.
    pub flags: Vec<Vec<u8>>,
    /// Arguments, as buildkit's `Next` chain.
    pub args: Vec<Arg>,
    /// Exec (JSON array) form.
    pub json: bool,
    /// 1-based first and last physical line (0 for an `ONBUILD` child).
    pub start_line: usize,
    pub end_line: usize,
    /// Comments directly above the instruction.
    pub prev_comment: Vec<Vec<u8>>,
    /// Heredocs attached to this instruction, in order.
    pub heredocs: Vec<Heredoc>,
}

/// One element of an instruction's argument chain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Arg {
    Word(Vec<u8>),
    /// `ONBUILD`'s wrapped instruction.
    Sub(Box<Node>),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Heredoc {
    /// Terminator word, quotes removed.
    pub name: Vec<u8>,
    pub file_descriptor: u64,
    /// False when any part of the terminator was quoted (no variable expansion).
    pub expand: bool,
    /// `<<-`: leading tabs are stripped from the terminator line (and, at
    /// build time, from the body).
    pub chomp: bool,
    /// Raw body lines, with their line endings, without the terminator.
    pub content: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Warning {
    pub short: Vec<u8>,
    pub line: usize,
}

/// A successful parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dockerfile {
    pub children: Vec<Node>,
    pub warnings: Vec<Warning>,
    /// `\` or `` ` `` (from the `# escape=` directive).
    pub escape_token: u8,
}

/// A parse error, with buildkit's message and location (1-based lines; a
/// few buildkit errors report line 0).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub message: Vec<u8>,
    pub start_line: usize,
    pub end_line: usize,
}

impl core::fmt::Display for ParseError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            f,
            "line {}: {}",
            self.start_line,
            String::from_utf8_lossy(&self.message)
        )
    }
}

pub(crate) struct Error(Vec<u8>);

impl Error {
    fn msg(s: &str) -> Error {
        Error(s.as_bytes().to_vec())
    }
    fn at(self, start: usize, end: usize) -> ParseError {
        ParseError {
            message: self.0,
            start_line: start,
            end_line: if end <= start { start } else { end },
        }
    }
}

// ---------------------------------------------------------------- scanner --

/// `bufio.Scanner` with buildkit's `scanLines` over a `strings.Reader`,
/// including the buffer growth that decides `ErrTooLong` and what a `Scan`
/// after that error returns.
struct Scanner<'a> {
    data: &'a [u8],
    base: usize,
    start: usize,
    end: usize,
    cap: usize,
    err: Option<ScanErr>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ScanErr {
    Eof,
    TooLong,
}

impl<'a> Scanner<'a> {
    fn new(data: &'a [u8]) -> Self {
        Scanner {
            data,
            base: 0,
            start: 0,
            end: 0,
            cap: 0,
            err: None,
        }
    }

    fn set_err(&mut self, e: ScanErr) {
        if self.err.is_none() || self.err == Some(ScanErr::Eof) {
            self.err = Some(e);
        }
    }

    fn scan(&mut self) -> Option<&'a [u8]> {
        loop {
            if self.end > self.start || self.err.is_some() {
                let win = &self.data[self.base + self.start..self.base + self.end];
                let at_eof = self.err.is_some();
                let tok = if at_eof && win.is_empty() {
                    None
                } else if let Some(i) = win.iter().position(|&b| b == b'\n') {
                    Some(&win[..=i])
                } else if at_eof {
                    Some(win)
                } else {
                    None
                };
                if let Some(t) = tok {
                    self.start += t.len();
                    return Some(t);
                }
            }
            if self.err.is_some() {
                self.start = 0;
                self.end = 0;
                return None;
            }
            if self.start > 0 && (self.end == self.cap || self.start > self.cap / 2) {
                self.base += self.start;
                self.end -= self.start;
                self.start = 0;
            }
            if self.end == self.cap {
                if self.cap >= MAX_LINE {
                    self.set_err(ScanErr::TooLong);
                    return None;
                }
                let n = if self.cap == 0 { 4096 } else { self.cap * 2 };
                self.cap = n.min(MAX_LINE);
                self.base += self.start;
                self.end -= self.start;
                self.start = 0;
            }
            let avail = self.data.len() - (self.base + self.end);
            if avail == 0 {
                self.set_err(ScanErr::Eof);
            } else {
                self.end += avail.min(self.cap - self.end);
            }
        }
    }
}

// ------------------------------------------------------------- directives --

struct Directives {
    escape: u8,
    line: usize,
    done: bool,
    seen_syntax: bool,
    seen_escape: bool,
    seen_check: bool,
}

/// `^([a-zA-Z][a-zA-Z0-9]*)\s*=\s*(.+?)\s*$` with Go's `\s` = `[\t\n\f\r ]`,
/// on a line that holds no `\n`. Leftmost-first submatches: the `\s*` after
/// `=` is greedy but gives back one byte when the value would be empty, so
/// `#escape= ` has the value `" "`.
fn directive_match(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let re_s = |b: u8| matches!(b, b'\t' | b'\n' | b'\x0c' | b'\r' | b' ');
    let first = *line.first()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while i < line.len() && line[i].is_ascii_alphanumeric() {
        i += 1;
    }
    let key = &line[..i];
    while i < line.len() && re_s(line[i]) {
        i += 1;
    }
    if line.get(i) != Some(&b'=') {
        return None;
    }
    let r = &line[i + 1..];
    if r.is_empty() || r.contains(&b'\n') {
        return None;
    }
    let a = r.iter().take_while(|&&b| re_s(b)).count();
    if a == r.len() {
        return Some((key, &r[r.len() - 1..]));
    }
    let mut end = r.len();
    while end > a && re_s(r[end - 1]) {
        end -= 1;
    }
    Some((key, &r[a..end]))
}

impl Directives {
    fn new() -> Self {
        Directives {
            escape: b'\\',
            line: 0,
            done: false,
            seen_syntax: false,
            seen_escape: false,
            seen_check: false,
        }
    }

    /// `possibleParserDirective`: Ok(true) when the line was a directive.
    fn possible(&mut self, line: &[u8]) -> Result<bool, Error> {
        self.line += 1;
        if self.done {
            return Ok(false);
        }
        let Some(rest) = line.strip_prefix(b"#") else {
            self.done = true;
            return Ok(false);
        };
        let rest = trim_left_space(rest);
        let Some((key, val)) = directive_match(rest) else {
            self.done = true;
            return Ok(false);
        };
        let k = key.to_ascii_lowercase();
        let seen = match &k[..] {
            b"syntax" => &mut self.seen_syntax,
            b"escape" => &mut self.seen_escape,
            b"check" => &mut self.seen_check,
            _ => {
                self.done = true;
                return Ok(false);
            }
        };
        if *seen {
            let mut m = b"only one ".to_vec();
            m.extend_from_slice(&k);
            m.extend_from_slice(b" parser directive can be used");
            return Err(Error(m));
        }
        *seen = true;
        if k == b"escape" {
            if val != b"`" && val != b"\\" {
                let mut m = b"invalid escape token '".to_vec();
                m.extend_from_slice(val);
                m.extend_from_slice(b"' does not match ` or \\");
                return Err(Error(m));
            }
            self.escape = val[0];
        }
        Ok(true)
    }
}

// ------------------------------------------------------------- line utils --

fn discard_bom(b: &[u8]) -> &[u8] {
    b.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(b)
}

fn trim_newline(b: &[u8]) -> &[u8] {
    let mut e = b.len();
    while e > 0 && matches!(b[e - 1], b'\r' | b'\n') {
        e -= 1;
    }
    &b[..e]
}

fn is_comment(line: &[u8]) -> bool {
    trim_left_space(line).first() == Some(&b'#')
}

fn is_empty_continuation_line(line: &[u8]) -> bool {
    trim_left_space(trim_newline(line)).is_empty()
}

/// `trimContinuationCharacter`: the line continues when it ends with the
/// escape token plus optional spaces/tabs, and the token is either the
/// first byte or not preceded by another escape token.
fn trim_continuation(line: &[u8], esc: u8) -> (&[u8], bool) {
    let mut e = line.len();
    while e > 0 && matches!(line[e - 1], b' ' | b'\t') {
        e -= 1;
    }
    if e == 0 || line[e - 1] != esc {
        return (line, true);
    }
    let tok = e - 1;
    if tok == 0 || line[tok - 1] != esc {
        return (&line[..tok], false);
    }
    (line, true)
}

fn process_line<'b>(
    d: &mut Directives,
    tok: &'b [u8],
    strip_left: bool,
) -> Result<(&'b [u8], bool), Error> {
    let mut t = trim_newline(tok);
    if strip_left {
        t = trim_left_space(t);
    }
    let ok = d.possible(t)?;
    Ok((if is_comment(t) { &[] } else { t }, ok))
}

/// Go `regexp.MustCompile("[\t\v\f\r ]+").Split(s, n)` (n = 2 or -1).
fn re_ws_split(s: &[u8], n: isize) -> Vec<&[u8]> {
    let ws = |b: u8| matches!(b, b'\t' | b'\x0b' | b'\x0c' | b'\r' | b' ');
    if s.is_empty() {
        return alloc::vec![s];
    }
    let mut out = Vec::new();
    let mut beg = 0;
    let mut end = 0;
    let mut i = 0;
    let mut found = 0isize;
    while i < s.len() {
        if !ws(s[i]) {
            i += 1;
            continue;
        }
        let m0 = i;
        while i < s.len() && ws(s[i]) {
            i += 1;
        }
        let m1 = i;
        found += 1;
        if n > 0 && found > n {
            break;
        }
        if n > 0 && out.len() as isize == n - 1 {
            break;
        }
        end = m0;
        if m1 != 0 {
            out.push(&s[beg..end]);
        }
        beg = m1;
    }
    if end != s.len() {
        out.push(&s[beg..]);
    }
    out
}

// ---------------------------------------------------------- line parsers --

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Spaces,
    Word,
    Quote,
}

/// `parseWords`: whitespace-separated words, quotes kept, escapes kept.
fn parse_words(rest: &[u8], esc: u8) -> Vec<Vec<u8>> {
    let esc = esc as u32;
    let mut words = Vec::new();
    let mut phase = Phase::Spaces;
    let mut quote = 0u32;
    let mut blank_ok = false;
    let (mut ch, mut w) = (0u32, 0usize);
    let mut sb: Vec<u8> = Vec::new();
    let mut pos = 0;
    while pos <= rest.len() {
        if pos != rest.len() {
            (ch, w) = gostr::decode_rune(&rest[pos..]);
        }
        if phase == Phase::Spaces {
            if pos == rest.len() {
                break;
            }
            if is_space(ch) {
                pos += w;
                continue;
            }
            phase = Phase::Word;
        }
        if (phase == Phase::Word || phase == Phase::Quote) && pos == rest.len() {
            if blank_ok || !sb.is_empty() {
                words.push(core::mem::take(&mut sb));
            }
            break;
        }
        if phase == Phase::Word {
            if is_space(ch) {
                phase = Phase::Spaces;
                if blank_ok || !sb.is_empty() {
                    words.push(sb.clone());
                }
                sb.clear();
                blank_ok = false;
                pos += w;
                continue;
            }
            if ch == b'\'' as u32 || ch == b'"' as u32 {
                quote = ch;
                blank_ok = true;
                phase = Phase::Quote;
            }
            if ch == esc {
                if pos + w == rest.len() {
                    pos += w;
                    continue;
                }
                gostr::push_rune(&mut sb, ch);
                pos += w;
                (ch, w) = gostr::decode_rune(&rest[pos..]);
            }
            gostr::push_rune(&mut sb, ch);
            pos += w;
            continue;
        }
        if phase == Phase::Quote {
            if ch == quote {
                phase = Phase::Word;
            }
            if ch == esc && quote != b'\'' as u32 {
                if pos + w == rest.len() {
                    phase = Phase::Word;
                    pos += w;
                    continue;
                }
                pos += w;
                gostr::push_rune(&mut sb, ch);
                (ch, w) = gostr::decode_rune(&rest[pos..]);
            }
            gostr::push_rune(&mut sb, ch);
        }
        pos += w;
    }
    words
}

type Parsed = (Vec<Arg>, bool);

fn words_to_args(v: Vec<Vec<u8>>) -> Vec<Arg> {
    v.into_iter().map(Arg::Word).collect()
}

fn parse_name_val(rest: &[u8], key: &str, esc: u8) -> Result<Vec<Arg>, Error> {
    let words = parse_words(rest, esc);
    if words.is_empty() {
        return Ok(Vec::new());
    }
    if !words[0].contains(&b'=') {
        let parts = re_ws_split(rest, 2);
        if parts.len() < 2 {
            let mut m = key.as_bytes().to_vec();
            m.extend_from_slice(b" must have two arguments");
            return Err(Error(m));
        }
        return Ok(alloc::vec![
            Arg::Word(parts[0].to_vec()),
            Arg::Word(parts[1].to_vec()),
            Arg::Word(Vec::new())
        ]);
    }
    let mut out = Vec::new();
    for word in words {
        let Some(eq) = word.iter().position(|&b| b == b'=') else {
            let mut m = b"Syntax error - can't find = in ".to_vec();
            m.extend_from_slice(&gostr::quote(&word));
            m.extend_from_slice(b". Must be of the form: name=value");
            return Err(Error(m));
        };
        out.push(Arg::Word(word[..eq].to_vec()));
        out.push(Arg::Word(word[eq + 1..].to_vec()));
        out.push(Arg::Word(b"=".to_vec()));
    }
    Ok(out)
}

fn parse_strings_ws(rest: &[u8]) -> Vec<Arg> {
    if rest.is_empty() {
        return Vec::new();
    }
    re_ws_split(rest, -1)
        .into_iter()
        .map(|s| Arg::Word(s.to_vec()))
        .collect()
}

fn parse_json(rest: &[u8]) -> Result<Option<Vec<Arg>>, Error> {
    let rest = trim_left_space(rest);
    if rest.first() != Some(&b'[') {
        return Ok(None);
    }
    match gojson::parse_string_array(rest) {
        JsonArray::NotJson => Ok(None),
        JsonArray::NotStrings => Err(Error::msg(
            "when using JSON array syntax, arrays must be comprised of strings only",
        )),
        JsonArray::Strings(v) => Ok(Some(words_to_args(v))),
    }
}

fn parse_maybe_json(rest: &[u8]) -> Result<Parsed, Error> {
    if rest.is_empty() {
        return Ok((Vec::new(), false));
    }
    match parse_json(rest)? {
        Some(a) => Ok((a, true)),
        None => Ok((alloc::vec![Arg::Word(rest.to_vec())], false)),
    }
}

fn parse_maybe_json_to_list(rest: &[u8]) -> Result<Parsed, Error> {
    match parse_json(rest)? {
        Some(a) => Ok((a, true)),
        None => Ok((parse_strings_ws(rest), false)),
    }
}

fn parse_health_config(rest: &[u8]) -> Result<Parsed, Error> {
    // byte-wise unicode.IsSpace(rune(b)): 0x85 and 0xA0 count as spaces.
    let mut sep = 0;
    while sep < rest.len() && !is_space(rest[sep] as u32) {
        sep += 1;
    }
    let mut next = sep;
    while next < rest.len() && is_space(rest[next] as u32) {
        next += 1;
    }
    if sep == 0 {
        return Ok((Vec::new(), false));
    }
    let (cmd, json) = parse_maybe_json(&rest[next..])?;
    let mut a = alloc::vec![Arg::Word(rest[..sep].to_vec())];
    a.extend(cmd);
    Ok((a, json))
}

/// `extractBuilderFlags`. Walks *bytes*, so each byte >= 0x80 is re-encoded
/// as the Latin-1 rune of the same value and bytes 0x85/0xA0 split words —
/// buildkit's own behaviour.
fn extract_builder_flags(line: &[u8], esc: u8) -> (&[u8], Vec<Vec<u8>>) {
    let mut words = Vec::new();
    let mut phase = Phase::Spaces;
    let mut sb: Vec<u8> = Vec::new();
    let mut quote = 0u8;
    let mut blank_ok = false;
    let mut ch = 0u8;
    let mut pos = 0;
    while pos <= line.len() {
        if pos != line.len() {
            ch = line[pos];
        }
        if phase == Phase::Spaces {
            if pos == line.len() {
                break;
            }
            if is_space(ch as u32) {
                pos += 1;
                continue;
            }
            if ch != b'-' || pos + 1 == line.len() || line[pos + 1] != b'-' {
                return (&line[pos..], words);
            }
            phase = Phase::Word;
        }
        if (phase == Phase::Word || phase == Phase::Quote) && pos == line.len() {
            if sb != b"--" && (blank_ok || !sb.is_empty()) {
                words.push(core::mem::take(&mut sb));
            }
            break;
        }
        if phase == Phase::Word {
            if is_space(ch as u32) {
                phase = Phase::Spaces;
                if sb == b"--" {
                    return (&line[pos..], words);
                }
                if blank_ok || !sb.is_empty() {
                    words.push(sb.clone());
                }
                sb.clear();
                blank_ok = false;
                pos += 1;
                continue;
            }
            if ch == b'\'' || ch == b'"' {
                quote = ch;
                blank_ok = true;
                phase = Phase::Quote;
                pos += 1;
                continue;
            }
            if ch == esc {
                if pos + 1 == line.len() {
                    pos += 1;
                    continue;
                }
                pos += 1;
                ch = line[pos];
            }
            gostr::push_rune(&mut sb, ch as u32);
            pos += 1;
            continue;
        }
        if phase == Phase::Quote {
            if ch == quote {
                phase = Phase::Word;
                pos += 1;
                continue;
            }
            if ch == esc {
                if pos + 1 == line.len() {
                    phase = Phase::Word;
                    pos += 1;
                    continue;
                }
                pos += 1;
                ch = line[pos];
            }
            gostr::push_rune(&mut sb, ch as u32);
        }
        pos += 1;
    }
    (&[], words)
}

fn split_command(line: &[u8], esc: u8) -> (&[u8], Vec<Vec<u8>>, &[u8]) {
    let parts = re_ws_split(trim_space(line), 2);
    let mut args: &[u8] = &[];
    let mut flags = Vec::new();
    if parts.len() == 2 {
        (args, flags) = extract_builder_flags(parts[1], esc);
    }
    (parts[0], flags, trim_space(args))
}

/// The instructions buildkit's parser dispatches on.
pub(crate) const COMMANDS: [&str; 18] = [
    "add",
    "arg",
    "cmd",
    "copy",
    "entrypoint",
    "env",
    "expose",
    "from",
    "healthcheck",
    "label",
    "maintainer",
    "onbuild",
    "run",
    "shell",
    "stopsignal",
    "user",
    "volume",
    "workdir",
];

/// The lowercase command name `strings.ToLower(cmd)` resolves to, if any.
pub fn resolve_command(cmd: &[u8]) -> Option<&'static str> {
    COMMANDS
        .iter()
        .copied()
        .find(|c| gostr::lower_eq(cmd, c.as_bytes()))
}

fn has_unset_flag(flags: &[Vec<u8>]) -> bool {
    for f in flags {
        let (name, value) = match f.iter().position(|&b| b == b'=') {
            Some(i) => (&f[..i], &f[i + 1..]),
            None => (&f[..], &[][..]),
        };
        if name == b"--unset" {
            return !value.eq_ignore_ascii_case(b"false");
        }
    }
    false
}

fn new_node_from_line(line: &[u8], d: &Directives, comments: Vec<Vec<u8>>) -> Result<Node, Error> {
    new_node_at(line, d, comments, 0)
}

fn new_node_at(
    line: &[u8],
    d: &Directives,
    comments: Vec<Vec<u8>>,
    depth: usize,
) -> Result<Node, Error> {
    if depth > crate::shlex::MAX_NESTING {
        return Err(Error::msg(crate::shlex::NESTING_ERROR));
    }
    let esc = d.escape;
    let (cmd, flags, args) = split_command(line, esc);
    let name = resolve_command(cmd);
    let (next, json) = if matches!(name, Some("env" | "label")) && has_unset_flag(&flags) {
        (words_to_args(parse_words(args, esc)), false)
    } else {
        match name {
            None => (alloc::vec![Arg::Word(Vec::new())], false),
            Some("add" | "copy" | "volume") => parse_maybe_json_to_list(args)?,
            Some("cmd" | "entrypoint" | "run" | "shell") => parse_maybe_json(args)?,
            Some("arg") => (words_to_args(parse_words(args, esc)), false),
            Some("env") => (parse_name_val(args, "ENV", esc)?, false),
            Some("label") => (parse_name_val(args, "LABEL", esc)?, false),
            Some("expose" | "from") => (parse_strings_ws(args), false),
            Some("healthcheck") => parse_health_config(args)?,
            Some("maintainer" | "stopsignal" | "user" | "workdir") => (
                if args.is_empty() {
                    Vec::new()
                } else {
                    alloc::vec![Arg::Word(args.to_vec())]
                },
                false,
            ),
            Some("onbuild") => {
                if args.is_empty() {
                    (Vec::new(), false)
                } else {
                    let child = new_node_at(args, d, Vec::new(), depth + 1)?;
                    (alloc::vec![Arg::Sub(Box::new(child))], false)
                }
            }
            Some(_) => unreachable!(),
        }
    };
    Ok(Node {
        value: cmd.to_vec(),
        original: line.to_vec(),
        flags,
        args: next,
        json,
        prev_comment: comments,
        ..Node::default()
    })
}

impl Node {
    /// `canContainHeredoc`.
    fn can_contain_heredoc(&self) -> bool {
        let mut n = self;
        if gostr::lower_eq(&n.value, b"onbuild") {
            if let Some(Arg::Sub(child)) = n.args.first() {
                n = child;
            }
        }
        let c = &n.value;
        (gostr::lower_eq(c, b"add") || gostr::lower_eq(c, b"copy") || gostr::lower_eq(c, b"run"))
            && !n.json
    }
}

// --------------------------------------------------------------- heredocs --

/// `^(\d*)<<(-?)\s*([^<]*)$` then `heredocFromMatch`.
pub(crate) fn parse_heredoc(word: &[u8]) -> Result<Option<Heredoc>, Error> {
    let mut i = 0;
    while i < word.len() && word[i].is_ascii_digit() {
        i += 1;
    }
    let digits = &word[..i];
    if !word[i..].starts_with(b"<<") {
        return Ok(None);
    }
    i += 2;
    let chomp = word.get(i) == Some(&b'-');
    if chomp {
        i += 1;
    }
    while i < word.len() && matches!(word[i], b'\t' | b'\n' | b'\x0c' | b'\r' | b' ') {
        i += 1;
    }
    let rest = &word[i..];
    if rest.contains(&b'<') {
        return Ok(None);
    }
    // strconv.ParseUint(digits, 10, 0): "" -> 0, overflow -> max.
    let mut fd: u64 = 0;
    for &c in digits {
        fd = match fd
            .checked_mul(10)
            .and_then(|v| v.checked_add((c - b'0') as u64))
        {
            Some(v) => v,
            None => {
                fd = u64::MAX;
                break;
            }
        };
    }
    if rest.is_empty() {
        return Ok(None);
    }
    let mut lex = Lex {
        escape: b'\\' as u32,
        raw_quotes: false,
        raw_escapes: false,
    };
    let words = lex
        .process_words(rest)
        .map_err(|e| Error(e.0.into_bytes()))?;
    if words.len() != 1 {
        return Ok(None);
    }
    lex.raw_quotes = true;
    let raw = lex
        .process_words(rest)
        .map_err(|e| Error(e.0.into_bytes()))?;
    if raw.len() != words.len() {
        let mut m = b"internal lexing of heredoc produced inconsistent results: ".to_vec();
        m.extend_from_slice(rest);
        return Err(Error(m));
    }
    let q = |s: &str| s.bytes().filter(|&b| b == b'\'' || b == b'"').count();
    let word = &words[0];
    Ok(Some(Heredoc {
        name: word.as_bytes().to_vec(),
        file_descriptor: fd,
        expand: q(word) == q(&raw[0]),
        chomp,
        content: Vec::new(),
    }))
}

fn heredocs_from_line(line: &[u8]) -> Result<Vec<Heredoc>, Error> {
    let lex = Lex {
        escape: b'\\' as u32,
        raw_quotes: true,
        raw_escapes: true,
    };
    let words = match lex.process_words(line) {
        Ok(w) => w,
        Err(e) if e.0 == crate::shlex::NESTING_ERROR => return Err(Error(e.0.into_bytes())),
        Err(_) => Vec::new(),
    };
    let mut docs = Vec::new();
    for w in words {
        if let Some(h) = parse_heredoc(w.as_bytes())? {
            docs.push(h);
        }
    }
    Ok(docs)
}

// ------------------------------------------------------------------ Parse --

/// Parses a Dockerfile exactly like buildkit's `parser.Parse`.
pub fn parse(src: &[u8]) -> Result<Dockerfile, ParseError> {
    let mut d = Directives::new();
    let mut current_line = 0usize;
    let mut children: Vec<Node> = Vec::new();
    let mut sc = Scanner::new(src);
    let mut warnings = Vec::new();
    let mut comments: Vec<Vec<u8>> = Vec::new();

    while let Some(tok) = sc.scan() {
        let mut bytes_read = tok;
        if current_line == 0 {
            bytes_read = discard_bom(bytes_read);
        }
        if is_comment(bytes_read) {
            let c = trim_space(&bytes_read[1..]);
            if c.is_empty() {
                comments.clear();
            } else {
                comments.push(c.to_vec());
            }
        }
        let (first, directive_ok) =
            process_line(&mut d, bytes_read, true).map_err(|e| e.at(current_line, 0))?;
        if directive_ok {
            comments.pop();
        }
        current_line += 1;
        let start_line = current_line;
        let (first, mut is_end) = trim_continuation(first, d.escape);
        if is_end && first.is_empty() {
            continue;
        }
        let mut buf = first.to_vec();
        let mut has_empty = false;
        while !is_end {
            let Some(raw) = sc.scan() else { break };
            let (b, _) = process_line(&mut d, raw, false).map_err(|e| e.at(current_line, 0))?;
            current_line += 1;
            if is_comment(raw) {
                continue;
            }
            if is_empty_continuation_line(b) {
                has_empty = true;
                continue;
            }
            let (b, e) = trim_continuation(b, d.escape);
            is_end = e;
            buf.extend_from_slice(b);
        }
        let line = buf;
        if has_empty {
            let mut short = b"Empty continuation line found in: ".to_vec();
            short.extend_from_slice(&line);
            warnings.push(Warning {
                short,
                line: current_line,
            });
        }
        let mut child = new_node_from_line(&line, &d, core::mem::take(&mut comments))
            .map_err(|e| e.at(start_line, current_line))?;
        if child.can_contain_heredoc() && line.windows(2).any(|w| w == b"<<") {
            let heredocs = heredocs_from_line(&line).map_err(|e| e.at(start_line, current_line))?;
            for mut h in heredocs {
                let mut terminated = false;
                let mut content = core::mem::take(&mut h.content);
                while let Some(l) = sc.scan() {
                    current_line += 1;
                    let mut t = trim_newline(l);
                    if h.chomp {
                        while let [b'\t', r @ ..] = t {
                            t = r;
                        }
                    }
                    if t == &h.name[..] {
                        terminated = true;
                        break;
                    }
                    content.extend_from_slice(l);
                }
                if !terminated {
                    return Err(Error::msg("unterminated heredoc").at(start_line, current_line));
                }
                h.content = content;
                child.heredocs.push(h);
            }
        }
        child.start_line = start_line;
        child.end_line = current_line;
        children.push(child);
    }

    if children.is_empty() {
        return Err(Error::msg("file with no instructions").at(current_line, 0));
    }
    if sc.err == Some(ScanErr::TooLong) {
        let mut m = b"dockerfile line greater than max allowed size of ".to_vec();
        push_decimal(&mut m, (MAX_LINE - 1) as u64);
        return Err(Error(m).at(current_line, 0));
    }
    Ok(Dockerfile {
        children,
        warnings,
        escape_token: d.escape,
    })
}

pub(crate) fn push_decimal(out: &mut Vec<u8>, mut v: u64) {
    let mut tmp = [0u8; 20];
    let mut i = tmp.len();
    loop {
        i -= 1;
        tmp[i] = b'0' + (v % 10) as u8;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    out.extend_from_slice(&tmp[i..]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn re_split_matches_go() {
        assert_eq!(
            re_ws_split(b"a  b c", 2),
            alloc::vec![&b"a"[..], &b"b c"[..]]
        );
        assert_eq!(re_ws_split(b"a ", -1), alloc::vec![&b"a"[..], &b""[..]]);
        assert_eq!(re_ws_split(b" a", -1), alloc::vec![&b""[..], &b"a"[..]]);
        assert_eq!(re_ws_split(b"", -1), alloc::vec![&b""[..]]);
        assert_eq!(re_ws_split(b"abc", 2), alloc::vec![&b"abc"[..]]);
    }

    #[test]
    fn continuation() {
        assert_eq!(trim_continuation(b"a \\ ", b'\\'), (&b"a "[..], false));
        assert_eq!(trim_continuation(b"a \\\\", b'\\'), (&b"a \\\\"[..], true));
        assert_eq!(trim_continuation(b"\\", b'\\'), (&b""[..], false));
    }
}
