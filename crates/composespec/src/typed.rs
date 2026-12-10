//! compose-go's binding of the model to Go structs and back: `loader.Transform`
//! (mapstructure v2.4.0 with compose-go's decode hooks and every type's
//! `DecodeMapstructure`) and go-yaml's representation of those structs (field order,
//! `omitempty`, `IsZero`, every type's `MarshalYAML`).
//!
//! A decoded value is still a [`Value`], normalized to its Go type: a struct is a map
//! keyed by the YAML output key of each field that was set (embedded structs are
//! flattened, as Go promotes their fields), a pointer is present or absent.

use alloc::collections::VecDeque;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::emit::Node;
use crate::gostd;
use crate::interp;
use crate::value::{go_format_float, Map, Value};

/// The Go type of a field.
#[derive(Debug)]
pub enum Ty {
    Str,
    Bool,
    Int,
    Int64,
    U16,
    U32,
    U64,
    F32,
    F64,
    /// `types.Extensions` (`map[string]any`, an inline map in YAML).
    Ext,
    Ptr(&'static Ty),
    Slice(&'static Ty),
    /// `map[string]T`
    Map(&'static Ty),
    Struct(&'static St),
    Sp(Sp),
}

/// The compose-go types with their own `DecodeMapstructure` / `MarshalYAML` / `IsZero`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sp {
    Mapping,
    MappingWithEquals,
    Labels,
    Options,
    MultiOptions,
    StringList,
    StringOrNumberList,
    ShellCommand,
    HealthCheckTest,
    HostsList,
    UnitBytes,
    Duration,
    NanoCPUs,
    DeviceCount,
    SshConfig,
    FileMode,
    OptOut,
    Ulimits,
}

#[derive(Debug)]
pub struct St {
    pub name: &'static str,
    pub fields: &'static [Field],
}

#[derive(Debug)]
pub struct Field {
    pub go: &'static str,
    pub gotype: &'static str,
    /// mapstructure key (the `yaml` tag name, or the Go field name).
    pub key: &'static str,
    /// go-yaml key (the `yaml` tag name, or the lowercased Go field name).
    pub out: &'static str,
    pub ty: &'static Ty,
    pub omitempty: bool,
    pub inline: bool,
}

impl Field {
    /// An embedded struct, squashed by mapstructure and inlined by go-yaml.
    fn embedded(&self) -> bool {
        self.inline && self.key.is_empty()
    }
}

/// Go type name, for mapstructure's messages.
pub fn go_name(ty: &Ty) -> String {
    match ty {
        Ty::Str => "string".into(),
        Ty::Bool => "bool".into(),
        Ty::Int => "int".into(),
        Ty::Int64 => "int64".into(),
        Ty::U16 => "uint16".into(),
        Ty::U32 => "uint32".into(),
        Ty::U64 => "uint64".into(),
        Ty::F32 => "float32".into(),
        Ty::F64 => "float64".into(),
        Ty::Ext => "types.Extensions".into(),
        Ty::Ptr(t) => format!("*{}", go_name(t)),
        Ty::Slice(t) => format!("[]{}", go_name(t)),
        Ty::Map(t) => format!("map[string]{}", go_name(t)),
        Ty::Struct(s) => s.name.into(),
        Ty::Sp(sp) => match sp {
            Sp::Mapping => "types.Mapping",
            Sp::MappingWithEquals => "types.MappingWithEquals",
            Sp::Labels => "types.Labels",
            Sp::Options => "types.Options",
            Sp::MultiOptions => "types.MultiOptions",
            Sp::StringList => "types.StringList",
            Sp::StringOrNumberList => "types.StringOrNumberList",
            Sp::ShellCommand => "types.ShellCommand",
            Sp::HealthCheckTest => "types.HealthCheckTest",
            Sp::HostsList => "types.HostsList",
            Sp::UnitBytes => "types.UnitBytes",
            Sp::Duration => "types.Duration",
            Sp::NanoCPUs => "types.NanoCPUs",
            Sp::DeviceCount => "types.DeviceCount",
            Sp::SshConfig => "types.SSHConfig",
            Sp::FileMode => "types.FileMode",
            Sp::OptOut => "types.OptOut",
            Sp::Ulimits => "types.UlimitsConfig",
        }
        .into(),
    }
}

/// `reflect.Kind` name of a dynamic value.
fn kind_name(v: &Value) -> &'static str {
    match v {
        Value::Null => "invalid",
        Value::Bool(_) | Value::OptOut(_) => "bool",
        Value::Int(_) => "int",
        Value::Int64(_) => "int64",
        Value::Uint(_) => "uint64",
        Value::U32(_) => "uint32",
        Value::Float(_) => "float64",
        Value::Float32(_) => "float32",
        Value::Str(_) => "string",
        Value::Time { .. } => "struct",
        Value::Seq(_) => "slice",
        Value::Map(_) => "map",
    }
}

// ---------------------------------------------------------------------------------------
// Decoding (mapstructure)

pub struct Decoder<'a> {
    pub errs: Vec<String>,
    pub warnings: &'a mut Vec<String>,
}

fn sprint(v: &Value) -> String {
    v.go_sprint()
}

fn str_seq(items: Vec<String>) -> Value {
    Value::Seq(items.into_iter().map(Value::Str).collect())
}

impl Decoder<'_> {
    fn err(&mut self, name: &str, msg: impl Into<String>) {
        self.errs.push(format!("'{}' {}", name, msg.into()));
    }

    fn unconvertible(&mut self, name: &str, expected: &str, data: &Value) {
        self.err(name, format!("expected type '{}', got unconvertible type '{}'", expected, data.go_type()));
    }

    /// `Decoder.decode(name, input, outVal)`; `None` leaves the field unset.
    pub fn decode(&mut self, name: &str, input: &Value, ty: &Ty, tn: &str) -> Option<Value> {
        if input.is_null() {
            return None;
        }
        match ty {
            Ty::Sp(sp) => return self.special(name, input, *sp),
            Ty::Ptr(inner) => {
                let inner_name = tn.strip_prefix('*').map(String::from).unwrap_or_else(|| go_name(inner));
                return self.decode(name, input, inner, &inner_name);
            }
            _ => {}
        }
        // the `cast` hook
        let cast: Value = match (input, ty) {
            (Value::Str(s), Ty::Bool) => match interp::to_boolean(s, self.warnings) {
                Ok(b) => Value::Bool(b),
                Err(e) => {
                    self.err(name, e);
                    return None;
                }
            },
            (Value::Str(s), Ty::Int) => match gostd::atoi(s) {
                Ok(i) => Value::Int(i),
                Err(e) => {
                    self.err(name, e.to_string());
                    return None;
                }
            },
            (Value::Str(s), Ty::Int64) => match gostd::parse_int(s, 10, 64) {
                Ok(i) => Value::Int64(i),
                Err(e) => {
                    self.err(name, e.to_string());
                    return None;
                }
            },
            (Value::Str(s), Ty::F32) => match gostd::parse_float(s, 32) {
                Ok(f) => Value::Float32(f as f32),
                Err(e) => {
                    self.err(name, e.to_string());
                    return None;
                }
            },
            (Value::Str(s), Ty::F64) => match gostd::parse_float(s, 64) {
                Ok(f) => Value::Float(f),
                Err(e) => {
                    self.err(name, e.to_string());
                    return None;
                }
            },
            (Value::Int(i), Ty::Str) => Value::Str(gostd::itoa(*i)),
            (v, _) => v.clone(),
        };
        let input = &cast;
        match ty {
            Ty::Bool => match input {
                Value::Bool(b) | Value::OptOut(b) => Some(Value::Bool(*b)),
                _ => {
                    self.unconvertible(name, tn, input);
                    None
                }
            },
            Ty::Str => match input {
                Value::Str(s) => Some(Value::Str(s.clone())),
                _ => {
                    self.unconvertible(name, tn, input);
                    None
                }
            },
            Ty::Int | Ty::Int64 => {
                let i = match input {
                    Value::Int(i) | Value::Int64(i) => *i,
                    Value::Uint(u) => *u as i64,
                    Value::U32(u) => *u as i64,
                    Value::Float(f) => *f as i64,
                    Value::Float32(f) => *f as i64,
                    _ => {
                        self.unconvertible(name, tn, input);
                        return None;
                    }
                };
                Some(Value::Int(i))
            }
            Ty::U16 | Ty::U32 | Ty::U64 => {
                let u = match input {
                    Value::Int(i) | Value::Int64(i) => {
                        if *i < 0 {
                            self.err(name, format!("cannot parse value as '{tn}': {i} overflows uint"));
                            return None;
                        }
                        *i as u64
                    }
                    Value::Uint(u) => *u,
                    Value::U32(u) => *u as u64,
                    Value::Float(_) | Value::Float32(_) => {
                        let f = match input {
                            Value::Float(f) => *f,
                            Value::Float32(f) => *f as f64,
                            _ => 0.0,
                        };
                        if f < 0.0 {
                            self.err(name, format!("cannot parse value as '{tn}': {} overflows uint", go_f_verb(f)));
                            return None;
                        }
                        f as u64
                    }
                    _ => {
                        self.unconvertible(name, tn, input);
                        return None;
                    }
                };
                let u = match ty {
                    Ty::U16 => u & 0xFFFF,
                    Ty::U32 => u & 0xFFFF_FFFF,
                    _ => u,
                };
                Some(Value::Uint(u))
            }
            Ty::F32 | Ty::F64 => {
                let f = match input {
                    Value::Int(i) | Value::Int64(i) => *i as f64,
                    Value::Uint(u) => *u as f64,
                    Value::U32(u) => *u as f64,
                    Value::Float(f) => *f,
                    Value::Float32(f) => *f as f64,
                    _ => {
                        self.unconvertible(name, tn, input);
                        return None;
                    }
                };
                Some(if matches!(ty, Ty::F32) { Value::Float32(f as f32) } else { Value::Float(f) })
            }
            Ty::Ext => match input {
                Value::Map(m) => Some(Value::Map(m.clone())),
                _ => {
                    self.unconvertible(name, tn, input);
                    None
                }
            },
            Ty::Struct(st) => match input {
                Value::Map(m) => {
                    let mut m = m.clone();
                    if st.name == "types.SecretConfig" {
                        secret_config_hook(&mut m);
                    }
                    let mut out = Map::new();
                    self.decode_struct(name, &m, st, &mut out);
                    Some(Value::Map(out))
                }
                other => {
                    self.err(name, format!("expected a map or struct, got {}", gostd::go_quote(kind_name(other))));
                    None
                }
            },
            Ty::Map(elem) => match input {
                Value::Map(m) => {
                    let ename = go_name(elem);
                    let mut out = Map::new();
                    for (k, v) in m {
                        let fname = format!("{name}[{k}]");
                        if let Some(d) = self.decode(&fname, v, elem, &ename) {
                            out.insert(k.clone(), d);
                        } else if !v.is_null() {
                            continue;
                        } else {
                            // a nil element is the element's zero value
                            out.insert(k.clone(), zero_marker(elem));
                        }
                    }
                    Some(Value::Map(out))
                }
                _ => {
                    self.unconvertible(name, tn, input);
                    None
                }
            },
            Ty::Slice(elem) => match input {
                Value::Seq(items) => {
                    let ename = go_name(elem);
                    let mut out = Vec::new();
                    for (i, v) in items.iter().enumerate() {
                        let fname = format!("{name}[{i}]");
                        match self.decode(&fname, v, elem, &ename) {
                            Some(d) => out.push(d),
                            None => out.push(zero_marker(elem)),
                        }
                    }
                    Some(Value::Seq(out))
                }
                other => {
                    self.err(name, format!("source data must be an array or slice, got {}", kind_name(other)));
                    None
                }
            },
            Ty::Sp(_) | Ty::Ptr(_) => unreachable!(),
        }
    }

    /// `decodeStructFromMap`.
    pub fn decode_struct(&mut self, name: &str, m: &Map, st: &St, out: &mut Map) {
        let mut queue: VecDeque<&St> = VecDeque::new();
        queue.push_back(st);
        let mut fields: Vec<&Field> = Vec::new();
        while let Some(s) = queue.pop_front() {
            for f in s.fields {
                if f.embedded() {
                    if let Ty::Struct(inner) = f.ty {
                        queue.push_back(inner);
                    }
                    continue;
                }
                fields.push(f);
            }
        }
        for f in fields {
            let raw = match m.get(f.key) {
                Some(v) => Some(v),
                None => m.iter().find(|(k, _)| equal_fold(k, f.key)).map(|(_, v)| v),
            };
            let Some(raw) = raw else { continue };
            let fname = if name.is_empty() { String::from(f.key) } else { format!("{name}.{}", f.key) };
            if let Some(v) = self.decode(&fname, raw, f.ty, f.gotype) {
                out.insert(String::from(f.out), v);
            }
        }
    }

    /// The types with a `DecodeMapstructure` method (compose-go `decoderHook`).
    fn special(&mut self, name: &str, input: &Value, sp: Sp) -> Option<Value> {
        let r: Result<Value, String> = match sp {
            Sp::OptOut => {
                return self.decode(name, input, &Ty::Bool, "types.OptOut");
            }
            Sp::UnitBytes => unit_bytes(input).map(Value::Int64),
            Sp::Duration => parse_duration(&sprint(input)).map(Value::Int64),
            Sp::NanoCPUs => match input {
                Value::Str(s) => gostd::parse_float(s, 64).map(|f| Value::Float32(f as f32)).map_err(|e| e.to_string()),
                Value::Int(i) => Ok(Value::Float32(*i as f32)),
                Value::Float32(f) => Ok(Value::Float32(*f)),
                Value::Float(f) => Ok(Value::Float32(*f as f32)),
                v => Err(format!("unexpected value type {} for cpus", v.go_type())),
            },
            Sp::DeviceCount => match input {
                Value::Int(i) => Ok(Value::Int64(*i)),
                Value::Str(s) => {
                    if gostd::go_lower(s) == "all" {
                        Ok(Value::Int64(-1))
                    } else {
                        gostd::parse_int(s, 10, 64)
                            .map(Value::Int64)
                            .map_err(|_| format!("invalid value {}, the only value allowed is 'all' or a number", gostd::go_quote(s)))
                    }
                }
                v => Err(format!("invalid type {} for device count", v.go_type())),
            },
            Sp::HealthCheckTest => match input {
                Value::Str(s) => Ok(str_seq(alloc::vec![String::from("CMD-SHELL"), s.clone()])),
                Value::Seq(items) => {
                    let mut out = Vec::new();
                    let mut bad = None;
                    for e in items {
                        match e {
                            Value::Str(s) => out.push(s.clone()),
                            o => {
                                bad = Some(format!("invalid type {} for healthcheck.test entry", o.go_type()));
                                break;
                            }
                        }
                    }
                    match bad {
                        Some(b) => Err(b),
                        None => Ok(str_seq(out)),
                    }
                }
                v => Err(format!("unexpected value type {} for healthcheck.test", v.go_type())),
            },
            Sp::ShellCommand => match input {
                Value::Str(s) => shellwords_parse(s).map(str_seq),
                Value::Seq(items) => {
                    let mut out = Vec::new();
                    let mut bad = None;
                    for e in items {
                        match e {
                            Value::Str(s) => out.push(s.clone()),
                            o => {
                                bad = Some(format!("invalid type {} for command entry", o.go_type()));
                                break;
                            }
                        }
                    }
                    match bad {
                        Some(b) => Err(b),
                        None => Ok(str_seq(out)),
                    }
                }
                _ => return None,
            },
            Sp::HostsList => hosts_list(input),
            Sp::Labels => match input {
                Value::Map(m) => Ok(Value::Map(m.iter().map(|(k, e)| (k.clone(), Value::Str(label_value(e)))).collect())),
                Value::Seq(items) => {
                    let mut out = Map::new();
                    for s in items {
                        let t = sprint(s);
                        let (k, e) = cut(&t, "=");
                        out.insert(k, Value::Str(e));
                    }
                    Ok(Value::Map(out))
                }
                v => Err(format!("unexpected value type {} for labels", v.go_type())),
            },
            Sp::MappingWithEquals => match input {
                Value::Map(m) => Ok(Value::Map(m.iter().map(|(k, e)| (k.clone(), mapping_value(e))).collect())),
                Value::Seq(items) => {
                    let mut out = Map::new();
                    let mut bad = None;
                    for s in items {
                        let t = sprint(s);
                        let (k, e, ok) = cut3(&t, "=");
                        if let Some(&last) = k.as_bytes().last() {
                            if latin1_is_space(last) {
                                bad = Some(format!("environment variable {k} is declared with a trailing space"));
                                break;
                            }
                        }
                        out.insert(k, if ok { Value::Str(e) } else { Value::Null });
                    }
                    match bad {
                        Some(b) => Err(b),
                        None => Ok(Value::Map(out)),
                    }
                }
                v => Err(format!("unexpected value type {} for mapping", v.go_type())),
            },
            Sp::Mapping => match input {
                Value::Map(m) => Ok(Value::Map(
                    m.iter().map(|(k, e)| (k.clone(), Value::Str(if e.is_null() { String::new() } else { sprint(e) }))).collect(),
                )),
                Value::Seq(items) => {
                    let mut out = Map::new();
                    for s in items {
                        let t = sprint(s);
                        let (k, e) = cut(&t, "=");
                        out.insert(k, Value::Str(e));
                    }
                    Ok(Value::Map(out))
                }
                v => Err(format!("unexpected value type {} for mapping", v.go_type())),
            },
            Sp::Options => match input {
                Value::Map(m) => Ok(Value::Map(
                    m.iter().map(|(k, e)| (k.clone(), Value::Str(if e.is_null() { String::new() } else { sprint(e) }))).collect(),
                )),
                v => Err(format!("invalid type {} for options", v.go_type())),
            },
            Sp::MultiOptions => match input {
                Value::Map(m) => {
                    let mut out = Map::new();
                    for (k, e) in m {
                        let vals: Vec<String> = match e {
                            Value::Seq(items) => items.iter().map(sprint).collect(),
                            o => alloc::vec![sprint(o)],
                        };
                        if !vals.is_empty() {
                            out.insert(k.clone(), str_seq(vals));
                        }
                    }
                    Ok(Value::Map(out))
                }
                v => Err(format!("invalid type {} for options", v.go_type())),
            },
            Sp::SshConfig => match input {
                Value::Map(m) => {
                    let mut out = Vec::new();
                    let mut bad = None;
                    for (id, path) in m {
                        if id.contains('=') {
                            bad = Some(format!("invalid ssh key id {}: must not contain \"=\"", gostd::go_quote(id)));
                            break;
                        }
                        let mut key = Map::new();
                        key.insert(String::from("id"), Value::Str(id.clone()));
                        key.insert(String::from("path"), Value::Str(if path.is_null() { String::new() } else { sprint(path) }));
                        out.push(Value::Map(key));
                    }
                    match bad {
                        Some(b) => Err(b),
                        None => Ok(Value::Seq(out)),
                    }
                }
                v => Err(format!("invalid ssh config type {}", v.go_type())),
            },
            Sp::StringList => match input {
                Value::Str(s) => Ok(str_seq(alloc::vec![s.clone()])),
                Value::Seq(items) => {
                    if items.iter().all(|e| matches!(e, Value::Str(_))) {
                        Ok(Value::Seq(items.clone()))
                    } else {
                        Err(format!("invalid type {} for string list", input.go_type()))
                    }
                }
                v => Err(format!("invalid type {} for string list", v.go_type())),
            },
            Sp::StringOrNumberList => match input {
                Value::Str(s) => Ok(str_seq(alloc::vec![s.clone()])),
                Value::Seq(items) => Ok(str_seq(items.iter().map(sprint).collect())),
                v => Err(format!("invalid type {} for string list", v.go_type())),
            },
            Sp::FileMode => match input {
                Value::Str(s) => {
                    let base = if s.starts_with('0') { 0 } else { 8 };
                    gostd::parse_uint(s, base, 32).map(|u| Value::Int64(u as i64)).map_err(|_| {
                        format!(
                            "invalid file mode {}: must be an octal number, or a number with a 0o, 0x or 0b prefix, that fits in 32 bits",
                            gostd::go_quote(s)
                        )
                    })
                }
                Value::Int(i) => {
                    if *i < 0 || *i > u32::MAX as i64 {
                        Err(format!("invalid file mode {i}: must be a non-negative number that fits in 32 bits"))
                    } else {
                        Ok(Value::Int64(*i))
                    }
                }
                v => Err(format!("unexpected value type {} for mode", v.go_type())),
            },
            Sp::Ulimits => match input {
                Value::Int(i) => {
                    let mut m = Map::new();
                    m.insert(String::from("single"), Value::Int(*i));
                    Ok(Value::Map(m))
                }
                Value::Map(src) => {
                    let mut m = Map::new();
                    let mut bad = None;
                    for k in ["soft", "hard"] {
                        if let Some(v) = src.get(k) {
                            match v {
                                Value::Int(i) => {
                                    m.insert(String::from(k), Value::Int(*i));
                                }
                                o => {
                                    bad = Some(format!("invalid type {} for ulimit {k} limit", o.go_type()));
                                    break;
                                }
                            }
                        }
                    }
                    match bad {
                        Some(b) => Err(b),
                        None => Ok(Value::Map(m)),
                    }
                }
                v => Err(format!("unexpected value type {} for ulimit", v.go_type())),
            },
        };
        match r {
            Ok(v) => Some(v),
            Err(e) => {
                self.err(name, e);
                None
            }
        }
    }
}

/// The value a Go field holds when decoding left it at its zero value (a `null` entry of
/// a map or a slice); only seen by maps of pointers (`networks: {default: null}`).
fn zero_marker(ty: &Ty) -> Value {
    match ty {
        Ty::Ptr(_) => Value::Null,
        Ty::Struct(_) => Value::Map(Map::new()),
        Ty::Str => Value::Str(String::new()),
        Ty::Bool => Value::Bool(false),
        Ty::Int | Ty::Int64 => Value::Int(0),
        Ty::U16 | Ty::U32 | Ty::U64 => Value::Uint(0),
        Ty::F32 => Value::Float32(0.0),
        Ty::F64 => Value::Float(0.0),
        _ => Value::Null,
    }
}

fn secret_config_hook(m: &mut Map) {
    let mut content = None;
    let mut drop_ext = false;
    if let Some(Value::Map(ext)) = m.get_mut("#extensions") {
        if let Some(Value::Str(v)) = ext.get("x-#value") {
            content = Some(v.clone());
            ext.remove("x-#value");
            drop_ext = ext.is_empty();
        }
    }
    if let Some(c) = content {
        m.insert(String::from("Content"), Value::Str(c));
        if drop_ext {
            m.remove("#extensions");
        }
    }
}

fn equal_fold(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// Go `%f` of a float64 (only used for negative values in an error message).
fn go_f_verb(f: f64) -> String {
    format!("{f:.6}")
}

fn latin1_is_space(b: u8) -> bool {
    matches!(b, b'\t' | b'\n' | 0x0B | 0x0C | b'\r' | b' ' | 0x85 | 0xA0)
}

fn cut(s: &str, sep: &str) -> (String, String) {
    let (k, v, _) = cut3(s, sep);
    (k, v)
}

fn cut3(s: &str, sep: &str) -> (String, String, bool) {
    match s.find(sep) {
        Some(i) => (String::from(&s[..i]), String::from(&s[i + sep.len()..]), true),
        None => (String::from(s), String::new(), false),
    }
}

fn label_value(e: &Value) -> String {
    match e {
        Value::Null => String::new(),
        Value::Str(s) => s.clone(),
        o => sprint(o),
    }
}

fn mapping_value(e: &Value) -> Value {
    match e {
        Value::Null => Value::Null,
        Value::Str(s) => Value::Str(s.clone()),
        o => Value::Str(sprint(o)),
    }
}

fn hosts_list(input: &Value) -> Result<Value, String> {
    let mut list: Vec<(String, Vec<String>)> = Vec::new();
    match input {
        Value::Map(m) => {
            for (host, e) in m {
                let ips = match e {
                    Value::Null => alloc::vec![String::new()],
                    Value::Str(t) => alloc::vec![t.clone()],
                    Value::Seq(t) => t.iter().map(sprint).collect(),
                    _ => return Err(format!("unexpected value type {} for extra_hosts entry", input.go_type())),
                };
                list.push((host.clone(), ips));
            }
        }
        Value::Seq(items) => {
            for e in items {
                let s = sprint(e);
                let mut found = false;
                for sep in ["=", ":"] {
                    if let Some(i) = s.find(sep) {
                        let host = String::from(&s[..i]);
                        let ips: Vec<String> = s[i + 1..].split(',').map(String::from).collect();
                        match list.iter_mut().find(|(h, _)| *h == host) {
                            Some((_, v)) => v.extend(ips),
                            None => list.push((host, ips)),
                        }
                        found = true;
                        break;
                    }
                }
                if !found {
                    return Err(format!("invalid additional host, missing IP: {s}"));
                }
            }
        }
        v => return Err(format!("unexpected value type {} for extra_hosts", v.go_type())),
    }
    // cleanup
    list.sort_by(|a, b| a.0.cmp(&b.0));
    let mut out = Map::new();
    for (host, ips) in list {
        if host.is_empty() || host.contains([':', '=']) {
            return Err(format!("bad host name '{host}'"));
        }
        let ips: Vec<String> = ips
            .into_iter()
            .map(|ip| if ip.len() > 2 && ip.starts_with('[') && ip.ends_with(']') { String::from(&ip[1..ip.len() - 1]) } else { ip })
            .collect();
        out.insert(host, str_seq(ips));
    }
    Ok(Value::Map(out))
}

/// `UnitBytes.DecodeMapstructure`.
pub fn unit_bytes(v: &Value) -> Result<i64, String> {
    match v {
        Value::Str(s) => unit_bytes_str(s),
        Value::Int(i) | Value::Int64(i) => Ok(*i),
        Value::Uint(u) => {
            if *u > i64::MAX as u64 {
                Err(format!("invalid size: '{u}': out of range, must fit in a signed 64 bits integer"))
            } else {
                Ok(*u as i64)
            }
        }
        Value::U32(u) => Ok(*u as i64),
        Value::Float(f) => set_bytes(&go_format_float(*f, 64), *f, true),
        Value::Float32(f) => set_bytes(&go_format_float(*f as f64, 64), *f as f64, true),
        o => Err(format!("unexpected value type {} for a byte value", o.go_type())),
    }
}

fn unit_bytes_str(s: &str) -> Result<i64, String> {
    if let Ok(n) = gostd::parse_int(s, 10, 64) {
        return Ok(n);
    }
    // ^(\d+\.?\d*|\.\d+)([eE][+-]?\d+)? ?([A-Za-z]*)$
    let b = s.as_bytes();
    let mut i = 0;
    let digits = |i: &mut usize| {
        let st = *i;
        while *i < b.len() && b[*i].is_ascii_digit() {
            *i += 1;
        }
        *i - st
    };
    let invalid = || format!("invalid size: '{s}'");
    if i < b.len() && b[i] == b'.' {
        i += 1;
        if digits(&mut i) == 0 {
            return Err(invalid());
        }
    } else {
        if digits(&mut i) == 0 {
            return Err(invalid());
        }
        if i < b.len() && b[i] == b'.' {
            i += 1;
        }
        digits(&mut i);
    }
    let m1_end = i;
    // ([eE][+-]?\d+)?
    let mut m2_end = i;
    if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let st = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > st {
            m2_end = j;
        }
    }
    let mut k = m2_end;
    if k < b.len() && b[k] == b' ' {
        k += 1;
    }
    let unit_start = k;
    while k < b.len() && b[k].is_ascii_alphabetic() {
        k += 1;
    }
    if k != b.len() {
        // the exponent group is optional: retry without it (`1e` followed by letters)
        if m2_end != m1_end {
            let mut k2 = m1_end;
            if k2 < b.len() && b[k2] == b' ' {
                k2 += 1;
            }
            let us = k2;
            while k2 < b.len() && b[k2].is_ascii_alphabetic() {
                k2 += 1;
            }
            if k2 == b.len() {
                return finish_bytes(s, &s[..m1_end], &s[us..]);
            }
        }
        return Err(invalid());
    }
    finish_bytes(s, &s[..m2_end], &s[unit_start..])
}

fn finish_bytes(s: &str, amount: &str, unit: &str) -> Result<i64, String> {
    let lower = gostd::go_lower(unit);
    let mult: f64 = if lower.is_empty() || lower == "b" {
        1.0
    } else {
        let power = match "kmgtp".find(lower.chars().next().unwrap_or(' ')) {
            Some(p) => p as i32 + 1,
            None => return Err(format!("invalid suffix: '{lower}'")),
        };
        let rest = &lower[lower.chars().next().map(|c| c.len_utf8()).unwrap_or(0)..];
        if !rest.is_empty() && rest != "b" && rest != "ib" {
            return Err(format!("invalid suffix: '{lower}'"));
        }
        let mut m = 1.0;
        for _ in 0..power {
            m *= 1024.0;
        }
        m
    };
    let a = gostd::parse_float(amount, 64).map_err(|e| format!("invalid size: '{s}': {e}"))?;
    set_bytes(s, a * mult, mult == 1.0)
}

fn set_bytes(original: &str, bytes: f64, in_bytes: bool) -> Result<i64, String> {
    let max = 9_223_372_036_854_775_808.0_f64;
    if bytes >= max || bytes < -max {
        return Err(format!("invalid size: '{original}': out of range, must fit in a signed 64 bits integer"));
    }
    if in_bytes && bytes != libm_trunc(bytes) {
        return Err(format!("invalid size: '{original}': a number of bytes must be an integer"));
    }
    Ok(bytes as i64)
}

fn libm_trunc(f: f64) -> f64 {
    if f.is_nan() || f.is_infinite() || f.abs() >= 4_503_599_627_370_496.0 {
        f
    } else {
        (f as i64) as f64
    }
}

/// `str2duration.ParseDuration`, in nanoseconds.
pub fn parse_duration(orig: &str) -> Result<i64, String> {
    let quote = |s: &str| format!("\"{s}\"");
    let invalid = || format!("time: invalid duration {}", quote(orig));
    let mut s = orig;
    let mut neg = false;
    if let Some(c) = s.as_bytes().first() {
        if *c == b'-' || *c == b'+' {
            neg = *c == b'-';
            s = &s[1..];
        }
    }
    if s == "0" {
        return Ok(0);
    }
    if s.is_empty() {
        return Err(invalid());
    }
    let mut d: i64 = 0;
    while !s.is_empty() {
        let b = s.as_bytes();
        if !(b[0] == b'.' || b[0].is_ascii_digit()) {
            return Err(invalid());
        }
        // leadingInt
        let pl = s.len();
        let mut v: i64 = 0;
        let mut i = 0;
        while i < b.len() && b[i].is_ascii_digit() {
            if v > (i64::MAX) / 10 {
                return Err(invalid());
            }
            v = v * 10 + (b[i] - b'0') as i64;
            if v < 0 {
                return Err(invalid());
            }
            i += 1;
        }
        s = &s[i..];
        let pre = pl != s.len();
        let mut post = false;
        let mut f: i64 = 0;
        let mut scale: f64 = 1.0;
        if s.as_bytes().first() == Some(&b'.') {
            s = &s[1..];
            let pl = s.len();
            let b = s.as_bytes();
            let mut i = 0;
            let mut overflow = false;
            while i < b.len() && b[i].is_ascii_digit() {
                if !overflow {
                    if f > i64::MAX / 10 {
                        overflow = true;
                    } else {
                        let y = f * 10 + (b[i] - b'0') as i64;
                        if y < 0 {
                            overflow = true;
                        } else {
                            f = y;
                            scale *= 10.0;
                        }
                    }
                }
                i += 1;
            }
            s = &s[i..];
            post = pl != s.len();
        }
        if !pre && !post {
            return Err(invalid());
        }
        let b = s.as_bytes();
        let mut i = 0;
        while i < b.len() && !(b[i] == b'.' || b[i].is_ascii_digit()) {
            i += 1;
        }
        if i == 0 {
            return Err(format!("time: missing unit in duration {}", quote(orig)));
        }
        let u = &s[..i];
        s = &s[i..];
        let unit: i64 = match u {
            "ns" => 1,
            "us" | "\u{b5}s" | "\u{3bc}s" => 1_000,
            "ms" => 1_000_000,
            "s" => 1_000_000_000,
            "m" => 60_000_000_000,
            "h" => 3_600_000_000_000,
            "d" => 86_400_000_000_000,
            "w" => 604_800_000_000_000,
            _ => return Err(format!("time: unknown unit {} in duration {}", quote(u), quote(orig))),
        };
        if v > i64::MAX / unit {
            return Err(invalid());
        }
        v *= unit;
        if f > 0 {
            v = v.wrapping_add((f as f64 * (unit as f64 / scale)) as i64);
            if v < 0 {
                return Err(invalid());
            }
        }
        d = d.wrapping_add(v);
        if d < 0 {
            return Err(invalid());
        }
    }
    Ok(if neg { -d } else { d })
}

/// Go `time.Duration.String`.
pub fn duration_string(d: i64) -> String {
    if d == 0 {
        return String::from("0s");
    }
    let neg = d < 0;
    let mut u = d.unsigned_abs();
    let mut out = String::new();
    if u < 1_000_000_000 {
        // sub-second: ns, µs or ms with a fraction
        let (unit, prec) = if u < 1_000 {
            ("ns", 0)
        } else if u < 1_000_000 {
            ("\u{b5}s", 3)
        } else {
            ("ms", 6)
        };
        out.push_str(&fmt_frac(u, prec));
        out.push_str(unit);
    } else {
        let secs_part = fmt_frac(u % 60_000_000_000, 9);
        out.push_str(&secs_part);
        out.push('s');
        u /= 60_000_000_000;
        if u > 0 {
            let m = u % 60;
            out = format!("{m}m{out}");
            u /= 60;
            if u > 0 {
                out = format!("{u}h{out}");
            }
        }
    }
    if neg {
        out.insert(0, '-');
    }
    out
}

/// `fmtFrac` + `fmtInt`: `v / 10^prec` with the fraction's trailing zeros removed.
fn fmt_frac(v: u64, prec: u32) -> String {
    let p = 10u64.pow(prec);
    let int = v / p;
    let mut frac = v % p;
    let mut s = format!("{int}");
    if prec > 0 && frac != 0 {
        let mut digits = format!("{:0width$}", frac, width = prec as usize);
        while digits.ends_with('0') {
            digits.pop();
        }
        frac = 0;
        s.push('.');
        s.push_str(&digits);
    }
    let _ = frac;
    s
}

/// `shellwords.Parse` (go-shellwords v1.0.12, no env, no backticks).
pub fn shellwords_parse(line: &str) -> Result<Vec<String>, String> {
    let invalid = || String::from("invalid command line string");
    let mut args = Vec::new();
    let mut buf = String::new();
    let (mut escaped, mut dq, mut sq, mut bq, mut dollar) = (false, false, false, false, false);
    #[derive(PartialEq)]
    enum Got {
        No,
        Single,
        Quoted,
    }
    let mut got = Got::No;
    for r in line.chars() {
        if escaped {
            buf.push(r);
            escaped = false;
            got = Got::Single;
            continue;
        }
        if r == '\\' {
            if sq {
                buf.push(r);
            } else {
                escaped = true;
            }
            continue;
        }
        if matches!(r, ' ' | '\t' | '\r' | '\n') {
            if sq || dq || bq || dollar {
                buf.push(r);
            } else if got != Got::No {
                args.push(core::mem::take(&mut buf));
                got = Got::No;
            }
            continue;
        }
        match r {
            '`' => {
                if !sq && !dq && !dollar {
                    bq = !bq;
                }
            }
            ')' => {
                if !sq && !dq && !bq {
                    dollar = !dollar;
                }
            }
            '(' => {
                if !sq && !dq && !bq {
                    if !dollar && buf.ends_with('$') {
                        dollar = true;
                        buf.push('(');
                        continue;
                    } else {
                        return Err(invalid());
                    }
                }
            }
            '"' => {
                if !sq && !dollar {
                    if dq {
                        got = Got::Quoted;
                    }
                    dq = !dq;
                    continue;
                }
            }
            '\'' => {
                if !dq && !dollar {
                    if sq {
                        got = Got::Quoted;
                    }
                    sq = !sq;
                    continue;
                }
            }
            ';' | '&' | '|' | '<' | '>' => {
                if !(escaped || sq || dq || bq || dollar) {
                    if r == '>' && !buf.is_empty() {
                        let c = buf.as_bytes()[0];
                        if c.is_ascii_digit() {
                            got = Got::No;
                        }
                    }
                    break;
                }
            }
            _ => {}
        }
        got = Got::Single;
        buf.push(r);
    }
    if got != Got::No {
        args.push(buf);
    }
    if escaped || sq || dq || bq || dollar {
        return Err(invalid());
    }
    Ok(args)
}

// ---------------------------------------------------------------------------------------
// Marshalling (go-yaml representer)

/// go-yaml `isZero` of a field value (`None`: the Go zero value).
pub fn is_zero(v: Option<&Value>, ty: &Ty) -> bool {
    let Some(v) = v else {
        // the zero value of an OptOut is `false`, which its IsZero reports as non-zero
        return !matches!(ty, Ty::Sp(Sp::OptOut));
    };
    match ty {
        Ty::Ptr(_) => false,
        Ty::Str => v.as_str() == Some(""),
        Ty::Bool => matches!(v, Value::Bool(false)),
        Ty::Int | Ty::Int64 | Ty::U16 | Ty::U32 | Ty::U64 => num_zero(v),
        Ty::F32 | Ty::F64 => num_zero(v),
        Ty::Ext | Ty::Map(_) => v.as_map().map(|m| m.is_empty()).unwrap_or(true),
        Ty::Slice(_) => v.as_seq().map(|s| s.is_empty()).unwrap_or(true),
        Ty::Struct(st) => {
            let m = v.as_map();
            all_fields(st).iter().all(|f| is_zero(m.and_then(|m| m.get(f.out)), f.ty))
        }
        Ty::Sp(sp) => match sp {
            Sp::ShellCommand => false,
            Sp::OptOut => matches!(v, Value::Bool(true)),
            Sp::UnitBytes | Sp::Duration | Sp::NanoCPUs | Sp::DeviceCount | Sp::FileMode => num_zero(v),
            Sp::Ulimits => false,
            _ => match v {
                Value::Map(m) => m.is_empty(),
                Value::Seq(s) => s.is_empty(),
                _ => false,
            },
        },
    }
}

fn num_zero(v: &Value) -> bool {
    match v {
        Value::Int(i) | Value::Int64(i) => *i == 0,
        Value::Uint(u) => *u == 0,
        Value::U32(u) => *u == 0,
        Value::Float(f) => *f == 0.0,
        Value::Float32(f) => *f == 0.0,
        _ => false,
    }
}

/// The fields of a struct with embedded structs expanded in place (go-yaml order).
fn all_fields(st: &'static St) -> Vec<&'static Field> {
    let mut out = Vec::new();
    for f in st.fields {
        if f.embedded() {
            if let Ty::Struct(inner) = f.ty {
                out.extend(all_fields(inner));
            }
        } else {
            out.push(f);
        }
    }
    out
}

fn int_of(v: &Value) -> i128 {
    match v {
        Value::Int(i) | Value::Int64(i) => *i as i128,
        Value::Uint(u) => *u as i128,
        Value::U32(u) => *u as i128,
        Value::Float(f) => *f as i128,
        Value::Float32(f) => *f as i128,
        Value::Bool(b) => *b as i128,
        _ => 0,
    }
}

fn float_node(f: f64, bits: u32) -> Node {
    let s = go_format_float(f, bits);
    Node::plain(match s.as_str() {
        "+Inf" => String::from(".inf"),
        "-Inf" => String::from("-.inf"),
        "NaN" => String::from(".nan"),
        _ => s,
    })
}

fn f64_of(v: &Value) -> f64 {
    match v {
        Value::Float(f) => *f,
        Value::Float32(f) => *f as f64,
        o => int_of(o) as f64,
    }
}

/// Marshals a dynamic value (`interface{}`: extensions).
pub fn marshal_any(v: &Value) -> Node {
    match v {
        Value::Null => Node::null(),
        Value::Bool(b) | Value::OptOut(b) => Node::plain(if *b { "true" } else { "false" }),
        Value::Int(i) | Value::Int64(i) => Node::plain(format!("{i}")),
        Value::Uint(u) => Node::plain(format!("{u}")),
        Value::U32(u) => Node::plain(format!("{u}")),
        Value::Float(f) => float_node(*f, 64),
        Value::Float32(f) => float_node(*f as f64, 32),
        Value::Str(s) => Node::str(s),
        Value::Time { go, .. } => Node::plain(rfc3339nano(go)),
        Value::Seq(items) => Node::Seq(items.iter().map(marshal_any).collect()),
        Value::Map(m) => Node::map_sorted(m.iter().map(|(k, v)| (k.clone(), marshal_any(v))).collect()),
    }
}

/// `time.Time.Format(time.RFC3339Nano)` from the `%v` form kept by the decoder.
pub(crate) fn rfc3339nano(go: &str) -> String {
    // "2006-01-02 15:04:05[.frac] +0000 UTC" or "... -0700 -0700"
    let mut parts = go.split(' ');
    let date = parts.next().unwrap_or("");
    let time = parts.next().unwrap_or("");
    let zone = parts.next().unwrap_or("");
    let utc = parts.next() == Some("UTC");
    let z = if utc || zone == "+0000" && utc {
        String::from("Z")
    } else if zone.len() == 5 {
        format!("{}:{}", &zone[..3], &zone[3..])
    } else {
        String::from("Z")
    };
    format!("{date}T{time}{z}")
}

/// Marshals a field value of a known Go type.
pub fn marshal(v: Option<&Value>, ty: &Ty) -> Node {
    match ty {
        Ty::Str => Node::str(v.and_then(|v| v.as_str()).unwrap_or("")),
        Ty::Bool => Node::plain(if matches!(v, Some(Value::Bool(true))) { "true" } else { "false" }),
        Ty::Int | Ty::Int64 | Ty::U16 | Ty::U32 | Ty::U64 => Node::plain(format!("{}", v.map(int_of).unwrap_or(0))),
        Ty::F32 => float_node(v.map(f64_of).unwrap_or(0.0) as f32 as f64, 32),
        Ty::F64 => float_node(v.map(f64_of).unwrap_or(0.0), 64),
        Ty::Ext => match v {
            Some(v) => marshal_any(v),
            None => Node::Map(Vec::new()),
        },
        Ty::Ptr(inner) => match v {
            None | Some(Value::Null) => Node::null(),
            Some(v) => marshal(Some(v), inner),
        },
        Ty::Slice(elem) => match v {
            Some(Value::Seq(items)) => Node::Seq(items.iter().map(|i| marshal(Some(i), elem)).collect()),
            _ => Node::Seq(Vec::new()),
        },
        Ty::Map(elem) => match v {
            Some(Value::Map(m)) => Node::map_sorted(m.iter().map(|(k, v)| (k.clone(), marshal(Some(v), elem))).collect()),
            _ => Node::Map(Vec::new()),
        },
        Ty::Struct(st) => marshal_struct(v.and_then(|v| v.as_map()), st),
        Ty::Sp(sp) => marshal_special(v, *sp),
    }
}

/// go-yaml `structv`: fields in order, `omitempty`, then the inline map's keys sorted.
pub fn marshal_struct(m: Option<&Map>, st: &'static St) -> Node {
    let empty = Map::new();
    let m = m.unwrap_or(&empty);
    let mut entries = Vec::new();
    let mut inline_map: Vec<(String, Node)> = Vec::new();
    for f in all_fields(st) {
        // MarshalYAML of these types drops a field
        if f.out == "name" && (st.name == "types.ServiceConfig" || st.name == "types.JobConfig") {
            continue;
        }
        if f.out == "content" && st.name == "types.SecretConfig" {
            continue;
        }
        if f.out == "content" && st.name == "types.ConfigObjConfig" && m.get("environment").and_then(|e| e.as_str()).is_some_and(|e| !e.is_empty()) {
            continue;
        }
        let v = m.get(f.out);
        if f.inline {
            if let Some(Value::Map(x)) = v {
                for (k, e) in x {
                    inline_map.push((k.clone(), marshal_any(e)));
                }
            }
            continue;
        }
        if f.omitempty && is_zero(v, f.ty) {
            continue;
        }
        entries.push((Node::str(f.out), marshal(v, f.ty)));
    }
    inline_map.sort_by(|a, b| crate::emit::key_cmp(&a.0, &b.0));
    for (k, n) in inline_map {
        entries.push((Node::str(&k), n));
    }
    Node::Map(entries)
}

fn marshal_special(v: Option<&Value>, sp: Sp) -> Node {
    let strs = |v: Option<&Value>| -> Node {
        match v {
            Some(Value::Seq(items)) => Node::Seq(items.iter().map(|i| Node::str(i.as_str().unwrap_or(""))).collect()),
            _ => Node::Seq(Vec::new()),
        }
    };
    match sp {
        Sp::Mapping | Sp::Labels | Sp::Options | Sp::MappingWithEquals => match v {
            Some(Value::Map(m)) => Node::map_sorted(
                m.iter()
                    .map(|(k, e)| {
                        (
                            k.clone(),
                            match e {
                                Value::Null => Node::null(),
                                o => Node::str(o.as_str().unwrap_or("")),
                            },
                        )
                    })
                    .collect(),
            ),
            _ => Node::Map(Vec::new()),
        },
        Sp::MultiOptions => match v {
            Some(Value::Map(m)) => Node::map_sorted(m.iter().map(|(k, e)| (k.clone(), strs(Some(e)))).collect()),
            _ => Node::Map(Vec::new()),
        },
        Sp::HostsList => {
            let mut list: Vec<String> = Vec::new();
            if let Some(Value::Map(m)) = v {
                for (host, ips) in m {
                    if let Value::Seq(ips) = ips {
                        for ip in ips {
                            list.push(format!("{host}={}", ip.as_str().unwrap_or("")));
                        }
                    }
                }
            }
            list.sort();
            Node::Seq(list.iter().map(|s| Node::str(s)).collect())
        }
        Sp::StringList | Sp::StringOrNumberList | Sp::HealthCheckTest | Sp::ShellCommand => match v {
            None if sp == Sp::ShellCommand => Node::null(),
            _ => strs(v),
        },
        Sp::UnitBytes => Node::str(&format!("{}", v.map(int_of).unwrap_or(0))),
        Sp::Duration => Node::str(&duration_string(v.map(int_of).unwrap_or(0) as i64)),
        Sp::NanoCPUs => float_node(v.map(f64_of).unwrap_or(0.0) as f32 as f64, 32),
        Sp::DeviceCount => Node::plain(format!("{}", v.map(int_of).unwrap_or(0))),
        Sp::FileMode => Node::str(&format!("0{:o}", v.map(int_of).unwrap_or(0))),
        Sp::OptOut => Node::plain(if matches!(v, Some(Value::Bool(true))) { "true" } else { "false" }),
        Sp::SshConfig => match v {
            Some(Value::Seq(keys)) => Node::Seq(
                keys.iter()
                    .map(|k| {
                        let m = k.as_map();
                        let id = m.and_then(|m| m.get("id")).and_then(|v| v.as_str()).unwrap_or("");
                        let path = m.and_then(|m| m.get("path")).and_then(|v| v.as_str()).unwrap_or("");
                        if path.is_empty() && id == "default" { Node::str(id) } else { Node::str(&format!("{id}={path}")) }
                    })
                    .collect(),
            ),
            _ => Node::Seq(Vec::new()),
        },
        Sp::Ulimits => {
            let m = v.and_then(|v| v.as_map());
            let get = |k: &str| m.and_then(|m| m.get(k)).map(int_of).unwrap_or(0);
            if get("single") != 0 {
                Node::plain(format!("{}", get("single")))
            } else {
                Node::Map(alloc::vec![
                    (Node::str("soft"), Node::plain(format!("{}", get("soft")))),
                    (Node::str("hard"), Node::plain(format!("{}", get("hard")))),
                ])
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("1m30s"), Ok(90_000_000_000));
        assert_eq!(duration_string(90_000_000_000), "1m30s");
        assert_eq!(duration_string(7_200_000_000_000), "2h0m0s");
        assert_eq!(duration_string(500_000_000), "500ms");
        assert_eq!(duration_string(1_500_000_000), "1.5s");
        assert_eq!(duration_string(1_500), "1.5\u{b5}s");
        assert_eq!(parse_duration("1d"), Ok(86_400_000_000_000));
        assert_eq!(parse_duration("10"), Err(String::from("time: missing unit in duration \"10\"")));
        assert_eq!(parse_duration("1.5h"), Ok(5_400_000_000_000));
    }

    #[test]
    fn bytes() {
        assert_eq!(unit_bytes_str("1g"), Ok(1 << 30));
        assert_eq!(unit_bytes_str("1.5k"), Ok(1536));
        assert_eq!(unit_bytes_str("512"), Ok(512));
        assert_eq!(unit_bytes_str("1 GiB"), Ok(1 << 30));
        assert_eq!(unit_bytes_str("2e3"), Ok(2000));
        assert_eq!(unit_bytes_str("1x"), Err(String::from("invalid suffix: 'x'")));
        assert_eq!(unit_bytes_str("1.5"), Err(String::from("invalid size: '1.5': a number of bytes must be an integer")));
        assert_eq!(unit_bytes_str("abc"), Err(String::from("invalid size: 'abc'")));
    }

    #[test]
    fn shellwords() {
        assert_eq!(shellwords_parse("echo 'a b' \"c\\\"d\""), Ok(alloc::vec![String::from("echo"), String::from("a b"), String::from("c\"d")]));
        assert_eq!(shellwords_parse("echo hi; ls"), Ok(alloc::vec![String::from("echo"), String::from("hi")]));
        assert_eq!(shellwords_parse("echo (x)"), Err(String::from("invalid command line string")));
        assert_eq!(shellwords_parse(""), Ok(Vec::new()));
    }
}
