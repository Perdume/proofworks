//! The part of YAML that lockfiles use, read the way the package managers'
//! YAML libraries read it: a line-by-line port of js-yaml's loader
//! (`lib/loader.js`), in its two generations.
//!
//! * [`Flavor::Pnpm`]: pnpm 10 reads `pnpm-lock.yaml` with
//!   `@zkochan/js-yaml` 0.0.11 (js-yaml 4) and the default schema: plain
//!   scalars become null, booleans, integers and floats, and a repeated
//!   mapping key is an error.
//! * [`Flavor::Berry`]: Yarn 4 reads `yarn.lock` with `parseSyml`, js-yaml 4
//!   with the FAILSAFE schema and `json: true`: every scalar is a string and
//!   a repeated key keeps its last value. Its js-yaml is newer than pnpm's:
//!   whitespace before a line break inside a quoted scalar is dropped.
//! * [`Flavor::Yarn1`]: yarn 1 falls back to js-yaml 3 with the FAILSAFE
//!   schema when its own tokenizer rejects a `yarn.lock`: every scalar is a
//!   string and a repeated key is an error. js-yaml 3 also accepts tabs
//!   before content, empty flow entries (`[,]` is `[null]`) and a second
//!   mapping entry on the same line.
//!
//! The port keeps js-yaml's control flow, so its quirks come along (a
//! sequence that continues after an empty entry at a lower indentation, a
//! comment right after a quoted scalar, tabs between indentation and
//! content accepted by js-yaml 3). What lockfiles never contain is refused
//! with an error that says "not supported" rather than guessed at: anchors,
//! aliases, tags, directives, explicit `?` keys, merge keys (`<<`),
//! timestamps (js-yaml 4 makes them `Date` objects), surrogate escapes, and
//! `__proto__` keys (js-yaml 3 sets the object's prototype with one, and the
//! package managers' own `Object.assign` and spreads would too).
//! research/lockdiff/yaml-corpus.js checks the port against the three real
//! readers.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::ParseError;

/// A YAML value.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Yaml {
    Null,
    Bool(bool),
    /// A number, as JavaScript's `String(n)` prints it.
    Num(String),
    Str(String),
    Seq(Vec<Yaml>),
    /// Keys in document order, repeats included (lookups take the last).
    Map(Vec<(String, Yaml)>),
}

impl Yaml {
    /// The value of `key` (the last one when the key repeats).
    pub fn get(&self, key: &str) -> Option<&Yaml> {
        match self {
            Yaml::Map(m) => m.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }
    /// A string, or a scalar as JavaScript's `String(value)` prints it.
    pub fn text(&self) -> Option<String> {
        match self {
            Yaml::Str(s) | Yaml::Num(s) => Some(s.clone()),
            Yaml::Bool(b) => Some(String::from(if *b { "true" } else { "false" })),
            _ => None,
        }
    }
    /// Only a string value.
    #[cfg(test)]
    pub fn str(&self) -> Option<&str> {
        match self {
            Yaml::Str(s) => Some(s),
            _ => None,
        }
    }
    /// The entries of a mapping with repeated keys collapsed to their last
    /// value, in the order the first occurrence of each key appeared (the
    /// order of a JavaScript object built by assignment, before JavaScript
    /// moves integer-like keys to the front).
    pub fn entries(&self) -> Vec<(&str, &Yaml)> {
        let mut out: Vec<(&str, &Yaml)> = Vec::new();
        let mut at: BTreeMap<&str, usize> = BTreeMap::new();
        if let Yaml::Map(m) = self {
            for (k, v) in m {
                match at.get(k.as_str()) {
                    Some(&i) => out[i].1 = v,
                    None => {
                        at.insert(k.as_str(), out.len());
                        out.push((k.as_str(), v));
                    }
                }
            }
        }
        out
    }
}

/// Which package manager's YAML reading.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Flavor {
    /// js-yaml 4, default schema, duplicate keys refused (pnpm).
    Pnpm,
    /// js-yaml 3, FAILSAFE schema, duplicate keys refused (yarn 1's fallback).
    Yarn1,
    /// js-yaml 4, FAILSAFE schema, `json: true` (Yarn Berry's parseSyml).
    Berry,
}

/// A parsed document and the repeated keys found in it (only
/// [`Flavor::Berry`] accepts repeated keys).
#[derive(Debug)]
pub(crate) struct Doc {
    pub root: Yaml,
    /// (path of the mapping, repeated key)
    pub duplicates: Vec<(Vec<String>, String)>,
}

const MAX_DEPTH: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ctx {
    FlowIn,
    FlowOut,
    BlockIn,
    BlockOut,
}

const CLIP: u8 = 1;
const STRIP: u8 = 2;
const KEEP: u8 = 3;

struct St {
    input: String,
    /// `input.len()`, without the end sentinel js-yaml appends
    length: usize,
    pos: usize,
    line: usize,
    line_start: usize,
    line_indent: isize,
    first_tab_in_line: Option<usize>,
    flavor: Flavor,
    /// js-yaml's state.result / state.tag == "?" / merge tag of the last node
    result: Yaml,
    plain: bool,
    merge: bool,
    depth: usize,
    path: Vec<String>,
    duplicates: Vec<(Vec<String>, String)>,
}

fn is_eol(c: u8) -> bool {
    c == b'\n' || c == b'\r'
}
fn is_ws(c: u8) -> bool {
    c == b' ' || c == b'\t'
}
fn is_ws_or_eol(c: u8) -> bool {
    is_ws(c) || is_eol(c)
}
fn is_flow_indicator(c: u8) -> bool {
    matches!(c, b',' | b'[' | b']' | b'{' | b'}')
}
fn from_hex(c: u8) -> Option<u32> {
    (c as char).to_digit(16)
}

fn not_supported(pos: usize, what: &str) -> ParseError {
    ParseError {
        offset: Some(pos),
        message: format!("{what} are not supported"),
    }
}

/// Parse one YAML document as `flavor`'s library would.
pub(crate) fn parse(text: &str, flavor: Flavor) -> Result<Doc, ParseError> {
    let mut input = String::from(text);
    if !input.is_empty() {
        if !input.ends_with(['\n', '\r']) {
            input.push('\n');
        }
        if input.starts_with('\u{feff}') {
            input.remove(0);
        }
    }
    if let Some(p) = input.find('\0') {
        return Err(ParseError {
            offset: Some(p),
            message: String::from("null byte is not allowed in input"),
        });
    }
    let length = input.len();
    let mut st = St {
        input,
        length,
        pos: 0,
        line: 0,
        line_start: 0,
        line_indent: 0,
        first_tab_in_line: None,
        flavor,
        result: Yaml::Null,
        plain: false,
        merge: false,
        depth: 0,
        path: Vec::new(),
        duplicates: Vec::new(),
    };
    while st.ch(st.pos) == b' ' {
        st.line_indent += 1;
        st.pos += 1;
    }
    let mut docs = Vec::new();
    while st.length > 0 && st.pos < st.length - 1 {
        docs.push(st.read_document()?);
    }
    if docs.len() > 1 {
        return Err(ParseError {
            offset: None,
            message: String::from("expected a single document in the stream, but found more"),
        });
    }
    Ok(Doc {
        root: docs.pop().unwrap_or(Yaml::Null),
        duplicates: st.duplicates,
    })
}

impl St {
    fn ch(&self, i: usize) -> u8 {
        self.input.as_bytes().get(i).copied().unwrap_or(0)
    }
    /// js-yaml 4 (pnpm, Yarn Berry) rather than js-yaml 3 (yarn 1).
    fn v4(&self) -> bool {
        self.flavor != Flavor::Yarn1
    }
    fn err(&self, msg: &str) -> ParseError {
        ParseError {
            offset: Some(self.pos),
            message: String::from(msg),
        }
    }
    /// `state.position - state.lineStart`, in UTF-16 units as in JavaScript.
    fn column(&self) -> isize {
        self.input[self.line_start..self.pos].encode_utf16().count() as isize
    }

    /// captureSegment: append input[start..end] to the scalar being read.
    fn capture(
        &self,
        out: &mut String,
        start: usize,
        end: usize,
        check_json: bool,
    ) -> Result<(), ParseError> {
        if start < end {
            let seg = &self.input[start..end];
            for c in seg.chars() {
                let u = c as u32;
                let bad = if check_json {
                    !(u == 9 || u >= 0x20)
                } else {
                    matches!(u, 0..=8 | 0xB | 0xC | 0xE..=0x1F | 0x7F..=0x84 | 0x86..=0x9F | 0xFFFE | 0xFFFF)
                };
                if bad {
                    return Err(self.err(if check_json {
                        "expected valid JSON character"
                    } else {
                        "the stream contains non-printable characters"
                    }));
                }
            }
            out.push_str(seg);
        }
        Ok(())
    }

    fn read_line_break(&mut self) -> Result<(), ParseError> {
        match self.ch(self.pos) {
            b'\n' => self.pos += 1,
            b'\r' => {
                self.pos += 1;
                if self.ch(self.pos) == b'\n' {
                    self.pos += 1;
                }
            }
            _ => return Err(self.err("a line break is expected")),
        }
        self.line += 1;
        self.line_start = self.pos;
        self.first_tab_in_line = None;
        Ok(())
    }

    fn skip_separation_space(&mut self, allow_comments: bool) -> Result<usize, ParseError> {
        let mut breaks = 0;
        let mut c = self.ch(self.pos);
        while c != 0 {
            while is_ws(c) {
                if c == b'\t' && self.first_tab_in_line.is_none() {
                    self.first_tab_in_line = Some(self.pos);
                }
                self.pos += 1;
                c = self.ch(self.pos);
            }
            if allow_comments && c == b'#' {
                loop {
                    self.pos += 1;
                    c = self.ch(self.pos);
                    if is_eol(c) || c == 0 {
                        break;
                    }
                }
            }
            if is_eol(c) {
                self.read_line_break()?;
                c = self.ch(self.pos);
                breaks += 1;
                self.line_indent = 0;
                while c == b' ' {
                    self.line_indent += 1;
                    self.pos += 1;
                    c = self.ch(self.pos);
                }
            } else {
                break;
            }
        }
        Ok(breaks)
    }

    fn test_document_separator(&self) -> bool {
        let p = self.pos;
        let c = self.ch(p);
        if (c == b'-' || c == b'.') && c == self.ch(p + 1) && c == self.ch(p + 2) {
            let n = self.ch(p + 3);
            return n == 0 || is_ws_or_eol(n);
        }
        false
    }

    fn read_plain_scalar(
        &mut self,
        node_indent: isize,
        within_flow: bool,
    ) -> Result<bool, ParseError> {
        let mut c = self.ch(self.pos);
        if is_ws_or_eol(c)
            || is_flow_indicator(c)
            || matches!(
                c,
                b'#' | b'&' | b'*' | b'!' | b'|' | b'>' | b'\'' | b'"' | b'%' | b'@' | b'`'
            )
        {
            return Ok(false);
        }
        if c == b'?' || c == b'-' {
            let f = self.ch(self.pos + 1);
            if is_ws_or_eol(f) || within_flow && is_flow_indicator(f) {
                return Ok(false);
            }
        }
        let mut out = String::new();
        let mut cap_start = self.pos;
        let mut cap_end = self.pos;
        let mut pending = false;
        // js-yaml's `_line`, `_lineStart`, `_lineIndent`: set at each line
        // break before they are read
        #[allow(unused_assignments)]
        let (mut l_line, mut l_line_start, mut l_line_indent) =
            (self.line, self.line_start, self.line_indent);
        while c != 0 {
            if c == b':' {
                let f = self.ch(self.pos + 1);
                if is_ws_or_eol(f) || within_flow && is_flow_indicator(f) {
                    break;
                }
            } else if c == b'#' {
                let p = self.ch(self.pos.wrapping_sub(1));
                if is_ws_or_eol(p) {
                    break;
                }
            } else if self.pos == self.line_start && self.test_document_separator()
                || within_flow && is_flow_indicator(c)
            {
                break;
            } else if is_eol(c) {
                l_line = self.line;
                l_line_start = self.line_start;
                l_line_indent = self.line_indent;
                self.skip_separation_space(false)?;
                if self.line_indent >= node_indent {
                    pending = true;
                    c = self.ch(self.pos);
                    continue;
                } else {
                    self.pos = cap_end;
                    self.line = l_line;
                    self.line_start = l_line_start;
                    self.line_indent = l_line_indent;
                    break;
                }
            }
            if pending {
                self.capture(&mut out, cap_start, cap_end, false)?;
                fold(&mut out, self.line - l_line);
                cap_start = self.pos;
                cap_end = self.pos;
                pending = false;
            }
            if !is_ws(c) {
                cap_end = self.pos + 1;
            }
            self.pos += 1;
            c = self.ch(self.pos);
        }
        // a multi-byte character may end the capture: extend to its boundary
        while !self.input.is_char_boundary(cap_end) {
            cap_end += 1;
        }
        self.capture(&mut out, cap_start, cap_end, false)?;
        if !out.is_empty() {
            self.result = Yaml::Str(out);
            return Ok(true);
        }
        Ok(false)
    }

    fn read_single_quoted(&mut self, node_indent: isize) -> Result<bool, ParseError> {
        if self.ch(self.pos) != b'\'' {
            return Ok(false);
        }
        let _ = node_indent;
        let mut out = String::new();
        self.pos += 1;
        let mut cap_start = self.pos;
        let mut cap_end = self.pos;
        loop {
            let c = self.ch(self.pos);
            if c == 0 {
                break;
            }
            if c == b'\'' {
                self.capture(&mut out, cap_start, self.pos, true)?;
                self.pos += 1;
                if self.ch(self.pos) == b'\'' {
                    cap_start = self.pos;
                    self.pos += 1;
                    cap_end = self.pos;
                } else {
                    self.result = Yaml::Str(out);
                    return Ok(true);
                }
            } else if is_eol(c) {
                self.capture(&mut out, cap_start, cap_end, true)?;
                let n = self.skip_separation_space(false)?;
                fold(&mut out, n);
                cap_start = self.pos;
                cap_end = self.pos;
            } else if self.pos == self.line_start && self.test_document_separator() {
                return Err(
                    self.err("unexpected end of the document within a single quoted scalar")
                );
            } else {
                self.pos += 1;
                if !(self.flavor == Flavor::Berry && is_ws(c)) {
                    cap_end = self.pos;
                }
            }
        }
        Err(self.err("unexpected end of the stream within a single quoted scalar"))
    }

    fn read_double_quoted(&mut self, node_indent: isize) -> Result<bool, ParseError> {
        if self.ch(self.pos) != b'"' {
            return Ok(false);
        }
        let _ = node_indent;
        let mut out = String::new();
        self.pos += 1;
        let mut cap_start = self.pos;
        let mut cap_end = self.pos;
        loop {
            let c = self.ch(self.pos);
            if c == 0 {
                break;
            }
            if c == b'"' {
                self.capture(&mut out, cap_start, self.pos, true)?;
                self.pos += 1;
                self.result = Yaml::Str(out);
                return Ok(true);
            } else if c == b'\\' {
                self.capture(&mut out, cap_start, self.pos, true)?;
                self.pos += 1;
                let c = self.ch(self.pos);
                if is_eol(c) {
                    self.skip_separation_space(false)?;
                } else if let Some(s) = simple_escape(c) {
                    out.push(s);
                    self.pos += 1;
                } else if let Some(len) = match c {
                    b'x' => Some(2),
                    b'u' => Some(4),
                    b'U' => Some(8),
                    _ => None,
                } {
                    let mut v: u32 = 0;
                    for _ in 0..len {
                        self.pos += 1;
                        match from_hex(self.ch(self.pos)) {
                            Some(d) => v = (v << 4) + d,
                            None => return Err(self.err("expected hexadecimal character")),
                        }
                    }
                    match char::from_u32(v) {
                        Some(ch) => out.push(ch),
                        None => {
                            return Err(not_supported(
                                self.pos,
                                "escapes of surrogates or past U+10FFFF",
                            ));
                        }
                    }
                    self.pos += 1;
                } else {
                    return Err(self.err("unknown escape sequence"));
                }
                cap_start = self.pos;
                cap_end = self.pos;
            } else if is_eol(c) {
                self.capture(&mut out, cap_start, cap_end, true)?;
                let n = self.skip_separation_space(false)?;
                fold(&mut out, n);
                cap_start = self.pos;
                cap_end = self.pos;
            } else if self.pos == self.line_start && self.test_document_separator() {
                return Err(
                    self.err("unexpected end of the document within a double quoted scalar")
                );
            } else {
                self.pos += 1;
                if !(self.flavor == Flavor::Berry && is_ws(c)) {
                    cap_end = self.pos;
                }
            }
        }
        Err(self.err("unexpected end of the stream within a double quoted scalar"))
    }

    /// storeMappingPair: `key` as JavaScript's `String(keyNode)`, duplicates
    /// refused unless the flavor is json-mode.
    /// Add a pair to a mapping being read. `seen` holds the mapping's keys
    /// once it has more than a few, so that the duplicate check stays cheap.
    fn store_pair(
        &mut self,
        map: &mut Vec<(String, Yaml)>,
        seen: &mut BTreeSet<String>,
        key: Yaml,
        merge: bool,
        value: Yaml,
        key_pos: usize,
    ) -> Result<(), ParseError> {
        if merge {
            return Err(not_supported(key_pos, "YAML merge keys (<<)"));
        }
        let key = key_string(key).map_err(|m| ParseError {
            offset: Some(key_pos),
            message: String::from(m),
        })?;
        if key == "__proto__" {
            return Err(not_supported(key_pos, "__proto__ keys"));
        }
        const SMALL: usize = 16;
        let repeated = if map.len() < SMALL {
            map.iter().any(|(k, _)| *k == key)
        } else {
            if seen.is_empty() {
                seen.extend(map.iter().map(|(k, _)| k.clone()));
            }
            !seen.insert(key.clone())
        };
        if repeated {
            if self.flavor != Flavor::Berry {
                return Err(ParseError {
                    offset: Some(key_pos),
                    message: format!("duplicated mapping key {key:?}"),
                });
            }
            self.duplicates.push((self.path.clone(), key.clone()));
        }
        map.push((key, value));
        Ok(())
    }

    fn read_flow_collection(&mut self, node_indent: isize) -> Result<bool, ParseError> {
        let open = self.ch(self.pos);
        let (terminator, is_mapping) = match open {
            b'[' => (b']', false),
            b'{' => (b'}', true),
            _ => return Ok(false),
        };
        let mut map: Vec<(String, Yaml)> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut seq: Vec<Yaml> = Vec::new();
        let mut read_next = true;
        self.pos += 1;
        let mut c = self.ch(self.pos);
        while c != 0 {
            self.skip_separation_space(true)?;
            c = self.ch(self.pos);
            if c == terminator {
                self.pos += 1;
                self.result = if is_mapping {
                    Yaml::Map(map)
                } else {
                    Yaml::Seq(seq)
                };
                self.plain = false;
                self.merge = false;
                return Ok(true);
            } else if !read_next {
                return Err(self.err("missed comma between flow collection entries"));
            } else if c == b',' && self.v4() {
                return Err(self.err("expected the node content, but found ','"));
            }
            if c == b'?' && is_ws_or_eol(self.ch(self.pos + 1)) {
                return Err(not_supported(self.pos, "explicit mapping keys (?)"));
            }
            let line = self.line;
            let key_pos = self.pos;
            self.compose_node(node_indent, Ctx::FlowIn, false, true)?;
            let key = core::mem::replace(&mut self.result, Yaml::Null);
            let key_merge = self.merge;
            self.skip_separation_space(true)?;
            c = self.ch(self.pos);
            let mut is_pair = false;
            let mut value = Yaml::Null;
            if self.line == line && c == b':' {
                is_pair = true;
                self.pos += 1;
                self.skip_separation_space(true)?;
                self.path.push(key_string(key.clone()).unwrap_or_default());
                self.compose_node(node_indent, Ctx::FlowIn, false, true)?;
                self.path.pop();
                value = core::mem::replace(&mut self.result, Yaml::Null);
            }
            if is_mapping {
                self.store_pair(&mut map, &mut seen, key, key_merge, value, key_pos)?;
            } else if is_pair {
                let mut one = Vec::new();
                self.store_pair(
                    &mut one,
                    &mut BTreeSet::new(),
                    key,
                    key_merge,
                    value,
                    key_pos,
                )?;
                seq.push(Yaml::Map(one));
            } else {
                seq.push(key);
            }
            self.skip_separation_space(true)?;
            c = self.ch(self.pos);
            if c == b',' {
                read_next = true;
                self.pos += 1;
                c = self.ch(self.pos);
            } else {
                read_next = false;
            }
        }
        Err(self.err("unexpected end of the stream within a flow collection"))
    }

    fn read_block_scalar(&mut self, node_indent: isize) -> Result<bool, ParseError> {
        let mut c = self.ch(self.pos);
        let folding = match c {
            b'|' => false,
            b'>' => true,
            _ => return Ok(false),
        };
        let mut out = String::new();
        let mut chomping = CLIP;
        let mut did_read_content = false;
        let mut detected_indent = false;
        let mut text_indent = node_indent;
        let mut empty_lines = 0usize;
        let mut at_more_indented = false;
        while c != 0 {
            self.pos += 1;
            c = self.ch(self.pos);
            if c == b'+' || c == b'-' {
                if chomping == CLIP {
                    chomping = if c == b'+' { KEEP } else { STRIP };
                } else {
                    return Err(self.err("repeat of a chomping mode identifier"));
                }
            } else if c.is_ascii_digit() {
                let d = (c - b'0') as isize;
                if d == 0 {
                    return Err(self.err("bad explicit indentation width of a block scalar; it cannot be less than one"));
                } else if !detected_indent {
                    text_indent = node_indent + d - 1;
                    detected_indent = true;
                } else {
                    return Err(self.err("repeat of an indentation width identifier"));
                }
            } else {
                break;
            }
        }
        if is_ws(c) {
            loop {
                self.pos += 1;
                c = self.ch(self.pos);
                if !is_ws(c) {
                    break;
                }
            }
            if c == b'#' {
                loop {
                    self.pos += 1;
                    c = self.ch(self.pos);
                    if is_eol(c) || c == 0 {
                        break;
                    }
                }
            }
        }
        while c != 0 {
            self.read_line_break()?;
            self.line_indent = 0;
            c = self.ch(self.pos);
            while (!detected_indent || self.line_indent < text_indent) && c == b' ' {
                self.line_indent += 1;
                self.pos += 1;
                c = self.ch(self.pos);
            }
            if !detected_indent && self.line_indent > text_indent {
                text_indent = self.line_indent;
            }
            if is_eol(c) {
                empty_lines += 1;
                continue;
            }
            if self.line_indent < text_indent {
                if chomping == KEEP {
                    push_n(
                        &mut out,
                        '\n',
                        if did_read_content {
                            1 + empty_lines
                        } else {
                            empty_lines
                        },
                    );
                } else if chomping == CLIP && did_read_content {
                    out.push('\n');
                }
                break;
            }
            if folding {
                if is_ws(c) {
                    at_more_indented = true;
                    push_n(
                        &mut out,
                        '\n',
                        if did_read_content {
                            1 + empty_lines
                        } else {
                            empty_lines
                        },
                    );
                } else if at_more_indented {
                    at_more_indented = false;
                    push_n(&mut out, '\n', empty_lines + 1);
                } else if empty_lines == 0 {
                    if did_read_content {
                        out.push(' ');
                    }
                } else {
                    push_n(&mut out, '\n', empty_lines);
                }
            } else {
                push_n(
                    &mut out,
                    '\n',
                    if did_read_content {
                        1 + empty_lines
                    } else {
                        empty_lines
                    },
                );
            }
            did_read_content = true;
            detected_indent = true;
            empty_lines = 0;
            let start = self.pos;
            while !is_eol(c) && c != 0 {
                self.pos += 1;
                c = self.ch(self.pos);
            }
            self.capture(&mut out, start, self.pos, false)?;
        }
        self.result = Yaml::Str(out);
        Ok(true)
    }

    fn read_block_sequence(&mut self, node_indent: isize) -> Result<bool, ParseError> {
        if self.v4() && self.first_tab_in_line.is_some() {
            return Ok(false);
        }
        let mut items: Vec<Yaml> = Vec::new();
        let mut detected = false;
        let mut c = self.ch(self.pos);
        while c != 0 {
            if self.v4() {
                if let Some(t) = self.first_tab_in_line {
                    self.pos = t;
                    return Err(self.err("tab characters must not be used in indentation"));
                }
            }
            if c != b'-' || !is_ws_or_eol(self.ch(self.pos + 1)) {
                break;
            }
            detected = true;
            self.pos += 1;
            if self.skip_separation_space(true)? > 0 && self.line_indent <= node_indent {
                items.push(Yaml::Null);
                c = self.ch(self.pos);
                continue;
            }
            let line = self.line;
            self.compose_node(node_indent, Ctx::BlockIn, false, true)?;
            items.push(core::mem::replace(&mut self.result, Yaml::Null));
            self.skip_separation_space(true)?;
            c = self.ch(self.pos);
            if (self.line == line || self.line_indent > node_indent) && c != 0 {
                return Err(self.err("bad indentation of a sequence entry"));
            } else if self.line_indent < node_indent {
                break;
            }
        }
        if detected {
            self.result = Yaml::Seq(items);
            self.plain = false;
            self.merge = false;
            return Ok(true);
        }
        Ok(false)
    }

    fn read_block_mapping(
        &mut self,
        node_indent: isize,
        flow_indent: isize,
    ) -> Result<bool, ParseError> {
        if self.v4() && self.first_tab_in_line.is_some() {
            return Ok(false);
        }
        let mut map: Vec<(String, Yaml)> = Vec::new();
        let mut seen = BTreeSet::new();
        let mut detected = false;
        let mut allow_compact;
        let mut c = self.ch(self.pos);
        while c != 0 {
            if self.v4() {
                if let Some(t) = self.first_tab_in_line {
                    self.pos = t;
                    return Err(self.err("tab characters must not be used in indentation"));
                }
            }
            let following = self.ch(self.pos + 1);
            let line = self.line;
            if (c == b'?' || c == b':') && is_ws_or_eol(following) {
                if c == b'?' {
                    return Err(not_supported(self.pos, "explicit mapping keys (?)"));
                }
                return Err(self.err("incomplete explicit mapping pair; a key node is missed; or followed by a non-tabulated empty line"));
            }
            let key_pos = self.pos;
            if !self.compose_node(flow_indent, Ctx::FlowOut, false, true)? {
                break;
            }
            let key;
            let key_merge;
            if self.line == line {
                c = self.ch(self.pos);
                while is_ws(c) {
                    self.pos += 1;
                    c = self.ch(self.pos);
                }
                if c == b':' {
                    self.pos += 1;
                    c = self.ch(self.pos);
                    if !is_ws_or_eol(c) {
                        return Err(self.err("a whitespace character is expected after the key-value separator within a block mapping"));
                    }
                    detected = true;
                    allow_compact = false;
                    key = core::mem::replace(&mut self.result, Yaml::Null);
                    key_merge = self.merge;
                } else if detected {
                    return Err(
                        self.err("can not read an implicit mapping pair; a colon is missed")
                    );
                } else {
                    // a scalar or flow collection, not a mapping: keep it
                    return Ok(true);
                }
            } else if detected {
                return Err(self.err("can not read a block mapping entry; a multiline key may not be an implicit key"));
            } else {
                return Ok(true);
            }
            let mut value = Yaml::Null;
            if self.line == line || self.line_indent > node_indent {
                self.path.push(key_string(key.clone()).unwrap_or_default());
                if self.compose_node(node_indent, Ctx::BlockOut, true, allow_compact)? {
                    value = core::mem::replace(&mut self.result, Yaml::Null);
                }
                self.path.pop();
                self.store_pair(&mut map, &mut seen, key, key_merge, value, key_pos)?;
                self.skip_separation_space(true)?;
                c = self.ch(self.pos);
            } else {
                self.store_pair(&mut map, &mut seen, key, key_merge, value, key_pos)?;
            }
            // js-yaml 3 lets another entry follow on the same line
            if (self.v4() && self.line == line || self.line_indent > node_indent) && c != 0 {
                return Err(self.err("bad indentation of a mapping entry"));
            } else if self.line_indent < node_indent {
                break;
            }
        }
        if detected {
            self.result = Yaml::Map(map);
            self.plain = false;
            self.merge = false;
        }
        Ok(detected)
    }

    fn compose_node(
        &mut self,
        parent_indent: isize,
        ctx: Ctx,
        allow_to_seek: bool,
        allow_compact: bool,
    ) -> Result<bool, ParseError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(self.err("YAML nested deeper than 256 levels"));
        }
        self.result = Yaml::Null;
        self.plain = false;
        self.merge = false;
        let block = ctx == Ctx::BlockOut || ctx == Ctx::BlockIn;
        let allow_block_scalars = block;
        let mut allow_block_collections = block;
        let mut indent_status = 1;
        let mut at_new_line = false;
        let mut has_content = false;
        if allow_to_seek && self.skip_separation_space(true)? > 0 {
            at_new_line = true;
            indent_status = (self.line_indent - parent_indent).signum();
        }
        if indent_status == 1 {
            match self.ch(self.pos) {
                b'!' => return Err(not_supported(self.pos, "YAML tags")),
                b'&' => return Err(not_supported(self.pos, "YAML anchors")),
                _ => {}
            }
        }
        if allow_block_collections {
            allow_block_collections = at_new_line || allow_compact;
        }
        if indent_status == 1 || ctx == Ctx::BlockOut {
            let flow_indent = if ctx == Ctx::FlowIn || ctx == Ctx::FlowOut {
                parent_indent
            } else {
                parent_indent + 1
            };
            let block_indent = self.column();
            if indent_status == 1 {
                if allow_block_collections
                    && (self.read_block_sequence(block_indent)?
                        || self.read_block_mapping(block_indent, flow_indent)?)
                    || self.read_flow_collection(flow_indent)?
                {
                    has_content = true;
                } else if allow_block_scalars && self.read_block_scalar(flow_indent)?
                    || self.read_single_quoted(flow_indent)?
                    || self.read_double_quoted(flow_indent)?
                {
                    has_content = true;
                    self.plain = false;
                } else if self.ch(self.pos) == b'*' {
                    return Err(not_supported(self.pos, "YAML aliases"));
                } else if self.read_plain_scalar(flow_indent, ctx == Ctx::FlowIn)? {
                    has_content = true;
                    self.plain = true;
                    self.resolve_plain()?;
                }
            } else if indent_status == 0 {
                has_content = allow_block_collections && self.read_block_sequence(block_indent)?;
            }
        }
        self.depth -= 1;
        Ok(has_content)
    }

    /// The implicit types of the flavor's schema, applied to a plain scalar
    /// in `self.result`.
    fn resolve_plain(&mut self) -> Result<(), ParseError> {
        if self.flavor != Flavor::Pnpm {
            return Ok(());
        }
        if let Yaml::Str(s) = &self.result {
            if is_timestamp(s) {
                return Err(not_supported(self.pos, "YAML timestamps"));
            }
            if s == "<<" {
                self.merge = true;
                return Ok(());
            }
            self.result = resolve_core(s);
        }
        Ok(())
    }

    fn read_document(&mut self) -> Result<Yaml, ParseError> {
        self.skip_separation_space(true)?;
        if self.line_indent == 0 && self.ch(self.pos) == b'%' {
            return Err(not_supported(self.pos, "YAML directives"));
        }
        if self.line_indent == 0
            && self.ch(self.pos) == b'-'
            && self.ch(self.pos + 1) == b'-'
            && self.ch(self.pos + 2) == b'-'
        {
            self.pos += 3;
            self.skip_separation_space(true)?;
        }
        self.compose_node(self.line_indent - 1, Ctx::BlockOut, false, true)?;
        let doc = core::mem::replace(&mut self.result, Yaml::Null);
        self.skip_separation_space(true)?;
        if self.pos == self.line_start && self.test_document_separator() {
            if self.ch(self.pos) == b'.' {
                self.pos += 3;
                self.skip_separation_space(true)?;
            }
            return Ok(doc);
        }
        if self.pos < self.length.saturating_sub(1) {
            return Err(self.err("end of the stream or a document separator is expected"));
        }
        Ok(doc)
    }
}

fn fold(out: &mut String, count: usize) {
    if count == 1 {
        out.push(' ');
    } else if count > 1 {
        push_n(out, '\n', count - 1);
    }
}

fn push_n(out: &mut String, c: char, n: usize) {
    for _ in 0..n {
        out.push(c);
    }
}

fn simple_escape(c: u8) -> Option<char> {
    Some(match c {
        b'0' => '\0',
        b'a' => '\u{7}',
        b'b' => '\u{8}',
        b't' | b'\t' => '\t',
        b'n' => '\n',
        b'v' => '\u{b}',
        b'f' => '\u{c}',
        b'r' => '\r',
        b'e' => '\u{1b}',
        b' ' => ' ',
        b'"' => '"',
        b'/' => '/',
        b'\\' => '\\',
        b'N' => '\u{85}',
        b'_' => '\u{a0}',
        b'L' => '\u{2028}',
        b'P' => '\u{2029}',
        _ => return None,
    })
}

/// JavaScript's `String(keyNode)` as js-yaml's storeMappingPair computes it.
fn key_string(k: Yaml) -> Result<String, &'static str> {
    Ok(match k {
        Yaml::Null => String::from("null"),
        Yaml::Seq(items) => {
            let mut out = String::new();
            for (i, it) in items.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                match it {
                    Yaml::Seq(_) => return Err("nested arrays are not supported inside keys"),
                    Yaml::Map(_) => out.push_str("[object Object]"),
                    Yaml::Null => {}
                    other => out.push_str(&other.text().unwrap_or_default()),
                }
            }
            out
        }
        Yaml::Map(_) => String::from("[object Object]"),
        other => other.text().unwrap_or_default(),
    })
}

/// js-yaml 4's core implicit types: null, bool, int, float.
pub(crate) fn resolve_core(raw: &str) -> Yaml {
    match raw {
        "~" | "null" | "Null" | "NULL" => return Yaml::Null,
        "true" | "True" | "TRUE" => return Yaml::Bool(true),
        "false" | "False" | "FALSE" => return Yaml::Bool(false),
        _ => {}
    }
    if let Some(n) = yaml_int(raw) {
        return Yaml::Num(n);
    }
    if let Some(n) = yaml_float(raw) {
        return Yaml::Num(n);
    }
    Yaml::Str(raw.to_string())
}

/// resolveYamlInteger + constructYamlInteger.
fn yaml_int(data: &str) -> Option<String> {
    let d = data.as_bytes();
    let max = d.len();
    if max == 0 {
        return None;
    }
    let mut i = 0;
    let mut c = d[0];
    if c == b'-' || c == b'+' {
        i += 1;
        c = d.get(i).copied().unwrap_or(0);
    }
    let digits = |from: usize, ok: fn(u8) -> bool| -> bool {
        let mut has = false;
        let mut last = 0u8;
        for &ch in &d[from..] {
            last = ch;
            if ch == b'_' {
                continue;
            }
            if !ok(ch) {
                return false;
            }
            has = true;
        }
        has && last != b'_'
    };
    let mut radix = 10;
    if c == b'0' {
        if i + 1 == max {
            return Some(String::from("0"));
        }
        i += 1;
        c = d[i];
        match c {
            b'b' if digits(i + 1, |x| x == b'0' || x == b'1') => radix = 2,
            b'x' if digits(i + 1, |x| x.is_ascii_hexdigit()) => radix = 16,
            b'o' if digits(i + 1, |x| (b'0'..=b'7').contains(&x)) => radix = 8,
            b'b' | b'x' | b'o' => return None,
            _ => {}
        }
    }
    if radix == 10 && (c == b'_' || !digits(i, |x| x.is_ascii_digit())) {
        return None;
    }
    // construct
    let neg = d[0] == b'-';
    let clean: String = data.chars().filter(|c| *c != '_').collect();
    let body = clean.trim_start_matches(['-', '+']);
    let body = if clean.starts_with(['-', '+']) {
        &clean[1..]
    } else {
        body
    };
    let v: f64 = if body == "0" {
        0.0
    } else if radix != 10 {
        parse_radix(&body[2..], radix)
    } else {
        body.parse::<f64>().ok()?
    };
    Some(js_number(if neg { -v } else { v }))
}

/// JavaScript parseInt for radix 2, 8 or 16 digits (correctly rounded).
fn parse_radix(s: &str, radix: u32) -> f64 {
    let mut exact: u128 = 0;
    let mut overflow = false;
    let mut approx = 0f64;
    for c in s.chars() {
        let d = c.to_digit(radix).unwrap_or(0);
        if !overflow {
            match exact
                .checked_mul(radix as u128)
                .and_then(|v| v.checked_add(d as u128))
            {
                Some(v) => exact = v,
                None => {
                    overflow = true;
                    approx = exact as f64;
                }
            }
        }
        if overflow {
            approx = approx * radix as f64 + d as f64;
        }
    }
    if overflow { approx } else { exact as f64 }
}

/// resolveYamlFloat + constructYamlFloat.
fn yaml_float(data: &str) -> Option<String> {
    let b = data.as_bytes();
    if b.last() == Some(&b'_') {
        return None;
    }
    let signed = b.first().is_some_and(|c| *c == b'-' || *c == b'+');
    let unsigned = if signed { &data[1..] } else { data };
    let special_inf = matches!(unsigned, ".inf" | ".Inf" | ".INF");
    let special_nan = !signed && matches!(data, ".nan" | ".NaN" | ".NAN");
    if !special_inf && !special_nan && !float_shape(b) {
        return None;
    }
    let value = data.replace('_', "").to_ascii_lowercase();
    let sign = if value.starts_with('-') { -1.0 } else { 1.0 };
    let value = value.strip_prefix(['+', '-']).unwrap_or(&value);
    if value == ".inf" {
        return Some(js_number(sign * f64::INFINITY));
    }
    if value == ".nan" {
        return Some(String::from("NaN"));
    }
    let v = parse_float_prefix(value)?;
    Some(js_number(sign * v))
}

/// js-yaml's YAML_DATE_REGEXP or YAML_TIMESTAMP_REGEXP.
fn is_timestamp(raw: &str) -> bool {
    let b = raw.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize, min: usize, max: usize| -> bool {
        let s = *i;
        while *i < b.len() && *i - s < max && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - s >= min
    };
    let lit = |i: &mut usize, c: u8| -> bool {
        if b.get(*i) == Some(&c) {
            *i += 1;
            true
        } else {
            false
        }
    };
    if !(digits(&mut i, 4, 4)
        && lit(&mut i, b'-')
        && digits(&mut i, 1, 2)
        && lit(&mut i, b'-')
        && digits(&mut i, 1, 2))
    {
        return false;
    }
    if i == b.len() {
        // a date alone needs two-digit month and day
        return b.len() == 10;
    }
    // time part
    if lit(&mut i, b'T') || lit(&mut i, b't') {
    } else {
        let s = i;
        while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        if i == s {
            return false;
        }
    }
    if !(digits(&mut i, 1, 2)
        && lit(&mut i, b':')
        && digits(&mut i, 2, 2)
        && lit(&mut i, b':')
        && digits(&mut i, 2, 2))
    {
        return false;
    }
    if lit(&mut i, b'.') {
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
    }
    if i == b.len() {
        return true;
    }
    while i < b.len() && (b[i] == b' ' || b[i] == b'\t') {
        i += 1;
    }
    if lit(&mut i, b'Z') {
        return i == b.len();
    }
    if !(lit(&mut i, b'-') || lit(&mut i, b'+')) || !digits(&mut i, 1, 2) {
        return false;
    }
    if lit(&mut i, b':') && !digits(&mut i, 2, 2) {
        return false;
    }
    i == b.len()
}

/// The finite-number alternatives of js-yaml's YAML_FLOAT_PATTERN.
fn float_shape(b: &[u8]) -> bool {
    let mut i = 0;
    let n = b.len();
    let exp = |mut i: usize| -> bool {
        if i == n {
            return true;
        }
        if b[i] != b'e' && b[i] != b'E' {
            return false;
        }
        i += 1;
        if i < n && (b[i] == b'-' || b[i] == b'+') {
            i += 1;
        }
        i < n && b[i..].iter().all(|c| c.is_ascii_digit())
    };
    if i < n && b[i] == b'.' {
        // \.[0-9_]+ (exp)?   (no sign allowed in this branch)
        i += 1;
        let s = i;
        while i < n && (b[i].is_ascii_digit() || b[i] == b'_') {
            i += 1;
        }
        return i > s && exp(i);
    }
    if i < n && (b[i] == b'-' || b[i] == b'+') {
        i += 1;
    }
    if i >= n || !b[i].is_ascii_digit() {
        return false;
    }
    while i < n && (b[i].is_ascii_digit() || b[i] == b'_') {
        i += 1;
    }
    if i < n && b[i] == b'.' {
        i += 1;
        while i < n && (b[i].is_ascii_digit() || b[i] == b'_') {
            i += 1;
        }
    }
    exp(i)
}

/// JavaScript `parseFloat` on an already validated float text.
fn parse_float_prefix(s: &str) -> Option<f64> {
    let t = if s.starts_with('.') {
        format!("0{s}")
    } else {
        s.to_string()
    };
    let t = if t.ends_with('.') { format!("{t}0") } else { t };
    let t = t.replace(".e", ".0e");
    t.parse::<f64>().ok()
}

/// JavaScript's `Number.prototype.toString()` for a finite or infinite value.
pub(crate) fn js_number(v: f64) -> String {
    if v.is_nan() {
        return String::from("NaN");
    }
    if v.is_infinite() {
        return String::from(if v > 0.0 { "Infinity" } else { "-Infinity" });
    }
    if v == 0.0 {
        return String::from("0");
    }
    // shortest round-trip digits and decimal exponent
    let e = format!("{:e}", v.abs());
    let (mant, exp) = e.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    let digits: String = mant.chars().filter(|c| c.is_ascii_digit()).collect();
    let k = digits.len() as i32;
    let n = exp + 1; // position of the decimal point
    let mut out = String::new();
    if v < 0.0 {
        out.push('-');
    }
    if k <= n && n <= 21 {
        out.push_str(&digits);
        for _ in 0..(n - k) {
            out.push('0');
        }
    } else if 0 < n && n <= 21 {
        out.push_str(&digits[..n as usize]);
        out.push('.');
        out.push_str(&digits[n as usize..]);
    } else if -6 < n && n <= 0 {
        out.push_str("0.");
        for _ in 0..(-n) {
            out.push('0');
        }
        out.push_str(&digits);
    } else {
        out.push_str(&digits[..1]);
        if k > 1 {
            out.push('.');
            out.push_str(&digits[1..]);
        }
        out.push('e');
        out.push(if n > 0 { '+' } else { '-' });
        out.push_str(&format!("{}", (n - 1).abs()));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORE: Flavor = Flavor::Pnpm;
    const FAILSAFE: Flavor = Flavor::Berry;

    fn p(s: &str) -> Yaml {
        parse(s, CORE).unwrap_or_else(|e| panic!("{s:?}: {e}")).root
    }

    #[test]
    fn numbers_print_like_javascript() {
        for (v, s) in [
            (5.4, "5.4"),
            (1.0, "1"),
            (1e21, "1e+21"),
            (1e20, "100000000000000000000"),
            (1.5e-7, "1.5e-7"),
            (0.000001, "0.000001"),
            (-2.5, "-2.5"),
            (123456789012345680000.0, "123456789012345680000"),
        ] {
            assert_eq!(js_number(v), s);
        }
        assert_eq!(resolve_core("1.10"), Yaml::Num("1.1".into()));
        assert_eq!(resolve_core("010"), Yaml::Num("10".into()));
        assert_eq!(resolve_core("0x1F"), Yaml::Num("31".into()));
        assert_eq!(resolve_core("1_000"), Yaml::Num("1000".into()));
        assert_eq!(resolve_core("1.2.3"), Yaml::Str("1.2.3".into()));
        assert_eq!(resolve_core("6.0"), Yaml::Num("6".into()));
        assert_eq!(resolve_core(".5"), Yaml::Num("0.5".into()));
        assert_eq!(resolve_core("1e3"), Yaml::Num("1000".into()));
        assert_eq!(resolve_core("-.inf"), Yaml::Num("-Infinity".into()));
        assert_eq!(resolve_core("~"), Yaml::Null);
        assert_eq!(resolve_core("True"), Yaml::Bool(true));
        assert_eq!(resolve_core("yes"), Yaml::Str("yes".into()));
    }

    #[test]
    fn pnpm_shapes() {
        let y = p(
            "lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    dependencies:\n      debug:\n        specifier: ^4.3.4\n        version: 4.4.3(supports-color@7.2.0)\n\npackages:\n\n  '@esbuild/aix-ppc64@0.20.2':\n    resolution: {integrity: sha512-D+E==, tarball: https://r.example/x.tgz}\n    cpu: [ppc64]\n    engines: {node: '>=12'}\n\n  is-number@7.0.0: {}\n",
        );
        assert_eq!(y.get("lockfileVersion"), Some(&Yaml::Str("9.0".into())));
        let imp = y.get("importers").unwrap().get(".").unwrap();
        let d = imp.get("dependencies").unwrap().get("debug").unwrap();
        assert_eq!(
            d.get("version").unwrap().str(),
            Some("4.4.3(supports-color@7.2.0)")
        );
        let pk = y
            .get("packages")
            .unwrap()
            .get("@esbuild/aix-ppc64@0.20.2")
            .unwrap();
        let r = pk.get("resolution").unwrap();
        assert_eq!(r.get("integrity").unwrap().str(), Some("sha512-D+E=="));
        assert_eq!(
            r.get("tarball").unwrap().str(),
            Some("https://r.example/x.tgz")
        );
        assert_eq!(
            pk.get("cpu"),
            Some(&Yaml::Seq(alloc::vec![Yaml::Str("ppc64".into())]))
        );
        assert_eq!(
            y.get("packages").unwrap().get("is-number@7.0.0"),
            Some(&Yaml::Map(alloc::vec![]))
        );
        assert_eq!(
            p("lockfileVersion: 5.4\n").get("lockfileVersion"),
            Some(&Yaml::Num("5.4".into()))
        );
    }

    #[test]
    fn berry_shapes() {
        let src = "# comment\n__metadata:\n  version: 10\n  cacheKey: 10c0\n\n\"ms@npm:2.1.3, ms@npm:^2.1.3\":\n  version: 2.1.3\n  resolution: \"ms@npm:2.1.3\"\n  conditions: os=aix & cpu=ppc64\n  dependenciesMeta:\n    \"@esbuild/aix-ppc64\":\n      optional: true\n";
        let y = parse(src, FAILSAFE).unwrap().root;
        assert_eq!(
            y.get("__metadata").unwrap().get("version").unwrap().str(),
            Some("10")
        );
        let e = y.get("ms@npm:2.1.3, ms@npm:^2.1.3").unwrap();
        assert_eq!(
            e.get("conditions").unwrap().str(),
            Some("os=aix & cpu=ppc64")
        );
        let m = e
            .get("dependenciesMeta")
            .unwrap()
            .get("@esbuild/aix-ppc64")
            .unwrap();
        assert_eq!(m.get("optional").unwrap().str(), Some("true"));
    }

    #[test]
    fn duplicates() {
        let d = parse("a:\n  b: 1\n  b: 2\n", FAILSAFE).unwrap();
        assert_eq!(d.root.get("a").unwrap().get("b").unwrap().str(), Some("2"));
        assert_eq!(
            d.duplicates,
            alloc::vec![(alloc::vec![String::from("a")], String::from("b"))]
        );
        let e = parse("a: 1\na: 2\n", CORE).unwrap_err();
        assert!(e.message.contains("duplicated mapping key"), "{e}");
        // keys compare after resolution, as js-yaml's String(key)
        assert!(parse("1.0: a\n1: b\n", CORE).is_err());
    }

    #[test]
    fn scalars_and_blocks() {
        assert_eq!(p("a: 'it''s'\n").get("a").unwrap().str(), Some("it's"));
        assert_eq!(
            p("a: \"x\\u0041\\ty\"\n").get("a").unwrap().str(),
            Some("xA\ty")
        );
        assert_eq!(
            p("a: \"one\n  two\"\n").get("a").unwrap().str(),
            Some("one two")
        );
        assert_eq!(p("a: plain # c\n").get("a").unwrap().str(), Some("plain"));
        assert_eq!(
            p("a: one\n  two\nb: 1\n").get("a").unwrap().str(),
            Some("one two")
        );
        assert_eq!(
            p("a: |-\n  l1\n  l2\nb: x\n").get("a").unwrap().str(),
            Some("l1\nl2")
        );
        assert_eq!(
            p("a: |\n  l1\n\n  l2\n").get("a").unwrap().str(),
            Some("l1\n\nl2\n")
        );
        assert_eq!(
            p("a: >\n  l1\n  l2\n\n  l3\n").get("a").unwrap().str(),
            Some("l1 l2\nl3\n")
        );
        assert_eq!(
            p("a:\n- x\n- y\nb: z\n").get("a"),
            Some(&Yaml::Seq(alloc::vec![
                Yaml::Str("x".into()),
                Yaml::Str("y".into())
            ]))
        );
        assert_eq!(
            p("a:\n  - k: v\n    j: w\n").get("a"),
            Some(&Yaml::Seq(alloc::vec![Yaml::Map(alloc::vec![
                (String::from("k"), Yaml::Str("v".into())),
                (String::from("j"), Yaml::Str("w".into()))
            ])]))
        );
        assert_eq!(
            p("a: {x: [1, 2],\n  y: 'z'}\n")
                .get("a")
                .unwrap()
                .get("y")
                .unwrap()
                .str(),
            Some("z")
        );
        assert_eq!(p("---\na: 1\n...\n").get("a"), Some(&Yaml::Num("1".into())));
        assert_eq!(p("a:\nb: 1\n").get("a"), Some(&Yaml::Null));
        assert_eq!(
            p("local-dir@file:local:\n  x: 1\n")
                .get("local-dir@file:local")
                .unwrap()
                .get("x"),
            Some(&Yaml::Num("1".into()))
        );
        assert_eq!(p(""), Yaml::Null);
    }

    #[test]
    fn refusals() {
        for bad in [
            "a: &x 1\n",
            "a: *x\n",
            "a: !!str 1\n",
            "%YAML 1.2\n---\na: 1\n",
            "a: 1\n---\nb: 2\n",
            "a: b: c\n",
            "a:\n\tb: 1\n",
            "a: 'open\n",
            "a: [1, 2\n",
            "? a\n: b\n",
            "a: 1\n  b: 2\n",
        ] {
            assert!(parse(bad, CORE).is_err(), "{bad:?} should be refused");
        }
    }

    #[test]
    fn deep_nesting_is_an_error() {
        let mut s = String::new();
        for _ in 0..300 {
            s.push('[');
        }
        assert!(parse(&s, CORE).is_err());
    }
}

/// The differential corpus from research/lockdiff/yaml-corpus.js: every
/// document read here exactly as pnpm's js-yaml 4, yarn 1's js-yaml 3
/// FAILSAFE fallback and Yarn Berry's parseSyml read it, or refused.
/// `LOCKDIFF_YAML_CORPUS=<file.jsonl>` checks another corpus as well.
#[cfg(test)]
mod corpus {
    extern crate std;
    use super::*;
    use crate::json;
    use std::println;

    fn esc(s: &str, out: &mut String) {
        out.push('"');
        for c in s.chars() {
            match c {
                '"' => out.push_str("\\\""),
                '\\' => out.push_str("\\\\"),
                '\n' => out.push_str("\\n"),
                '\r' => out.push_str("\\r"),
                '\t' => out.push_str("\\t"),
                '\u{8}' => out.push_str("\\b"),
                '\u{c}' => out.push_str("\\f"),
                c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
                c => out.push(c),
            }
        }
        out.push('"');
    }

    fn canon(y: &Yaml, out: &mut String) {
        match y {
            Yaml::Null => out.push('~'),
            Yaml::Bool(b) => out.push(if *b { 'T' } else { 'F' }),
            Yaml::Num(n) => {
                out.push('#');
                out.push_str(n);
            }
            Yaml::Str(s) => esc(s, out),
            Yaml::Seq(items) => {
                out.push('[');
                for (i, v) in items.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    canon(v, out);
                }
                out.push(']');
            }
            Yaml::Map(_) => {
                let mut e = y.entries();
                // JavaScript sorts strings by UTF-16 code units
                e.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
                out.push('{');
                for (i, (k, v)) in e.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    esc(k, out);
                    out.push(':');
                    canon(v, out);
                }
                out.push('}');
            }
        }
    }

    fn ours(src: &str, mode: &str) -> Result<String, String> {
        let opts = match mode {
            "core" => Flavor::Pnpm,
            "failsafe" => Flavor::Yarn1,
            _ => Flavor::Berry,
        };
        let doc = parse(src, opts).map_err(|e| e.message)?;
        let mut root = doc.root;
        if mode == "syml" {
            // parseSyml: an empty document is {}, anything but a mapping an error
            match root {
                Yaml::Null => root = Yaml::Map(Vec::new()),
                Yaml::Map(_) => {}
                _ => return Err(String::from("not a mapping")),
            }
        }
        let mut out = String::new();
        canon(&root, &mut out);
        Ok(out)
    }

    /// (documents, refusals, failures)
    fn check(corpus: &str) -> (usize, usize, Vec<String>) {
        let (mut n, mut refused, mut fails) = (0, 0, Vec::new());
        for line in corpus.lines().filter(|l| !l.is_empty()) {
            let v = json::parse(line.as_bytes()).expect("corpus line");
            let src = json::string(json::get(&v, "src")).unwrap();
            n += 1;
            for mode in ["core", "failsafe", "syml"] {
                let want = json::string(json::get(&v, mode)).unwrap();
                let got = ours(&src, mode);
                let ok = match (&got, want.as_str()) {
                    (Err(_), "!error" | "!unmodelled") => true,
                    (Ok(g), w) => g == w,
                    (Err(e), _) if e.contains("not supported") => {
                        refused += 1;
                        true
                    }
                    (Err(_), _) => false,
                };
                if !ok {
                    fails.push(format!(
                        "{mode}: {src:?}\n  js-yaml: {want}\n  lockdiff: {got:?}"
                    ));
                }
            }
        }
        (n, refused, fails)
    }

    #[test]
    fn js_yaml_corpus() {
        let mut corpora = alloc::vec![(
            String::from("yaml corpus"),
            String::from(include_str!("../../tests/data/yaml/corpus.jsonl"))
        )];
        if let Ok(p) = std::env::var("LOCKDIFF_YAML_CORPUS") {
            corpora.push((p.clone(), std::fs::read_to_string(&p).unwrap()));
        }
        for (name, c) in corpora {
            let (n, refused, fails) = check(&c);
            println!(
                "{name}: {n} documents x 3 readers, {refused} refusals, {} mismatches",
                fails.len()
            );
            for f in fails.iter().take(15) {
                println!("{f}");
            }
            assert!(
                fails.is_empty(),
                "{} mismatches with js-yaml in {name}",
                fails.len()
            );
        }
    }
}
