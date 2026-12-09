//! Where readers disagree: every node of a stream as each reader reads it,
//! readers grouped by the value they give the node.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::Limits;
use crate::compose::{Document, NodeId, NodeKind};
use crate::error::Mark;
use crate::event::ScalarStyle;

use super::build::{self, Fail, Trace};
use super::{ParseError, Reader, Refusal, Value, civil, num};

/// The kind of disagreement.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// `y`, `n`, `yes`, `no`, `on`, `off`: booleans in YAML 1.1, strings in 1.2.
    Yaml11Bool,
    /// A leading zero (`010`): octal 8 in YAML 1.1 and go-yaml v3, decimal 10
    /// or a string elsewhere.
    Octal,
    /// Digits separated by `:` (`1:30`): a base-60 number in YAML 1.1.
    Sexagesimal,
    /// `_` between digits (`1_000`).
    Underscore,
    /// A date or time: a timestamp, a date, a string, or refused (Psych).
    Timestamp,
    /// A null spelling.
    Null,
    /// Any other number syntax (`1e3`, `0x1F`, `0o17`, `.5`, `+1`, `.inf`,
    /// big integers that lose precision).
    Number,
    /// A key that some readers keep as a bool, number or null and others
    /// turn into a string.
    KeyType,
    /// An explicit tag (`!!binary`, `!`, `!Ref`).
    Tag,
    /// A `<<` merge key.
    MergeKey,
    /// The same key twice in one mapping.
    DuplicateKey,
    /// A version-like number (`3.10`) that every reader agrees on, and
    /// that loses its trailing zero (3.1).
    VersionFloat,
    /// An alias (Psych's `YAML.load` refuses them).
    Alias,
    /// The readers find a different number of documents, or some refuse the
    /// stream as a whole (more than one document, no mapping at the top).
    Documents,
    Other,
}

impl Rule {
    pub const ALL: [Rule; 15] = [
        Rule::Yaml11Bool,
        Rule::Octal,
        Rule::Sexagesimal,
        Rule::Underscore,
        Rule::Timestamp,
        Rule::Null,
        Rule::Number,
        Rule::KeyType,
        Rule::Tag,
        Rule::MergeKey,
        Rule::DuplicateKey,
        Rule::VersionFloat,
        Rule::Alias,
        Rule::Documents,
        Rule::Other,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Rule::Yaml11Bool => "yaml11-bool",
            Rule::Octal => "octal",
            Rule::Sexagesimal => "sexagesimal",
            Rule::Underscore => "underscore",
            Rule::Timestamp => "timestamp",
            Rule::Null => "null",
            Rule::Number => "number",
            Rule::KeyType => "key-type",
            Rule::Tag => "tag",
            Rule::MergeKey => "merge-key",
            Rule::DuplicateKey => "duplicate-key",
            Rule::VersionFloat => "version-float",
            Rule::Alias => "alias",
            Rule::Documents => "documents",
            Rule::Other => "other",
        }
    }

    /// `high` when a value changes meaning without an error (a string
    /// becomes a boolean or another number, keys go missing), `medium` when
    /// it changes type or a reader refuses the file, `low` for key types and
    /// tags.
    pub fn severity(self) -> &'static str {
        match self {
            Rule::Yaml11Bool | Rule::Octal | Rule::Sexagesimal | Rule::MergeKey | Rule::DuplicateKey | Rule::Documents => "high",
            Rule::Underscore | Rule::Timestamp | Rule::Null | Rule::Number | Rule::Alias | Rule::VersionFloat | Rule::Other => "medium",
            Rule::KeyType | Rule::Tag => "low",
        }
    }

    pub fn explain(self) -> &'static str {
        match self {
            Rule::Yaml11Bool => "YAML 1.1 readers take y/n/yes/no/on/off as booleans, YAML 1.2 readers keep the string",
            Rule::Octal => "a leading zero is octal in YAML 1.1 and go-yaml v3, decimal or a string elsewhere",
            Rule::Sexagesimal => "YAML 1.1 reads numbers separated by `:` as base 60",
            Rule::Underscore => "some readers allow `_` between digits of a number, others keep the string",
            Rule::Timestamp => "a date or time: some readers give a timestamp or date, others the string, Psych refuses it",
            Rule::Null => "readers spell null differently",
            Rule::Number => "the readers' number syntaxes differ",
            Rule::KeyType => "some readers keep this key as a bool, number or null, others turn it into a string",
            Rule::Tag => "readers treat this tag differently",
            Rule::MergeKey => "`<<` merge keys: YAML 1.1 readers merge (in different orders), YAML 1.2 readers keep a `<<` key or refuse",
            Rule::DuplicateKey => "a key appears twice: some readers keep the last value, some the first, some refuse the file",
            Rule::VersionFloat => "a version written as a number loses its trailing zero (3.10 is 3.1); quote it",
            Rule::Alias => "Ruby's YAML.load (Psych 4+, Rails) refuses aliases",
            Rule::Documents => "readers split or refuse the stream differently",
            Rule::Other => "readers read this differently",
        }
    }
}

impl core::fmt::Display for Rule {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}

/// Readers that read a node the same way: one value (numbers compared by
/// value, so Python's `8` and JavaScript's `8` agree), or one refusal.
#[derive(Clone, Debug, PartialEq)]
pub struct Reading {
    pub readers: Vec<Reader>,
    pub outcome: Result<Value, Refusal>,
}

impl Reading {
    /// `false (bool)`, `"no" (string)`, `{"x": 1, "y": 3}`, `refused: duplicate-key`.
    pub fn describe(&self) -> String {
        match &self.outcome {
            Ok(v) => brief(v),
            Err(r) => format!("refused: {}", r.code()),
        }
    }
}

impl Finding {
    /// [`Reading::describe`], with a document count written plainly.
    pub fn reading_text(&self, r: &Reading) -> String {
        match (&r.outcome, self.rule) {
            (Ok(Value::Str(s)), Rule::Documents) => s.clone(),
            _ => r.describe(),
        }
    }
}

/// One place where readers disagree.
#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub rule: Rule,
    /// Which document of the stream (from 0).
    pub document: usize,
    pub mark: Mark,
    /// Where in the document: `services.web.ports[0]`, empty for the root.
    pub path: String,
    /// The node as written: a scalar's text, `<<`, `*name`; empty for a
    /// collection.
    pub source: String,
    /// The node is a mapping key.
    pub key: bool,
    pub readings: Vec<Reading>,
}

impl Finding {
    pub fn message(&self) -> String {
        let what = if self.source.is_empty() {
            String::new()
        } else {
            let mut s = String::from("`");
            for c in self.source.chars() {
                if c.is_control() {
                    let _ = write!(s, "\\u{{{:x}}}", c as u32);
                } else {
                    s.push(c);
                }
            }
            s.push_str("` ");
            s
        };
        let key = if self.key { "(key) " } else { "" };
        let groups: Vec<String> = self.readings.iter().map(|r| format!("{} to {}", self.reading_text(r), names(&r.readers))).collect();
        let note = if self.rule == Rule::Yaml11Bool && self.key && self.path == "on" && self.document == 0 {
            " (a GitHub Actions workflow's `on:` is `true:` to them)"
        } else {
            ""
        };
        format!("{what}{key}reads as {}: {}{note}", groups.join("; "), self.rule.explain())
    }
}

fn names(readers: &[Reader]) -> String {
    readers.iter().map(|r| r.name()).collect::<Vec<_>>().join(", ")
}

/// Every disagreement of a stream.
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub readers: Vec<Reader>,
    /// Documents in the stream (YAML 1.2).
    pub documents: usize,
    pub findings: Vec<Finding>,
}

impl Report {
    /// All the readers read the stream the same way.
    pub fn agree(&self) -> bool {
        self.findings.is_empty()
    }
}

/// [`compare_with`] for every reader.
pub fn compare(text: &str) -> Result<Report, ParseError> {
    compare_with(text, &Reader::ALL)
}

/// Reads `text` with each of `readers` and reports the nodes they read
/// differently. `Err` when the text is not valid YAML 1.2 (or hits a limit).
pub fn compare_with(text: &str, readers: &[Reader]) -> Result<Report, ParseError> {
    let docs = crate::load(text)?;
    for d in &docs {
        d.check_expansion(&Limits::default())?;
    }
    let mut readers: Vec<Reader> = readers.to_vec();
    readers.sort();
    readers.dedup();
    let mut findings = Vec::new();

    // The stream as a whole: how many documents each reader gives, or the
    // refusals the node walk does not meet (decided after the nodes, which
    // explain some of them).
    let mut stream: Vec<(Reader, Result<usize, (Refusal, Mark)>)> = Vec::new();
    let mut traces: Vec<(Reader, Result<Vec<Trace>, Fail>)> = Vec::new();
    for &r in &readers {
        let full = build::read(r, text);
        let trace = build::trace(r, &docs);
        match (&full, &trace) {
            (Ok(b), _) => stream.push((r, Ok(b.docs.len()))),
            (Err(Ok(e)), Ok(_)) => stream.push((r, Err((e.refusal, e.mark)))),
            (Err(Err(e)), _) => stream.push((r, Err((Refusal::Syntax, e.mark)))),
            (Err(Ok(_)), Err(_)) => {}
        }
        traces.push((r, trace));
    }
    let stream_refusal = |r: Reader| stream.iter().find(|(x, _)| *x == r).and_then(|(_, o)| o.as_ref().err().map(|(rf, _)| *rf));

    // Node by node: scalars and aliases each read on their own (so that a
    // reader refusing one node still counts everywhere else), collections
    // from the walk of the whole document.
    for (di, d) in docs.iter().enumerate() {
        let paths = paths(d);
        let parents = parents(d);
        let scalars: Vec<(Reader, BTreeMap<(NodeId, bool), Result<Value, Refusal>>)> =
            readers.iter().filter(|&&r| r != Reader::Actions || di == 0).map(|&r| (r, build::scalars(r, d))).collect();
        for id in 0..d.nodes.len() {
            let node = &d.nodes[id];
            let collection = matches!(node.kind, NodeKind::Mapping { .. } | NodeKind::Sequence { .. });
            for key in [false, true] {
                let used = if key { paths.keys.contains_key(&id) } else { paths.values.contains_key(&id) };
                if !used {
                    continue;
                }
                // `<<` as a key is the mapping's business.
                if key && matches!(&node.kind, NodeKind::Scalar { value, style: ScalarStyle::Plain } if value == "<<") {
                    continue;
                }
                let mut groups: Vec<(String, Reading)> = Vec::new();
                let mut add = |r: Reader, outcome: Result<Value, Refusal>| {
                    let k = match &outcome {
                        Ok(v) => norm(v),
                        Err(rf) => format!("!{}", rf.code()),
                    };
                    match groups.iter_mut().find(|(g, _)| *g == k) {
                        Some((_, g)) => g.readers.push(r),
                        None => groups.push((k, Reading { readers: alloc::vec![r], outcome })),
                    }
                };
                if collection {
                    for (r, t) in &traces {
                        match t {
                            Ok(ts) => {
                                if let Some(v) = ts.get(di).and_then(|t| t.get(&(id, key))) {
                                    add(*r, Ok(v.clone()));
                                } else if *r == Reader::Kubernetes
                                    && stream_refusal(*r) == Some(Refusal::Nondeterministic)
                                    && keys_may_collide(d, id)
                                    && ts.get(di).is_some_and(|t| children_converted(d, id, t))
                                {
                                    // The innermost mapping whose JSON conversion
                                    // failed: its keys collide as strings.
                                    add(*r, Err(Refusal::Nondeterministic));
                                }
                            }
                            Err(f) if f.doc == di => {
                                if refusal_belongs(d, &parents, f, id, key) {
                                    add(*r, Err(f.error.refusal));
                                } else if let Some(v) = f.partial.get(&(id, key)) {
                                    add(*r, Ok(v.clone()));
                                }
                            }
                            Err(f) if f.doc > di => {
                                // Refused in a later document: this one was read.
                                if let Some(v) = f.partial.get(&(id, key)) {
                                    add(*r, Ok(v.clone()));
                                }
                            }
                            Err(_) => {}
                        }
                    }
                } else {
                    for (r, m) in &scalars {
                        if let Some(o) = m.get(&(id, key)) {
                            add(*r, o.clone());
                        }
                    }
                }
                let refused = groups.iter().any(|(_, g)| g.outcome.is_err());
                let version =
                    !key && !collection && version_float(d, id) && groups.iter().any(|(_, g)| matches!(g.outcome, Ok(Value::Float(_) | Value::Num(_))));
                if groups.len() < 2 && !refused && !version {
                    continue;
                }
                // A collection is reported for what is its own (merge keys,
                // duplicate keys, a refusal); a value inside that differs is
                // reported at that value.
                if collection && !refused && !own_difference(d, id) {
                    continue;
                }
                let readings: Vec<Reading> = groups.into_iter().map(|(_, g)| g).collect();
                let path = if key { paths.keys.get(&id) } else { paths.values.get(&id) }.cloned().unwrap_or_default();
                let source = match &node.kind {
                    NodeKind::Scalar { value, .. } => value.clone(),
                    NodeKind::Alias { target } => format!("*{}", d.nodes[*target].anchor.as_deref().unwrap_or("")),
                    _ => String::new(),
                };
                let rule = if version && readings.len() < 2 && !refused { Rule::VersionFloat } else { classify(d, id, key, &readings) };
                findings.push(Finding { rule, document: di, mark: node.start, path, source, key, readings });
            }
        }
    }
    // Stream-level outcomes, less the refusals a node above already shows.
    let shown = |r: Reader, rf: Refusal| findings.iter().any(|f: &Finding| f.readings.iter().any(|g| g.outcome == Err(rf) && g.readers.contains(&r)));
    let mut counts: BTreeMap<Result<usize, Refusal>, (Vec<Reader>, Mark)> = BTreeMap::new();
    for (r, o) in &stream {
        match o {
            Ok(n) => counts.entry(Ok(*n)).or_insert((Vec::new(), Mark::default())).0.push(*r),
            Err((rf, m)) if !shown(*r, *rf) => counts.entry(Err(*rf)).or_insert((Vec::new(), *m)).0.push(*r),
            Err(_) => {}
        }
    }
    if counts.len() > 1 || counts.keys().any(|k| k.is_err()) {
        let mark = counts.values().map(|(_, m)| *m).max().unwrap_or_default();
        let n = docs.len();
        let readings = counts
            .into_iter()
            .map(|(k, (rs, _))| {
                let label = |c: usize| {
                    let merged = if c == 1 && n > 1 && rs == [Reader::Compose] { " (compose merges them)" } else { "" };
                    format!("{c} document{}{merged}", if c == 1 { "" } else { "s" })
                };
                Reading { outcome: k.map(|c| Value::Str(label(c))), readers: rs }
            })
            .collect();
        findings.push(Finding { rule: Rule::Documents, document: 0, mark, path: String::new(), source: String::new(), key: false, readings });
    }
    findings.sort_by(|a, b| (a.document, a.mark.index, a.key).cmp(&(b.document, b.mark.index, b.key)).then(a.rule.cmp(&b.rule)));
    Ok(Report { readers, documents: docs.len(), findings })
}

/// How each reader reads `text` as a plain scalar value (`k: TEXT`). `Err`
/// when `TEXT` is not one plain scalar.
pub fn scalar_readings(text: &str, readers: &[Reader]) -> Result<Vec<Reading>, ParseError> {
    let doc = format!("k: {text}\n");
    let docs = crate::load(&doc)?;
    let plain = docs.len() == 1
        && matches!(&docs[0].nodes[docs[0].root].kind, NodeKind::Mapping { entries, .. }
            if entries.len() == 1 && matches!(&docs[0].nodes[entries[0].1].kind, NodeKind::Scalar { value, style: ScalarStyle::Plain } if value == text));
    if !plain {
        return Err(crate::Error::new(crate::ErrorKind::Syntax, Mark::default(), "not a single plain scalar (quote-free, one line)"));
    }
    entry_readings(&doc, false, readers)
}

/// How each reader reads the key (`key`) or the value of the single entry
/// of a one-entry mapping (`k: !!binary aGk=`), the node on its own,
/// readers grouped by value.
pub fn entry_readings(doc: &str, key: bool, readers: &[Reader]) -> Result<Vec<Reading>, ParseError> {
    Ok(group(entry_outcomes(doc, key, readers)?))
}

/// [`entry_readings`] reader by reader (a reader that drops the entry,
/// such as compose for a `<<` value, is left out).
pub fn entry_outcomes(doc: &str, key: bool, readers: &[Reader]) -> Result<Vec<(Reader, Result<Value, Refusal>)>, ParseError> {
    let docs = crate::load(doc)?;
    let entry = match docs.first().map(|d| &d.nodes[d.root].kind) {
        Some(NodeKind::Mapping { entries, .. }) if docs.len() == 1 && entries.len() == 1 => entries[0],
        _ => return Err(crate::Error::new(crate::ErrorKind::Syntax, Mark::default(), "not a mapping of one entry")),
    };
    let id = if key { entry.0 } else { entry.1 };
    let mut readers = readers.to_vec();
    readers.sort();
    readers.dedup();
    Ok(readers.into_iter().filter_map(|r| build::scalars(r, &docs[0]).remove(&(id, key)).map(|o| (r, o))).collect())
}

fn group(outcomes: Vec<(Reader, Result<Value, Refusal>)>) -> Vec<Reading> {
    let mut groups: Vec<(String, Reading)> = Vec::new();
    for (r, outcome) in outcomes {
        let k = match &outcome {
            Ok(v) => norm(v),
            Err(rf) => format!("!{}", rf.code()),
        };
        match groups.iter_mut().find(|(g, _)| *g == k) {
            Some((_, g)) => g.readers.push(r),
            None => groups.push((k, Reading { readers: alloc::vec![r], outcome })),
        }
    }
    groups.into_iter().map(|(_, g)| g).collect()
}

/// What is wrong with plain scalar `text` read as `readings`: the readers
/// disagree, or they agree on a number that drops a version's trailing
/// zero. `None` when it is safe.
pub fn scalar_rule(text: &str, readings: &[Reading]) -> Option<Rule> {
    if readings.len() >= 2 || readings.iter().any(|r| r.outcome.is_err()) {
        return Some(classify_scalar(text, false, readings));
    }
    let version = text.split_once('.').is_some_and(|(a, b)| {
        !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.len() >= 2 && b.bytes().all(|c| c.is_ascii_digit()) && b.ends_with('0')
    });
    if version && readings.iter().any(|r| matches!(r.outcome, Ok(Value::Float(_) | Value::Num(_)))) {
        return Some(Rule::VersionFloat);
    }
    None
}

/// The rule for scalar text `s` read as `readings`.
pub fn classify_scalar(s: &str, key: bool, readings: &[Reading]) -> Rule {
    let any = |f: &dyn Fn(&Result<Value, Refusal>) -> bool| readings.iter().any(|r| f(&r.outcome));
    let numeric = any(&|o| matches!(o, Ok(Value::Int(_) | Value::Float(_) | Value::Num(_))));
    let lower = s.to_ascii_lowercase();
    if matches!(lower.as_str(), "y" | "n" | "yes" | "no" | "on" | "off") && any(&|o| matches!(o, Ok(Value::Bool(_)))) {
        return Rule::Yaml11Bool;
    }
    if any(&|o| matches!(o, Ok(Value::Time { .. } | Value::Date { .. }) | Err(Refusal::DisallowedClass))) {
        return Rule::Timestamp;
    }
    if matches!(s, "~" | "null" | "Null" | "NULL" | "") {
        return Rule::Null;
    }
    let body = s.trim_start_matches(['-', '+']);
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit() || b == b'_');
    if numeric && s.contains(':') && s.split(':').all(|p| digits(p.trim_start_matches(['-', '+']).split('.').next().unwrap_or(""))) {
        return Rule::Sexagesimal;
    }
    if numeric && s.contains('_') {
        return Rule::Underscore;
    }
    if (body.len() > 1 && body.starts_with('0') && digits(&body[1..])) || body.starts_with("0o") {
        return Rule::Octal;
    }
    if key
        && readings.iter().any(|r| matches!(r.outcome, Ok(Value::Str(_))))
        && readings.iter().any(|r| matches!(r.outcome, Ok(Value::Bool(_) | Value::Int(_) | Value::Float(_) | Value::Num(_) | Value::Null)))
    {
        return Rule::KeyType;
    }
    if numeric || any(&|o| matches!(o, Err(Refusal::JsonUnsupported))) {
        return Rule::Number;
    }
    Rule::Other
}

fn classify(d: &Document, id: NodeId, key: bool, readings: &[Reading]) -> Rule {
    let refusal = readings.iter().find_map(|r| r.outcome.as_ref().err().copied());
    match refusal {
        Some(Refusal::AliasesDisabled) => return Rule::Alias,
        Some(Refusal::DuplicateKey) => return Rule::DuplicateKey,
        Some(Refusal::Merge) => return Rule::MergeKey,
        Some(Refusal::DisallowedClass) => return Rule::Timestamp,
        Some(Refusal::NonStringKey | Refusal::UnsupportedKey | Refusal::Nondeterministic) => return Rule::KeyType,
        _ => {}
    }
    let node = &d.nodes[id];
    if let Some(t) = &node.tag {
        if t != "tag:yaml.org,2002:str" || refusal.is_some() {
            return Rule::Tag;
        }
    }
    match &node.kind {
        NodeKind::Mapping { entries, .. } => {
            if entries.iter().any(|&(k, _)| d.scalar(k) == Some("<<")) {
                Rule::MergeKey
            } else if has_duplicates(d, id) {
                Rule::DuplicateKey
            } else {
                Rule::Other
            }
        }
        NodeKind::Scalar { value, style } => {
            if value == "<<" || value == "=" {
                return Rule::MergeKey;
            }
            if *style != ScalarStyle::Plain {
                return Rule::Other;
            }
            classify_scalar(value, key, readings)
        }
        NodeKind::Alias { .. } => Rule::Alias,
        NodeKind::Sequence { .. } => Rule::Other,
    }
}

/// A plain, untagged `3.10`: digits, a dot, digits ending in zero.
fn version_float(d: &Document, id: NodeId) -> bool {
    let n = &d.nodes[id];
    let NodeKind::Scalar { value, style: ScalarStyle::Plain } = &n.kind else { return false };
    if n.tag.is_some() {
        return false;
    }
    let Some((a, b)) = value.split_once('.') else { return false };
    !a.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.len() >= 2 && b.bytes().all(|c| c.is_ascii_digit()) && b.ends_with('0')
}

/// A refusal is reported at the node it is about; a duplicate key or a bad
/// merge at the mapping that holds the key.
fn refusal_belongs(d: &Document, parents: &BTreeMap<NodeId, NodeId>, f: &Fail, id: NodeId, key: bool) -> bool {
    let Some(at) = f.node else { return false };
    match f.error.refusal {
        Refusal::DuplicateKey | Refusal::Merge => {
            let holder = if matches!(d.nodes[at].kind, NodeKind::Mapping { .. }) { Some(at) } else { parents.get(&at).copied() };
            !key && holder == Some(id)
        }
        _ => {
            if at != id {
                return false;
            }
            // A key scalar is refused as a key; a collection as a value.
            let is_key =
                parents.get(&at).is_some_and(|&p| matches!(&d.nodes[p].kind, NodeKind::Mapping { entries, .. } if entries.iter().any(|&(k, _)| k == at)));
            key == is_key
        }
    }
}

/// Every collection directly inside `id` is in the trace `t` (converted).
fn children_converted(d: &Document, id: NodeId, t: &Trace) -> bool {
    let NodeKind::Mapping { entries, .. } = &d.nodes[id].kind else { return false };
    entries
        .iter()
        .all(|&(k, v)| [k, v].iter().all(|&x| !matches!(d.nodes[x].kind, NodeKind::Mapping { .. } | NodeKind::Sequence { .. }) || t.contains_key(&(x, false))))
}

/// A mapping whose readings can differ by more than its values: a `<<`
/// key, a key twice, or keys that are equal to some readers.
fn own_difference(d: &Document, id: NodeId) -> bool {
    match &d.nodes[id].kind {
        NodeKind::Mapping { entries, .. } => entries.iter().any(|&(k, _)| d.scalar(k) == Some("<<")) || has_duplicates(d, id) || keys_may_collide(d, id),
        _ => false,
    }
}

fn has_duplicates(d: &Document, id: NodeId) -> bool {
    let NodeKind::Mapping { entries, .. } = &d.nodes[id].kind else { return false };
    let keys: Vec<String> = entries.iter().map(|&(k, _)| node_text(d, k)).collect();
    keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k))
}

/// Two scalar keys some reader may take for the same key: equal once
/// lower-cased (GitHub Actions), or both numbers or booleans.
fn keys_may_collide(d: &Document, id: NodeId) -> bool {
    let NodeKind::Mapping { entries, .. } = &d.nodes[id].kind else { return false };
    let keys: Vec<String> = entries
        .iter()
        .filter_map(|&(k, _)| d.scalar(k))
        .map(|s| {
            let l = s.to_ascii_lowercase();
            match l.as_str() {
                "y" | "yes" | "on" | "true" => String::from("\u{0}true"),
                "n" | "no" | "off" | "false" => String::from("\u{0}false"),
                "~" | "null" | "" => String::from("\u{0}null"),
                _ if l.bytes().all(|b| b.is_ascii_digit() || b"+-._:xob".contains(&b)) && l.bytes().any(|b| b.is_ascii_digit()) => {
                    format!("\u{0}num{}", num_key(&l))
                }
                _ => l,
            }
        })
        .collect();
    keys.iter().enumerate().any(|(i, k)| keys[..i].contains(k))
}

/// A rough numeric identity for collision detection: digits without signs,
/// leading zeros, underscores and a trailing `.0`.
fn num_key(s: &str) -> String {
    let t: String = s.chars().filter(|c| *c != '_' && *c != '+').collect();
    let t = t.strip_suffix(".0").unwrap_or(&t);
    let neg = t.starts_with('-');
    let t = t.trim_start_matches('-').trim_start_matches('0');
    format!("{}{}", if neg { "-" } else { "" }, t)
}

/// A node's text for duplicate detection: a scalar's value, an alias's
/// target text, or the collection's position.
fn node_text(d: &Document, id: NodeId) -> String {
    let r = d.resolve(id);
    match &d.nodes[r].kind {
        NodeKind::Scalar { value, .. } => format!("s{value}"),
        _ => format!("@{r}"),
    }
}

struct Paths {
    values: BTreeMap<NodeId, String>,
    keys: BTreeMap<NodeId, String>,
}

fn path_step(base: &str, key: &str) -> String {
    let simple = !key.is_empty() && key.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/' | '@' | '$'));
    let step = if simple {
        String::from(key)
    } else {
        let mut q = String::new();
        super::jstr(key, &mut q);
        format!("[{q}]")
    };
    if base.is_empty() || !simple { format!("{base}{step}") } else { format!("{base}.{step}") }
}

fn paths(d: &Document) -> Paths {
    let mut p = Paths { values: BTreeMap::new(), keys: BTreeMap::new() };
    let mut stack = alloc::vec![(d.root, String::new())];
    while let Some((id, at)) = stack.pop() {
        if p.values.contains_key(&id) && id != d.root {
            continue;
        }
        p.values.insert(id, at.clone());
        match &d.nodes[id].kind {
            NodeKind::Mapping { entries, .. } => {
                for &(k, v) in entries.iter().rev() {
                    let ktext = match &d.nodes[k].kind {
                        NodeKind::Scalar { value, .. } => value.clone(),
                        _ => String::from("?"),
                    };
                    let here = path_step(&at, &ktext);
                    p.keys.entry(k).or_insert_with(|| here.clone());
                    if let NodeKind::Mapping { .. } | NodeKind::Sequence { .. } = d.nodes[k].kind {
                        stack.push((k, here.clone()));
                    }
                    stack.push((v, here));
                }
            }
            NodeKind::Sequence { items, .. } => {
                for (i, &x) in items.iter().enumerate().rev() {
                    stack.push((x, format!("{at}[{i}]")));
                }
            }
            _ => {}
        }
    }
    p
}

fn parents(d: &Document) -> BTreeMap<NodeId, NodeId> {
    let mut out = BTreeMap::new();
    for (id, n) in d.nodes.iter().enumerate() {
        match &n.kind {
            NodeKind::Mapping { entries, .. } => {
                for &(k, v) in entries {
                    out.entry(k).or_insert(id);
                    out.entry(v).or_insert(id);
                }
            }
            NodeKind::Sequence { items, .. } => {
                for &x in items {
                    out.entry(x).or_insert(id);
                }
            }
            _ => {}
        }
    }
    out
}

/// A value's identity across readers: numbers by value (`8`, `8.0` and a
/// JavaScript 8 are one), a date as midnight UTC, everything else by type
/// and content.
fn norm(v: &Value) -> String {
    let mut s = String::new();
    norm_into(v, &mut s);
    s
}

fn norm_into(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => {
            out.push('#');
            out.push_str(if i == "-0" { "0" } else { i });
        }
        Value::Float(f) | Value::Num(f) => {
            out.push('#');
            out.push_str(&exact(*f));
        }
        Value::Str(s) => {
            out.push('s');
            super::jstr(s, out);
        }
        Value::Binary(b) => {
            let _ = write!(out, "b{}", super::hex(b));
        }
        Value::Time { days, nanos } => {
            let _ = write!(out, "t{}", civil::format_time(*days, *nanos));
        }
        Value::Date { year, month, day } => {
            let _ = write!(out, "t{}", civil::format_time(civil::days_from_civil(*year, *month, *day), 0));
        }
        Value::Symbol(s) => {
            out.push(':');
            super::jstr(s, out);
        }
        Value::Seq(items) | Value::Tuple(items) => {
            out.push('[');
            for (i, x) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                norm_into(x, out);
            }
            out.push(']');
        }
        Value::Map(entries) => {
            let mut e: Vec<String> = entries.iter().map(|(k, x)| format!("{}={}", norm(k), norm(x))).collect();
            e.sort();
            out.push('{');
            out.push_str(&e.join(","));
            out.push('}');
        }
    }
}

/// The exact decimal value of a double that holds an integer, else its
/// shortest representation.
fn exact(f: f64) -> String {
    if f.is_nan() {
        return String::from("nan");
    }
    if f.is_infinite() {
        return String::from(if f > 0.0 { "inf" } else { "-inf" });
    }
    if f == 0.0 {
        return String::from("0");
    }
    if !num::is_integral(f) {
        let (digits, exp) = num::shortest(f.abs());
        return format!("{}{digits}e{exp}", if f < 0.0 { "-" } else { "" });
    }
    // mantissa * 2^shift, written out with a base-10^9 big number.
    let bits = f.abs().to_bits();
    let e = ((bits >> 52) & 0x7ff) as i32;
    let m = (bits & ((1 << 52) - 1)) | (1 << 52);
    let shift = e - 1075;
    if shift <= 0 {
        return format!("{}{}", if f < 0.0 { "-" } else { "" }, m >> -shift);
    }
    let mut limbs: Vec<u64> = alloc::vec![m % 1_000_000_000, (m / 1_000_000_000) % 1_000_000_000, m / 1_000_000_000_000_000_000];
    for _ in 0..shift {
        let mut carry = 0u64;
        for l in limbs.iter_mut() {
            let x = *l * 2 + carry;
            *l = x % 1_000_000_000;
            carry = x / 1_000_000_000;
        }
        if carry > 0 {
            limbs.push(carry);
        }
    }
    while limbs.len() > 1 && limbs.last() == Some(&0) {
        limbs.pop();
    }
    let mut s = String::from(if f < 0.0 { "-" } else { "" });
    let _ = write!(s, "{}", limbs[limbs.len() - 1]);
    for l in limbs.iter().rev().skip(1) {
        let _ = write!(s, "{l:09}");
    }
    s
}

/// A short rendering: scalars as [`Value::describe`] gives them,
/// collections as compact JSON-like text cut at 120 characters.
pub(crate) fn brief(v: &Value) -> String {
    match v {
        Value::Seq(_) | Value::Tuple(_) | Value::Map(_) => {
            let mut s = String::new();
            flow(v, &mut s);
            if s.chars().count() > 120 {
                let mut t: String = s.chars().take(117).collect();
                t.push_str("...");
                t
            } else {
                s
            }
        }
        _ => v.describe(),
    }
}

fn flow(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => out.push_str(i),
        Value::Float(f) => out.push_str(&num::display_f64(*f)),
        Value::Num(f) => out.push_str(&num::js_number_to_string(*f)),
        Value::Str(s) => super::jstr(s, out),
        Value::Seq(items) | Value::Tuple(items) => {
            out.push('[');
            for (i, x) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                flow(x, out);
            }
            out.push(']');
        }
        Value::Map(entries) => {
            out.push('{');
            for (i, (k, x)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                flow(k, out);
                out.push_str(": ");
                flow(x, out);
            }
            out.push('}');
        }
        other => out.push_str(&other.canonical()),
    }
}

impl Finding {
    /// The readings as JSON: `[{"readers": [...], "value": <canonical>,
    /// "text": "false (bool)"} | {"readers": [...], "refusal": "duplicate-key"}]`.
    pub fn readings_json(&self) -> String {
        let mut s = String::from("[");
        for (i, r) in self.readings.iter().enumerate() {
            if i > 0 {
                s.push(',');
            }
            s.push_str("{\"readers\":[");
            s.push_str(&r.readers.iter().map(|x| format!("\"{}\"", x.name())).collect::<Vec<_>>().join(","));
            s.push_str("],");
            match &r.outcome {
                Ok(v) => {
                    s.push_str("\"value\":");
                    s.push_str(&v.canonical());
                    s.push_str(",\"text\":");
                    let mut t = String::new();
                    super::jstr(&self.reading_text(r), &mut t);
                    s.push_str(&json_safe(&t));
                }
                Err(rf) => {
                    let _ = write!(s, "\"refusal\":\"{}\"", rf.code());
                }
            }
            s.push('}');
        }
        s.push(']');
        s
    }
}

/// A JSON string from [`super::jstr`] with U+2028/U+2029 escaped as well.
pub(crate) fn json_safe(s: &str) -> String {
    s.replace('\u{2028}', "\\u2028").replace('\u{2029}', "\\u2029")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_integers() {
        assert_eq!(exact(8.0), "8");
        assert_eq!(exact(-3.0), "-3");
        assert_eq!(exact(9007199254740993.0), "9007199254740992");
        assert_eq!(exact(1e21), "1000000000000000000000");
        assert_eq!(exact(9.223372036854776e18), "9223372036854775808");
        assert_eq!(exact(0.5), "5e-1");
    }

    #[test]
    fn norway() {
        let r = compare("country: no\n").unwrap();
        assert_eq!(r.findings.len(), 1);
        let f = &r.findings[0];
        assert_eq!(f.rule, Rule::Yaml11Bool);
        assert_eq!(f.path, "country");
        assert_eq!(f.readings.len(), 2);
    }

    #[test]
    fn agreement() {
        assert!(compare("name: web\nreplicas: 3\nports: [80, 443]\n").unwrap().agree());
    }
}
