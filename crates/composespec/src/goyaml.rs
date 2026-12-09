//! A YAML document as compose-go reads it: parsed by yamlguard, then the `!reset` /
//! `!override` pass of compose-go's `ResetProcessor`, then decoded into `any` values the
//! way go.yaml.in/yaml/v4 does (scalar resolution, `<<` merge keys, aliases copied).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use alloc::borrow::Cow;
use yamlguard::{Document, NodeKind, ScalarStyle};


use crate::path::Path;
use crate::value::{Map, Value};

/// compose-go's `defaultMaxNodeVisits`.
const MAX_NODE_VISITS: usize = 100_000;
/// Most nodes an alias-expanded document may decode to here (go-yaml has its own alias
/// limits; this keeps hostile input bounded).
const MAX_DECODED_NODES: usize = 2_000_000;

#[derive(Clone, Debug)]
enum YKind {
    Scalar { value: String, style: ScalarStyle },
    Seq(Vec<usize>),
    /// key, value, key, value, ...
    Map(Vec<usize>),
    Alias(usize),
}

#[derive(Clone, Debug)]
struct YNode {
    kind: YKind,
    /// go-yaml's form: `!!str`, `!reset`, `!`; `None` when the node has no tag.
    tag: Option<String>,
    /// 1-based line
    line: usize,
    /// 1-based column (characters)
    col: usize,
}

/// One YAML document after the reset pass.
pub struct YDoc {
    nodes: Vec<YNode>,
    root: usize,
    /// Paths tagged `!reset` or `!override` (`ResetProcessor.paths`).
    pub reset_paths: Vec<Path>,
}

fn go_tag(t: &str) -> String {
    match t.strip_prefix("tag:yaml.org,2002:") {
        Some(rest) => format!("!!{rest}"),
        None => String::from(t),
    }
}

impl YDoc {
    fn from_document(d: &Document) -> YDoc {
        let nodes = d
            .nodes
            .iter()
            .map(|n| YNode {
                kind: match &n.kind {
                    NodeKind::Scalar { value, style } => YKind::Scalar { value: value.clone(), style: *style },
                    NodeKind::Sequence { items, .. } => YKind::Seq(items.clone()),
                    NodeKind::Mapping { entries, .. } => YKind::Map(entries.iter().flat_map(|&(k, v)| [k, v]).collect()),
                    NodeKind::Alias { target } => YKind::Alias(*target),
                },
                tag: n.tag.as_deref().map(go_tag),
                line: n.start.line + 1,
                col: n.start.column + 1,
            })
            .collect();
        YDoc { nodes, root: d.root, reset_paths: Vec::new() }
    }
}

/// libyaml (and so go-yaml) reads U+0085 NEXT LINE as a line break where YAML 1.2 reads
/// it as content; its reader turns it into `\n` in every context. Feeding yamlguard the
/// same text with each NEL replaced by `\n` gives libyaml's reading (`\r` + NEL is two
/// breaks there, so it becomes `\r\n\n`).
fn libyaml_breaks(text: &str) -> Cow<'_, str> {
    if !text.contains('\u{85}') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut prev = '\0';
    for c in text.chars() {
        if c == '\u{85}' {
            out.push_str(if prev == '\r' { "\n\n" } else { "\n" });
        } else {
            out.push(c);
        }
        prev = c;
    }
    Cow::Owned(out)
}

/// libyaml also breaks lines at U+2028 / U+2029 but keeps the character in the scalar
/// where a `\n` would fold to a space; yamlguard has no such mode, so a compose file
/// holding one raw is reported as unsupported rather than read differently.
pub fn check_line_separators(text: &str) -> Result<(), crate::Error> {
    if text.contains(['\u{2028}', '\u{2029}']) {
        return Err(crate::Error::unsupported("a raw U+2028/U+2029 line separator in a compose file (go-yaml reads it as a line break)"));
    }
    Ok(())
}

/// Parse a compose file into its YAML documents. An error is a YAML syntax error as
/// go-yaml words it (`yaml: line N: ...`), which compose-go wraps as
/// `failed to parse <file>: ...`.
pub fn parse_stream(text: &str) -> Result<Vec<Document>, String> {
    let s = parse_stream_prefix(text);
    match s.error {
        Some(e) => Err(e),
        None => Ok(s.docs),
    }
}

/// The documents of a stream that go-yaml's decoder yields before it meets a syntax
/// error, and that error: go-yaml parses document by document, so a compose file whose
/// second document is malformed still loads (or fails on) its first.
pub struct Stream {
    pub docs: Vec<Document>,
    pub error: Option<String>,
}

pub fn parse_stream_prefix(text: &str) -> Stream {
    let text = libyaml_breaks(text);
    let limits = yamlguard::Limits { max_depth: 512, max_alias_expansion: u64::MAX, libyaml_indentation: true };
    match yamlguard::load_with_limits(&text, &limits) {
        Ok(docs) => Stream { docs, error: None },
        Err(e) => {
            let line = e.mark.line + 1;
            let error = syntax_error(&text, line, &e.message);
            // the last document boundary (`---` / `...` at column 0) before the error line
            let mut start = 0;
            let mut boundary = None;
            for (i, l) in text.split('\n').enumerate() {
                if i + 1 >= line {
                    break;
                }
                let marker = (l.starts_with("---") || l.starts_with("...")) && l[3..].chars().next().is_none_or(|c| c == ' ' || c == '\t' || c == '\r');
                if marker && i > 0 {
                    boundary = Some(start);
                }
                start += l.len() + 1;
            }
            match boundary {
                Some(b) => {
                    let prefix = parse_stream_prefix(&text[..b]);
                    match prefix.error {
                        Some(_) => prefix,
                        None => Stream { docs: prefix.docs, error: Some(error) },
                    }
                }
                None => Stream { docs: Vec::new(), error: Some(error) },
            }
        }
    }
}

/// A yamlguard syntax error in go-yaml's words: libyaml's base message (yamlguard adds
/// what it found and where), at the line go-yaml reports.
fn syntax_error(text: &str, line: usize, msg: &str) -> String {
    let eof_line = text.matches('\n').count() + 1;
    let strip = |m: &str, tail: &str| m.find(tail).map(|i| String::from(&m[..i]));
    let (line, m) = if let Some(m) = strip(msg, " in a flow sequence (found ") {
        (line, m)
    } else if let Some(m) = strip(msg, " in a flow mapping (found ") {
        (line, m)
    } else if let Some(m) = strip(msg, " in a block mapping (found ") {
        (line, m)
    } else if msg.starts_with("did not find expected '-' in a block sequence") {
        (line, String::from("did not find expected '-' indicator"))
    } else if let Some(m) = strip(msg, " (found ") {
        (line, m)
    } else if msg == "could not find expected ':' after this implicit key" {
        (line, String::from("could not find expected ':'"))
    } else if msg == "found end of stream inside a quoted scalar" {
        (eof_line, String::from("found unexpected end of stream"))
    } else if msg == "found a document marker inside a quoted scalar" {
        (line, String::from("found unexpected document indicator"))
    } else if msg.starts_with("tab character used as indentation") {
        (line, String::from("found a tab character that violates indentation"))
    } else if let Some(rest) = msg.strip_prefix("alias *") {
        let name = rest.split(' ').next().unwrap_or("");
        (line, format!("unknown anchor '{name}' referenced"))
    } else if msg.starts_with("unknown escape sequence") {
        (line, String::from("found unknown escape character"))
    } else if msg.starts_with("escape '") && msg.contains("hex digits") {
        (line, String::from("did not find expected hexdecimal number"))
    } else if msg.contains("which is not a Unicode scalar value") {
        (line, String::from("found invalid Unicode character escape code"))
    } else if msg.starts_with("found '") && msg.ends_with("' outside a flow collection") {
        // go-yaml's parser reports the token where it wanted a key (a compose file's
        // usual context; in a block sequence it would say `did not find expected '-'`)
        (line, String::from("did not find expected key"))
    } else if msg.starts_with("found reserved indicator") {
        (line, String::from("found character that cannot start any token"))
    } else if msg.starts_with("did not find the expected '>'") {
        (line, String::from("did not find the expected '>'"))
    } else if msg == "found a second %YAML directive in one document" {
        (line, String::from("found duplicate %YAML directive"))
    } else if msg == "alias name is empty" || msg == "anchor name is empty" {
        (line, String::from("did not find expected alphabetic or numeric character"))
    } else if msg.starts_with("a directive must follow the document end marker") {
        (line, String::from("did not find expected <document end> before directive"))
    } else if msg.starts_with("did not find expected '---'") {
        (line, String::from("did not find expected <document start>"))
    } else if msg.starts_with("did not find expected comment or line break") {
        (line, String::from("did not find expected comment or line break"))
    } else if msg == "block scalar indentation indicator must be 1-9" {
        (line, String::from("found an indentation indicator equal to 0"))
    } else if msg.starts_with("found '") && msg.ends_with("after a tag (expected whitespace)") {
        (line, String::from("did not find expected whitespace or line break"))
    } else {
        (line, String::from(msg))
    };
    format!("yaml: line {line}: {m}")
}

/// compose-go's `ResetProcessor.UnmarshalYAML` on one document. go-yaml reports an error
/// returned by an unmarshaler as `yaml: construct errors: line <document line>: <error>`.
pub fn reset_pass(d: &Document) -> Result<YDoc, String> {
    let mut y = YDoc::from_document(d);
    let root = y.root;
    let line = y.nodes[root].line;
    let wrap = |e: &str| format!("yaml: construct errors: line {line}: {e}");
    let mut rp = ResetPass::new(&y);
    let resolved = rp.resolve(&mut y, root, &Path::root()).map_err(|e| wrap(&e))?;
    if resolved.is_none() {
        return Err(wrap("!reset cannot be set on the whole document"));
    }
    let mut paths = rp.paths;
    // addAliasPaths
    let n = paths.len();
    for i in 0..n {
        let r = resolve_alias_path(&paths[i]);
        if r != paths[i] {
            paths.push(r);
        }
    }
    y.reset_paths = paths;
    Ok(y)
}

/// Every document of a compose file through the reset pass (tests and tools; the loader
/// interleaves the reset pass with loading, as compose-go does).
pub fn load_documents(text: &str) -> Result<Vec<YDoc>, String> {
    parse_stream(text)?.iter().map(reset_pass).collect()
}

/// The 1-based line of a document's root node.
pub fn root_line(y: &YDoc) -> usize {
    y.nodes[y.root].line
}

/// The top-level `name` of each document, as go-yaml decodes a document into
/// `struct{ Name string `yaml:"name"` }` (no reset pass): `Ok(None)` when absent, the
/// scalar's text when present (null gives `""`), `Err` when the document cannot decode into
/// that struct. The outer `Err` is a YAML syntax error.
pub fn doc_names(text: &str) -> Result<Vec<Result<Option<String>, String>>, String> {
    // yaml.Unmarshal reads the first document only
    let s = parse_stream_prefix(text);
    if s.docs.is_empty() {
        if let Some(e) = s.error {
            return Err(e);
        }
    }
    Ok(s.docs.iter().map(doc_name).collect())
}

fn deref(d: &Document, mut n: usize) -> usize {
    let mut guard = 0;
    while let NodeKind::Alias { target } = d.nodes[n].kind {
        n = target;
        guard += 1;
        if guard > 1000 {
            break;
        }
    }
    n
}

/// go-yaml v4's `yaml.Unmarshal(document, &cli.named{})` (a struct with one field,
/// `Name string `yaml:"name"``): `Ok(None)` when absent, the name when present (null gives
/// `""`), `Err` with go-yaml's whole message otherwise.
fn doc_name(d: &Document) -> Result<Option<String>, String> {
    let root = d.root;
    let node = &d.nodes[root];
    let line = node.start.line + 1;
    match &node.kind {
        NodeKind::Mapping { .. } => {}
        NodeKind::Scalar { value, style } => {
            let tag = node.tag.as_deref().map(go_tag);
            let shown = match scalar(tag.as_deref(), value, *style) {
                Ok(Value::Null) => return Ok(None),
                Err(ScalarError::Resolve(m)) => return Err(format!("yaml: {m}")),
                _ => tag.unwrap_or_else(|| String::from(if *style == ScalarStyle::Plain { resolve_tag(value) } else { "!!str" })),
            };
            return Err(format!("yaml: construct errors: line {line}: cannot construct {shown} `{}` into cli.named", short_value(value)));
        }
        NodeKind::Sequence { .. } => return Err(format!("yaml: construct errors: line {line}: cannot construct !!seq into cli.named")),
        NodeKind::Alias { .. } => return Ok(None),
    }
    // checkMappingKeys: every pair of equal keys
    let NodeKind::Mapping { entries, .. } = &node.kind else { return Ok(None) };
    let mut errs: Vec<String> = Vec::new();
    for (i, (ki, _)) in entries.iter().enumerate() {
        for (kj, _) in &entries[i + 1..] {
            if key_identity(d, *ki) == key_identity(d, *kj) {
                let (a, b) = (&d.nodes[*ki], &d.nodes[*kj]);
                let shown = match &a.kind {
                    NodeKind::Scalar { value, .. } => value.clone(),
                    _ => String::new(),
                };
                errs.push(format!("line {}: mapping key {} already defined at line {}", b.start.line + 1, go_quote(&shown), a.start.line + 1));
            }
        }
    }
    if !errs.is_empty() {
        return Err(format!("yaml: construct errors: {}", errs.join("; ")));
    }
    let name = name_in(d, root, 0, &mut errs)?;
    if !errs.is_empty() {
        return Err(format!("yaml: construct errors: {}", errs.join("; ")));
    }
    Ok(name)
}

/// go-yaml compares keys by kind and text (`ni.Kind == nj.Kind && ni.Value == nj.Value`).
fn key_identity(d: &Document, k: usize) -> (u8, String) {
    match &d.nodes[k].kind {
        NodeKind::Scalar { value, .. } => (0, value.clone()),
        NodeKind::Sequence { .. } => (1, String::new()),
        NodeKind::Mapping { .. } => (2, String::new()),
        NodeKind::Alias { target } => (3, format!("{target}")),
    }
}

/// go-yaml's `tagError` excerpt: more than 10 bytes are cut to 7 and `...` (bytes, so a
/// cut character shows as U+FFFD per byte, as Go's JSON and terminal output do).
fn short_value(v: &str) -> String {
    if v.len() <= 10 {
        return String::from(v);
    }
    let b = &v.as_bytes()[..7];
    let mut out = String::new();
    let mut i = 0;
    while i < b.len() {
        match core::str::from_utf8(&b[i..]) {
            Ok(s) => {
                out.push_str(s);
                break;
            }
            Err(e) => {
                let ok = e.valid_up_to();
                out.push_str(core::str::from_utf8(&b[i..i + ok]).unwrap_or(""));
                i += ok;
                let bad = e.error_len().unwrap_or(b.len() - i);
                for _ in 0..bad {
                    out.push('\u{FFFD}');
                }
                i += bad;
            }
        }
    }
    out.push_str("...");
    out
}

/// A scalar decoded into a Go string: the text (a `!!binary` value decoded), `""` for null.
fn string_field(d: &Document, n: usize) -> Result<Result<String, String>, String> {
    let n = deref(d, n);
    let node = &d.nodes[n];
    let line = node.start.line + 1;
    match &node.kind {
        NodeKind::Scalar { value, style } => {
            let tag = node.tag.as_deref().map(go_tag);
            match scalar(tag.as_deref(), value, *style) {
                Ok(Value::Null) => Ok(Ok(String::new())),
                Ok(Value::Str(s)) if tag.as_deref() == Some("!!binary") => Ok(Ok(s)),
                Ok(_) => Ok(Ok(value.clone())),
                Err(ScalarError::Resolve(m)) => Err(format!("yaml: {m}")),
                Err(ScalarError::Construct(m)) => Err(format!("yaml: line {line}: {m}")),
            }
        }
        NodeKind::Sequence { .. } => Ok(Err(format!("line {line}: cannot construct !!seq into string"))),
        NodeKind::Mapping { .. } => Ok(Err(format!("line {line}: cannot construct !!map into string"))),
        NodeKind::Alias { .. } => Ok(Ok(String::new())),
    }
}

/// The `name` field of a mapping decoded into the struct: explicit keys first, then `<<`
/// merged mappings. Type errors are collected in `errs`; the outer `Err` is a failure that
/// stops go-yaml at once.
fn name_in(d: &Document, map: usize, depth: usize, errs: &mut Vec<String>) -> Result<Option<String>, String> {
    if depth > 64 {
        return Ok(None);
    }
    let NodeKind::Mapping { entries, .. } = &d.nodes[map].kind else { return Ok(None) };
    let mut found: Option<String> = None;
    let mut merges = Vec::new();
    for (k, v) in entries {
        let kd = deref(d, *k);
        if let NodeKind::Scalar { value: key, style } = &d.nodes[kd].kind {
            if key == "<<" && *style == ScalarStyle::Plain && d.nodes[kd].tag.is_none() {
                merges.push(*v);
                continue;
            }
        }
        let key = match string_field(d, *k)? {
            Ok(key) => key,
            Err(e) => {
                errs.push(e);
                continue;
            }
        };
        if key != "name" {
            continue;
        }
        match string_field(d, *v)? {
            Ok(n) => found = Some(n),
            Err(e) => errs.push(e),
        }
    }
    if found.is_some() {
        return Ok(found);
    }
    for m in merges {
        let m = deref(d, m);
        match &d.nodes[m].kind {
            NodeKind::Mapping { .. } => {
                if let Some(n) = name_in(d, m, depth + 1, errs)? {
                    return Ok(Some(n));
                }
            }
            NodeKind::Sequence { items, .. } => {
                for it in items {
                    let it = deref(d, *it);
                    if let Some(n) = name_in(d, it, depth + 1, errs)? {
                        return Ok(Some(n));
                    }
                }
            }
            _ => {}
        }
    }
    Ok(None)
}

/// `resolveAliasPath`: `services.*.x-develop` stands for `services.*.develop`, and
/// `services.*.develop.watch.[].x-initialSync` for `...initial_sync`.
pub fn resolve_alias_path(path: &Path) -> Path {
    let mut parts: Vec<String> = path.0.split('.').map(String::from).collect();
    let aliases: [(&[&str], &str, &str); 2] =
        [(&["services", "*"], "x-develop", "develop"), (&["services", "*", "develop", "watch", "[]"], "x-initialSync", "initial_sync")];
    for (parent, from, to) in aliases {
        let depth = parent.len();
        if parts.len() <= depth || parts[depth] != from {
            continue;
        }
        let ok = parts[..depth].iter().zip(parent.iter()).all(|(p, pat)| {
            let p = if p.parse::<i64>().is_ok() && p.bytes().all(|b| b.is_ascii_digit() || b == b'-' || b == b'+') { "[]" } else { p };
            *pat == "*" || p == *pat
        });
        if ok {
            parts[depth] = String::from(to);
        }
    }
    Path(parts.join("."))
}

struct ResetPass {
    paths: Vec<Path>,
    visited: BTreeMap<usize, Vec<Path>>,
    resolved: BTreeMap<usize, (usize, Vec<Path>)>,
    resolving: BTreeMap<usize, Path>,
    enclosing_aliases: BTreeSet<usize>,
    visits: usize,
}

impl ResetPass {
    fn new(_d: &YDoc) -> ResetPass {
        ResetPass {
            paths: Vec::new(),
            visited: BTreeMap::new(),
            resolved: BTreeMap::new(),
            resolving: BTreeMap::new(),
            enclosing_aliases: BTreeSet::new(),
            visits: 0,
        }
    }

    fn resolve(&mut self, d: &mut YDoc, node: usize, path: &Path) -> Result<Option<usize>, String> {
        self.visits += 1;
        if self.visits > MAX_NODE_VISITS {
            return Err(format!("compose file exceeds maximum node visit limit ({MAX_NODE_VISITS})"));
        }
        let mut path = path.clone();
        let shown = path.display();
        if shown.contains(".<<") {
            path = Path(shown.replacen(".<<", "", 1));
        }
        let tag = d.nodes[node].tag.clone();
        if tag.as_deref() == Some("!reset") {
            self.paths.push(path);
            return Ok(None);
        }
        if tag.as_deref() == Some("!override") {
            self.paths.push(path);
            return Ok(Some(node));
        }
        match d.nodes[node].kind.clone() {
            YKind::Alias(target) => {
                self.check_for_cycle(target, &path)?;
                if let Some(enclosing) = self.resolving.get(&target).cloned() {
                    if self.enclosing_aliases.contains(&node) {
                        return Err(format!(
                            "cycle detected: node at path {} references node at path {}",
                            path.display(),
                            enclosing.display()
                        ));
                    }
                    self.enclosing_aliases.insert(node);
                }
                let ttag = d.nodes[target].tag.clone();
                if ttag.as_deref() == Some("!reset") {
                    self.paths.push(path);
                    return Ok(None);
                }
                if ttag.as_deref() == Some("!override") {
                    self.paths.push(path);
                    return Ok(Some(target));
                }
                self.cached_resolve(d, target, &path)
            }
            YKind::Seq(_) | YKind::Map(_) => self.cached_resolve(d, node, &path),
            YKind::Scalar { .. } => Ok(Some(node)),
        }
    }

    fn cached_resolve(&mut self, d: &mut YDoc, node: usize, path: &Path) -> Result<Option<usize>, String> {
        if let Some((n, rels)) = self.resolved.get(&node).cloned() {
            for rel in rels {
                self.paths.push(join_path(path, &rel));
            }
            return Ok(Some(n));
        }
        let start = self.paths.len();
        self.resolving.insert(node, path.clone());
        let r = self.resolve_container(d, node, path);
        self.resolving.remove(&node);
        let n = r?;
        let mut rels = Vec::new();
        for added in &self.paths[start..] {
            rels.push(sub_path(added, path)?);
        }
        self.resolved.insert(node, (n, rels));
        Ok(Some(n))
    }

    fn resolve_container(&mut self, d: &mut YDoc, node: usize, path: &Path) -> Result<usize, String> {
        match d.nodes[node].kind.clone() {
            YKind::Seq(items) => {
                let mut kept = Vec::new();
                for (idx, v) in items.iter().enumerate() {
                    let next = path.next(&idx.to_string());
                    let Some(resolved) = self.resolve(d, *v, &next)? else { continue };
                    if matches!(d.nodes[*v].kind, YKind::Alias(_)) {
                        kept.push(*v);
                    } else {
                        kept.push(resolved);
                    }
                }
                d.nodes[node].kind = YKind::Seq(kept);
            }
            YKind::Map(content) => {
                let mut keys: BTreeMap<String, usize> = BTreeMap::new();
                let mut kept = Vec::new();
                let mut key = String::new();
                for (idx, v) in content.iter().enumerate() {
                    if idx % 2 == 0 {
                        key = node_value(d, *v);
                        let line = d.nodes[*v].line;
                        if let Some(prev) = keys.get(&key) {
                            return Err(format!("line {line}: mapping key {} already defined at line {prev}", go_quote(&key)));
                        }
                        keys.insert(key.clone(), line);
                    } else {
                        let Some(resolved) = self.resolve(d, *v, &path.next(&key))? else { continue };
                        if matches!(d.nodes[*v].kind, YKind::Alias(_)) && key != "<<" {
                            kept.push(content[idx - 1]);
                            kept.push(*v);
                        } else {
                            kept.push(content[idx - 1]);
                            kept.push(resolved);
                        }
                    }
                }
                d.nodes[node].kind = YKind::Map(kept);
            }
            _ => {}
        }
        Ok(node)
    }

    fn check_for_cycle(&mut self, node: usize, path: &Path) -> Result<(), String> {
        let prev = self.visited.get(&node).cloned().unwrap_or_default();
        for p in &prev {
            if p == path {
                continue;
            }
            let (a, b) = (path.as_str(), p.as_str());
            if a.contains("<<") || b.contains("<<") {
                continue;
            }
            let nested = a.strip_prefix(b).is_some_and(|r| r.starts_with('.')) || b.strip_prefix(a).is_some_and(|r| r.starts_with('.'));
            if nested && !in_different_services(path, p) {
                return Err(format!("cycle detected: node at path {} references node at path {}", path.display(), p.display()));
            }
        }
        self.visited.entry(node).or_default().push(path.clone());
        Ok(())
    }
}

fn in_different_services(a: &Path, b: &Path) -> bool {
    let pa = a.parts();
    let pb = b.parts();
    let n = pa.len().min(pb.len());
    for i in 0..n {
        if pa[i] == "services" && i + 1 < pa.len() && pb[i] == "services" && i + 1 < pb.len() {
            return pa[i + 1] != pb[i + 1];
        }
    }
    false
}

fn sub_path(full: &Path, base: &Path) -> Result<Path, String> {
    if base.is_root() {
        return Ok(full.clone());
    }
    if full == base {
        return Ok(Path::root());
    }
    match full.0.strip_prefix(&base.0).and_then(|r| r.strip_prefix('.')) {
        Some(r) => Ok(Path(String::from(r))),
        None => Err(format!("internal error: path {:?} is not a sub-path of {:?}", full.0, base.0)),
    }
}

fn join_path(base: &Path, rel: &Path) -> Path {
    if rel.is_root() {
        return base.clone();
    }
    if base.is_root() {
        return rel.clone();
    }
    Path(format!("{}.{}", base.0, rel.0))
}

/// go-yaml `Node.Value`: the text of a scalar, the anchor name of an alias, "" otherwise.
fn node_value(d: &YDoc, n: usize) -> String {
    match &d.nodes[n].kind {
        YKind::Scalar { value, .. } => value.clone(),
        _ => String::new(),
    }
}

/// Go `%#v` of a string.
pub fn go_quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\t' => o.push_str("\\t"),
            '\r' => o.push_str("\\r"),
            '\x07' => o.push_str("\\a"),
            '\x08' => o.push_str("\\b"),
            '\x0c' => o.push_str("\\f"),
            '\x0b' => o.push_str("\\v"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\x{:02x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

// ---------------------------------------------------------------------------------------
// Decoding (go-yaml v4 constructor into `any`)

/// A decoded key that is not a string: compose-go reports `non-string key ...: %#v`.
#[derive(Debug)]
pub enum DecodeError {
    NonStringKey { prefix: String, key: String },
    /// go-yaml's decode failed (`go-yaml load error in ...`): the reset processor wraps it
    /// as `yaml: construct errors: line <document line>: ...`.
    GoYaml(String),
    Other(String),
}

struct Decoder<'d> {
    d: &'d YDoc,
    count: usize,
    /// compose-go converts keys after go-yaml has decoded the whole document, so a go-yaml
    /// failure anywhere wins over a non-string key.
    non_string: Option<DecodeError>,
}

/// Why go-yaml cannot construct a scalar.
#[derive(Debug)]
pub enum ScalarError {
    /// The tag does not match the resolved value (`!!int x`): a resolver failure.
    Resolve(String),
    /// A constructor failure at the node (`!!binary` that is not base64).
    Construct(String),
}

impl ScalarError {
    pub fn message(&self) -> &str {
        match self {
            ScalarError::Resolve(m) | ScalarError::Construct(m) => m,
        }
    }
}

fn constructor_error(n: &YNode, msg: &str) -> DecodeError {
    DecodeError::GoYaml(format!("go-yaml load error in constructor at L{}.C{}: {msg}", n.line, n.col))
}

fn scalar_error(n: &YNode, e: ScalarError) -> DecodeError {
    match e {
        ScalarError::Resolve(m) => DecodeError::GoYaml(format!("go-yaml load error in resolver at <unknown position>: {m}")),
        ScalarError::Construct(m) => constructor_error(n, &m),
    }
}

/// Go `%#v` of a value decoded into `interface{}`.
fn go_sharp_v_any(v: &Value, top: bool) -> String {
    match v {
        Value::Null if !top => String::from("interface {}(nil)"),
        Value::Seq(items) => {
            let inner: Vec<String> = items.iter().map(|i| go_sharp_v_any(i, false)).collect();
            format!("[]interface {{}}{{{}}}", inner.join(", "))
        }
        Value::Map(m) => {
            let inner: Vec<String> = m.iter().map(|(k, i)| format!("{}:{}", go_quote(k), go_sharp_v_any(i, false))).collect();
            format!("map[string]interface {{}}{{{}}}", inner.join(", "))
        }
        other => go_sharp_v(other),
    }
}

/// Decode the document root into an `any` value. Mappings whose keys are not all strings
/// are reported the way compose-go's `convertToStringKeysRecursive` reports them.
pub fn decode(d: &YDoc) -> Result<Value, DecodeError> {
    let mut dec = Decoder { d, count: 0, non_string: None };
    let v = dec.node(d.root, "")?;
    match dec.non_string {
        Some(e) => Err(e),
        None => Ok(v),
    }
}

/// What go-yaml decodes a key to (only scalars can be keys of a string map).
enum Key {
    Str(String),
    Other(String),
}

impl<'d> Decoder<'d> {
    fn bump(&mut self) -> Result<(), DecodeError> {
        self.count += 1;
        if self.count > MAX_DECODED_NODES {
            return Err(DecodeError::Other(String::from("yaml: document contains excessive aliasing")));
        }
        Ok(())
    }

    fn node(&mut self, n: usize, prefix: &str) -> Result<Value, DecodeError> {
        self.bump()?;
        let node = &self.d.nodes[n];
        match &node.kind {
            YKind::Alias(t) => self.node(*t, prefix),
            YKind::Scalar { value, style } => scalar(node.tag.as_deref(), value, *style).map_err(|e| scalar_error(node, e)),
            YKind::Seq(items) => {
                let items = items.clone();
                let mut out = Vec::with_capacity(items.len());
                for (i, it) in items.iter().enumerate() {
                    out.push(self.node(*it, &format!("{prefix}[{i}]"))?);
                }
                Ok(Value::Seq(out))
            }
            YKind::Map(_) => {
                let entries = self.effective_mapping(n)?;
                let mut m = Map::new();
                for (k, v) in entries {
                    let key = self.key(k)?;
                    let key = match key {
                        Key::Str(s) => s,
                        Key::Other(shown) => {
                            // go-yaml decodes the value too, then compose-go rejects the key
                            self.node(v, prefix)?;
                            if self.non_string.is_none() {
                                self.non_string = Some(DecodeError::NonStringKey { prefix: String::from(prefix), key: shown });
                            }
                            continue;
                        }
                    };
                    let p = if prefix.is_empty() { key.clone() } else { format!("{prefix}.{key}") };
                    let val = self.node(v, &p)?;
                    m.insert(key, val);
                }
                Ok(Value::Map(m))
            }
        }
    }

    fn key(&mut self, k: usize) -> Result<Key, DecodeError> {
        // an alias key is reported at the alias
        let at = &self.d.nodes[k];
        let mut t = k;
        let mut guard = 0;
        while let YKind::Alias(next) = self.d.nodes[t].kind {
            t = next;
            guard += 1;
            if guard > 1000 {
                break;
            }
        }
        let node = &self.d.nodes[t];
        match &node.kind {
            YKind::Scalar { value, style } => {
                let v = scalar(node.tag.as_deref(), value, *style).map_err(|e| scalar_error(node, e))?;
                Ok(match v {
                    Value::Str(s) => Key::Str(s),
                    other => Key::Other(go_sharp_v(&other)),
                })
            }
            _ => {
                // a sequence or mapping cannot be a Go map key
                let v = self.node(t, "")?;
                Err(constructor_error(at, &format!("cannot use '{}' as a map key; try decoding into yaml.Node", go_sharp_v_any(&v, true))))
            }
        }
    }

    /// `effectiveMapping`: the entries of a mapping with its `<<` merge keys applied
    /// (default config: the last `<<` key only; on a conflict the first owner wins: the
    /// mapping itself, then the merged mappings in order).
    fn effective_mapping(&mut self, n: usize) -> Result<Vec<(usize, usize)>, DecodeError> {
        let node = &self.d.nodes[n];
        let n = match node.kind {
            YKind::Alias(t) => {
                if !matches!(self.d.nodes[t].kind, YKind::Map(_)) {
                    return Err(constructor_error(node, "map merge requires map or sequence of maps as the value"));
                }
                t
            }
            _ => n,
        };
        let YKind::Map(content) = &self.d.nodes[n].kind else {
            return Err(constructor_error(&self.d.nodes[n], "map merge requires map or sequence of maps as the value"));
        };
        let content = content.clone();
        let mut target = Vec::new();
        let mut directive: Option<usize> = None;
        for pair in content.chunks(2) {
            if self.is_merge(pair[0]) {
                directive = Some(pair[1]);
                continue;
            }
            target.push((pair[0], pair[1]));
        }
        let Some(directive) = directive else { return Ok(target) };
        let mut sources: Vec<Vec<(usize, usize)>> = Vec::new();
        let candidates: Vec<usize> = match &self.d.nodes[directive].kind {
            YKind::Seq(items) => items.clone(),
            _ => alloc::vec![directive],
        };
        for c in candidates {
            sources.push(self.effective_mapping(c)?);
        }
        // mergekey.Merge with conflicts "" (first owner wins)
        let mut groups = alloc::vec![target];
        groups.extend(sources);
        let mut owners: BTreeMap<String, usize> = BTreeMap::new();
        let mut keys: Vec<Vec<Option<String>>> = Vec::new();
        for (g, entries) in groups.iter().enumerate() {
            let mut ks = Vec::new();
            for &(k, _) in entries {
                let kk = match self.key(k)? {
                    Key::Str(s) => Some(format!("s:{s}")),
                    Key::Other(s) => Some(format!("o:{s}")),
                };
                if let Some(kk) = &kk {
                    owners.entry(kk.clone()).or_insert(g);
                }
                ks.push(kk);
            }
            keys.push(ks);
        }
        let mut out = Vec::new();
        for (g, entries) in groups.iter().enumerate() {
            for (i, e) in entries.iter().enumerate() {
                if let Some(k) = &keys[g][i] {
                    if owners.get(k) == Some(&g) {
                        out.push(*e);
                    }
                }
            }
        }
        Ok(out)
    }

    fn is_merge(&self, k: usize) -> bool {
        let node = &self.d.nodes[k];
        match &node.kind {
            YKind::Scalar { value, style } => {
                node.tag.as_deref() == Some("!!merge") || (node.tag.is_none() && value == "<<" && *style == ScalarStyle::Plain)
            }
            _ => false,
        }
    }
}

/// Go `%#v` for a decoded key.
fn go_sharp_v(v: &Value) -> String {
    match v {
        Value::Null => String::from("<nil>"),
        Value::Str(s) => go_quote(s),
        Value::Float(f) => {
            let s = crate::value::go_format_float(*f, 64);
            if s.contains(['.', 'e', 'I', 'N']) { s } else { format!("{s}") }
        }
        Value::Uint(u) => format!("0x{u:x}"),
        other => other.go_sprint(),
    }
}

/// go-yaml v4 `resolve` + constructor for a scalar decoded into `any`.
pub fn scalar(tag: Option<&str>, value: &str, style: ScalarStyle) -> Result<Value, ScalarError> {
    let quoted = style != ScalarStyle::Plain;
    // indicatedString: !!str, or no tag / "!" with a quoted or block style
    if tag == Some("!!str") || ((tag.is_none() || tag == Some("!")) && quoted) {
        return Ok(Value::Str(String::from(value)));
    }
    let t = tag.unwrap_or("");
    let resolvable = matches!(t, "" | "!!str" | "!!bool" | "!!int" | "!!float" | "!!null" | "!!timestamp");
    if !resolvable {
        if t == "!!binary" {
            return base64_decode(value).ok_or_else(|| ScalarError::Construct(String::from("!!binary value contains invalid base64 data")));
        }
        return Ok(Value::Str(String::from(value)));
    }
    let (rtag, out) = resolve_plain(t, value);
    if t.is_empty() || t == rtag {
        return Ok(out);
    }
    if t == "!!float" && rtag == "!!int" {
        return Ok(match out {
            Value::Int(i) | Value::Int64(i) => Value::Float(i as f64),
            Value::Uint(u) => Value::Float(u as f64),
            o => o,
        });
    }
    Err(ScalarError::Resolve(format!("cannot construct {rtag} `{value}` as a {t}")))
}

/// A plain scalar as go-yaml decodes it into an `interface{}`.
pub fn scalar_plain(value: &str) -> Result<Value, String> {
    scalar(None, value, ScalarStyle::Plain).map_err(|e| String::from(e.message()))
}

/// The tag go-yaml resolves a plain scalar to (`!!str`, `!!int`, `!!null`, …).
pub fn resolve_tag(s: &str) -> &'static str {
    resolve_plain("", s).0
}

fn resolve_plain(tag: &str, s: &str) -> (&'static str, Value) {
    let hint = match s.as_bytes().first() {
        None => b'N',
        Some(b'+' | b'-') => b'S',
        Some(b'0'..=b'9') => b'D',
        Some(b'y' | b'Y' | b'n' | b'N' | b't' | b'T' | b'f' | b'F' | b'o' | b'O' | b'~' | b'<') => b'M',
        Some(b'.') => b'.',
        Some(_) => 0,
    };
    if hint == 0 {
        return ("!!str", Value::str(s));
    }
    match s {
        "true" | "True" | "TRUE" => return ("!!bool", Value::Bool(true)),
        "false" | "False" | "FALSE" => return ("!!bool", Value::Bool(false)),
        "" | "~" | "null" | "Null" | "NULL" => return ("!!null", Value::Null),
        ".nan" | ".NaN" | ".NAN" => return ("!!float", Value::Float(f64::NAN)),
        ".inf" | ".Inf" | ".INF" | "+.inf" | "+.Inf" | "+.INF" => return ("!!float", Value::Float(f64::INFINITY)),
        "-.inf" | "-.Inf" | "-.INF" => return ("!!float", Value::Float(f64::NEG_INFINITY)),
        "-0" | "-0.0" => return ("!!float", Value::Float(-0.0)),
        "<<" => return ("!!merge", Value::str("<<")),
        _ => {}
    }
    match hint {
        b'.' => {
            if let Some(f) = go_parse_float(s) {
                return ("!!float", Value::Float(f));
            }
        }
        b'D' | b'S' => {
            if tag.is_empty() || tag == "!!timestamp" {
                if let Some(t) = parse_timestamp(s) {
                    return ("!!timestamp", t);
                }
            }
            let plain: String = s.chars().filter(|c| *c != '_').collect();
            if let Some(i) = go_parse_int(&plain) {
                return ("!!int", Value::Int(i));
            }
            if let Some(u) = go_parse_uint(plain.strip_prefix('+').unwrap_or(&plain)) {
                return ("!!int", Value::Uint(u));
            }
            if yaml_style_float(&plain) {
                if let Some(f) = go_parse_float(&plain) {
                    return ("!!float", Value::Float(f));
                }
            }
        }
        _ => {}
    }
    ("!!str", Value::str(s))
}

/// `^[-+]?(?:\.[0-9]+|[0-9]+(?:\.[0-9]*)?)(?:[eE][-+]?[0-9]+)?$`
fn yaml_style_float(s: &str) -> bool {
    let b = s.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    let digits = |i: &mut usize| {
        let st = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i > st
    };
    if i < b.len() && b[i] == b'.' {
        i += 1;
        if !digits(&mut i) {
            return false;
        }
    } else {
        if !digits(&mut i) {
            return false;
        }
        if i < b.len() && b[i] == b'.' {
            i += 1;
            digits(&mut i);
        }
    }
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        if !digits(&mut i) {
            return false;
        }
    }
    i == b.len()
}

/// Go `strconv.ParseInt(s, 0, 64)` (underscores already removed by the caller, so a
/// literal `_` never reaches here).
pub fn go_parse_int(s: &str) -> Option<i64> {
    let (neg, body) = match s.as_bytes().first() {
        Some(b'+') => (false, &s[1..]),
        Some(b'-') => (true, &s[1..]),
        _ => (false, s),
    };
    let u = go_parse_uint_base0(body)?;
    if neg {
        if u <= i64::MAX as u64 + 1 { Some((u as i128).wrapping_neg() as i64) } else { None }
    } else if u <= i64::MAX as u64 {
        Some(u as i64)
    } else {
        None
    }
}

/// Go `strconv.ParseUint(s, 0, 64)`.
pub fn go_parse_uint(s: &str) -> Option<u64> {
    if s.starts_with(['+', '-']) {
        return None;
    }
    go_parse_uint_base0(s)
}

fn go_parse_uint_base0(s: &str) -> Option<u64> {
    if s.is_empty() {
        return None;
    }
    let b = s.as_bytes();
    let (base, digits) = if b[0] == b'0' && b.len() > 1 {
        match b[1] {
            b'x' | b'X' => (16, &s[2..]),
            b'o' | b'O' => (8, &s[2..]),
            b'b' | b'B' => (2, &s[2..]),
            _ => (8, &s[1..]),
        }
    } else {
        (10, s)
    };
    if digits.is_empty() {
        return None;
    }
    let mut v: u64 = 0;
    for c in digits.chars() {
        let d = c.to_digit(base)? as u64;
        v = v.checked_mul(base as u64)?.checked_add(d)?;
    }
    Some(v)
}

/// Go `strconv.ParseFloat(s, 64)` for the decimal forms go-yaml passes it (plus Go's own
/// extras: `inf`, `nan`, hex floats and underscores are not reached from YAML input here).
pub fn go_parse_float(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    if b.is_empty() {
        return None;
    }
    // Go accepts: [+-] digits [. digits] [e[+-]digits], ".5", "5.", "inf"/"infinity"/"nan" (case-insensitive)
    let body = s.strip_prefix(['+', '-']).unwrap_or(s);
    let lower = body.to_ascii_lowercase();
    if lower == "inf" || lower == "infinity" {
        return Some(if s.starts_with('-') { f64::NEG_INFINITY } else { f64::INFINITY });
    }
    if lower == "nan" {
        return Some(f64::NAN);
    }
    if lower.starts_with("0x") {
        return None;
    }
    if !yaml_style_float(s) {
        return None;
    }
    let f: f64 = s.parse().ok()?;
    if f.is_infinite() {
        // Go returns ±Inf with a range error: ParseFloat fails
        return None;
    }
    Some(f)
}

fn base64_decode(s: &str) -> Option<Value> {
    let mut bits: u32 = 0;
    let mut n = 0;
    let mut out = Vec::new();
    let mut pad = 0;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => {
                pad += 1;
                continue;
            }
            b'\n' | b'\r' => continue,
            _ => return None,
        };
        if pad > 0 {
            return None;
        }
        bits = (bits << 6) | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            out.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    Some(Value::Str(String::from_utf8_lossy(&out).into_owned()))
}

// ---------------------------------------------------------------------------------------
// Timestamps (go-yaml's parseTimestamp with Go's time.Parse, Local = UTC)

fn take_digits(s: &[u8], i: &mut usize, min: usize, max: usize) -> Option<u32> {
    let st = *i;
    while *i < s.len() && *i - st < max && s[*i].is_ascii_digit() {
        *i += 1;
    }
    if *i - st < min {
        return None;
    }
    core::str::from_utf8(&s[st..*i]).ok()?.parse().ok()
}

fn days_in(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 {
                29
            } else {
                28
            }
        }
    }
}

fn parse_timestamp(s: &str) -> Option<Value> {
    let b = s.as_bytes();
    // all formats start with YYYY-
    let mut i = 0;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    if i != 4 || i == b.len() || b[i] != b'-' {
        return None;
    }
    let year: i64 = s[..4].parse().ok()?;
    let mut i = 5;
    let month = take_digits(b, &mut i, 1, 2)?;
    if i >= b.len() || b[i] != b'-' {
        return None;
    }
    i += 1;
    let day = take_digits(b, &mut i, 1, 2)?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in(year, month) {
        return None;
    }
    let (mut hh, mut mm, mut ss, mut frac, mut frac_digits) = (0u32, 0u32, 0u32, 0u64, 0usize);
    let mut offset: Option<i32> = Some(0);
    let mut utc_named = true;
    if i < b.len() {
        let sep = b[i];
        if sep != b'T' && sep != b't' && sep != b' ' {
            return None;
        }
        i += 1;
        hh = take_digits(b, &mut i, 1, 2)?;
        if i >= b.len() || b[i] != b':' {
            return None;
        }
        i += 1;
        mm = take_digits(b, &mut i, 1, 2)?;
        if i >= b.len() || b[i] != b':' {
            return None;
        }
        i += 1;
        ss = take_digits(b, &mut i, 1, 2)?;
        if i < b.len() && b[i] == b'.' && i + 1 < b.len() && b[i + 1].is_ascii_digit() {
            i += 1;
            let st = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            let ds = &s[st..i];
            if ds.len() > 9 {
                return None;
            }
            frac_digits = ds.len();
            frac = ds.parse().ok()?;
            for _ in ds.len()..9 {
                frac *= 10;
            }
        }
        if hh > 23 || mm > 59 || ss > 59 {
            return None;
        }
        if sep == b' ' {
            if i != b.len() {
                return None;
            }
        } else {
            // Z07:00
            if i >= b.len() {
                return None;
            }
            if b[i] == b'Z' {
                i += 1;
            } else if b[i] == b'+' || b[i] == b'-' {
                let neg = b[i] == b'-';
                i += 1;
                let st = i;
                let oh = take_digits(b, &mut i, 2, 2)?;
                let _ = st;
                if i >= b.len() || b[i] != b':' {
                    return None;
                }
                i += 1;
                let om = take_digits(b, &mut i, 2, 2)?;
                if oh > 24 || om > 59 {
                    return None;
                }
                let o = (oh * 3600 + om * 60) as i32;
                offset = Some(if neg { -o } else { o });
                utc_named = o == 0;
            } else {
                return None;
            }
            if i != b.len() {
                return None;
            }
        }
    }
    let _ = frac_digits;
    let off = offset.unwrap_or(0);
    let mut go = format!("{year:04}-{month:02}-{day:02} {hh:02}:{mm:02}:{ss:02}");
    if frac > 0 {
        let mut f = format!("{frac:09}");
        while f.ends_with('0') {
            f.pop();
        }
        go.push('.');
        go.push_str(&f);
    }
    let sign = if off < 0 { '-' } else { '+' };
    let a = off.unsigned_abs();
    let zone = format!("{sign}{:02}{:02}", a / 3600, (a % 3600) / 60);
    if utc_named {
        go.push_str(" +0000 UTC");
    } else {
        go.push(' ');
        go.push_str(&zone);
        go.push(' ');
        go.push_str(&zone);
    }
    Some(Value::Time { text: String::from(s), go })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalars() {
        let p = |s: &str| scalar(None, s, ScalarStyle::Plain).unwrap();
        assert_eq!(p("010"), Value::Int(8));
        assert_eq!(p("0x1F"), Value::Int(31));
        assert_eq!(p("1_000"), Value::Int(1000));
        assert_eq!(p("yes"), Value::str("yes"));
        assert_eq!(p("True"), Value::Bool(true));
        assert_eq!(p("1e6"), Value::Float(1e6));
        assert_eq!(p("12345678901234567890"), Value::Uint(12345678901234567890));
        assert_eq!(p("~"), Value::Null);
        assert!(matches!(p("2024-01-02"), Value::Time { .. }));
        assert_eq!(p("1:30"), Value::str("1:30"));
    }
}
