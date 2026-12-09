//! A YAML reader for workflow files: the subset GitHub Actions workflows use
//! (block and flow collections, the three scalar styles, block scalars,
//! anchors and aliases, comments), typed the way GitHub's workflow reader
//! types plain scalars (YAML 1.2 core schema, see [`resolve_plain`]).
//!
//! It is not a general YAML parser. Anything outside the subset (complex
//! keys, several documents, unknown tags, tabs as indentation) is an error
//! rather than a guess, so a result is either what GitHub reads or a refusal.

use alloc::boxed::Box;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::value::{utf8_len, Value};

/// A node with the 1-based line and column where it starts.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub line: u32,
    pub col: u32,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Null,
    Bool(bool),
    /// The number and, for a plain scalar, the text it was written as
    /// (`3.10` reads as 3.1; the text lets callers say so).
    Number(f64, Option<String>),
    String(String),
    Seq(Vec<Node>),
    Map(Vec<Entry>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub key: String,
    pub key_line: u32,
    pub value: Node,
}

impl Node {
    pub fn to_value(&self) -> Value {
        match &self.kind {
            Kind::Null => Value::Null,
            Kind::Bool(b) => Value::Bool(*b),
            Kind::Number(n, _) => Value::Number(*n),
            Kind::String(s) => Value::String(s.clone()),
            Kind::Seq(items) => Value::Array(items.iter().map(Node::to_value).collect()),
            Kind::Map(entries) => Value::Object(entries.iter().map(|e| (e.key.clone(), e.value.to_value())).collect()),
        }
    }

    /// The entry under `key` (ASCII case-insensitive, as GitHub reads
    /// workflow keys such as `strategy` and `matrix` case-sensitively but
    /// matrix variables case-insensitively; callers choose).
    pub fn get(&self, key: &str) -> Option<&Node> {
        match &self.kind {
            Kind::Map(entries) => entries.iter().find(|e| e.key == key).map(|e| &e.value),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match &self.kind {
            Kind::String(s) => Some(s),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct YamlError {
    pub line: u32,
    pub col: u32,
    pub message: String,
}

impl core::fmt::Display for YamlError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "line {} column {}: {}", self.line, self.col, self.message)
    }
}

/// Upper bound on nodes produced by alias expansion (billion-laughs guard).
const ALIAS_BUDGET: usize = 1_000_000;
const MAX_DEPTH: u32 = 256;

/// Parse a workflow file into a node tree.
pub fn parse(text: &str) -> Result<Node, YamlError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut p = Parser {
        s: text.as_bytes(),
        pos: 0,
        line_starts: core::iter::once(0).chain(text.bytes().enumerate().filter(|&(_, b)| b == b'\n').map(|(i, _)| i + 1)).collect(),
        anchors: Vec::new(),
        budget: ALIAS_BUDGET,
        depth: 0,
    };
    p.document()
}

struct Parser<'a> {
    s: &'a [u8],
    pos: usize,
    line_starts: Vec<usize>,
    anchors: Vec<(String, Node)>,
    budget: usize,
    depth: u32,
}

/// Properties written before a node: `&anchor` and `!tag`.
#[derive(Default)]
struct Props {
    anchor: Option<String>,
    tag: Option<String>,
}

impl Parser<'_> {
    // ---- positions -------------------------------------------------------

    fn line_index(&self, pos: usize) -> usize {
        match self.line_starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i - 1,
        }
    }
    fn line_col(&self, pos: usize) -> (u32, u32) {
        let li = self.line_index(pos);
        let start = self.line_starts[li];
        let col = core::str::from_utf8(&self.s[start..pos.min(self.s.len())]).map(|t| t.chars().count()).unwrap_or(pos - start);
        (li as u32 + 1, col as u32 + 1)
    }
    /// 0-based byte column; indentation is ASCII spaces so bytes == chars there.
    fn col(&self, pos: usize) -> usize {
        pos - self.line_starts[self.line_index(pos)]
    }
    fn err<T>(&self, pos: usize, msg: impl Into<String>) -> Result<T, YamlError> {
        let (line, col) = self.line_col(pos);
        Err(YamlError { line, col, message: msg.into() })
    }
    fn node(&self, pos: usize, kind: Kind) -> Node {
        let (line, col) = self.line_col(pos);
        Node { line, col, kind }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.pos).copied()
    }
    fn peek_at(&self, i: usize) -> Option<u8> {
        self.s.get(i).copied()
    }
    fn at_eol(&self) -> bool {
        matches!(self.peek(), None | Some(b'\n') | Some(b'\r'))
    }
    fn is_ws_or_end(&self, i: usize) -> bool {
        matches!(self.peek_at(i), None | Some(b' ' | b'\t' | b'\n' | b'\r'))
    }
    fn skip_inline_space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t')) {
            self.pos += 1;
        }
    }
    /// After a value: optional spaces and a comment, then end of line.
    fn end_of_line(&mut self) -> Result<(), YamlError> {
        let before = self.pos;
        self.skip_inline_space();
        if self.peek() == Some(b'#') {
            if self.pos == before && before > 0 && !matches!(self.peek_at(before - 1), Some(b' ' | b'\t')) {
                return self.err(self.pos, "a comment needs a space before '#'");
            }
            while !self.at_eol() {
                self.pos += 1;
            }
        }
        if !self.at_eol() {
            return self.err(self.pos, "unexpected text after the value");
        }
        Ok(())
    }
    /// Move to the first content character of the next non-blank,
    /// non-comment line. Returns its column, or None at the end of the
    /// document. `self.pos` must be at an end of line (or line start).
    fn next_content(&mut self) -> Result<Option<usize>, YamlError> {
        loop {
            // to start of next line if we are at EOL
            match self.peek() {
                None => return Ok(None),
                Some(b'\r') => {
                    self.pos += 1;
                    if self.peek() == Some(b'\n') {
                        self.pos += 1;
                    }
                }
                Some(b'\n') => self.pos += 1,
                _ => {}
            }
            let line_start = self.pos;
            while self.peek() == Some(b' ') {
                self.pos += 1;
            }
            match self.peek() {
                None => return Ok(None),
                Some(b'\n' | b'\r') => continue,
                Some(b'#') => {
                    while !self.at_eol() {
                        self.pos += 1;
                    }
                    continue;
                }
                Some(b'\t') => {
                    // a tab after indentation spaces: allowed only if the
                    // rest of the line is blank or a comment
                    let save = self.pos;
                    self.skip_inline_space();
                    if self.at_eol() || self.peek() == Some(b'#') {
                        while !self.at_eol() {
                            self.pos += 1;
                        }
                        continue;
                    }
                    return self.err(save, "tabs are not allowed as indentation");
                }
                _ => {}
            }
            if self.pos == line_start && (self.s[self.pos..].starts_with(b"---") || self.s[self.pos..].starts_with(b"...")) && self.is_ws_or_end(self.pos + 3) {
                return Ok(None);
            }
            return Ok(Some(self.pos - line_start));
        }
    }

    // ---- document --------------------------------------------------------

    fn document(&mut self) -> Result<Node, YamlError> {
        // directives and an optional `---`
        loop {
            let Some(_) = self.next_content_or_marker()? else {
                return Ok(self.node(0, Kind::Null));
            };
            if self.col(self.pos) == 0 && self.peek() == Some(b'%') {
                while !self.at_eol() {
                    self.pos += 1;
                }
                continue;
            }
            break;
        }
        let mut explicit = false;
        if self.col(self.pos) == 0 && self.s[self.pos..].starts_with(b"---") && self.is_ws_or_end(self.pos + 3) {
            explicit = true;
            self.pos += 3;
            self.skip_inline_space();
            if !self.at_eol() && self.peek() != Some(b'#') {
                // `--- value` on the marker line
                let n = self.block_node_inline(-1)?;
                return self.finish(n);
            }
            self.end_of_line()?;
        }
        let _ = explicit;
        let root = match self.next_content()? {
            None => self.node(self.pos.min(self.s.len().saturating_sub(1)), Kind::Null),
            Some(_) => self.block_node_here(-1)?,
        };
        self.finish(root)
    }

    fn next_content_or_marker(&mut self) -> Result<Option<usize>, YamlError> {
        // like next_content, but stops at markers too
        loop {
            let line_start = self.pos;
            while self.peek() == Some(b' ') {
                self.pos += 1;
            }
            match self.peek() {
                None => return Ok(None),
                Some(b'\n') => {
                    self.pos += 1;
                    continue;
                }
                Some(b'\r') => {
                    self.pos += 1;
                    continue;
                }
                Some(b'#') => {
                    while !self.at_eol() {
                        self.pos += 1;
                    }
                    continue;
                }
                _ => return Ok(Some(self.pos - line_start)),
            }
        }
    }

    fn finish(&mut self, root: Node) -> Result<Node, YamlError> {
        // only blank lines, comments and an optional `...` may follow
        loop {
            match self.next_content_or_marker()? {
                None => return Ok(root),
                Some(_) => {
                    if self.col(self.pos) == 0 && self.s[self.pos..].starts_with(b"...") && self.is_ws_or_end(self.pos + 3) {
                        self.pos += 3;
                        self.end_of_line()?;
                        continue;
                    }
                    if self.col(self.pos) == 0 && self.s[self.pos..].starts_with(b"---") && self.is_ws_or_end(self.pos + 3) {
                        return self.err(self.pos, "a workflow file holds one YAML document; found a second '---'");
                    }
                    return self.err(self.pos, "unexpected text (check the indentation)");
                }
            }
        }
    }

    // ---- block context ---------------------------------------------------

    /// A block node starting at `self.pos` (the first character on its line
    /// or after `- `). `parent` is the indentation of the enclosing block
    /// (-1 for the root).
    fn block_node_here(&mut self, parent: i64) -> Result<Node, YamlError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err(self.pos, "nesting too deep");
        }
        let r = self.block_node_inline(parent);
        self.depth -= 1;
        r
    }

    fn block_node_inline(&mut self, parent: i64) -> Result<Node, YamlError> {
        let start = self.pos;
        let col = self.col(start);
        if self.peek() == Some(b'-') && self.is_ws_or_end(self.pos + 1) {
            return self.block_seq(col);
        }
        if self.peek() == Some(b'?') && self.is_ws_or_end(self.pos + 1) {
            return self.err(self.pos, "complex mapping keys ('? ') are not supported");
        }
        if self.implicit_key_end().is_some() {
            return self.block_map(col);
        }
        // properties may precede a block collection on the following lines
        let props = self.props()?;
        if props.anchor.is_some() || props.tag.is_some() {
            self.skip_inline_space();
            if self.at_eol() || self.peek() == Some(b'#') {
                self.end_of_line()?;
                let node = match self.next_content()? {
                    Some(c) if c as i64 > parent => self.block_node_here(parent)?,
                    Some(c) if c as i64 == parent && self.peek() == Some(b'-') && self.is_ws_or_end(self.pos + 1) => self.block_seq(c)?,
                    _ => self.node(start, Kind::Null),
                };
                return self.apply_props(props, node, start);
            }
            if self.implicit_key_end().is_some() {
                return self.err(self.pos, "properties before a mapping key on the same line are not supported");
            }
        }
        let node = self.inline_value(parent, start)?;
        let node = self.apply_props(props, node, start)?;
        self.end_of_line()?;
        Ok(node)
    }

    fn block_seq(&mut self, col: usize) -> Result<Node, YamlError> {
        let start = self.pos;
        let mut items = Vec::new();
        loop {
            // at '-'
            self.pos += 1;
            self.skip_inline_space();
            let item = if self.at_eol() || self.peek() == Some(b'#') {
                self.end_of_line()?;
                let save = self.pos;
                match self.next_content()? {
                    Some(c) if c > col => self.block_node_here(col as i64)?,
                    _ => {
                        self.pos = save;
                        self.node(save, Kind::Null)
                    }
                }
            } else {
                self.block_node_here(col as i64)?
            };
            items.push(item);
            let save = self.pos;
            match self.next_content()? {
                Some(c) if c == col && self.peek() == Some(b'-') && self.is_ws_or_end(self.pos + 1) => continue,
                Some(c) if c > col => return self.err(self.pos, "unexpected indentation in a sequence"),
                _ => {
                    self.pos = save;
                    break;
                }
            }
        }
        Ok(self.node(start, Kind::Seq(items)))
    }

    fn block_map(&mut self, col: usize) -> Result<Node, YamlError> {
        let start = self.pos;
        let mut entries: Vec<Entry> = Vec::new();
        loop {
            let key_pos = self.pos;
            let Some(colon) = self.implicit_key_end() else {
                return self.err(self.pos, "expected a 'key:' at this indentation");
            };
            let key = self.key_text(colon)?;
            self.pos = colon + 1;
            self.skip_inline_space();
            let value = if self.at_eol() || self.peek() == Some(b'#') {
                self.end_of_line()?;
                let save = self.pos;
                match self.next_content()? {
                    Some(c) if c > col => self.block_node_here(col as i64)?,
                    Some(c) if c == col && self.peek() == Some(b'-') && self.is_ws_or_end(self.pos + 1) => self.block_seq(c)?,
                    _ => {
                        self.pos = save;
                        self.node(colon, Kind::Null)
                    }
                }
            } else {
                let vstart = self.pos;
                let props = self.props()?;
                self.skip_inline_space();
                if (props.anchor.is_some() || props.tag.is_some()) && (self.at_eol() || self.peek() == Some(b'#')) {
                    self.end_of_line()?;
                    let save = self.pos;
                    let node = match self.next_content()? {
                        Some(c) if c > col => self.block_node_here(col as i64)?,
                        Some(c) if c == col && self.peek() == Some(b'-') && self.is_ws_or_end(self.pos + 1) => self.block_seq(c)?,
                        _ => {
                            self.pos = save;
                            self.node(vstart, Kind::Null)
                        }
                    };
                    self.apply_props(props, node, vstart)?
                } else {
                    if self.implicit_key_end().is_some() && !matches!(self.peek(), Some(b'"' | b'\'' | b'[' | b'{')) {
                        return self.err(self.pos, "a mapping cannot start on the same line as its parent key");
                    }
                    let node = self.inline_value(col as i64, vstart)?;
                    let node = self.apply_props(props, node, vstart)?;
                    self.end_of_line()?;
                    node
                }
            };
            let (key_line, _) = self.line_col(key_pos);
            entries.push(Entry { key, key_line, value });
            let save = self.pos;
            match self.next_content()? {
                Some(c) if c == col => {
                    if self.peek() == Some(b'-') && self.is_ws_or_end(self.pos + 1) {
                        self.pos = save;
                        break;
                    }
                    continue;
                }
                Some(c) if c > col => return self.err(self.pos, "unexpected indentation in a mapping"),
                _ => {
                    self.pos = save;
                    break;
                }
            }
        }
        Ok(self.node(start, Kind::Map(entries)))
    }

    /// If a block mapping key starts at `self.pos`, the byte offset of its ':'.
    fn implicit_key_end(&self) -> Option<usize> {
        let mut i = self.pos;
        match self.peek_at(i)? {
            q @ (b'"' | b'\'') => {
                i += 1;
                loop {
                    match self.peek_at(i)? {
                        b'\n' | b'\r' => return None,
                        b'\\' if q == b'"' => i += 2,
                        c if c == q => {
                            if q == b'\'' && self.peek_at(i + 1) == Some(b'\'') {
                                i += 2;
                                continue;
                            }
                            i += 1;
                            break;
                        }
                        _ => i += 1,
                    }
                }
                while matches!(self.peek_at(i), Some(b' ' | b'\t')) {
                    i += 1;
                }
                if self.peek_at(i) == Some(b':') && self.is_ws_or_end(i + 1) {
                    return Some(i);
                }
                None
            }
            b'[' | b'{' | b'#' | b'|' | b'>' | b'*' | b'&' | b'!' | b'%' | b'@' | b'`' => None,
            b'-' if self.is_ws_or_end(i + 1) => None,
            _ => {
                while let Some(c) = self.peek_at(i) {
                    match c {
                        b'\n' | b'\r' => return None,
                        b':' if self.is_ws_or_end(i + 1) => return Some(i),
                        b'#' if i > self.pos && matches!(self.peek_at(i - 1), Some(b' ' | b'\t')) => return None,
                        _ => i += 1,
                    }
                }
                None
            }
        }
    }

    fn key_text(&mut self, colon: usize) -> Result<String, YamlError> {
        let start = self.pos;
        match self.peek() {
            Some(b'"') => {
                self.pos += 1;
                let s = self.double_quoted(-1)?;
                Ok(s)
            }
            Some(b'\'') => {
                self.pos += 1;
                let s = self.single_quoted(-1)?;
                Ok(s)
            }
            _ => {
                let raw = core::str::from_utf8(&self.s[start..colon]).map_err(|_| YamlError { line: 0, col: 0, message: "invalid UTF-8".into() })?;
                Ok(raw.trim_end().to_string())
            }
        }
    }

    fn props(&mut self) -> Result<Props, YamlError> {
        let mut props = Props::default();
        loop {
            match self.peek() {
                Some(b'&') if props.anchor.is_none() => {
                    self.pos += 1;
                    let name = self.prop_name();
                    if name.is_empty() {
                        return self.err(self.pos, "empty anchor name");
                    }
                    props.anchor = Some(name);
                }
                Some(b'!') if props.tag.is_none() => {
                    let name = self.prop_name();
                    props.tag = Some(name);
                }
                _ => return Ok(props),
            }
            self.skip_inline_space();
        }
    }

    fn prop_name(&mut self) -> String {
        let st = self.pos;
        while let Some(c) = self.peek() {
            if matches!(c, b' ' | b'\t' | b'\n' | b'\r' | b',' | b'[' | b']' | b'{' | b'}') {
                break;
            }
            self.pos += 1;
        }
        String::from_utf8_lossy(&self.s[st..self.pos]).into_owned()
    }

    fn apply_props(&mut self, props: Props, mut node: Node, pos: usize) -> Result<Node, YamlError> {
        if let Some(tag) = props.tag {
            node = self.apply_tag(&tag, node, pos)?;
        }
        if let Some(a) = props.anchor {
            if let Some(slot) = self.anchors.iter_mut().find(|(n, _)| *n == a) {
                slot.1 = node.clone();
            } else {
                self.anchors.push((a, node.clone()));
            }
        }
        Ok(node)
    }

    fn apply_tag(&self, tag: &str, node: Node, pos: usize) -> Result<Node, YamlError> {
        let text = match &node.kind {
            Kind::Null => Some(String::new()),
            Kind::Bool(b) => Some(if *b { "true".into() } else { "false".into() }),
            Kind::Number(_, Some(src)) => Some(src.clone()),
            Kind::Number(n, None) => Some(crate::value::format_number(*n)),
            Kind::String(s) => Some(s.clone()),
            _ => None,
        };
        let kind = match (tag, text) {
            ("!!str" | "!", Some(t)) => Kind::String(t),
            ("!!int" | "!!float" | "!!bool" | "!!null", Some(t)) => match resolve_plain(&t) {
                Ok(k @ Kind::Number(..)) if tag == "!!int" || tag == "!!float" => k,
                Ok(k @ Kind::Bool(_)) if tag == "!!bool" => k,
                Ok(k @ Kind::Null) if tag == "!!null" => k,
                _ => return self.err(pos, alloc::format!("the value '{}' is not valid for the tag {}", t, tag)),
            },
            ("!!map", None) if matches!(node.kind, Kind::Map(_)) => return Ok(node),
            ("!!seq", None) if matches!(node.kind, Kind::Seq(_)) => return Ok(node),
            _ => return self.err(pos, alloc::format!("unsupported tag {}", tag)),
        };
        Ok(Node { kind, ..node })
    }

    /// A value that starts on the current line: alias, flow collection,
    /// quoted scalar, block scalar or plain scalar. `parent` is the block
    /// indentation the value belongs to (continuation lines must be deeper).
    fn inline_value(&mut self, parent: i64, start: usize) -> Result<Node, YamlError> {
        match self.peek() {
            Some(b'*') => self.alias(),
            Some(b'[' | b'{') => {
                let n = self.flow_node()?;
                Ok(n)
            }
            Some(b'"') => {
                self.pos += 1;
                let s = self.double_quoted(parent)?;
                Ok(self.node(start, Kind::String(s)))
            }
            Some(b'\'') => {
                self.pos += 1;
                let s = self.single_quoted(parent)?;
                Ok(self.node(start, Kind::String(s)))
            }
            Some(b'|' | b'>') => {
                let s = self.block_scalar(parent)?;
                Ok(self.node(start, Kind::String(s)))
            }
            _ => {
                let text = self.plain_block(parent)?;
                let kind = resolve_plain(&text).map_err(|m| {
                    let (line, col) = self.line_col(start);
                    YamlError { line, col, message: m }
                })?;
                Ok(self.node(start, kind))
            }
        }
    }

    fn alias(&mut self) -> Result<Node, YamlError> {
        let start = self.pos;
        self.pos += 1;
        let name = self.prop_name();
        let Some((_, node)) = self.anchors.iter().rev().find(|(n, _)| *n == name) else {
            return self.err(start, alloc::format!("unknown alias *{}", name));
        };
        let size = node_size(node);
        if size > self.budget {
            return self.err(start, "aliases expand to too many nodes");
        }
        self.budget -= size;
        let mut n = node.clone();
        let (line, col) = self.line_col(start);
        n.line = line;
        n.col = col;
        Ok(n)
    }

    /// A plain scalar in block context, with continuation lines deeper than
    /// `parent`, folded.
    fn plain_block(&mut self, parent: i64) -> Result<String, YamlError> {
        let mut out = String::new();
        let first = self.plain_line()?;
        out.push_str(first);
        loop {
            // look ahead for a continuation line
            let save = self.pos;
            let mut blank = 0usize;
            let mut p = self.pos;
            let cont = loop {
                // skip to next line
                while p < self.s.len() && self.s[p] != b'\n' {
                    p += 1;
                }
                if p >= self.s.len() {
                    break None;
                }
                p += 1;
                let ls = p;
                while p < self.s.len() && self.s[p] == b' ' {
                    p += 1;
                }
                match self.s.get(p) {
                    None => break None,
                    Some(b'\n') | Some(b'\r') => {
                        blank += 1;
                        continue;
                    }
                    Some(b'#') => break None,
                    _ => {}
                }
                if (p - ls) as i64 <= parent {
                    break None;
                }
                if p == ls && (self.s[p..].starts_with(b"---") || self.s[p..].starts_with(b"...")) {
                    break None;
                }
                break Some(p);
            };
            let Some(p) = cont else {
                self.pos = save;
                break;
            };
            // a continuation that looks like a key or a sequence entry is a
            // structure error in YAML; report it rather than fold it
            self.pos = p;
            if self.implicit_key_end().is_some() {
                return self.err(p, "a plain value continued on the next line looks like a key (check indentation or quote the value)");
            }
            if blank == 0 {
                out.push(' ');
            } else {
                for _ in 0..blank {
                    out.push('\n');
                }
            }
            let more = self.plain_line()?;
            out.push_str(more);
        }
        Ok(out)
    }

    /// One line of a plain block scalar; stops before ` #` or `: `.
    fn plain_line(&mut self) -> Result<&str, YamlError> {
        let st = self.pos;
        let mut end = st;
        while let Some(c) = self.peek() {
            match c {
                b'\n' | b'\r' => break,
                b':' if self.is_ws_or_end(self.pos + 1) => {
                    return self.err(self.pos, "a plain value cannot contain ': ' (quote the value)");
                }
                b'#' if self.pos > st && matches!(self.peek_at(self.pos - 1), Some(b' ' | b'\t')) => break,
                b' ' | b'\t' => self.pos += 1,
                _ => {
                    self.pos += utf8_len(c);
                    end = self.pos;
                }
            }
        }
        self.pos = end;
        core::str::from_utf8(&self.s[st..end]).map_err(|_| YamlError { line: 0, col: 0, message: "invalid UTF-8".into() })
    }

    /// Body of a double-quoted scalar; `self.pos` is after the opening quote.
    fn double_quoted(&mut self, _parent: i64) -> Result<String, YamlError> {
        let open = self.pos - 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return self.err(open, "unterminated double-quoted string");
            };
            match c {
                b'"' => {
                    self.pos += 1;
                    return Ok(out);
                }
                b'\\' => {
                    self.pos += 1;
                    let Some(e) = self.peek() else {
                        return self.err(open, "unterminated double-quoted string");
                    };
                    self.pos += 1;
                    let ch = match e {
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
                        b'x' | b'u' | b'U' => {
                            let n = match e {
                                b'x' => 2,
                                b'u' => 4,
                                _ => 8,
                            };
                            let hex = self.s.get(self.pos..self.pos + n).and_then(|h| core::str::from_utf8(h).ok()).and_then(|h| u32::from_str_radix(h, 16).ok());
                            match hex.and_then(char::from_u32) {
                                Some(ch) => {
                                    self.pos += n;
                                    ch
                                }
                                None => return self.err(self.pos, "invalid escape in double-quoted string"),
                            }
                        }
                        b'\n' | b'\r' => {
                            // escaped line break: join without a space
                            if e == b'\r' && self.peek() == Some(b'\n') {
                                self.pos += 1;
                            }
                            while matches!(self.peek(), Some(b' ' | b'\t')) {
                                self.pos += 1;
                            }
                            continue;
                        }
                        _ => return self.err(self.pos - 1, "invalid escape in double-quoted string"),
                    };
                    out.push(ch);
                }
                b'\n' | b'\r' => {
                    self.fold_quoted_break(&mut out);
                }
                _ => {
                    let len = utf8_len(c);
                    let end = (self.pos + len).min(self.s.len());
                    out.push_str(core::str::from_utf8(&self.s[self.pos..end]).unwrap_or("\u{fffd}"));
                    self.pos = end;
                }
            }
        }
    }

    /// Line folding inside a quoted scalar: trailing spaces before the break
    /// are dropped, one break becomes a space, n>1 breaks become n-1 newlines.
    fn fold_quoted_break(&mut self, out: &mut String) {
        while out.ends_with(' ') || out.ends_with('\t') {
            out.pop();
        }
        let mut breaks = 0;
        loop {
            match self.peek() {
                Some(b'\r') => {
                    self.pos += 1;
                    if self.peek() == Some(b'\n') {
                        self.pos += 1;
                    }
                    breaks += 1;
                }
                Some(b'\n') => {
                    self.pos += 1;
                    breaks += 1;
                }
                Some(b' ' | b'\t') => self.pos += 1,
                _ => break,
            }
        }
        if breaks == 1 {
            out.push(' ');
        } else {
            for _ in 1..breaks {
                out.push('\n');
            }
        }
    }

    fn single_quoted(&mut self, _parent: i64) -> Result<String, YamlError> {
        let open = self.pos - 1;
        let mut out = String::new();
        loop {
            let Some(c) = self.peek() else {
                return self.err(open, "unterminated single-quoted string");
            };
            match c {
                b'\'' => {
                    if self.peek_at(self.pos + 1) == Some(b'\'') {
                        out.push('\'');
                        self.pos += 2;
                    } else {
                        self.pos += 1;
                        return Ok(out);
                    }
                }
                b'\n' | b'\r' => self.fold_quoted_break(&mut out),
                _ => {
                    let len = utf8_len(c);
                    let end = (self.pos + len).min(self.s.len());
                    out.push_str(core::str::from_utf8(&self.s[self.pos..end]).unwrap_or("\u{fffd}"));
                    self.pos = end;
                }
            }
        }
    }

    /// `|` or `>` block scalar. `parent` is the indentation of the owning
    /// block; content lines must be deeper.
    fn block_scalar(&mut self, parent: i64) -> Result<String, YamlError> {
        let start = self.pos;
        let literal = self.peek() == Some(b'|');
        self.pos += 1;
        let mut chomp = 0i8; // 0 clip, -1 strip, 1 keep
        let mut explicit: Option<usize> = None;
        for _ in 0..2 {
            match self.peek() {
                Some(b'-') if chomp == 0 => {
                    chomp = -1;
                    self.pos += 1;
                }
                Some(b'+') if chomp == 0 => {
                    chomp = 1;
                    self.pos += 1;
                }
                Some(d @ b'1'..=b'9') if explicit.is_none() => {
                    explicit = Some((d - b'0') as usize);
                    self.pos += 1;
                }
                _ => {}
            }
        }
        self.end_of_line().or_else(|_| self.err(start, "invalid block scalar header"))?;
        let base = if parent < 0 { 0 } else { parent as usize };
        let mut indent = explicit.map(|e| if parent < 0 { e } else { base + e });
        // gather lines
        let mut lines: Vec<(usize, usize, usize)> = Vec::new(); // (line start, content start, line end)
        let mut p = self.pos;
        // move past the header's line break
        if p < self.s.len() && self.s[p] == b'\r' {
            p += 1;
        }
        if p < self.s.len() && self.s[p] == b'\n' {
            p += 1;
        }
        let mut last_end = self.pos;
        while p < self.s.len() {
            let ls = p;
            let mut q = p;
            while q < self.s.len() && self.s[q] == b' ' {
                q += 1;
            }
            let mut le = q;
            while le < self.s.len() && self.s[le] != b'\n' {
                le += 1;
            }
            let content_end = if le > ls && self.s[le - 1] == b'\r' { le - 1 } else { le };
            let blank = q >= content_end;
            let spaces = q - ls;
            if !blank {
                if indent.is_none() {
                    if (spaces as i64) <= parent {
                        break;
                    }
                    indent = Some(spaces);
                }
                if spaces < indent.unwrap() {
                    break;
                }
                if ls == q && (self.s[q..].starts_with(b"---") || self.s[q..].starts_with(b"...")) && self.is_ws_or_end(q + 3) {
                    break;
                }
            }
            lines.push((ls, q, content_end));
            last_end = content_end;
            p = if le < self.s.len() { le + 1 } else { le };
        }
        // trailing blank lines beyond the scalar belong to it only for chomping;
        // the parser position goes to the end of the last consumed line
        let ind = indent.unwrap_or(0);
        let mut texts: Vec<Option<&[u8]>> = Vec::new(); // None = blank
        for &(ls, q, le) in &lines {
            if q >= le {
                // blank (spaces only); spaces beyond the indent are content in
                // literal style only if the line is not "blank" per spec; treat as blank
                let _ = ls;
                texts.push(None);
            } else {
                texts.push(Some(&self.s[ls + ind..le]));
            }
        }
        self.pos = last_end;
        let mut out = String::new();
        let mut trailing = 0usize;
        let mut started = false;
        let mut prev_more = false;
        let mut pending = 0usize;
        for t in &texts {
            match t {
                None => {
                    pending += 1;
                }
                Some(text) => {
                    let s = core::str::from_utf8(text).unwrap_or("");
                    let more = s.starts_with(' ') || s.starts_with('\t');
                    if !started {
                        for _ in 0..pending {
                            out.push('\n');
                        }
                    } else if literal {
                        for _ in 0..pending + 1 {
                            out.push('\n');
                        }
                    } else if pending == 0 && !more && !prev_more {
                        out.push(' ');
                    } else if !more && !prev_more {
                        for _ in 0..pending {
                            out.push('\n');
                        }
                    } else {
                        for _ in 0..pending + 1 {
                            out.push('\n');
                        }
                    }
                    out.push_str(s);
                    started = true;
                    prev_more = more;
                    pending = 0;
                }
            }
        }
        trailing += pending;
        match chomp {
            -1 => {}
            0 => {
                if started {
                    out.push('\n');
                }
            }
            _ => {
                if started {
                    out.push('\n');
                }
                for _ in 0..trailing {
                    out.push('\n');
                }
            }
        }
        Ok(out)
    }

    // ---- flow context ----------------------------------------------------

    fn flow_ws(&mut self) -> Result<(), YamlError> {
        loop {
            match self.peek() {
                Some(b' ' | b'\t' | b'\n' | b'\r') => self.pos += 1,
                Some(b'#') => {
                    if self.pos > 0 && !matches!(self.peek_at(self.pos - 1), Some(b' ' | b'\t' | b'\n' | b'\r')) {
                        return self.err(self.pos, "a comment needs a space before '#'");
                    }
                    while !self.at_eol() {
                        self.pos += 1;
                    }
                }
                _ => return Ok(()),
            }
        }
    }

    fn flow_node(&mut self) -> Result<Node, YamlError> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err(self.pos, "nesting too deep");
        }
        let start = self.pos;
        let props = self.props()?;
        let node = match self.peek() {
            Some(b'[') => {
                self.pos += 1;
                let mut items = Vec::new();
                loop {
                    self.flow_ws()?;
                    match self.peek() {
                        Some(b']') => {
                            self.pos += 1;
                            break;
                        }
                        None => return self.err(start, "unterminated '['"),
                        _ => {}
                    }
                    let item_start = self.pos;
                    let item = self.flow_node()?;
                    self.flow_ws()?;
                    // `[a: b]` single-pair mapping
                    let item = if self.peek() == Some(b':') {
                        self.pos += 1;
                        self.flow_ws()?;
                        let v = if matches!(self.peek(), Some(b',' | b']')) { self.node(self.pos, Kind::Null) } else { self.flow_node()? };
                        let key = scalar_key(&item).ok_or_else(|| self.err::<()>(item_start, "flow mapping keys must be scalars").unwrap_err())?;
                        Node { line: item.line, col: item.col, kind: Kind::Map(alloc::vec![Entry { key, key_line: item.line, value: v }]) }
                    } else {
                        item
                    };
                    items.push(item);
                    self.flow_ws()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            break;
                        }
                        _ => return self.err(self.pos, "expected ',' or ']'"),
                    }
                }
                self.node(start, Kind::Seq(items))
            }
            Some(b'{') => {
                self.pos += 1;
                let mut entries: Vec<Entry> = Vec::new();
                loop {
                    self.flow_ws()?;
                    match self.peek() {
                        Some(b'}') => {
                            self.pos += 1;
                            break;
                        }
                        None => return self.err(start, "unterminated '{'"),
                        _ => {}
                    }
                    let kpos = self.pos;
                    let k = self.flow_node()?;
                    let key = scalar_key(&k).ok_or_else(|| self.err::<()>(kpos, "flow mapping keys must be scalars").unwrap_err())?;
                    self.flow_ws()?;
                    let v = if self.peek() == Some(b':') {
                        self.pos += 1;
                        self.flow_ws()?;
                        if matches!(self.peek(), Some(b',' | b'}')) { self.node(self.pos, Kind::Null) } else { self.flow_node()? }
                    } else {
                        self.node(self.pos, Kind::Null)
                    };
                    entries.push(Entry { key, key_line: k.line, value: v });
                    self.flow_ws()?;
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            break;
                        }
                        _ => return self.err(self.pos, "expected ',' or '}'"),
                    }
                }
                self.node(start, Kind::Map(entries))
            }
            Some(b'"') => {
                self.pos += 1;
                let s = self.double_quoted(-1)?;
                self.node(start, Kind::String(s))
            }
            Some(b'\'') => {
                self.pos += 1;
                let s = self.single_quoted(-1)?;
                self.node(start, Kind::String(s))
            }
            Some(b'*') => self.alias()?,
            _ => {
                let text = self.plain_flow()?;
                if text.is_empty() {
                    return self.err(self.pos, "expected a value");
                }
                let kind = resolve_plain(&text).map_err(|m| {
                    let (line, col) = self.line_col(start);
                    YamlError { line, col, message: m }
                })?;
                self.node(start, kind)
            }
        };
        let node = self.apply_props(props, node, start)?;
        self.depth -= 1;
        Ok(node)
    }

    fn plain_flow(&mut self) -> Result<String, YamlError> {
        let mut out = String::new();
        let mut pending_space = false;
        while let Some(c) = self.peek() {
            match c {
                b',' | b'[' | b']' | b'{' | b'}' => break,
                b':' if matches!(self.peek_at(self.pos + 1), None | Some(b' ' | b'\t' | b'\n' | b'\r' | b',' | b'[' | b']' | b'{' | b'}')) => break,
                b'#' if self.pos > 0 && matches!(self.peek_at(self.pos - 1), Some(b' ' | b'\t' | b'\n' | b'\r')) => break,
                b' ' | b'\t' | b'\n' | b'\r' => {
                    pending_space = true;
                    self.pos += 1;
                }
                _ => {
                    if pending_space && !out.is_empty() {
                        out.push(' ');
                    }
                    pending_space = false;
                    let len = utf8_len(c);
                    let end = (self.pos + len).min(self.s.len());
                    out.push_str(core::str::from_utf8(&self.s[self.pos..end]).unwrap_or("\u{fffd}"));
                    self.pos = end;
                }
            }
        }
        Ok(out)
    }
}

fn scalar_key(n: &Node) -> Option<String> {
    match &n.kind {
        Kind::String(s) => Some(s.clone()),
        Kind::Number(_, Some(src)) => Some(src.clone()),
        Kind::Number(v, None) => Some(crate::value::format_number(*v)),
        Kind::Bool(b) => Some(if *b { "true".into() } else { "false".into() }),
        Kind::Null => Some(String::new()),
        _ => None,
    }
}

fn node_size(n: &Node) -> usize {
    match &n.kind {
        Kind::Seq(items) => 1 + items.iter().map(node_size).sum::<usize>(),
        Kind::Map(entries) => 1 + entries.iter().map(|e| node_size(&e.value)).sum::<usize>(),
        _ => 1,
    }
}

/// Type a plain (unquoted, untagged) scalar the way GitHub's workflow reader
/// does: YAML 1.2 core schema (null, true/false in three spellings, decimal,
/// `0o` octal and `0x` hex integers, floats, `.inf`, `.nan`), everything else
/// a string. `Err` for text GitHub refuses (see the oracle notes in
/// research/ghaflow/README.md).
pub fn resolve_plain(s: &str) -> Result<Kind, String> {
    match s {
        "" | "null" | "Null" | "NULL" | "~" => return Ok(Kind::Null),
        "true" | "True" | "TRUE" => return Ok(Kind::Bool(true)),
        "false" | "False" | "FALSE" => return Ok(Kind::Bool(false)),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return Ok(Kind::Number(f64::INFINITY, Some(s.into()))),
        "-.inf" | "-.Inf" | "-.INF" => return Ok(Kind::Number(f64::NEG_INFINITY, Some(s.into()))),
        ".nan" | ".NaN" | ".NAN" => return Ok(Kind::Number(f64::NAN, Some(s.into()))),
        _ => {}
    }
    let b = s.as_bytes();
    let num = |v: f64| Ok(Kind::Number(v, Some(s.into())));
    // [0-9]+ and [-+][0-9]+
    let digits_from = |i: usize| b.len() > i && b[i..].iter().all(u8::is_ascii_digit);
    if digits_from(0) || ((b[0] == b'-' || b[0] == b'+') && digits_from(1)) {
        return match s.parse::<f64>() {
            Ok(v) if v.is_finite() => num(v),
            _ => Err(alloc::format!("the value '{}' is out of range for an integer", s)),
        };
    }
    // 0x[0-9a-fA-F]+ parsed as a 32-bit signed integer (two's complement)
    if b.len() > 2 && b[0] == b'0' && b[1] == b'x' && b[2..].iter().all(u8::is_ascii_hexdigit) {
        return match u32::from_str_radix(&s[2..], 16) {
            Ok(v) => num(v as i32 as f64),
            Err(_) => Err(alloc::format!("the value '{}' is out of range for an integer", s)),
        };
    }
    // 0b[01]+: GitHub refuses the whole workflow file (observed on
    // github.com, research/ghaflow/README.md), although YAML 1.2 core reads
    // it as a string and `1_000` or `3.10.1` are accepted as strings.
    if b.len() > 2 && b[0] == b'0' && b[1] == b'b' && b[2..].iter().all(|c| *c == b'0' || *c == b'1') {
        return Err(alloc::format!("GitHub rejects the plain value '{}' (binary-looking); quote it", s));
    }
    // 0o[0-7]+ as a 32-bit signed integer
    if b.len() > 2 && b[0] == b'0' && b[1] == b'o' && b[2..].iter().all(|c| (b'0'..=b'7').contains(c)) {
        return match i32::from_str_radix(&s[2..], 8) {
            Ok(v) => num(v as f64),
            Err(_) => Err(alloc::format!("the value '{}' is out of range for an integer", s)),
        };
    }
    // [-+]?(\.[0-9]+|[0-9]+(\.[0-9]*)?)([eE][-+]?[0-9]+)?
    let mut i = if b[0] == b'-' || b[0] == b'+' { 1 } else { 0 };
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let has_int = i > int_start;
    let mut has_dec = false;
    let mut has_dot = false;
    if i < b.len() && b[i] == b'.' {
        has_dot = true;
        i += 1;
        let ds = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        has_dec = i > ds;
    }
    let _ = has_dot;
    if has_int || has_dec {
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            i += 1;
            if i < b.len() && (b[i] == b'-' || b[i] == b'+') {
                i += 1;
            }
            let es = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == es {
                return Ok(Kind::String(s.into()));
            }
        }
        if i == b.len() {
            return match s.parse::<f64>() {
                Ok(v) if v.is_finite() => num(v),
                _ => Err(alloc::format!("the value '{}' is out of range for a float", s)),
            };
        }
    }
    Ok(Kind::String(s.into()))
}

#[allow(dead_code)]
fn _unused(_: Box<()>) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> String {
        parse(text).map(|n| n.to_value().to_json()).unwrap_or_else(|e| alloc::format!("ERR {}", e))
    }

    #[test]
    fn block_and_flow() {
        assert_eq!(v("a: 1\nb: [x, 'y', \"z\"]\nc:\n  - d: 2\n    e: {f: g}\n  - 3\n"), r#"{"a":1,"b":["x","y","z"],"c":[{"d":2,"e":{"f":"g"}},3]}"#);
        assert_eq!(v("k:\n- a\n- b\nz: 1\n"), r#"{"k":["a","b"],"z":1}"#);
        assert_eq!(v("# c\n---\na: b # c\n...\n"), r#"{"a":"b"}"#);
        assert_eq!(v("a: |\n  x\n   y\n\n  z\nb: >-\n  p\n  q\n\n  r\n"), r#"{"a":"x\n y\n\nz\n","b":"p q\nr"}"#);
        assert_eq!(v("a: &x [1, 2]\nb: *x\n"), r#"{"a":[1,2],"b":[1,2]}"#);
        assert_eq!(v("a: plain\n  continued\nb: 2"), r#"{"a":"plain continued","b":2}"#);
        assert_eq!(v("a: \"x\\ty\"\nb: 'it''s'\n"), "{\"a\":\"x\\ty\",\"b\":\"it's\"}");
        assert_eq!(v("- - a\n  - b\n- c\n"), r#"[["a","b"],"c"]"#);
        assert_eq!(v("a:\n  - x: 1\n    y: [1,\n      2]\n"), r#"{"a":[{"x":1,"y":[1,2]}]}"#);
        assert_eq!(v("a: ${{ fromJSON(x) }}\n"), r#"{"a":"${{ fromJSON(x) }}"}"#);
        assert!(v("a: b: c\n").starts_with("ERR"));
        assert!(v("a: 1\n b: 2\n").starts_with("ERR"));
        assert!(v("a: 1\n---\nb: 2\n").starts_with("ERR"));
    }

    #[test]
    fn scalars() {
        assert_eq!(v("[3.10, 1.0, 1e3, 0x1A, 0o17, 010, +5, .5, -0, 1.5e+3, 0xFFFFFFFF]"), "[3.1,1,1000,26,15,10,5,0.5,0,1500,-1]");
        assert_eq!(v("[true, True, TRUE, tRUE, yes, on, null, ~, Null, '', 2001-12-14, 1:30]"), r#"[true,true,true,"tRUE","yes","on",null,null,null,"","2001-12-14","1:30"]"#);
        assert_eq!(v("a:\nb: !!str 10\n"), r#"{"a":null,"b":"10"}"#);
    }
}
