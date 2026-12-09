//! `strategy.matrix` expansion as GitHub Actions does it.
//!
//! 1. Every key other than `include` and `exclude` is a vector (a non-empty
//!    array). The jobs are the cartesian product, first key outermost. A
//!    matrix with neither vectors nor `include` entries is an error.
//! 2. `exclude` entries are partial matches: an entry removes every
//!    combination whose values agree on all of the entry's keys. An entry key
//!    that is not a vector is an error, and so is an empty entry.
//! 3. `include` entries, in order: an entry is merged into every *original*
//!    combination (from step 1-2) where it does not change an original
//!    vector value; keys added by an earlier entry may be overwritten. An
//!    entry that merges into none becomes a job of its own, which later
//!    entries never extend. An empty entry is an error.
//! 4. More than 256 jobs is an error. When `exclude` removed every
//!    combination and no `include` entry added a job, the job still runs
//!    once, with a null `matrix`.
//!
//! Keys are compared ASCII case-insensitively and keep the vector's spelling;
//! of two matrix keys that differ only in case the first wins (a `fromJSON`
//! matrix can have both; a workflow file cannot). Values compare as
//! [`values_match`] says. Numbers are rounded to 15 significant digits first.
//! Default job names show the vector values (or every value of an
//! include-created job), flattened. Checked against real workflow runs
//! (research/ghaflow/oracle/observed.json).

use alloc::string::String;
use alloc::vec::Vec;

use crate::value::{eq_ignore_case, format_number, loose_equal, Value};

/// GitHub's limit on jobs from one matrix.
pub const MAX_JOBS: usize = 256;

/// Products larger than this are reported without being enumerated.
const PRODUCT_CAP: usize = 1 << 22;

/// One job of an expanded matrix.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    /// The `matrix` context of the job, in `toJSON(matrix)` order.
    pub values: Vec<(String, Value)>,
    pub origin: Origin,
    /// How many leading entries of `values` appear in the default job name:
    /// the vector values of a product job (values an `include` added are not
    /// shown), every value of a job an `include` created.
    pub named: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    /// A product combination; the `include` entries merged into it.
    Product { extended_by: Vec<usize> },
    /// A job created by the `include` entry with this index.
    Include(usize),
}

impl Job {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.values.iter().find(|(k, _)| eq_ignore_case(k, key)).map(|(_, v)| v)
    }

    /// The job's `matrix` context: null for the one job left when `exclude`
    /// removed every combination (the only job without values).
    pub fn to_value(&self) -> Value {
        if self.values.is_empty() {
            return Value::Null;
        }
        Value::Object(self.values.clone())
    }

    /// The name GitHub shows for this job (and uses as the check-run name in
    /// branch protection): `<job> (<v1>, <v2>, ...)`.
    pub fn default_name(&self, job: &str) -> String {
        default_name(job, &self.values[..self.named])
    }

    /// The values that appear in the default name.
    pub fn named_values(&self) -> &[(String, Value)] {
        &self.values[..self.named]
    }
}

/// Longest display name GitHub keeps; longer names end in `...` at this length.
pub const MAX_NAME: usize = 100;

/// The default display name of a matrix job: the job's `name` (or id)
/// followed by the leaf values of `values` (objects and arrays flattened,
/// nulls and empty strings left out); no parentheses when nothing is left.
pub fn default_name(job: &str, values: &[(String, Value)]) -> String {
    let mut parts = Vec::new();
    for (_, v) in values {
        name_leaves(v, &mut parts);
    }
    let mut s = String::from(job);
    if !parts.is_empty() {
        s.push_str(" (");
        s.push_str(&parts.join(", "));
        s.push(')');
    }
    truncate_name(s)
}

/// Cut a display name to [`MAX_NAME`] characters, ending in `...`.
pub fn truncate_name(s: String) -> String {
    if s.chars().count() <= MAX_NAME {
        return s;
    }
    let mut t: String = s.chars().take(MAX_NAME - 3).collect();
    t.push_str("...");
    t
}

/// The texts a value contributes to a default name.
pub fn name_leaves(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Null => {}
        Value::String(s) if s.is_empty() => {}
        Value::Array(a) => a.iter().for_each(|x| name_leaves(x, out)),
        Value::Object(m) => m.iter().for_each(|(_, x)| name_leaves(x, out)),
        other => out.push(name_part(other)),
    }
}

/// How a value converts to a string (`${{ }}` in a name, `format()`).
pub fn name_part(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::Bool(b) => (if *b { "true" } else { "false" }).into(),
        Value::Number(n) => format_number(*n),
        Value::String(s) => s.clone(),
        Value::Array(_) => "Array".into(),
        Value::Object(_) => "Object".into(),
    }
}

/// What GitHub would do with a matrix, plus the surprises worth reporting.
#[derive(Clone, Debug, PartialEq)]
pub struct Expansion {
    pub jobs: Vec<Job>,
    pub notes: Vec<Note>,
    /// The matrix's `include` and `exclude` entries, for messages that cite them.
    pub include: Vec<Value>,
    pub exclude: Vec<Value>,
}

/// Findings that do not stop the workflow but usually mean the matrix does
/// not do what its author meant.
#[derive(Clone, Debug, PartialEq)]
pub enum Note {
    /// `include[index]` disagreed with every combination on an original
    /// vector value, so it became a job of its own. `conflicts` names the
    /// keys whose values matched no combination; `missing` lists vector keys
    /// the new job lacks (`matrix.<key>` is empty there).
    IncludeAddedJob { index: usize, conflicts: Vec<String>, missing: Vec<String> },
    /// `exclude[index]` removed nothing.
    ExcludeUnused { index: usize },
    /// `include[index]` replaced a value an earlier include had added.
    IncludeOverwrote { index: usize, key: String, jobs: usize },
    /// Jobs `first` and `second` have equal matrix values.
    DuplicateJob { first: usize, second: usize },
    /// `exclude` removed every combination: the job runs once, with a null
    /// `matrix`.
    AllExcluded,
    /// Matrix key `key` differs from the earlier key `kept` only in case;
    /// GitHub ignores it (only a `fromJSON` matrix can contain both).
    KeyIgnored { key: String, kept: String },
}

impl Note {
    /// Warnings usually mean the matrix does not do what it looks like it
    /// does; the rest describe deliberate patterns (the documentation's own
    /// "add a configuration" and "overwrite an added value" examples).
    pub fn is_warning(&self) -> bool {
        match self {
            Note::IncludeAddedJob { missing, .. } => !missing.is_empty(),
            Note::ExcludeUnused { .. } | Note::DuplicateJob { .. } | Note::AllExcluded | Note::KeyIgnored { .. } => true,
            Note::IncludeOverwrote { .. } => false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MatrixError {
    /// The matrix is not a mapping.
    NotAMapping { found: &'static str },
    /// A vector is not an array.
    VectorNotArray { key: String, found: &'static str },
    /// A vector is an empty array.
    EmptyVector { key: String },
    /// `include` or `exclude` is not an array.
    ListNotArray { list: &'static str, found: &'static str },
    /// An `include` or `exclude` entry is not a mapping.
    EntryNotMapping { list: &'static str, index: usize, found: &'static str },
    /// An `exclude` entry names a key that is not a vector.
    ExcludeUnknownKey { index: usize, key: String },
    /// An `include` or `exclude` entry is an empty mapping.
    EmptyEntry { list: &'static str, index: usize },
    /// Two keys of one mapping in a workflow file differ only in case
    /// (reported by the workflow reader; [`expand`] keeps the first).
    DuplicateKey { key: String },
    /// More than [`MAX_JOBS`] jobs.
    TooManyJobs { count: usize },
    /// No vectors and no `include` entries.
    NoJobs,
}

impl core::fmt::Display for MatrixError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            MatrixError::NotAMapping { found } => write!(f, "the matrix must be a mapping, found {}", found),
            MatrixError::VectorNotArray { key, found } => write!(f, "matrix vector '{}' must be an array, found {}", key, found),
            MatrixError::EmptyVector { key } => write!(f, "matrix vector '{}' does not contain any values", key),
            MatrixError::ListNotArray { list, found } => write!(f, "matrix '{}' must be an array of mappings, found {}", list, found),
            MatrixError::EntryNotMapping { list, index, found } => write!(f, "matrix {}[{}] must be a mapping, found {}", list, index, found),
            MatrixError::ExcludeUnknownKey { index, key } => write!(f, "matrix exclude[{}] key '{}' does not match any key within the matrix", index, key),
            MatrixError::EmptyEntry { list, index } => write!(f, "matrix {}[{}] is empty", list, index),
            MatrixError::DuplicateKey { key } => write!(f, "matrix key '{}' is defined more than once (keys are case-insensitive)", key),
            MatrixError::TooManyJobs { count } => write!(f, "the matrix produces {} jobs; GitHub allows at most {}", count, MAX_JOBS),
            MatrixError::NoJobs => write!(f, "the matrix has no vectors and no include entries"),
        }
    }
}

/// Does the matrix value `actual` match `pattern`, an `include` or
/// `exclude` entry's value for the same key?
///
/// * Primitives compare with GitHub's `==` ([`loose_equal`]): strings ignore
///   case and a number equals a string that parses to it (`12` matches
///   `"12"`), but `true` does not match `"true"`.
/// * An object pattern matches an object that has every key of the pattern
///   (case-insensitively, in any order) with a matching value; extra keys
///   are allowed (`{"v": 20}` matches `{"v": 20, "env": "e"}`).
/// * Arrays match element by element (not checked against GitHub yet).
///
/// Everything but the array rule was observed on github.com
/// (research/ghaflow/oracle, cases d01-d09, d27, d42).
pub fn values_match(actual: &Value, pattern: &Value) -> bool {
    match (actual, pattern) {
        (Value::Object(a), Value::Object(p)) => p.iter().all(|(k, pv)| a.iter().find(|(ak, _)| eq_ignore_case(ak, k)).is_some_and(|(_, av)| values_match(av, pv))),
        (Value::Array(a), Value::Array(p)) => a.len() == p.len() && a.iter().zip(p).all(|(x, y)| values_match(x, y)),
        _ => loose_equal(actual, pattern),
    }
}

fn find(vals: &[(String, Value)], key: &str) -> Option<usize> {
    vals.iter().position(|(k, _)| eq_ignore_case(k, key))
}

/// Expand a matrix given as a value (a parsed workflow mapping or the result
/// of `fromJSON`).
pub fn expand(matrix: &Value) -> Result<Expansion, MatrixError> {
    let matrix = &crate::value::round_numbers(matrix);
    let Value::Object(all) = matrix else {
        return Err(MatrixError::NotAMapping { found: matrix.type_name() });
    };
    let mut notes = Vec::new();
    let mut entries: Vec<&(String, Value)> = Vec::new();
    for e in all {
        match entries.iter().find(|(k, _)| eq_ignore_case(k, &e.0)) {
            Some((kept, _)) => notes.push(Note::KeyIgnored { key: e.0.clone(), kept: kept.clone() }),
            None => entries.push(e),
        }
    }
    let mut vectors: Vec<(&str, &Vec<Value>)> = Vec::new();
    let mut include: &[Value] = &[];
    let mut exclude: &[Value] = &[];
    for (k, v) in entries {
        let list = if eq_ignore_case(k, "include") {
            Some("include")
        } else if eq_ignore_case(k, "exclude") {
            Some("exclude")
        } else {
            None
        };
        match (list, v) {
            (Some(l), Value::Array(a)) => {
                for (i, e) in a.iter().enumerate() {
                    match e {
                        Value::Object(m) if m.is_empty() => return Err(MatrixError::EmptyEntry { list: l, index: i }),
                        Value::Object(_) => {}
                        _ => return Err(MatrixError::EntryNotMapping { list: l, index: i, found: e.type_name() }),
                    }
                }
                if l == "include" {
                    include = a;
                } else {
                    exclude = a;
                }
            }
            (Some(l), other) => return Err(MatrixError::ListNotArray { list: l, found: other.type_name() }),
            (None, Value::Array(a)) if a.is_empty() => return Err(MatrixError::EmptyVector { key: k.clone() }),
            (None, Value::Array(a)) => vectors.push((k, a)),
            (None, other) => return Err(MatrixError::VectorNotArray { key: k.clone(), found: other.type_name() }),
        }
    }
    if vectors.is_empty() && include.is_empty() {
        return Err(MatrixError::NoJobs);
    }
    for (i, e) in exclude.iter().enumerate() {
        if let Value::Object(m) = e {
            for (k, _) in m {
                if !vectors.iter().any(|(vk, _)| eq_ignore_case(vk, k)) {
                    return Err(MatrixError::ExcludeUnknownKey { index: i, key: k.clone() });
                }
            }
        }
    }

    // 1-2. product (first key outermost) minus exclude. Jobs past the limit
    // are only counted, so a huge product cannot exhaust memory.
    let mut product_size: usize = 1;
    for (_, a) in &vectors {
        product_size = product_size.saturating_mul(a.len());
    }
    if product_size > PRODUCT_CAP {
        return Err(MatrixError::TooManyJobs { count: product_size });
    }
    let mut exclude_used = alloc::vec![false; exclude.len()];
    let mut jobs: Vec<Job> = Vec::new();
    let mut kept = 0usize;
    if !vectors.is_empty() {
        let mut idx = alloc::vec![0usize; vectors.len()];
        'outer: loop {
            let combo: Vec<(String, Value)> = vectors.iter().zip(&idx).map(|((k, a), &i)| (String::from(*k), a[i].clone())).collect();
            let mut excluded = false;
            for (ei, e) in exclude.iter().enumerate() {
                if let Value::Object(m) = e {
                    if m.iter().all(|(k, v)| find(&combo, k).is_some_and(|p| values_match(&combo[p].1, v))) {
                        exclude_used[ei] = true;
                        excluded = true;
                    }
                }
            }
            if !excluded {
                kept += 1;
                if jobs.len() <= MAX_JOBS {
                    let named = combo.len();
                    jobs.push(Job { values: combo, origin: Origin::Product { extended_by: Vec::new() }, named });
                }
            }
            // advance the odometer (last key fastest)
            let mut d = vectors.len();
            loop {
                if d == 0 {
                    break 'outer;
                }
                d -= 1;
                idx[d] += 1;
                if idx[d] < vectors[d].1.len() {
                    break;
                }
                idx[d] = 0;
            }
        }
    }
    if kept > MAX_JOBS {
        return Err(MatrixError::TooManyJobs { count: kept });
    }
    for (i, used) in exclude_used.iter().enumerate() {
        if !used {
            notes.push(Note::ExcludeUnused { index: i });
        }
    }

    // 3. include
    let original = jobs.len();
    for (ii, e) in include.iter().enumerate() {
        let Value::Object(m) = e else { continue };
        let mut matched = 0usize;
        let mut overwrote: Vec<(String, usize)> = Vec::new();
        for job in jobs.iter_mut().take(original) {
            let fits = m.iter().all(|(k, v)| {
                let is_vector = vectors.iter().any(|(vk, _)| eq_ignore_case(vk, k));
                !is_vector || find(&job.values, k).is_some_and(|p| values_match(&job.values[p].1, v))
            });
            if !fits {
                continue;
            }
            matched += 1;
            for (k, v) in m {
                let is_vector = vectors.iter().any(|(vk, _)| eq_ignore_case(vk, k));
                if is_vector {
                    continue;
                }
                match find(&job.values, k) {
                    Some(p) => {
                        if job.values[p].1 != *v {
                            if let Some(o) = overwrote.iter_mut().find(|(ok, _)| eq_ignore_case(ok, k)) {
                                o.1 += 1;
                            } else {
                                overwrote.push((k.clone(), 1));
                            }
                        }
                        job.values[p].1 = v.clone();
                    }
                    None => job.values.push((k.clone(), v.clone())),
                }
            }
            if let Origin::Product { extended_by } = &mut job.origin {
                extended_by.push(ii);
            }
        }
        for (k, n) in overwrote {
            notes.push(Note::IncludeOverwrote { index: ii, key: k, jobs: n });
        }
        if matched == 0 {
            if original > 0 {
                let conflicts: Vec<String> = m
                    .iter()
                    .filter(|(k, v)| {
                        let pos = vectors.iter().position(|(vk, _)| eq_ignore_case(vk, k));
                        match pos {
                            Some(p) => !jobs[..original].iter().any(|j| find(&j.values, k).is_some_and(|q| values_match(&j.values[q].1, v)))
                                || vectors[p].1.is_empty(),
                            None => false,
                        }
                    })
                    .map(|(k, _)| k.clone())
                    .collect();
                let missing: Vec<String> = vectors.iter().filter(|(vk, _)| !m.iter().any(|(k, _)| eq_ignore_case(k, vk))).map(|(vk, _)| String::from(*vk)).collect();
                notes.push(Note::IncludeAddedJob { index: ii, conflicts, missing });
            }
            jobs.push(Job { values: m.clone(), origin: Origin::Include(ii), named: m.len() });
        }
    }

    if jobs.is_empty() {
        // Every combination excluded, nothing included: one job, matrix null
        // (observed, case d18).
        notes.push(Note::AllExcluded);
        jobs.push(Job { values: Vec::new(), origin: Origin::Product { extended_by: Vec::new() }, named: 0 });
    }
    if jobs.len() > MAX_JOBS {
        return Err(MatrixError::TooManyJobs { count: jobs.len() });
    }
    for i in 0..jobs.len() {
        for j in 0..i {
            if same_values(&jobs[i].values, &jobs[j].values) {
                notes.push(Note::DuplicateJob { first: j, second: i });
                break;
            }
        }
    }
    Ok(Expansion { jobs, notes, include: include.to_vec(), exclude: exclude.to_vec() })
}

fn same_values(a: &[(String, Value)], b: &[(String, Value)]) -> bool {
    a.len() == b.len() && a.iter().all(|(k, v)| find(b, k).is_some_and(|p| b[p].1 == *v))
}
