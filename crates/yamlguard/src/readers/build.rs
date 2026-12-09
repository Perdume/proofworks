//! Documents as each reader builds them: the node tree of yamlguard's YAML
//! 1.2 parser walked with the reader's scalar rules, merge-key and
//! duplicate-key behaviour, key conversion, and stream-level rules.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::Limits;
use crate::compose::{Document, NodeId, NodeKind};
use crate::event::ScalarStyle;

use super::go::{self, R, V};
use super::java;
use super::js::{self, Js};
use super::python::{self, Py};
use super::ruby;
use super::{ParseError, ReadError, Reader, Refusal, Value};

pub(super) struct Built {
    pub docs: Vec<Value>,
}

/// What a reader made of each node of one document: `(node, as a key)` to
/// the value (for a key, the key as it ends up in the mapping: a string for
/// the JavaScript readers and Kubernetes).
pub(super) type Trace = BTreeMap<(NodeId, bool), Value>;

/// A refusal met while tracing: the document and the node it is about,
/// and the trace of that document up to the refusal (the collections
/// completed before it).
pub(super) struct Fail {
    pub error: ReadError,
    pub doc: usize,
    pub node: Option<NodeId>,
    pub partial: Trace,
}

/// The trace of every document of `docs` (yamlguard's tree of the whole
/// stream), or the reader's refusal. Kubernetes is go-yaml v2 with its JSON
/// conversion applied to each node; stream splitting is left to [`read`].
pub(super) fn trace(reader: Reader, docs: &[Document]) -> Result<Vec<Trace>, Fail> {
    let walk_as = if reader == Reader::Kubernetes { Reader::GoYamlV2 } else { reader };
    let docs = if reader == Reader::Actions { &docs[..docs.len().min(1)] } else { docs };
    let mut out = Vec::new();
    for d in docs {
        let mut w = Walker::new(walk_as, d);
        w.trace = Some(BTreeMap::new());
        let r = w.document();
        let mut t = w.trace.take().unwrap_or_default();
        t.retain(|_, v| !is_dropped(v));
        if reader == Reader::Kubernetes {
            t = t
                .into_iter()
                .filter_map(|((id, key), v)| {
                    let v = if key { go::k8s_key(&v).ok().map(Value::Str) } else { go::k8s_json(v).ok() }?;
                    Some(((id, key), v))
                })
                .collect();
        }
        if reader == Reader::Compose {
            // compose-go wants string keys all the way down.
            t.retain(|&(_, key), v| if key { matches!(v, Value::Str(_)) } else { string_keys(v.clone()).is_ok() });
        }
        if let Err(error) = r {
            return Err(Fail { error, doc: out.len(), node: w.failed.get(), partial: t });
        }
        out.push(t);
    }
    Ok(out)
}

/// Every scalar and alias of `doc` read on its own by `reader`, as a key
/// or a value (as it is used): the value as it ends up in the loaded data
/// (keys of the JavaScript readers and Kubernetes as strings, Kubernetes
/// values after the JSON round trip), or the refusal.
pub(super) fn scalars(reader: Reader, doc: &Document) -> BTreeMap<(NodeId, bool), Result<Value, Refusal>> {
    let mut uses: BTreeSet<(NodeId, bool)> = BTreeSet::new();
    uses.insert((doc.root, false));
    for n in &doc.nodes {
        match &n.kind {
            NodeKind::Mapping { entries, .. } => {
                for &(k, v) in entries {
                    uses.insert((k, true));
                    uses.insert((v, false));
                }
            }
            NodeKind::Sequence { items, .. } => {
                for &x in items {
                    uses.insert((x, false));
                }
            }
            _ => {}
        }
    }
    let mut w = Walker::new(reader, doc);
    let mut out = BTreeMap::new();
    for (id, key) in uses {
        let r = match &doc.nodes[id].kind {
            NodeKind::Scalar { value, style } => w.scalar(id, value, *style, key).map_err(|e| e.refusal),
            NodeKind::Alias { .. } if reader == Reader::Psych => Err(Refusal::AliasesDisabled),
            _ => continue,
        };
        let r = r.and_then(|v| if key { w.key_form(v) } else { w.value_form(v) });
        match r {
            Ok(v) if is_dropped(&v) => {}
            r => {
                out.insert((id, key), r);
            }
        }
    }
    out
}

type Res<T> = Result<T, ReadError>;

const MERGE: &str = "tag:yaml.org,2002:merge";
const STR: &str = "tag:yaml.org,2002:str";

/// Marks a value go-yaml v4 leaves out (a `<<` scalar that is not a key,
/// a mapping it refused as a soft error).
const DROPPED: &str = "\u{0}dropped";

fn dropped() -> Value {
    Value::Symbol(String::from(DROPPED))
}

fn is_dropped(v: &Value) -> bool {
    matches!(v, Value::Symbol(s) if s == DROPPED)
}

pub(super) fn read(reader: Reader, text: &str) -> Result<Built, Result<ReadError, ParseError>> {
    match reader {
        Reader::Kubernetes => return k8s(text),
        Reader::Compose => return compose(text),
        _ => {}
    }
    let docs = crate::load(text).map_err(Err)?;
    for d in &docs {
        d.check_expansion(&Limits::default()).map_err(Err)?;
    }
    if reader == Reader::Actions {
        if docs.len() > 1 {
            let mark = docs[1].nodes[docs[1].root].start;
            return Err(Ok(ReadError::new(Refusal::MultipleDocuments, mark, "the workflow parser reads one document; this stream has more")));
        }
        let Some(d) = docs.first() else {
            // The workflow parser yields no value at all for a stream with
            // no document.
            let mark = crate::Mark::default();
            return Err(Ok(ReadError::new(Refusal::EmptyFile, mark, describe(Refusal::EmptyFile))));
        };
        let mut w = Walker::new(reader, d);
        return w.document().map(|v| Built { docs: vec![v] }).map_err(Ok);
    }
    if docs.is_empty() && matches!(reader, Reader::JsYaml41 | Reader::JsYaml43) && js4_reads_a_document(text) {
        return Ok(Built { docs: vec![Value::Null] });
    }
    let mut out = Vec::new();
    for d in &docs {
        let mut w = Walker::new(reader, d);
        out.push(w.document().map_err(Ok)?);
    }
    Ok(Built { docs: out })
}

/// js-yaml 4's loadDocuments on a stream with no document: it appends a
/// line break when the text does not end in one, drops a BOM, skips
/// leading spaces, and reads a (null) document whenever more than one
/// character is left. So a comment-only file is `[null]`, an empty one `[]`.
fn js4_reads_a_document(text: &str) -> bool {
    if text.is_empty() {
        return false;
    }
    let mut units = text.encode_utf16().count();
    if !text.ends_with(['\n', '\r']) {
        units += 1;
    }
    let body = text.strip_prefix('\u{feff}');
    if body.is_some() {
        units -= 1;
    }
    let spaces = body.unwrap_or(text).bytes().take_while(|&b| b == b' ').count();
    spaces + 1 < units
}

/// What kubectl does: apimachinery's YAMLReader cuts the stream at lines
/// that start with `---`, and each piece is read by go-yaml v2 (its first
/// document) and converted to JSON.
fn k8s(text: &str) -> Result<Built, Result<ReadError, ParseError>> {
    // (offset of the piece in `text`, the piece)
    let mut chunks: Vec<(usize, String)> = Vec::new();
    let mut piece_at = 0usize;
    let mut buf = String::new();
    let lines = text.split_inclusive('\n');
    let mut offset = 0usize;
    for line in lines {
        if let Some(rest) = line.strip_prefix("---") {
            let trimmed = rest.trim();
            if !trimmed.is_empty() && !trimmed.starts_with('#') {
                let mark = mark_at(text, offset);
                return Err(Ok(ReadError::new(Refusal::Separator, mark, "kubectl's YAML reader accepts only a comment after `---`")));
            }
            if !buf.is_empty() {
                chunks.push((piece_at, core::mem::take(&mut buf)));
                offset += line.len();
                continue;
            }
        }
        if buf.is_empty() {
            piece_at = offset;
        }
        buf.push_str(line);
        offset += line.len();
    }
    if !buf.is_empty() {
        chunks.push((piece_at, buf));
    }
    let mut out = Vec::new();
    for (at, c) in &chunks {
        let at = *at;
        let docs = match crate::load(c) {
            Ok(d) => d,
            Err(e) => {
                // A piece cut out of a valid stream that is not valid YAML on
                // its own: go-yaml rejects it too.
                let mark = crate::Mark { index: at + e.mark.index, line: text[..at].matches('\n').count() + e.mark.line, column: e.mark.column };
                return Err(Ok(ReadError::new(Refusal::Syntax, mark, describe(Refusal::Syntax))));
            }
        };
        let Some(d) = docs.first() else {
            out.push(Value::Null);
            continue;
        };
        d.check_expansion(&Limits::default()).map_err(Err)?;
        let mut w = Walker::new(Reader::GoYamlV2, d);
        let v = w.document().map_err(Ok)?;
        let mark = d.nodes[d.root].start;
        let j = go::k8s_json(v).map_err(|r| Ok(ReadError::new(r, mark, describe(r))))?;
        out.push(j);
    }
    Ok(Built { docs: out })
}

fn mark_at(text: &str, offset: usize) -> crate::Mark {
    let offset = offset.min(text.len());
    let line = text[..offset].matches('\n').count();
    crate::Mark { index: offset, line, column: 0 }
}

/// Docker Compose: every document goes through compose-go's `!reset`
/// processing and go-yaml v4, must be a mapping with string keys, and is
/// merged over the documents before it.
fn compose(text: &str) -> Result<Built, Result<ReadError, ParseError>> {
    let docs = crate::load(text).map_err(Err)?;
    let mut model: Vec<(Value, Value)> = Vec::new();
    for d in &docs {
        d.check_expansion(&Limits::default()).map_err(Err)?;
        let mut w = Walker::new(Reader::Compose, d);
        let root_mark = d.nodes[d.root].start;
        let v = w.document().map_err(Ok)?;
        let v = string_keys(v).map_err(|r| Ok(ReadError::new(r, root_mark, describe(r))))?;
        let Value::Map(entries) = v else {
            return Err(Ok(ReadError::new(Refusal::TopLevel, root_mark, describe(Refusal::TopLevel))));
        };
        merge_compose(&mut model, entries);
    }
    if model.is_empty() {
        let mark = crate::Mark::default();
        return Err(Ok(ReadError::new(Refusal::EmptyFile, mark, describe(Refusal::EmptyFile))));
    }
    Ok(Built { docs: vec![Value::Map(model)] })
}

/// compose-go's convertToStringKeysRecursive.
fn string_keys(v: Value) -> Result<Value, Refusal> {
    Ok(match v {
        Value::Map(e) => {
            let mut out = Vec::new();
            for (k, x) in e {
                let Value::Str(_) = k else { return Err(Refusal::NonStringKey) };
                out.push((k, string_keys(x)?));
            }
            Value::Map(out)
        }
        Value::Seq(items) => Value::Seq(items.into_iter().map(string_keys).collect::<Result<_, _>>()?),
        other => other,
    })
}

fn merge_compose(model: &mut Vec<(Value, Value)>, entries: Vec<(Value, Value)>) {
    for (k, v) in entries {
        if let Some(slot) = model.iter_mut().find(|(k2, _)| *k2 == k) {
            match (&mut slot.1, v) {
                (Value::Map(a), Value::Map(b)) => merge_compose(a, b),
                (s, v) => *s = v,
            }
        } else {
            model.push((k, v));
        }
    }
}

pub(super) fn describe(r: Refusal) -> String {
    String::from(match r {
        Refusal::DuplicateKey => "a key appears twice in one mapping",
        Refusal::AliasesDisabled => "aliases are refused (YAML.load needs aliases: true)",
        Refusal::DisallowedClass => "a date or time is refused (YAML.load needs permitted_classes: [Date, Time])",
        Refusal::Merge => "a merge key `<<` whose value is not a mapping or a list of mappings",
        Refusal::Constructor => "a tag the reader has no constructor for",
        Refusal::NonStringKey => "a key that is not a string",
        Refusal::UnsupportedKey => "a key of a type the reader cannot use (a list, a mapping, null or a big integer)",
        Refusal::JsonUnsupported => "a value JSON cannot hold (NaN or infinity)",
        Refusal::Nondeterministic => "two keys become the same string, so the result depends on map order",
        Refusal::BadValue => "a value the reader fails to construct",
        Refusal::Version => "an unsupported %YAML version",
        Refusal::Separator => "text after `---` on the separator line",
        Refusal::MultipleDocuments => "more than one document",
        Refusal::EmptyFile => "nothing to read: no document (compose: no mapping in any document)",
        Refusal::TopLevel => "the top level is not a mapping",
        Refusal::Syntax => "the reader's parser rejects the text",
    })
}

struct Walker<'a> {
    reader: Reader,
    doc: &'a Document,
    /// A refusal go-yaml v3/v4 records and reports after the document
    /// (duplicate keys), unless a hard error comes first.
    soft: Option<ReadError>,
    py: Py,
    js: Js,
    trace: Option<Trace>,
    /// The node of the last refusal made.
    failed: core::cell::Cell<Option<NodeId>>,
}

impl<'a> Walker<'a> {
    fn new(reader: Reader, doc: &'a Document) -> Walker<'a> {
        let v11 = doc.version == Some((1, 1));
        Walker {
            reader,
            doc,
            soft: None,
            trace: None,
            failed: core::cell::Cell::new(None),
            py: match reader {
                Reader::Ruamel if v11 => Py::Ruamel11,
                Reader::Ruamel => Py::Ruamel12,
                _ => Py::PyYaml,
            },
            js: match reader {
                Reader::JsYaml41 => Js::V41,
                Reader::JsYaml43 => Js::V43,
                Reader::JsYaml5 => Js::V5,
                _ if v11 => Js::Eemeli11,
                _ => Js::Eemeli,
            },
        }
    }

    /// Records a node's value when tracing; `replace` for the final form
    /// of a key that was recorded as a scalar first.
    fn note(&mut self, id: NodeId, key: bool, v: &Value, replace: bool) {
        if let Some(t) = &mut self.trace {
            if replace || !t.contains_key(&(id, key)) {
                t.insert((id, key), v.clone());
            }
        }
    }

    /// A scalar key as it ends up in the loaded mapping.
    fn key_form(&self, v: Value) -> Result<Value, Refusal> {
        Ok(match self.reader {
            Reader::JsYaml41 | Reader::JsYaml43 => Value::Str(js::string_key4(&v).map_err(|_| Refusal::BadValue)?),
            Reader::JsYaml5 => Value::Str(js::js_string(&v)),
            Reader::EemeliYaml => Value::Str(if v == Value::Null { String::new() } else { js::js_string(&v) }),
            Reader::Actions => Value::Str(if v == Value::Null { String::from("null") } else { js::js_string(&v) }),
            Reader::Kubernetes => Value::Str(go::k8s_key(&v)?),
            Reader::Compose if !matches!(v, Value::Str(_)) && !is_dropped(&v) => return Err(Refusal::NonStringKey),
            _ => v,
        })
    }

    /// A scalar value as it ends up in the loaded data.
    fn value_form(&self, v: Value) -> Result<Value, Refusal> {
        match self.reader {
            Reader::Kubernetes => go::k8s_json(v),
            Reader::Actions if matches!(v, Value::Time { .. } | Value::Binary(_)) => Err(Refusal::BadValue),
            _ => Ok(v),
        }
    }

    fn err(&self, r: Refusal, id: NodeId) -> ReadError {
        self.failed.set(Some(id));
        ReadError::new(r, self.doc.nodes[id].start, describe(r))
    }

    fn document(&mut self) -> Res<Value> {
        let root = self.doc.root;
        let v = match self.reader {
            Reader::Actions => self.actions(root)?,
            _ => self.node(root)?,
        };
        // eemeli finds duplicate keys while composing, before anything else;
        // nothing else in its walk can fail, so checking after the walk
        // gives the same result and lets a trace keep the mappings.
        if self.reader == Reader::EemeliYaml {
            self.eemeli_dups()?;
        }
        if let Some(e) = self.soft.take() {
            return Err(e);
        }
        Ok(if is_dropped(&v) { Value::Null } else { v })
    }

    fn resolve(&self, id: NodeId) -> NodeId {
        self.doc.resolve(id)
    }

    fn kind(&self, id: NodeId) -> &'a NodeKind {
        &self.doc.nodes[id].kind
    }

    fn tag(&self, id: NodeId) -> Option<&'a str> {
        self.doc.nodes[id].tag.as_deref()
    }

    fn node(&mut self, id: NodeId) -> Res<Value> {
        match self.kind(id) {
            NodeKind::Alias { target } => {
                if self.reader == Reader::Psych {
                    return Err(self.err(Refusal::AliasesDisabled, id));
                }
                self.node(*target)
            }
            NodeKind::Scalar { value, style } => self.scalar(id, value, *style, false),
            NodeKind::Sequence { items, .. } => {
                self.collection_tag(id, false)?;
                let mut out = Vec::new();
                for &i in items {
                    let v = self.node(i)?;
                    if !is_dropped(&v) {
                        out.push(v);
                    }
                }
                Ok(Value::Seq(out))
            }
            NodeKind::Mapping { .. } => {
                self.collection_tag(id, true)?;
                let v = self.mapping(id)?;
                self.note(id, false, &v, false);
                Ok(v)
            }
        }
    }

    /// An explicit tag on a collection: the readers with a fixed set of
    /// constructors refuse the ones they do not know.
    fn collection_tag(&self, id: NodeId, map: bool) -> Res<()> {
        let Some(t) = self.tag(id) else { return Ok(()) };
        let known = t == "!" || t == if map { "tag:yaml.org,2002:map" } else { "tag:yaml.org,2002:seq" };
        let strict = matches!(self.reader, Reader::PyYaml | Reader::Ruamel | Reader::SnakeYaml | Reader::JsYaml41 | Reader::JsYaml43 | Reader::JsYaml5);
        if strict && !known {
            return Err(self.err(Refusal::Constructor, id));
        }
        Ok(())
    }

    // ---- scalars ----

    fn scalar(&mut self, id: NodeId, value: &str, style: ScalarStyle, key: bool) -> Res<Value> {
        let tag = self.tag(id);
        let plain = style == ScalarStyle::Plain;
        let r: Result<Value, Refusal> = match self.reader {
            Reader::PyYaml | Reader::Ruamel => self.py_scalar(tag, value, plain, key),
            Reader::Psych => ruby::deserialize(tag, value, !plain && tag.is_none()),
            Reader::SnakeYaml => match tag {
                None | Some("!") => {
                    let implicit = (plain && tag.is_none()) || tag == Some("!");
                    let t = if implicit { java::resolve(value) } else { java::Tag::Str };
                    java::construct(t, value)
                }
                Some(t) => java::explicit(t, value),
            },
            Reader::GoYamlV2 | Reader::Kubernetes => self.go_scalar(V::V2, tag, value, plain),
            Reader::GoYamlV3 => self.go_scalar(V::V3, tag, value, plain),
            Reader::Compose => {
                if tag == Some("!reset") {
                    Ok(dropped())
                } else {
                    self.go_scalar(V::V4, tag.filter(|t| *t != "!override"), value, plain)
                }
            }
            Reader::JsYaml41 | Reader::JsYaml43 => match tag {
                None if plain => {
                    let t = js::resolve4(self.js, value);
                    js::construct4(self.js, t, value)
                }
                None => Ok(Value::Str(String::from(value))),
                Some("!") => Ok(if plain && value.is_empty() { Value::Null } else { Value::Str(String::from(value)) }),
                Some(t) => js::explicit4(self.js, t, if plain && value.is_empty() { None } else { Some(value) }),
            },
            Reader::JsYaml5 => match tag {
                None if plain => Ok(js::resolve5(value)),
                None | Some("!") => Ok(Value::Str(String::from(value))),
                Some(t) => js::explicit5(t, value),
            },
            Reader::EemeliYaml | Reader::Actions => match tag {
                None if plain => Ok(js::resolve_eemeli(self.js, value)),
                None | Some("!") => Ok(Value::Str(String::from(value))),
                Some(t) => Ok(js::explicit_eemeli(self.js, t, value)),
            },
        };
        let v = r.map_err(|e| self.err(e, id))?;
        self.note(id, key, &v, false);
        Ok(v)
    }

    fn py_scalar(&self, tag: Option<&str>, value: &str, plain: bool, key: bool) -> Result<Value, Refusal> {
        let py = self.py;
        match tag {
            None | Some("!") => {
                let implicit = (plain && tag.is_none()) || tag == Some("!");
                if !implicit {
                    return Ok(Value::Str(String::from(value)));
                }
                let t = python::resolve(py, value);
                if key && t == python::Tag::Value {
                    return Ok(Value::Str(String::from(value)));
                }
                python::construct(py, t, value)
            }
            Some(t) => match t.strip_prefix("tag:yaml.org,2002:") {
                Some("null") => Ok(Value::Null),
                Some("bool") => python::construct_bool(value),
                Some("int") => python::construct_int(py, value),
                Some("float") => python::construct_float(py, value),
                Some("timestamp") => python::construct_timestamp(py, value),
                Some("str") => Ok(Value::Str(String::from(value))),
                Some("binary") => python::construct_binary(value),
                Some("value") if key => Ok(Value::Str(String::from(value))),
                _ => Err(Refusal::Constructor),
            },
        }
    }

    /// The short tag go-yaml v3/v4 give a scalar node before decoding.
    fn go_node_tag(&self, v: V, tag: Option<&str>, value: &str, plain: bool) -> String {
        match tag {
            Some(t) if t != "!" => go::short_tag(t),
            Some(_) if v == V::V4 => String::from("!"),
            _ if !plain => String::from("!!str"),
            _ if v == V::V3 && value == "<<" => String::from("!!merge"),
            _ => match go::resolve(v, "", value) {
                Ok(R::Null) => String::from("!!null"),
                Ok(R::Bool(_)) => String::from("!!bool"),
                Ok(R::Int(_)) => String::from("!!int"),
                Ok(R::Float(_)) => String::from("!!float"),
                Ok(R::Time(..)) => String::from("!!timestamp"),
                Ok(R::Merge) => String::from("!!merge"),
                _ => String::from("!!str"),
            },
        }
    }

    fn go_scalar(&self, v: V, tag: Option<&str>, value: &str, plain: bool) -> Result<Value, Refusal> {
        let text = || Value::Str(String::from(value));
        let (rtag, r) = if v == V::V2 {
            if tag.is_none() && !plain {
                return Ok(text());
            }
            let t = tag.map(go::short_tag).unwrap_or_default();
            if t == "!!binary" {
                return go::base64(value).map(go::bytes_value).ok_or(Refusal::BadValue);
            }
            (t.clone(), go::resolve(v, &t, value)?)
        } else {
            let t = self.go_node_tag(v, tag, value, plain);
            if t == "!!str" || (t == "!" && !plain) {
                return Ok(text());
            }
            if t == "!!binary" {
                return go::base64(value).map(go::bytes_value).ok_or(Refusal::BadValue);
            }
            (t.clone(), go::resolve(v, &t, value)?)
        };
        let _ = rtag;
        Ok(match r {
            R::Null => Value::Null,
            R::Bool(b) => Value::Bool(b),
            R::Int(i) => Value::Int(i),
            R::Float(f) => Value::Float(f),
            R::Str | R::Other => text(),
            R::Merge => {
                if v == V::V4 {
                    dropped()
                } else {
                    text()
                }
            }
            R::Time(days, nanos) => {
                if v == V::V2 {
                    text()
                } else {
                    Value::Time { days, nanos }
                }
            }
        })
    }

    // ---- mappings ----

    fn entries(&self, id: NodeId) -> &'a [(NodeId, NodeId)] {
        match self.kind(id) {
            NodeKind::Mapping { entries, .. } => entries,
            _ => &[],
        }
    }

    fn key(&mut self, id: NodeId) -> Res<Value> {
        match self.kind(id) {
            NodeKind::Scalar { value, style } => self.scalar(id, value, *style, true),
            _ => self.node(id),
        }
    }

    fn mapping(&mut self, id: NodeId) -> Res<Value> {
        match self.reader {
            Reader::PyYaml | Reader::Ruamel => self.py_mapping(id),
            Reader::Psych => self.ruby_mapping(id),
            Reader::SnakeYaml => self.java_mapping(id),
            Reader::GoYamlV2 | Reader::Kubernetes => {
                let mut out = Vec::new();
                self.go2_into(id, &mut out)?;
                Ok(Value::Map(out))
            }
            Reader::GoYamlV3 => {
                let mut out = Vec::new();
                if !self.go3_into(id, &mut out, None)? {
                    return Ok(dropped());
                }
                Ok(Value::Map(out))
            }
            Reader::Compose => self.go4_mapping(id),
            Reader::JsYaml41 | Reader::JsYaml43 => self.js4_mapping(id),
            Reader::JsYaml5 => self.js5_mapping(id),
            Reader::EemeliYaml => self.eemeli_mapping(id),
            Reader::Actions => self.actions(id),
        }
    }

    /// Whether a key node is a merge key for the readers that resolve `<<`
    /// as a tag (Python, Java): plain untagged or `!`-tagged `<<`, or `!!merge`.
    fn merge_key_by_tag(&self, k: NodeId) -> bool {
        match self.kind(k) {
            NodeKind::Scalar { value, style } => match self.tag(k) {
                Some(MERGE) => true,
                None => *style == ScalarStyle::Plain && value == "<<",
                Some("!") => value == "<<",
                _ => false,
            },
            _ => false,
        }
    }

    // Python: flatten_mapping, then dict assignment.
    fn py_flatten(&mut self, id: NodeId) -> Res<(Vec<(NodeId, NodeId)>, bool)> {
        let mut merge: Vec<(NodeId, NodeId)> = Vec::new();
        let mut rest: Vec<(NodeId, NodeId)> = Vec::new();
        let mut merged = false;
        for &(k, v) in self.entries(id) {
            if !self.merge_key_by_tag(k) {
                rest.push((k, v));
                continue;
            }
            if merged && self.reader == Reader::Ruamel {
                return Err(self.err(Refusal::DuplicateKey, k));
            }
            merged = true;
            let vt = self.resolve(v);
            match self.kind(vt) {
                NodeKind::Mapping { .. } => {
                    let (m, _) = self.py_flatten(vt)?;
                    merge.extend(m);
                }
                NodeKind::Sequence { items, .. } => {
                    let mut sub = Vec::new();
                    for &s in items {
                        let st = self.resolve(s);
                        if !matches!(self.kind(st), NodeKind::Mapping { .. }) {
                            return Err(self.err(Refusal::Merge, s));
                        }
                        sub.push(self.py_flatten(st)?.0);
                    }
                    for m in sub.into_iter().rev() {
                        merge.extend(m);
                    }
                }
                _ => return Err(self.err(Refusal::Merge, v)),
            }
        }
        merge.extend(rest);
        Ok((merge, merged))
    }

    fn py_mapping(&mut self, id: NodeId) -> Res<Value> {
        let (entries, merged) = self.py_flatten(id)?;
        let check = self.reader == Reader::Ruamel && !merged;
        let mut out: Vec<(Value, Value)> = Vec::new();
        for (k, v) in entries {
            let mut key = self.key(k)?;
            if let Value::Seq(items) = key {
                if self.reader == Reader::Ruamel {
                    key = Value::Tuple(items);
                } else {
                    return Err(self.err(Refusal::UnsupportedKey, k));
                }
            }
            if matches!(key, Value::Map(_) | Value::Seq(_)) || contains_unhashable(&key) {
                return Err(self.err(Refusal::UnsupportedKey, k));
            }
            let val = self.node(v)?;
            if let Some(slot) = out.iter_mut().find(|(k2, _)| python::key_eq(k2, &key)) {
                if check {
                    return Err(self.err(Refusal::DuplicateKey, k));
                }
                slot.1 = val;
            } else {
                out.push((key, val));
            }
        }
        Ok(Value::Map(out))
    }

    // Ruby: revive_hash.
    fn ruby_mapping(&mut self, id: NodeId) -> Res<Value> {
        let mut out: Vec<(Value, Value)> = Vec::new();
        fn put(out: &mut Vec<(Value, Value)>, k: Value, v: Value) {
            if let Some(slot) = out.iter_mut().find(|(k2, _)| ruby::key_eq(k2, &k)) {
                slot.1 = v;
            } else {
                out.push((k, v));
            }
        }
        for &(k, v) in self.entries(id) {
            let key = self.key(k)?;
            let val = self.node(v)?;
            let is_merge = key == Value::Str(String::from("<<")) && self.tag(k) != Some(STR);
            if !is_merge {
                put(&mut out, key, val);
                continue;
            }
            match (self.kind(v), &val) {
                (NodeKind::Alias { .. } | NodeKind::Mapping { .. }, Value::Map(m)) => {
                    for (a, b) in m.clone() {
                        put(&mut out, a, b);
                    }
                }
                (NodeKind::Sequence { .. }, Value::Seq(items)) if items.iter().all(|x| matches!(x, Value::Map(_))) => {
                    let mut h: Vec<(Value, Value)> = Vec::new();
                    for x in items.iter().rev() {
                        if let Value::Map(m) = x {
                            for (a, b) in m.clone() {
                                put(&mut h, a, b);
                            }
                        }
                    }
                    for (a, b) in h {
                        put(&mut out, a, b);
                    }
                }
                _ => put(&mut out, key, val),
            }
        }
        Ok(Value::Map(out))
    }

    // Java: processDuplicateKeys, mergeNode, then LinkedHashMap.put.
    fn java_flatten(&mut self, id: NodeId) -> Res<Vec<(NodeId, NodeId, Value)>> {
        // processDuplicateKeys: keep the last of equal keys
        let mut kept: Vec<(NodeId, NodeId, Option<Value>)> = Vec::new();
        for &(k, v) in self.entries(id) {
            if self.merge_key_by_tag(k) {
                kept.push((k, v, None));
                continue;
            }
            let key = self.key(k)?;
            if let Some(pos) = kept.iter().position(|(_, _, kk)| kk.as_ref().is_some_and(|x| java::key_eq(x, &key))) {
                kept.remove(pos);
            }
            kept.push((k, v, Some(key)));
        }
        if kept.iter().all(|e| e.2.is_some()) {
            return Ok(kept.into_iter().map(|(k, v, key)| (k, v, key.unwrap_or(Value::Null))).collect());
        }
        let mut values: Vec<(NodeId, NodeId, Value)> = Vec::new();
        self.java_merge(&kept, true, &mut values)?;
        Ok(values)
    }

    fn java_merge(&mut self, entries: &[(NodeId, NodeId, Option<Value>)], preferred: bool, values: &mut Vec<(NodeId, NodeId, Value)>) -> Res<()> {
        for (k, v, key) in entries {
            let (k, v) = (*k, *v);
            match key {
                Some(key) => {
                    if let Some(pos) = values.iter().position(|(_, _, x)| java::key_eq(x, key)) {
                        if preferred {
                            values[pos] = (k, v, key.clone());
                        }
                    } else {
                        values.push((k, v, key.clone()));
                    }
                }
                None => {
                    let vt = self.resolve(v);
                    match self.kind(vt) {
                        NodeKind::Mapping { .. } => {
                            let sub = self.java_source(vt)?;
                            self.java_merge(&sub, false, values)?;
                        }
                        NodeKind::Sequence { items, .. } => {
                            for &s in items {
                                let st = self.resolve(s);
                                if !matches!(self.kind(st), NodeKind::Mapping { .. }) {
                                    return Err(self.err(Refusal::Merge, s));
                                }
                                let sub = self.java_source(st)?;
                                self.java_merge(&sub, false, values)?;
                            }
                        }
                        _ => return Err(self.err(Refusal::Merge, v)),
                    }
                }
            }
        }
        Ok(())
    }

    /// The entries of a merge source: flattened as when it was constructed.
    fn java_source(&mut self, id: NodeId) -> Res<Vec<(NodeId, NodeId, Option<Value>)>> {
        Ok(self.java_flatten(id)?.into_iter().map(|(k, v, key)| (k, v, Some(key))).collect())
    }

    fn java_mapping(&mut self, id: NodeId) -> Res<Value> {
        let entries = self.java_flatten(id)?;
        let mut out: Vec<(Value, Value)> = Vec::new();
        for (_, v, key) in entries {
            let val = self.node(v)?;
            if let Some(slot) = out.iter_mut().find(|(k2, _)| java::key_eq(k2, &key)) {
                slot.1 = val;
            } else {
                out.push((key, val));
            }
        }
        Ok(Value::Map(out))
    }

    // go-yaml v2: entries in order, merges override what is there.
    fn go2_is_merge(&self, k: NodeId) -> bool {
        match self.kind(k) {
            NodeKind::Scalar { value, style } => {
                value == "<<"
                    && match self.tag(k) {
                        None => *style == ScalarStyle::Plain,
                        Some("!") => true,
                        Some(t) => t == MERGE,
                    }
            }
            _ => false,
        }
    }

    fn go_set(out: &mut Vec<(Value, Value)>, k: Value, v: Value) {
        if let Some(slot) = out.iter_mut().find(|(k2, _)| go::key_eq(k2, &k)) {
            slot.1 = v;
        } else {
            out.push((k, v));
        }
    }

    fn go2_into(&mut self, id: NodeId, out: &mut Vec<(Value, Value)>) -> Res<()> {
        for &(k, v) in self.entries(id) {
            if self.go2_is_merge(k) {
                match self.kind(v) {
                    NodeKind::Mapping { .. } => self.go2_into(v, out)?,
                    NodeKind::Alias { target } => {
                        if !matches!(self.kind(*target), NodeKind::Mapping { .. }) {
                            return Err(self.err(Refusal::Merge, v));
                        }
                        self.go2_into(*target, out)?;
                    }
                    NodeKind::Sequence { items, .. } => {
                        for &s in items.iter().rev() {
                            let st = self.resolve(s);
                            if !matches!(self.kind(st), NodeKind::Mapping { .. }) {
                                return Err(self.err(Refusal::Merge, s));
                            }
                            self.go2_into(st, out)?;
                        }
                    }
                    _ => return Err(self.err(Refusal::Merge, v)),
                }
                continue;
            }
            let key = self.key(k)?;
            if matches!(key, Value::Map(_) | Value::Seq(_)) {
                return Err(self.err(Refusal::UnsupportedKey, k));
            }
            let val = self.node(v)?;
            Self::go_set(out, key, val);
        }
        Ok(())
    }

    /// go-yaml's uniqueKeys check: two keys with the same node kind and text.
    fn go_textual_dup(&self, id: NodeId) -> Option<NodeId> {
        let e = self.entries(id);
        for i in 0..e.len() {
            for j in i + 1..e.len() {
                if self.go_node_text(e[i].0) == self.go_node_text(e[j].0) {
                    return Some(e[j].0);
                }
            }
        }
        None
    }

    fn go_node_text(&self, id: NodeId) -> (u8, &'a str) {
        match self.kind(id) {
            NodeKind::Scalar { value, .. } => (0, value.as_str()),
            NodeKind::Alias { .. } => (1, self.alias_name(id)),
            NodeKind::Sequence { .. } => (2, ""),
            NodeKind::Mapping { .. } => (3, ""),
        }
    }

    fn alias_name(&self, id: NodeId) -> &'a str {
        let t = self.resolve(id);
        self.doc.nodes[t].anchor.as_deref().unwrap_or("")
    }

    fn go3_is_merge(&self, k: NodeId) -> bool {
        match self.kind(k) {
            NodeKind::Scalar { value, style } => {
                value == "<<"
                    && match self.tag(k) {
                        None | Some("!") => *style == ScalarStyle::Plain,
                        Some(t) => t == MERGE,
                    }
            }
            _ => false,
        }
    }

    /// go-yaml v3 `mapping` into `out`; false when the mapping is refused
    /// with a duplicate key (recorded as a soft error).
    fn go3_into(&mut self, id: NodeId, out: &mut Vec<(Value, Value)>, merged: Option<&mut Vec<Value>>) -> Res<bool> {
        if let Some(d) = self.go_textual_dup(id) {
            if self.soft.is_none() {
                self.soft = Some(self.err(Refusal::DuplicateKey, d));
            }
            return Ok(false);
        }
        let mut merge_node: Option<NodeId> = None;
        let mut merged = merged;
        for &(k, v) in self.entries(id) {
            if self.go3_is_merge(k) {
                merge_node = Some(v);
                continue;
            }
            let key = self.key(k)?;
            if is_dropped(&key) {
                continue;
            }
            if let Some(m) = merged.as_deref_mut() {
                if m.iter().any(|x| go::key_eq(x, &key)) {
                    continue;
                }
                m.push(key.clone());
            }
            if matches!(key, Value::Map(_) | Value::Seq(_)) {
                return Err(self.err(Refusal::UnsupportedKey, k));
            }
            let val = self.node(v)?;
            if !is_dropped(&val) {
                Self::go_set(out, key, val);
            }
        }
        if let Some(mn) = merge_node {
            let mut fields: Vec<Value> = match merged {
                Some(m) => core::mem::take(m),
                None => {
                    let mut f = Vec::new();
                    for &(k, _) in self.entries(id) {
                        let key = self.key(k)?;
                        if matches!(key, Value::Map(_) | Value::Seq(_)) {
                            return Err(self.err(Refusal::UnsupportedKey, k));
                        }
                        f.push(key);
                    }
                    f
                }
            };
            let sources: Vec<NodeId> = match self.kind(mn) {
                NodeKind::Mapping { .. } => vec![mn],
                NodeKind::Alias { target } => {
                    if !matches!(self.kind(*target), NodeKind::Mapping { .. }) {
                        return Err(self.err(Refusal::Merge, mn));
                    }
                    vec![*target]
                }
                NodeKind::Sequence { items, .. } => {
                    let mut s = Vec::new();
                    for &i in items {
                        let it = self.resolve(i);
                        if !matches!(self.kind(it), NodeKind::Mapping { .. }) {
                            return Err(self.err(Refusal::Merge, i));
                        }
                        s.push(it);
                    }
                    s
                }
                _ => return Err(self.err(Refusal::Merge, mn)),
            };
            for s in sources {
                self.go3_into(s, out, Some(&mut fields))?;
            }
        }
        Ok(true)
    }

    // go-yaml v4 (compose-go): duplicate keys by text, `<<` sources merged
    // with explicit keys first, then the sources in order; compose-go
    // drops `!reset` entries first.
    fn go4_is_merge(&self, k: NodeId) -> bool {
        match self.kind(k) {
            NodeKind::Scalar { value, style } => match self.tag(k) {
                Some(t) => t == MERGE,
                None => *style == ScalarStyle::Plain && value == "<<",
            },
            _ => false,
        }
    }

    fn reset_dropped(&self, v: NodeId) -> bool {
        self.tag(v) == Some("!reset") || self.tag(self.resolve(v)) == Some("!reset")
    }

    fn go4_effective(&mut self, id: NodeId) -> Res<Option<Vec<(NodeId, NodeId)>>> {
        // compose-go's ResetProcessor: keys by text must be unique
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for &(k, _) in self.entries(id) {
            let (_, t) = self.go_node_text(k);
            if !seen.insert(t) {
                return Err(self.err(Refusal::DuplicateKey, k));
            }
        }
        if let Some(d) = self.go_textual_dup(id) {
            if self.soft.is_none() {
                self.soft = Some(self.err(Refusal::DuplicateKey, d));
            }
            return Ok(None);
        }
        let mut target: Vec<(NodeId, NodeId)> = Vec::new();
        let mut directives: Vec<NodeId> = Vec::new();
        for &(k, v) in self.entries(id) {
            if self.reset_dropped(v) {
                continue;
            }
            if self.go4_is_merge(k) {
                directives.push(v);
            } else {
                target.push((k, v));
            }
        }
        let Some(&last) = directives.last() else {
            return Ok(Some(target));
        };
        let candidates: Vec<NodeId> = match self.kind(last) {
            NodeKind::Sequence { items, .. } => items.clone(),
            _ => vec![last],
        };
        let mut groups: Vec<Vec<(NodeId, NodeId)>> = vec![target];
        for c in candidates {
            let ct = self.resolve(c);
            if !matches!(self.kind(ct), NodeKind::Mapping { .. }) {
                return Err(self.err(Refusal::Merge, c));
            }
            if let Some(src) = self.go4_effective(ct)? {
                groups.push(src);
            }
        }
        // owners: the first group that has the key
        let mut owners: Vec<(Value, usize)> = Vec::new();
        let mut keyed: Vec<Vec<(NodeId, NodeId, Value)>> = Vec::new();
        for (g, entries) in groups.iter().enumerate() {
            let mut ks = Vec::new();
            for &(k, v) in entries {
                let key = self.key(k)?;
                if matches!(key, Value::Map(_) | Value::Seq(_)) {
                    return Err(self.err(Refusal::UnsupportedKey, k));
                }
                if !owners.iter().any(|(x, _)| go::key_eq(x, &key)) {
                    owners.push((key.clone(), g));
                }
                ks.push((k, v, key));
            }
            keyed.push(ks);
        }
        let mut result = Vec::new();
        for (g, ks) in keyed.into_iter().enumerate() {
            for (k, v, key) in ks {
                let owner = owners.iter().find(|(x, _)| go::key_eq(x, &key)).map(|(_, o)| *o);
                if owner.is_none() || owner == Some(g) {
                    result.push((k, v));
                }
            }
        }
        Ok(Some(result))
    }

    fn go4_mapping(&mut self, id: NodeId) -> Res<Value> {
        let Some(entries) = self.go4_effective(id)? else {
            return Ok(dropped());
        };
        let mut out = Vec::new();
        for (k, v) in entries {
            let key = self.key(k)?;
            if is_dropped(&key) {
                continue;
            }
            if matches!(key, Value::Map(_) | Value::Seq(_)) {
                return Err(self.err(Refusal::UnsupportedKey, k));
            }
            let val = self.node(v)?;
            if !is_dropped(&val) {
                Self::go_set(&mut out, key, val);
            }
        }
        Ok(Value::Map(out))
    }

    // js-yaml 4: storeMappingPair / mergeMappings on a plain object.
    fn js4_mapping(&mut self, id: NodeId) -> Res<Value> {
        let mut out: Vec<(String, Value)> = Vec::new();
        let mut overridable: BTreeSet<String> = BTreeSet::new();
        for &(k, v) in self.entries(id) {
            let key = self.key(k)?;
            let val = self.node(v)?;
            let is_merge = match self.kind(k) {
                NodeKind::Scalar { value, style } => value == "<<" && ((self.tag(k).is_none() && *style == ScalarStyle::Plain) || self.tag(k) == Some(MERGE)),
                _ => false,
            };
            if is_merge {
                let sources: Vec<Value> = match val {
                    Value::Seq(items) => items,
                    other => vec![other],
                };
                for src in sources {
                    let pairs: Vec<(String, Value)> = match src {
                        Value::Map(m) => m.into_iter().map(|(a, b)| (js::js_string(&a), b)).collect(),
                        Value::Seq(items) => items.into_iter().enumerate().map(|(i, b)| (i.to_string(), b)).collect(),
                        Value::Time { .. } => Vec::new(),
                        Value::Binary(b) => b.into_iter().enumerate().map(|(i, x)| (i.to_string(), Value::Num(x as f64))).collect(),
                        _ => return Err(self.err(Refusal::Merge, v)),
                    };
                    for (a, b) in pairs {
                        if !out.iter().any(|(x, _)| *x == a) {
                            out.push((a.clone(), b));
                            overridable.insert(a);
                        }
                    }
                }
                continue;
            }
            let ks = js::string_key4(&key).map_err(|_| self.err(Refusal::BadValue, k))?;
            self.note(k, true, &Value::Str(ks.clone()), true);
            let exists = out.iter().position(|(x, _)| *x == ks);
            if exists.is_some() && !overridable.contains(&ks) {
                return Err(self.err(Refusal::DuplicateKey, k));
            }
            match exists {
                Some(p) => out[p].1 = val,
                None => out.push((ks.clone(), val)),
            }
            overridable.remove(&ks);
        }
        Ok(Value::Map(out.into_iter().map(|(a, b)| (Value::Str(a), b)).collect()))
    }

    // js-yaml 5: the object map of CORE_SCHEMA (no merge keys).
    fn js5_mapping(&mut self, id: NodeId) -> Res<Value> {
        let mut out: Vec<(String, Value)> = Vec::new();
        for &(k, v) in self.entries(id) {
            let key = self.key(k)?;
            let val = self.node(v)?;
            if matches!(key, Value::Seq(_) | Value::Map(_)) {
                return Err(self.err(Refusal::UnsupportedKey, k));
            }
            let ks = js::js_string(&key);
            self.note(k, true, &Value::Str(ks.clone()), true);
            if out.iter().any(|(x, _)| *x == ks) {
                return Err(self.err(Refusal::DuplicateKey, k));
            }
            out.push((ks, val));
        }
        Ok(Value::Map(out.into_iter().map(|(a, b)| (Value::Str(a), b)).collect()))
    }

    // eemeli/yaml: duplicate keys are found while composing (keys equal by
    // resolved value, `===`), then toJS turns keys into strings.
    fn eemeli_dups(&mut self) -> Res<()> {
        for id in 0..self.doc.nodes.len() {
            let e = self.entries(id);
            if e.is_empty() {
                continue;
            }
            let mut keys: Vec<Option<Value>> = Vec::new();
            for &(k, _) in e {
                let v = match self.kind(k) {
                    NodeKind::Scalar { value, style } => Some(self.scalar(k, value, *style, true)?),
                    _ => None,
                };
                for prev in &keys {
                    if let (Some(a), Some(b)) = (prev, &v) {
                        if js_strict_eq(a, b) {
                            return Err(self.err(Refusal::DuplicateKey, k));
                        }
                    }
                }
                keys.push(v);
            }
        }
        Ok(())
    }

    fn eemeli_mapping(&mut self, id: NodeId) -> Res<Value> {
        let mut out: Vec<(String, Value)> = Vec::new();
        for &(k, v) in self.entries(id) {
            let key = self.key(k)?;
            let ks = match &key {
                Value::Null => String::new(),
                Value::Seq(_) | Value::Map(_) => js::eemeli_key(&key),
                other => js::js_string(other),
            };
            self.note(k, true, &Value::Str(ks.clone()), true);
            let val = self.node(v)?;
            match out.iter().position(|(x, _)| *x == ks) {
                Some(p) => out[p].1 = val,
                None => out.push((ks, val)),
            }
        }
        Ok(Value::Map(out.into_iter().map(|(a, b)| (Value::Str(a), b)).collect()))
    }

    // GitHub Actions: the workflow parser's token walk.
    fn actions(&mut self, id: NodeId) -> Res<Value> {
        let id = self.resolve(id);
        match self.kind(id) {
            NodeKind::Scalar { value, style } => {
                let v = self.scalar(id, value, *style, false)?;
                match v {
                    Value::Time { .. } | Value::Binary(_) => Err(self.err(Refusal::BadValue, id)),
                    v => Ok(v),
                }
            }
            NodeKind::Sequence { items, .. } => {
                let mut out = Vec::new();
                for &i in items {
                    out.push(self.actions(i)?);
                }
                Ok(Value::Seq(out))
            }
            NodeKind::Mapping { entries, .. } => {
                let mut out: Vec<(Value, Value)> = Vec::new();
                let mut upper: BTreeSet<String> = BTreeSet::new();
                for &(k, v) in entries {
                    let key = match self.kind(k) {
                        NodeKind::Scalar { value, style } => match self.scalar(k, value, *style, true)? {
                            Value::Null => String::from("null"),
                            other => js::js_string(&other),
                        },
                        _ => String::from("undefined"),
                    };
                    self.note(k, true, &Value::Str(key.clone()), true);
                    let val = self.actions(v)?;
                    if !upper.insert(key.to_uppercase()) {
                        return Err(self.err(Refusal::DuplicateKey, k));
                    }
                    let kv = Value::Str(key);
                    match out.iter().position(|(x, _)| *x == kv) {
                        Some(p) => out[p].1 = val,
                        None => out.push((kv, val)),
                    }
                }
                let m = Value::Map(out);
                self.note(id, false, &m, false);
                Ok(m)
            }
            NodeKind::Alias { .. } => Ok(Value::Null),
        }
    }
}

/// JavaScript `===` between two scalar values (eemeli's duplicate test).
fn js_strict_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Num(x), Value::Num(y)) => x == y,
        (Value::Str(x), Value::Str(y)) => x == y,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::Null, Value::Null) => true,
        _ => false,
    }
}

fn contains_unhashable(v: &Value) -> bool {
    match v {
        Value::Map(_) | Value::Seq(_) => true,
        Value::Tuple(items) => items.iter().any(contains_unhashable),
        _ => false,
    }
}
