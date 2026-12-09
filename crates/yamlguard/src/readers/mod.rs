//! What widely used YAML readers make of a document.
//!
//! The YAML 1.2 parser gives one event stream; the libraries people load
//! configuration files with then resolve plain scalars under their own rules
//! (YAML 1.1 booleans `yes`/`no`/`on`/`off`, 1.1 octal `010`, sexagesimal
//! `1:30`, timestamps, `1_000`), merge `<<` keys or not, refuse or keep
//! duplicate keys, and turn keys into strings or not. Each [`Reader`] here
//! models one library at a pinned version, and [`read`] gives the documents
//! as that library loads them. The models are checked case by case against
//! the real libraries (`tests/readers.rs`, recorded by
//! `research/yamlguard/readers`).
//!
//! [`compare`] reads a stream with every reader and reports the values they
//! disagree on.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt::Write;

use crate::error::Mark;

mod b64;
mod build;
mod civil;
mod compare;
mod go;
mod java;
mod js;
mod num;
mod pat;
mod python;
mod ruby;

pub use compare::{Finding, Reading, Report, Rule, classify_scalar, compare, compare_with, entry_outcomes, entry_readings, scalar_readings, scalar_rule};

/// A YAML reader: a library and the call people load files with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Reader {
    /// PyYAML 6.0.3, `yaml.safe_load` (YAML 1.1). Ansible, many Python tools.
    PyYaml,
    /// ruamel.yaml 0.19.1, `YAML(typ='safe', pure=True)` (YAML 1.2 unless
    /// the document says `%YAML 1.1`).
    Ruamel,
    /// Ruby Psych 5.1.2 (Ruby 3.3), `YAML.load`: safe since Psych 4, so it
    /// refuses aliases, dates and times.
    Psych,
    /// SnakeYAML 2.7, `new Yaml().load` (YAML 1.1). Spring Boot, Jackson.
    SnakeYaml,
    /// gopkg.in/yaml.v2 2.4.0, `yaml.Unmarshal` into `interface{}`.
    GoYamlV2,
    /// gopkg.in/yaml.v3 3.0.1, `yaml.Unmarshal` into `interface{}`.
    GoYamlV3,
    /// What kubectl sends: k8s.io/apimachinery's YAML reader splits the
    /// stream, sigs.k8s.io/yaml 1.6.0 `YAMLToJSON` (go-yaml v2 underneath)
    /// converts each document to JSON. Helm values go through the same path.
    Kubernetes,
    /// Docker Compose: compose-go 2.17.0 (go.yaml.in/yaml/v4) as it builds
    /// the model of a compose file, before the schema is applied.
    Compose,
    /// js-yaml 4.1.1, `load` (YAML 1.2 core plus timestamps and merge).
    JsYaml41,
    /// js-yaml 4.3.3: as 4.1, but numbers with `_` are strings.
    JsYaml43,
    /// js-yaml 5.5.1, `load`: the YAML 1.2 core schema only.
    JsYaml5,
    /// eemeli/yaml 2.9.1, `parseAllDocuments` / `parse` (YAML 1.2 core).
    EemeliYaml,
    /// GitHub Actions workflows: GitHub's workflow parser
    /// (@actions/workflow-parser 0.3.62) on eemeli/yaml; keys are strings,
    /// compared without case.
    Actions,
}

impl Reader {
    pub const ALL: [Reader; 13] = [
        Reader::PyYaml,
        Reader::Ruamel,
        Reader::Psych,
        Reader::SnakeYaml,
        Reader::GoYamlV2,
        Reader::GoYamlV3,
        Reader::Kubernetes,
        Reader::Compose,
        Reader::JsYaml41,
        Reader::JsYaml43,
        Reader::JsYaml5,
        Reader::EemeliYaml,
        Reader::Actions,
    ];

    /// Short name, as on the command line and in the recorded corpus.
    pub fn name(self) -> &'static str {
        match self {
            Reader::PyYaml => "pyyaml",
            Reader::Ruamel => "ruamel",
            Reader::Psych => "psych",
            Reader::SnakeYaml => "snakeyaml",
            Reader::GoYamlV2 => "goyaml-v2",
            Reader::GoYamlV3 => "goyaml-v3",
            Reader::Kubernetes => "k8s",
            Reader::Compose => "compose",
            Reader::JsYaml41 => "js-yaml-4.1",
            Reader::JsYaml43 => "js-yaml-4.3",
            Reader::JsYaml5 => "js-yaml-5",
            Reader::EemeliYaml => "yaml",
            Reader::Actions => "actions",
        }
    }

    pub fn from_name(s: &str) -> Option<Reader> {
        Reader::ALL.iter().copied().find(|r| r.name() == s)
    }

    /// The library and version the model was checked against.
    pub fn library(self) -> &'static str {
        match self {
            Reader::PyYaml => "PyYAML 6.0.3 safe_load",
            Reader::Ruamel => "ruamel.yaml 0.19.1 typ=safe",
            Reader::Psych => "Ruby Psych 5.1.2 YAML.load",
            Reader::SnakeYaml => "SnakeYAML 2.7",
            Reader::GoYamlV2 => "gopkg.in/yaml.v2 2.4.0",
            Reader::GoYamlV3 => "gopkg.in/yaml.v3 3.0.1",
            Reader::Kubernetes => "kubectl: sigs.k8s.io/yaml 1.6.0 YAMLToJSON",
            Reader::Compose => "Docker Compose: compose-go 2.17.0",
            Reader::JsYaml41 => "js-yaml 4.1.1",
            Reader::JsYaml43 => "js-yaml 4.3.3",
            Reader::JsYaml5 => "js-yaml 5.5.1",
            Reader::EemeliYaml => "yaml (eemeli) 2.9.1",
            Reader::Actions => "GitHub Actions (@actions/workflow-parser 0.3.62)",
        }
    }

    /// Who reads files this way.
    pub fn used_by(self) -> &'static str {
        match self {
            Reader::PyYaml => "Ansible, Salt, MkDocs, pre-commit, most Python tools",
            Reader::Ruamel => "Python tools that need YAML 1.2 or round-tripping",
            Reader::Psych => "Ruby on Rails, Jekyll, RuboCop, GitLab",
            Reader::SnakeYaml => "Spring Boot, Jackson YAML, most Java tools",
            Reader::GoYamlV2 => "older Go tools",
            Reader::GoYamlV3 => "most Go tools (kustomize, golangci-lint, actionlint)",
            Reader::Kubernetes => "kubectl apply, Helm values, Kubernetes manifests",
            Reader::Compose => "docker compose",
            Reader::JsYaml41 => "Node tools with an older lockfile (ESLint configs, many CLIs)",
            Reader::JsYaml43 => "Node tools installed with js-yaml ^4 today",
            Reader::JsYaml5 => "Node tools on js-yaml 5",
            Reader::EemeliYaml => "Node tools on the yaml package (Prettier, VS Code YAML)",
            Reader::Actions => "GitHub Actions workflow files",
        }
    }

    /// The YAML version whose plain-scalar rules the reader mostly follows.
    pub fn yaml_version(self) -> &'static str {
        match self {
            Reader::PyYaml | Reader::Psych | Reader::SnakeYaml | Reader::GoYamlV2 | Reader::Kubernetes => "1.1",
            Reader::GoYamlV3 | Reader::Compose => "1.2 with 1.1 octal and _",
            _ => "1.2",
        }
    }
}

/// A loaded value, in the reader's own type system.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    /// An integer of a language with integer types: decimal digits with an
    /// optional `-`.
    Int(String),
    /// A double of a language with separate integer and float types.
    Float(f64),
    /// A JavaScript number (no integer/float distinction).
    Num(f64),
    Str(String),
    Binary(Vec<u8>),
    /// A point in time (UTC): days since 1970-01-01 and nanoseconds of day.
    Time {
        days: i64,
        nanos: u64,
    },
    /// A calendar date with no time (Python `date`, Ruby `Date`).
    Date {
        year: i64,
        month: u32,
        day: u32,
    },
    /// A Ruby symbol (`:name`).
    Symbol(String),
    Seq(Vec<Value>),
    /// A Python tuple (ruamel turns a sequence used as a key into one).
    Tuple(Vec<Value>),
    /// Entries as loaded (duplicate keys already resolved the reader's way).
    Map(Vec<(Value, Value)>),
}

/// Why a reader refuses a stream. The same classes as the recorded corpus.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Refusal {
    DuplicateKey,
    AliasesDisabled,
    DisallowedClass,
    Merge,
    /// A tag the reader has no constructor for (`!Ref`, or `<<` / `=` as a
    /// value in a 1.1 reader).
    Constructor,
    NonStringKey,
    UnsupportedKey,
    JsonUnsupported,
    Nondeterministic,
    /// The reader fails to construct the value (an invalid date, a value
    /// that does not fit its explicit tag, a number its own conversion
    /// rejects).
    BadValue,
    Version,
    Separator,
    MultipleDocuments,
    EmptyFile,
    TopLevel,
    /// The reader's parser rejects text yamlguard accepts (kubectl's stream
    /// splitting can cut a valid stream into invalid pieces).
    Syntax,
}

impl Refusal {
    pub fn code(self) -> &'static str {
        match self {
            Refusal::DuplicateKey => "duplicate-key",
            Refusal::AliasesDisabled => "aliases-disabled",
            Refusal::DisallowedClass => "disallowed-class",
            Refusal::Merge => "merge",
            Refusal::Constructor => "constructor",
            Refusal::NonStringKey => "non-string-key",
            Refusal::UnsupportedKey => "unsupported-key",
            Refusal::JsonUnsupported => "json-unsupported",
            Refusal::Nondeterministic => "nondeterministic",
            Refusal::BadValue => "bad-value",
            Refusal::Version => "version",
            Refusal::Separator => "separator",
            Refusal::MultipleDocuments => "multiple-documents",
            Refusal::EmptyFile => "empty-file",
            Refusal::TopLevel => "top-level",
            Refusal::Syntax => "syntax",
        }
    }
}

/// A reader's refusal of a stream, with where and why.
#[derive(Clone, Debug, PartialEq)]
pub struct ReadError {
    pub refusal: Refusal,
    pub mark: Mark,
    pub message: String,
}

impl ReadError {
    pub(crate) fn new(refusal: Refusal, mark: Mark, message: impl Into<String>) -> ReadError {
        ReadError { refusal, mark, message: message.into() }
    }
}

/// Why a stream could not be modeled at all (it is not valid YAML 1.2, or it
/// hits a limit).
pub type ParseError = crate::Error;

/// The documents of `text` as `reader` loads them. `Err(Ok(..))` is the
/// reader's refusal, `Err(Err(..))` a stream yamlguard itself rejects.
pub fn read(reader: Reader, text: &str) -> Result<Vec<Value>, Result<ReadError, ParseError>> {
    build::read(reader, text).map(|r| r.docs)
}

/// The canonical text of a read: the form every recorded driver prints (see
/// research/yamlguard/readers/README.md). Maps are sorted by the bytes of
/// their entries' text, floats are their IEEE bits in hex.
pub fn canonical(result: &Result<Vec<Value>, ReadError>) -> String {
    match result {
        Err(e) => format!("{{\"error\":\"{}\"}}", e.refusal.code()),
        Ok(docs) => {
            let mut s = String::from("[");
            for (i, d) in docs.iter().enumerate() {
                if i > 0 {
                    s.push(',');
                }
                canon(d, &mut s);
            }
            s.push(']');
            s
        }
    }
}

fn jstr(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn fbits(f: f64) -> String {
    if f.is_nan() { String::from("nan") } else { format!("{:016x}", f.to_bits()) }
}

pub(crate) fn hex(b: &[u8]) -> String {
    let mut s = String::new();
    for x in b {
        let _ = write!(s, "{x:02x}");
    }
    s
}

pub(crate) fn canon(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Int(i) => {
            let _ = write!(out, "{{\"int\":\"{i}\"}}");
        }
        Value::Float(f) => {
            let _ = write!(out, "{{\"float\":\"{}\"}}", fbits(*f));
        }
        Value::Num(f) => {
            let _ = write!(out, "{{\"num\":\"{}\"}}", fbits(*f));
        }
        Value::Str(s) => jstr(s, out),
        Value::Binary(b) => {
            let _ = write!(out, "{{\"binary\":\"{}\"}}", hex(b));
        }
        Value::Time { days, nanos } => {
            let _ = write!(out, "{{\"time\":\"{}\"}}", civil::format_time(*days, *nanos));
        }
        Value::Date { year, month, day } => {
            let _ = write!(out, "{{\"date\":\"{}\"}}", civil::format_date(*year, *month, *day));
        }
        Value::Symbol(s) => {
            out.push_str("{\"symbol\":");
            jstr(s, out);
            out.push('}');
        }
        Value::Seq(items) => {
            out.push('[');
            for (i, x) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon(x, out);
            }
            out.push(']');
        }
        Value::Tuple(items) => {
            out.push_str("{\"pair\":[");
            for (i, x) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon(x, out);
            }
            out.push_str("]}");
        }
        Value::Map(entries) => {
            let mut e: Vec<String> = entries
                .iter()
                .map(|(k, v)| {
                    let mut s = String::from("[");
                    canon(k, &mut s);
                    s.push(',');
                    canon(v, &mut s);
                    s.push(']');
                    s
                })
                .collect();
            e.sort();
            out.push_str("{\"map\":[");
            out.push_str(&e.join(","));
            out.push_str("]}");
        }
    }
}

impl Value {
    /// The canonical text of one value.
    pub fn canonical(&self) -> String {
        let mut s = String::new();
        canon(self, &mut s);
        s
    }

    /// A short human description: `false (bool)`, `8 (int)`, `"no" (string)`.
    pub fn describe(&self) -> String {
        match self {
            Value::Null => String::from("null"),
            Value::Bool(b) => format!("{b} (bool)"),
            Value::Int(i) => format!("{i} (int)"),
            Value::Float(f) => format!("{} (float)", num::display_f64(*f)),
            Value::Num(f) => format!("{} (number)", num::js_number_to_string(*f)),
            Value::Str(s) => {
                let mut q = String::new();
                jstr(s, &mut q);
                format!("{q} (string)")
            }
            Value::Binary(b) => format!("{} bytes (binary)", b.len()),
            Value::Time { days, nanos } => format!("{} (timestamp)", civil::format_time(*days, *nanos)),
            Value::Date { year, month, day } => format!("{} (date)", civil::format_date(*year, *month, *day)),
            Value::Symbol(s) => format!(":{s} (symbol)"),
            Value::Seq(items) => format!("a sequence of {}", items.len()),
            Value::Tuple(items) => format!("a tuple of {}", items.len()),
            Value::Map(e) => format!("a mapping of {}", e.len()),
        }
    }
}

impl core::fmt::Display for Reader {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(self.name())
    }
}
