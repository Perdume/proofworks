//! The Compose Specification JSON Schema check compose-go runs on every file
//! (`schema.Validate`): the model goes through a JSON round trip, is validated by
//! santhosh-tekuri/jsonschema v6.0.1 (draft 2020-12, with its error tree), and
//! compose-go reports the most specific error of the tree.
//!
//! `compose-spec.json` is the schema compose-go v2.17.0 embeds (Apache-2.0, the
//! Compose Specification authors).

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::value::{go_format_float, Map, Value};

const SCHEMA_JSON: &str = include_str!("compose-spec.json");

/// A JSON value (the schema, and the model after `json.Marshal` / `json.Unmarshal`).
#[derive(Clone, Debug, PartialEq)]
pub enum J {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<J>),
    Obj(BTreeMap<String, J>),
}

impl J {
    fn type_name(&self) -> &'static str {
        match self {
            J::Null => "null",
            J::Bool(_) => "boolean",
            J::Num(_) => "number",
            J::Str(_) => "string",
            J::Arr(_) => "array",
            J::Obj(_) => "object",
        }
    }
}

fn parse_json(s: &str) -> Result<J, String> {
    fn ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r') {
            *i += 1;
        }
    }
    fn val(b: &[u8], i: &mut usize) -> Result<J, String> {
        ws(b, i);
        match b.get(*i) {
            Some(b'{') => {
                *i += 1;
                let mut m = BTreeMap::new();
                ws(b, i);
                if b.get(*i) == Some(&b'}') {
                    *i += 1;
                    return Ok(J::Obj(m));
                }
                loop {
                    let k = match val(b, i)? {
                        J::Str(s) => s,
                        _ => return Err("key".into()),
                    };
                    ws(b, i);
                    *i += 1; // ':'
                    let v = val(b, i)?;
                    m.insert(k, v);
                    ws(b, i);
                    match b.get(*i) {
                        Some(b',') => *i += 1,
                        Some(b'}') => {
                            *i += 1;
                            return Ok(J::Obj(m));
                        }
                        _ => return Err("object".into()),
                    }
                }
            }
            Some(b'[') => {
                *i += 1;
                let mut a = Vec::new();
                ws(b, i);
                if b.get(*i) == Some(&b']') {
                    *i += 1;
                    return Ok(J::Arr(a));
                }
                loop {
                    a.push(val(b, i)?);
                    ws(b, i);
                    match b.get(*i) {
                        Some(b',') => *i += 1,
                        Some(b']') => {
                            *i += 1;
                            return Ok(J::Arr(a));
                        }
                        _ => return Err("array".into()),
                    }
                }
            }
            Some(b'"') => {
                *i += 1;
                let mut out = String::new();
                loop {
                    let c = *b.get(*i).ok_or("string")?;
                    match c {
                        b'"' => {
                            *i += 1;
                            break;
                        }
                        b'\\' => {
                            let e = *b.get(*i + 1).ok_or("escape")?;
                            *i += 2;
                            match e {
                                b'n' => out.push('\n'),
                                b't' => out.push('\t'),
                                b'r' => out.push('\r'),
                                b'u' => {
                                    let h = core::str::from_utf8(&b[*i..*i + 4]).map_err(|_| "u")?;
                                    let cp = u32::from_str_radix(h, 16).map_err(|_| "u")?;
                                    out.push(char::from_u32(cp).unwrap_or('\u{FFFD}'));
                                    *i += 4;
                                }
                                o => out.push(o as char),
                            }
                        }
                        _ => {
                            let st = *i;
                            while *i < b.len() && b[*i] != b'"' && b[*i] != b'\\' {
                                *i += 1;
                            }
                            out.push_str(core::str::from_utf8(&b[st..*i]).map_err(|_| "utf8")?);
                        }
                    }
                }
                Ok(J::Str(out))
            }
            Some(b't') => {
                *i += 4;
                Ok(J::Bool(true))
            }
            Some(b'f') => {
                *i += 5;
                Ok(J::Bool(false))
            }
            Some(b'n') => {
                *i += 4;
                Ok(J::Null)
            }
            Some(_) => {
                let st = *i;
                while *i < b.len() && matches!(b[*i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9') {
                    *i += 1;
                }
                let s = core::str::from_utf8(&b[st..*i]).map_err(|_| "num")?;
                crate::gostd::parse_float(s, 64).map(J::Num).map_err(|_| String::from("num"))
            }
            None => Err("eof".into()),
        }
    }
    let b = s.as_bytes();
    let mut i = 0;
    val(b, &mut i)
}

// ---------------------------------------------------------------------------------------
// Compiled schema

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pat {
    XPrefix,
    Name,
    NonEmptyLine,
    AnyLineChar,
    Lower,
    PullPolicy,
    ImageLike,
}

impl Pat {
    fn from(s: &str) -> Pat {
        match s {
            "^x-" => Pat::XPrefix,
            "^[a-zA-Z0-9._-]+$" => Pat::Name,
            "^.+$" => Pat::NonEmptyLine,
            ".+" => Pat::AnyLineChar,
            "^[a-z]+$" => Pat::Lower,
            "^(always|never|build|if_not_present|missing|refresh|daily|weekly|every_([0-9]+[wdhms])+)$" => Pat::PullPolicy,
            "[a-zA-Z0-9][a-zA-Z0-9_.-]+" => Pat::ImageLike,
            other => panic!("composespec: unsupported schema pattern {other}"),
        }
    }

    fn matches(self, s: &str) -> bool {
        match self {
            Pat::XPrefix => s.starts_with("x-"),
            Pat::Name => !s.is_empty() && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'_' | b'-')),
            Pat::NonEmptyLine => !s.is_empty() && !s.contains('\n'),
            Pat::AnyLineChar => s.chars().any(|c| c != '\n'),
            Pat::Lower => !s.is_empty() && s.bytes().all(|c| c.is_ascii_lowercase()),
            Pat::PullPolicy => {
                matches!(s, "always" | "never" | "build" | "if_not_present" | "missing" | "refresh" | "daily" | "weekly")
                    || s.strip_prefix("every_").is_some_and(|r| {
                        // ([0-9]+[wdhms])+
                        let b = r.as_bytes();
                        let mut i = 0;
                        if b.is_empty() {
                            return false;
                        }
                        while i < b.len() {
                            let st = i;
                            while i < b.len() && b[i].is_ascii_digit() {
                                i += 1;
                            }
                            if i == st || i >= b.len() || !matches!(b[i], b'w' | b'd' | b'h' | b'm' | b's') {
                                return false;
                            }
                            i += 1;
                        }
                        true
                    })
            }
            Pat::ImageLike => {
                let b = s.as_bytes();
                (0..b.len()).any(|i| b[i].is_ascii_alphanumeric() && i + 1 < b.len() && (b[i + 1].is_ascii_alphanumeric() || matches!(b[i + 1], b'_' | b'.' | b'-')))
            }
        }
    }

    fn source(self) -> &'static str {
        match self {
            Pat::XPrefix => "^x-",
            Pat::Name => "^[a-zA-Z0-9._-]+$",
            Pat::NonEmptyLine => "^.+$",
            Pat::AnyLineChar => ".+",
            Pat::Lower => "^[a-z]+$",
            Pat::PullPolicy => "^(always|never|build|if_not_present|missing|refresh|daily|weekly|every_([0-9]+[wdhms])+)$",
            Pat::ImageLike => "[a-zA-Z0-9][a-zA-Z0-9_.-]+",
        }
    }
}

#[derive(Clone, Debug)]
enum Add {
    Bool(bool),
    Schema(usize),
}

#[derive(Clone, Debug, Default)]
struct Sch {
    boolean: Option<bool>,
    types: Vec<&'static str>,
    enum_: Option<Vec<J>>,
    const_: Option<J>,
    ref_: Option<usize>,
    properties: Vec<(String, usize)>,
    pattern_props: Vec<(Pat, usize)>,
    additional: Option<Add>,
    required: Vec<String>,
    items: Option<usize>,
    unique: bool,
    minimum: Option<f64>,
    maximum: Option<f64>,
    pattern: Option<Pat>,
    all_of: Vec<usize>,
    any_of: Vec<usize>,
    one_of: Vec<usize>,
    uneval_props: Option<Add>,
}

/// The embedded compose-spec schema, compiled.
pub struct Schema {
    nodes: Vec<Sch>,
    /// `schema.AttributePaths()`, sorted.
    attribute_paths: Vec<Vec<String>>,
}

const TYPE_ORDER: [&str; 7] = ["null", "boolean", "number", "integer", "string", "array", "object"];

struct Compiler<'a> {
    nodes: Vec<Sch>,
    defs: &'a BTreeMap<String, J>,
    def_idx: BTreeMap<String, usize>,
}

impl Compiler<'_> {
    fn def(&mut self, name: &str) -> usize {
        if let Some(i) = self.def_idx.get(name) {
            return *i;
        }
        let i = self.nodes.len();
        self.nodes.push(Sch::default());
        self.def_idx.insert(String::from(name), i);
        let j = self.defs.get(name).cloned().unwrap_or(J::Bool(true));
        let s = self.build(&j);
        self.nodes[i] = s;
        i
    }

    fn add(&mut self, j: &J) -> usize {
        let i = self.nodes.len();
        self.nodes.push(Sch::default());
        let s = self.build(j);
        self.nodes[i] = s;
        i
    }

    fn build(&mut self, j: &J) -> Sch {
        let mut s = Sch::default();
        let o = match j {
            J::Bool(b) => {
                s.boolean = Some(*b);
                return s;
            }
            J::Obj(o) => o,
            _ => return s,
        };
        match o.get("type") {
            Some(J::Str(t)) => s.types = TYPE_ORDER.iter().copied().filter(|x| x == t).collect(),
            Some(J::Arr(ts)) => {
                s.types = TYPE_ORDER.iter().copied().filter(|x| ts.iter().any(|t| matches!(t, J::Str(t) if t == x))).collect()
            }
            _ => {}
        }
        if let Some(J::Arr(e)) = o.get("enum") {
            s.enum_ = Some(e.clone());
        }
        if let Some(c) = o.get("const") {
            s.const_ = Some(c.clone());
        }
        if let Some(J::Str(r)) = o.get("$ref") {
            let name = r.trim_start_matches("#/$defs/").to_string();
            s.ref_ = Some(self.def(&name));
        }
        if let Some(J::Obj(props)) = o.get("properties") {
            for (k, v) in props {
                let i = self.add(v);
                s.properties.push((k.clone(), i));
            }
        }
        if let Some(J::Obj(props)) = o.get("patternProperties") {
            for (k, v) in props {
                let i = self.add(v);
                s.pattern_props.push((Pat::from(k), i));
            }
        }
        s.additional = match o.get("additionalProperties") {
            Some(J::Bool(b)) => Some(Add::Bool(*b)),
            Some(v @ J::Obj(_)) => Some(Add::Schema(self.add(v))),
            _ => None,
        };
        s.uneval_props = match o.get("unevaluatedProperties") {
            Some(J::Bool(b)) => Some(Add::Bool(*b)),
            Some(v @ J::Obj(_)) => Some(Add::Schema(self.add(v))),
            _ => None,
        };
        if let Some(J::Arr(r)) = o.get("required") {
            s.required = r.iter().filter_map(|x| if let J::Str(x) = x { Some(x.clone()) } else { None }).collect();
        }
        if let Some(it) = o.get("items") {
            s.items = Some(self.add(it));
        }
        s.unique = matches!(o.get("uniqueItems"), Some(J::Bool(true)));
        if let Some(J::Num(n)) = o.get("minimum") {
            s.minimum = Some(*n);
        }
        if let Some(J::Num(n)) = o.get("maximum") {
            s.maximum = Some(*n);
        }
        if let Some(J::Str(p)) = o.get("pattern") {
            s.pattern = Some(Pat::from(p));
        }
        for (kw, dst) in [("allOf", 0), ("anyOf", 1), ("oneOf", 2)] {
            if let Some(J::Arr(list)) = o.get(kw) {
                let idx: Vec<usize> = list.iter().map(|x| self.add(x)).collect();
                match dst {
                    0 => s.all_of = idx,
                    1 => s.any_of = idx,
                    _ => s.one_of = idx,
                }
            }
        }
        s
    }
}

// ---------------------------------------------------------------------------------------
// Validation

#[derive(Clone, Debug)]
enum Kind {
    Group,
    Reference,
    FalseSchema,
    Type(Vec<&'static str>),
    Enum(Vec<J>),
    Const(J),
    Required(Vec<String>),
    Additional(Vec<String>),
    Unique(usize, usize),
    Pattern(String, Pat),
    Minimum(f64),
    Maximum(f64),
    AllOf,
    AnyOf,
    OneOfNone,
    OneOfMulti(usize, usize),
}

#[derive(Clone, Debug)]
struct VErr {
    loc: Vec<String>,
    kind: Kind,
    causes: Vec<VErr>,
}

#[derive(Clone, Debug, Default)]
struct Uneval {
    props: Option<BTreeSet<String>>,
}

impl Uneval {
    fn is_empty(&self) -> bool {
        self.props.as_ref().map(|p| p.is_empty()).unwrap_or(true)
    }

    fn merge(&mut self, other: &Uneval) {
        if let Some(p) = &mut self.props {
            match &other.props {
                Some(o) => p.retain(|k| o.contains(k)),
                None => p.clear(),
            }
        }
    }
}

fn is_integer(f: f64) -> bool {
    f.is_finite() && f == (f as i128) as f64
}

fn equals(a: &J, b: &J) -> bool {
    a == b
}

struct Vd<'a> {
    s: &'a Schema,
}

impl Vd<'_> {
    fn uneval_from(&self, v: &J, sch: usize, caller_needs: bool) -> Uneval {
        let s = &self.s.nodes[sch];
        match v {
            J::Obj(o) if s.additional.is_none() && (caller_needs || s.uneval_props.is_some()) => {
                Uneval { props: Some(o.keys().cloned().collect()) }
            }
            _ => Uneval::default(),
        }
    }

    fn err(loc: &[String], kind: Kind) -> VErr {
        VErr { loc: loc.to_vec(), kind, causes: Vec::new() }
    }

    /// `validator.validate`: `Ok(uneval)` or the error.
    fn validate(&self, sch: usize, v: &J, loc: &[String], uneval: Uneval, bool_result: bool) -> Result<Uneval, VErr> {
        let mut uneval = uneval;
        let s = &self.s.nodes[sch];
        if let Some(b) = s.boolean {
            return if b { Ok(uneval) } else { Err(Self::err(loc, Kind::FalseSchema)) };
        }
        let t = v.type_name();
        if !s.types.is_empty() {
            let ok = s.types.contains(&t) || (s.types.contains(&"integer") && matches!(v, J::Num(f) if is_integer(*f)));
            if !ok {
                return Err(Self::err(loc, Kind::Type(s.types.clone())));
            }
        }
        if let Some(c) = &s.const_ {
            if !equals(v, c) {
                return Err(Self::err(loc, Kind::Const(c.clone())));
            }
        }
        if let Some(e) = &s.enum_ {
            if !e.iter().any(|x| x.type_name() == t && equals(v, x)) {
                return Err(Self::err(loc, Kind::Enum(e.clone())));
            }
        }
        let mut errors: Vec<VErr> = Vec::new();
        if let Some(r) = s.ref_ {
            let sub = self.uneval_from(v, r, !uneval.is_empty());
            match self.validate(r, v, loc, sub, bool_result) {
                Ok(u) => uneval.merge(&u),
                Err(e) => {
                    let mut re = Self::err(loc, Kind::Reference);
                    if matches!(e.kind, Kind::Group) {
                        re.causes = e.causes;
                    } else {
                        re.causes.push(e);
                    }
                    errors.push(re);
                }
            }
        }
        match v {
            J::Obj(obj) => {
                let missing: Vec<String> = s.required.iter().filter(|r| !obj.contains_key(*r)).cloned().collect();
                if !missing.is_empty() {
                    errors.push(Self::err(loc, Kind::Required(missing)));
                }
                if !(bool_result && !errors.is_empty()) {
                    let mut additional = Vec::new();
                    for (pname, pv) in obj {
                        if bool_result && !errors.is_empty() {
                            break;
                        }
                        let mut evaluated = false;
                        let mut ploc = loc.to_vec();
                        ploc.push(pname.clone());
                        if let Some((_, ps)) = s.properties.iter().find(|(k, _)| k == pname) {
                            evaluated = true;
                            if let Err(e) = self.validate(*ps, pv, &ploc, self.uneval_from(pv, *ps, false), bool_result) {
                                errors.push(e);
                            }
                        }
                        for (pat, ps) in &s.pattern_props {
                            if pat.matches(pname) {
                                evaluated = true;
                                if let Err(e) = self.validate(*ps, pv, &ploc, self.uneval_from(pv, *ps, false), bool_result) {
                                    errors.push(e);
                                }
                            }
                        }
                        if !evaluated {
                            if let Some(a) = &s.additional {
                                evaluated = true;
                                match a {
                                    Add::Bool(false) => additional.push(pname.clone()),
                                    Add::Bool(true) => {}
                                    Add::Schema(ps) => {
                                        if let Err(e) = self.validate(*ps, pv, &ploc, self.uneval_from(pv, *ps, false), bool_result) {
                                            errors.push(e);
                                        }
                                    }
                                }
                            }
                        }
                        if evaluated {
                            if let Some(p) = &mut uneval.props {
                                p.remove(pname);
                            }
                        }
                    }
                    if !additional.is_empty() {
                        errors.push(Self::err(loc, Kind::Additional(additional)));
                    }
                }
            }
            J::Arr(arr) => {
                if s.unique && arr.len() > 1 {
                    'outer: for i in 1..arr.len() {
                        for j in 0..i {
                            if equals(&arr[i], &arr[j]) {
                                errors.push(Self::err(loc, Kind::Unique(j, i)));
                                break 'outer;
                            }
                        }
                    }
                }
                if let Some(items) = s.items {
                    for (i, it) in arr.iter().enumerate() {
                        let mut iloc = loc.to_vec();
                        iloc.push(i.to_string());
                        if let Err(e) = self.validate(items, it, &iloc, self.uneval_from(it, items, false), bool_result) {
                            errors.push(e);
                        }
                    }
                }
            }
            J::Str(st) => {
                if let Some(p) = s.pattern {
                    if !p.matches(st) {
                        errors.push(Self::err(loc, Kind::Pattern(st.clone(), p)));
                    }
                }
            }
            J::Num(n) => {
                if let Some(m) = s.minimum {
                    if *n < m {
                        errors.push(Self::err(loc, Kind::Minimum(m)));
                    }
                }
                if let Some(m) = s.maximum {
                    if *n > m {
                        errors.push(Self::err(loc, Kind::Maximum(m)));
                    }
                }
            }
            _ => {}
        }
        if errors.is_empty() || !bool_result {
            // condValidate
            if !s.all_of.is_empty() {
                let mut errs = Vec::new();
                for &sub in &s.all_of {
                    let su = self.uneval_from(v, sub, !uneval.is_empty());
                    match self.validate(sub, v, loc, su, bool_result) {
                        Ok(u) => uneval.merge(&u),
                        Err(e) => {
                            errs.push(e);
                            if bool_result {
                                break;
                            }
                        }
                    }
                }
                if !errs.is_empty() {
                    errors.push(VErr { loc: loc.to_vec(), kind: Kind::AllOf, causes: errs });
                }
            }
            if !s.any_of.is_empty() {
                let mut matched = false;
                let mut errs = Vec::new();
                for &sub in &s.any_of {
                    let su = self.uneval_from(v, sub, !uneval.is_empty());
                    match self.validate(sub, v, loc, su, bool_result) {
                        Ok(u) => {
                            uneval.merge(&u);
                            matched = true;
                            if uneval.is_empty() {
                                break;
                            }
                        }
                        Err(e) => errs.push(e),
                    }
                }
                if !matched {
                    errors.push(VErr { loc: loc.to_vec(), kind: Kind::AnyOf, causes: errs });
                }
            }
            if !s.one_of.is_empty() {
                let mut matched: Option<usize> = None;
                let mut errs = Vec::new();
                for (i, &sub) in s.one_of.iter().enumerate() {
                    let su = self.uneval_from(v, sub, !uneval.is_empty());
                    match self.validate(sub, v, loc, su, bool_result || matched.is_some()) {
                        Ok(u) => {
                            uneval.merge(&u);
                            match matched {
                                None => matched = Some(i),
                                Some(m) => {
                                    errors.push(Self::err(loc, Kind::OneOfMulti(m, i)));
                                    break;
                                }
                            }
                        }
                        Err(e) => {
                            if matched.is_none() {
                                errs.push(e);
                            }
                        }
                    }
                }
                if matched.is_none() {
                    errors.push(VErr { loc: loc.to_vec(), kind: Kind::OneOfNone, causes: errs });
                }
            }
            // unevalValidate
            if let (J::Obj(obj), Some(up)) = (v, &s.uneval_props) {
                if let Some(props) = uneval.props.take() {
                    for pname in props {
                        let Some(pv) = obj.get(&pname) else { continue };
                        let mut ploc = loc.to_vec();
                        ploc.push(pname.clone());
                        match up {
                            Add::Bool(true) => {}
                            Add::Bool(false) => errors.push(Self::err(&ploc, Kind::FalseSchema)),
                            Add::Schema(ps) => {
                                if let Err(e) = self.validate(*ps, pv, &ploc, self.uneval_from(pv, *ps, false), bool_result) {
                                    errors.push(e);
                                }
                            }
                        }
                    }
                }
            }
        }
        match errors.len() {
            0 => Ok(uneval),
            1 => Err(errors.pop().unwrap_or_else(|| Self::err(loc, Kind::Group))),
            _ => Err(VErr { loc: loc.to_vec(), kind: Kind::Group, causes: errors }),
        }
    }
}

fn specificity(e: &VErr) -> usize {
    match e.kind {
        Kind::Additional(_) => e.loc.len() + 1,
        _ => e.loc.len(),
    }
}

fn most_specific(e: &VErr) -> &VErr {
    if e.causes.is_empty() {
        return e;
    }
    let mut best: Option<&VErr> = None;
    for c in &e.causes {
        let c = most_specific(c);
        if best.is_none_or(|b| specificity(c) > specificity(b)) {
            best = Some(c);
        }
    }
    best.unwrap_or(e)
}

/// jsonschema's `quote`: Go `%q` with `"` unescaped and `'` escaped, in single quotes.
fn squote(s: &str) -> String {
    let q = crate::gostd::go_quote(s);
    let inner = &q[1..q.len() - 1];
    let inner = inner.replace("\\\"", "\"").replace('\'', "\\'");
    format!("'{inner}'")
}

fn display(v: &J) -> String {
    match v {
        J::Str(s) => squote(s),
        J::Arr(_) | J::Obj(_) => String::from("value"),
        J::Null => String::from("<nil>"),
        J::Bool(b) => String::from(if *b { "true" } else { "false" }),
        J::Num(n) => go_format_float(*n, 64),
    }
}

fn human_type(want: &[&str]) -> String {
    let h = |t: &str| String::from(if t == "object" { "mapping" } else { t });
    if want.len() == 1 {
        return h(want[0]);
    }
    let mut w: Vec<String> = want.iter().map(|t| h(t)).collect();
    w.sort();
    let last = w.pop().unwrap_or_default();
    format!("{} or {}", w.join(", "), last)
}

fn num_text(f: f64) -> String {
    // big.Rat.Num() of an integral minimum / maximum
    format!("{}", f as i64)
}

fn message(e: &VErr) -> String {
    let path = e.loc.join(".");
    match &e.kind {
        Kind::Type(want) => format!("{path} must be a {}", human_type(want)),
        Kind::Minimum(m) => format!("{path} must be greater than or equal to {}", num_text(*m)),
        Kind::Maximum(m) => format!("{path} must be less than or equal to {}", num_text(*m)),
        k => {
            let s = match k {
                Kind::Group => String::from("validation failed"),
                Kind::Reference => String::from("validation failed"),
                Kind::FalseSchema => String::from("false schema"),
                Kind::Enum(want) => {
                    if want.iter().all(|w| !matches!(w, J::Arr(_) | J::Obj(_))) {
                        if want.len() == 1 {
                            format!("value must be {}", display(&want[0]))
                        } else {
                            format!("value must be one of {}", want.iter().map(display).collect::<Vec<_>>().join(", "))
                        }
                    } else {
                        String::from("enum failed")
                    }
                }
                Kind::Const(c) => match c {
                    J::Arr(_) | J::Obj(_) => String::from("const failed"),
                    c => format!("value must be {}", display(c)),
                },
                Kind::Required(m) => {
                    if m.len() == 1 {
                        format!("missing property {}", squote(&m[0]))
                    } else {
                        format!("missing properties {}", m.iter().map(|x| squote(x)).collect::<Vec<_>>().join(", "))
                    }
                }
                Kind::Additional(p) => format!("additional properties {} not allowed", p.iter().map(|x| squote(x)).collect::<Vec<_>>().join(", ")),
                Kind::Unique(i, j) => format!("items at {i} and {j} are equal"),
                Kind::Pattern(got, p) => format!("{} does not match pattern {}", squote(got), squote(p.source())),
                Kind::AllOf => String::from("allOf failed"),
                Kind::AnyOf => String::from("anyOf failed"),
                Kind::OneOfNone => String::from("oneOf failed, none matched"),
                Kind::OneOfMulti(a, b) => format!("oneOf failed, subschemas {a}, {b} matched"),
                Kind::Type(_) | Kind::Minimum(_) | Kind::Maximum(_) => String::new(),
            };
            format!("{path} {s}")
        }
    }
}

/// `json.Marshal` + `json.Unmarshal` of the model.
fn to_json(v: &Value) -> Result<J, String> {
    Ok(match v {
        Value::Null => J::Null,
        Value::Bool(b) | Value::OptOut(b) => J::Bool(*b),
        Value::Int(i) | Value::Int64(i) => J::Num(*i as f64),
        Value::Uint(u) => J::Num(*u as f64),
        Value::U32(u) => J::Num(*u as f64),
        Value::Float(f) => {
            if !f.is_finite() {
                return Err(format!("json: unsupported value: {}", go_format_float(*f, 64)));
            }
            J::Num(*f)
        }
        Value::Float32(f) => {
            if !f.is_finite() {
                return Err(format!("json: unsupported value: {}", go_format_float(*f as f64, 32)));
            }
            J::Num(*f as f64)
        }
        Value::Str(s) => J::Str(s.clone()),
        Value::Time { go, .. } => J::Str(crate::typed::rfc3339nano(go)),
        Value::Seq(items) => J::Arr(items.iter().map(to_json).collect::<Result<_, _>>()?),
        Value::Map(m) => {
            let mut o = BTreeMap::new();
            for (k, v) in m {
                o.insert(k.clone(), to_json(v)?);
            }
            J::Obj(o)
        }
    })
}

impl Schema {
    pub fn new() -> Schema {
        let root = parse_json(SCHEMA_JSON).unwrap_or(J::Bool(true));
        let empty = BTreeMap::new();
        let defs = match &root {
            J::Obj(o) => match o.get("$defs") {
                Some(J::Obj(d)) => d,
                _ => &empty,
            },
            _ => &empty,
        };
        let mut c = Compiler { nodes: Vec::new(), defs, def_idx: BTreeMap::new() };
        c.add(&root);
        let mut paths = BTreeSet::new();
        if let J::Obj(o) = &root {
            collect_paths(o, defs, &mut Vec::new(), &mut BTreeSet::new(), &mut paths);
        }
        // tree.Path strings sort with the separator inside: compare as joined strings
        let mut attribute_paths: Vec<Vec<String>> = paths.into_iter().collect();
        attribute_paths.sort_by(|a, b| a.join(".").cmp(&b.join(".")));
        Schema { nodes: c.nodes, attribute_paths }
    }

    /// compose-go's `schema.AttributePaths()`: every attribute path the schema declares,
    /// `*` for pattern-keyed or typed-additional mappings, `[]` for sequence items.
    pub fn attribute_paths(&self) -> &[Vec<String>] {
        &self.attribute_paths
    }

    /// `schema.Validate(dict)`.
    pub fn validate(&self, dict: &Map) -> Result<(), String> {
        let v = to_json(&Value::Map(dict.clone()))?;
        let vd = Vd { s: self };
        let u = vd.uneval_from(&v, 0, false);
        match vd.validate(0, &v, &[], u, false) {
            Ok(_) => Ok(()),
            Err(e) => {
                let top = VErr {
                    loc: Vec::new(),
                    kind: Kind::Group,
                    causes: if matches!(e.kind, Kind::Group) { e.causes } else { alloc::vec![e] },
                };
                Err(message(most_specific(&top)))
            }
        }
    }
}

/// `pathCollector.walk`.
fn collect_paths(node: &BTreeMap<String, J>, defs: &BTreeMap<String, J>, path: &mut Vec<String>, active: &mut BTreeSet<String>, out: &mut BTreeSet<Vec<String>>) {
    if let Some(J::Str(r)) = node.get("$ref") {
        let name = r.strip_prefix("#/$defs/").unwrap_or(r);
        if active.contains(name) {
            return;
        }
        if let Some(J::Obj(def)) = defs.get(name) {
            active.insert(String::from(name));
            collect_paths(def, defs, path, active, out);
            active.remove(name);
        }
        return;
    }
    for comb in ["oneOf", "anyOf", "allOf"] {
        if let Some(J::Arr(alts)) = node.get(comb) {
            for a in alts {
                if let J::Obj(sub) = a {
                    collect_paths(sub, defs, path, active, out);
                }
            }
        }
    }
    let descend = |name: &str, sub: Option<&BTreeMap<String, J>>, path: &mut Vec<String>, active: &mut BTreeSet<String>, out: &mut BTreeSet<Vec<String>>| {
        path.push(String::from(name));
        out.insert(path.clone());
        if let Some(sub) = sub {
            collect_paths(sub, defs, path, active, out);
        }
        path.pop();
    };
    if let Some(J::Obj(props)) = node.get("properties") {
        for (name, sub) in props {
            let sub = if let J::Obj(o) = sub { Some(o) } else { None };
            descend(name, sub, path, active, out);
        }
    }
    if let Some(J::Obj(pp)) = node.get("patternProperties") {
        for (key, sub) in pp {
            if key.contains("x-") {
                continue;
            }
            if let J::Obj(sub) = sub {
                descend("*", Some(sub), path, active, out);
            }
        }
    }
    if let Some(J::Obj(ap)) = node.get("additionalProperties") {
        descend("*", Some(ap), path, active, out);
    }
    if let Some(J::Obj(items)) = node.get("items") {
        path.push(String::from("[]"));
        collect_paths(items, defs, path, active, out);
        path.pop();
    }
}

impl Default for Schema {
    fn default() -> Self {
        Schema::new()
    }
}

#[allow(dead_code)]
fn _unused(_: Box<()>) {}
