//! Workflow files: find every job's `strategy.matrix`, expand it, name the
//! jobs, and point out matrix values that GitHub reads differently from how
//! they look (`3.10` is the number 3.1).

use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::matrix::{self, Expansion, MatrixError};
use crate::value::{eq_ignore_case, format_number, Value};
use crate::yaml::{self, Kind, Node, YamlError};

/// Values supplied for parts of a matrix written as `${{ ... }}`.
#[derive(Clone, Debug, Default)]
pub struct Inputs {
    /// (job id or None for "any job", key or None for the whole matrix, value)
    pub values: Vec<(Option<String>, Option<String>, Value)>,
}

impl Inputs {
    fn lookup(&self, job: &str, key: Option<&str>) -> Option<&Value> {
        self.values
            .iter()
            .rev()
            .find(|(j, k, _)| j.as_deref().is_none_or(|j| j == job) && match (k.as_deref(), key) {
                (None, None) => true,
                (Some(a), Some(b)) => eq_ignore_case(a, b),
                _ => false,
            })
            .map(|(_, _, v)| v)
    }
}

/// One job of a workflow and what its matrix does.
#[derive(Clone, Debug, PartialEq)]
pub struct JobReport {
    pub id: String,
    pub line: u32,
    /// The job's `name:` as written, if any.
    pub name: Option<String>,
    pub outcome: Outcome,
    /// Plain scalars in the matrix that GitHub reads as something other than
    /// their text: (line, as written, as read).
    pub rewrites: Vec<(u32, String, String)>,
    /// Matrix values written as expressions that were kept as text.
    pub expressions: Vec<(u32, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    /// No `strategy.matrix`: one job.
    NoMatrix,
    /// The matrix expanded; `names` are the display (check-run) names.
    Expanded { expansion: Expansion, names: Vec<String>, names_exact: bool },
    /// GitHub would reject the matrix.
    Rejected(MatrixError),
    /// Part of the matrix is `${{ ... }}` and no value was supplied:
    /// (key or None for the whole matrix, expression).
    NeedsInput(Vec<(Option<String>, String)>),
}

#[derive(Clone, Debug, PartialEq)]
pub enum WorkflowError {
    Yaml(YamlError),
    /// The file has no `jobs:` mapping.
    NoJobs,
}

impl core::fmt::Display for WorkflowError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            WorkflowError::Yaml(e) => write!(f, "{}", e),
            WorkflowError::NoJobs => write!(f, "no 'jobs:' mapping (is this a workflow file?)"),
        }
    }
}

fn is_expression(s: &str) -> bool {
    s.contains("${{")
}

/// Analyse every job of a workflow file.
pub fn analyze(text: &str, inputs: &Inputs) -> Result<Vec<JobReport>, WorkflowError> {
    let root = yaml::parse(text).map_err(WorkflowError::Yaml)?;
    let Some(jobs) = root.get("jobs") else {
        return Err(WorkflowError::NoJobs);
    };
    let Kind::Map(entries) = &jobs.kind else {
        return Err(WorkflowError::NoJobs);
    };
    let mut out = Vec::new();
    for e in entries {
        out.push(analyze_job(&e.key, e.key_line, &e.value, inputs));
    }
    Ok(out)
}

fn analyze_job(id: &str, line: u32, job: &Node, inputs: &Inputs) -> JobReport {
    let name = job.get("name").and_then(|n| match &n.kind {
        Kind::String(s) => Some(s.clone()),
        Kind::Number(v, _) => Some(format_number(*v)),
        Kind::Bool(b) => Some(b.to_string()),
        _ => None,
    });
    let mut report = JobReport { id: id.into(), line, name: name.clone(), outcome: Outcome::NoMatrix, rewrites: Vec::new(), expressions: Vec::new() };
    let Some(matrix) = job.get("strategy").and_then(|s| s.get("matrix")) else {
        return report;
    };
    collect_rewrites(matrix, &mut report.rewrites);
    if let Some(key) = duplicate_key(matrix) {
        // GitHub's workflow reader refuses the whole file; a `fromJSON`
        // matrix with such keys is accepted (expand keeps the first).
        report.outcome = Outcome::Rejected(MatrixError::DuplicateKey { key });
        return report;
    }
    let value = match resolve_dynamic(id, matrix, inputs, &mut report.expressions) {
        Ok(v) => v,
        Err(needs) => {
            report.outcome = Outcome::NeedsInput(needs);
            return report;
        }
    };
    report.outcome = outcome_for(id, name.as_deref(), &value);
    report
}

/// Expand `value` for job `id` with display name `name` (the job's `name:`).
pub fn outcome_for(id: &str, name: Option<&str>, value: &Value) -> Outcome {
    match matrix::expand(value) {
        Ok(expansion) => {
            let mut exact = true;
            let names = expansion
                .jobs
                .iter()
                .map(|j| {
                    let (n, ok) = job_display_name(id, name, &j.values, j.named);
                    exact &= ok;
                    n
                })
                .collect();
            Outcome::Expanded { expansion, names, names_exact: exact }
        }
        Err(e) => Outcome::Rejected(e),
    }
}

/// The display name of one matrix job. With no `name:` it is the default
/// `<id> (<values>)`. A `name:` that uses the matrix context is evaluated
/// (simple `matrix.key[.sub]` references only; the bool says whether the
/// result is exact); one that does not gets the values appended like the
/// default.
/// `named` is [`matrix::Job::named`]: how many leading values the default
/// name shows.
pub fn job_display_name(id: &str, name: Option<&str>, values: &[(String, Value)], named: usize) -> (String, bool) {
    let shown = &values[..named.min(values.len())];
    let Some(name) = name else {
        return (matrix::default_name(id, shown), true);
    };
    if !is_expression(name) {
        return (matrix::default_name(name, shown), true);
    }
    let ctx = Value::Object(values.to_vec());
    let mut out = String::new();
    let mut exact = true;
    let mut uses_matrix = false;
    let mut rest = name;
    while let Some(i) = rest.find("${{") {
        out.push_str(&rest[..i]);
        let after = &rest[i + 3..];
        let Some(j) = after.find("}}") else {
            out.push_str(&rest[i..]);
            rest = "";
            break;
        };
        let expr = after[..j].trim();
        match eval_reference(expr, &ctx) {
            Some(v) => {
                uses_matrix = true;
                out.push_str(&matrix::name_part(&v));
            }
            None => {
                if expr.to_ascii_lowercase().contains("matrix") {
                    uses_matrix = true;
                }
                exact = false;
                out.push_str(&rest[i..i + 3 + j + 2]);
            }
        }
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    if !uses_matrix {
        return (matrix::default_name(&out, shown), exact);
    }
    (matrix::truncate_name(out), exact)
}

/// `matrix.a`, `matrix.a.b`, `matrix['a']` against the matrix context.
fn eval_reference(expr: &str, ctx: &Value) -> Option<Value> {
    let lower = expr.to_ascii_lowercase();
    if !lower.starts_with("matrix") {
        return None;
    }
    let mut rest = &expr[6..];
    let mut cur = ctx.clone();
    if rest.is_empty() {
        return None; // whole object: GitHub prints "Object"; not a simple name
    }
    while !rest.is_empty() {
        let (key, next) = if let Some(r) = rest.strip_prefix('.') {
            let end = r.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(r.len());
            if end == 0 {
                return None;
            }
            (&r[..end], &r[end..])
        } else {
            let r = rest.strip_prefix("['")?;
            let end = r.find("']")?;
            (&r[..end], &r[end + 2..])
        };
        cur = cur.get(key).cloned().unwrap_or(Value::Null);
        rest = next;
    }
    Some(cur)
}

/// Replace `${{ ... }}` parts of the matrix with supplied values, or report
/// what is missing. Expressions inside include/exclude entries stay as text.
fn resolve_dynamic(id: &str, matrix: &Node, inputs: &Inputs, kept: &mut Vec<(u32, String)>) -> Result<Value, Vec<(Option<String>, String)>> {
    if let Kind::String(s) = &matrix.kind {
        if is_expression(s) {
            return match inputs.lookup(id, None) {
                Some(v) => Ok(v.clone()),
                None => Err(alloc::vec![(None, s.clone())]),
            };
        }
    }
    let Kind::Map(entries) = &matrix.kind else {
        return Ok(matrix.to_value());
    };
    let mut needs = Vec::new();
    let mut out = Vec::new();
    for e in entries {
        let v = match &e.value.kind {
            Kind::String(s) if is_expression(s) => match inputs.lookup(id, Some(&e.key)) {
                Some(v) => v.clone(),
                None => {
                    needs.push((Some(e.key.clone()), s.clone()));
                    continue;
                }
            },
            _ => {
                collect_expressions(&e.value, kept);
                e.value.to_value()
            }
        };
        out.push((e.key.clone(), v));
    }
    if needs.is_empty() { Ok(Value::Object(out)) } else { Err(needs) }
}

fn collect_expressions(n: &Node, out: &mut Vec<(u32, String)>) {
    match &n.kind {
        Kind::String(s) if is_expression(s) => out.push((n.line, s.clone())),
        Kind::Seq(items) => items.iter().for_each(|i| collect_expressions(i, out)),
        Kind::Map(entries) => entries.iter().for_each(|e| collect_expressions(&e.value, out)),
        _ => {}
    }
}

/// The first key that repeats an earlier key of the same mapping, ignoring
/// case (observed: a workflow file with `os:` and `OS:` in one matrix is
/// rejected).
fn duplicate_key(n: &Node) -> Option<String> {
    match &n.kind {
        Kind::Seq(items) => items.iter().find_map(duplicate_key),
        Kind::Map(entries) => {
            for (i, e) in entries.iter().enumerate() {
                if entries[..i].iter().any(|p| eq_ignore_case(&p.key, &e.key)) {
                    return Some(e.key.clone());
                }
            }
            entries.iter().find_map(|e| duplicate_key(&e.value))
        }
        _ => None,
    }
}

/// Plain scalars whose value prints differently from how they were written.
fn collect_rewrites(n: &Node, out: &mut Vec<(u32, String, String)>) {
    match &n.kind {
        Kind::Number(v, Some(src)) => {
            let shown = format_number(*v);
            if shown != *src {
                out.push((n.line, src.clone(), shown));
            }
        }
        Kind::Seq(items) => items.iter().for_each(|i| collect_rewrites(i, out)),
        Kind::Map(entries) => entries.iter().for_each(|e| collect_rewrites(&e.value, out)),
        _ => {}
    }
}
