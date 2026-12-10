//! Combinatorial test bundle: `test_matrix`.
//!
//! Engine: [`covarr`] (t-wise covering arrays with PICT models and
//! constraints). Every table the tool returns is recounted from scratch
//! before it leaves the handler: each row is checked against every
//! constraint, existing rows are checked to be kept, and every required
//! t-way value combination is looked up in the rows twice (a bitmap recount
//! here and `covarr::verify::verify_space`). A disagreement is a bug and
//! becomes an error, never a table.

use std::time::{Duration, Instant};

use covarr::array::{Array, Sym};
use covarr::constraint::{Constraints, Feasibility, Formula, Tri, UNSET};
use covarr::engine::{Error as EngineError, Options, Prepared, Problem};
use covarr::model::{Model, ModelError};
use covarr::par::{ParOptions, generate_parallel};
use covarr::verify::verify_space;
use mcpserve::{Json, Tool, ToolResult, json};

/// Default annealing move budget (also the symbol-group search budget).
pub const DEFAULT_MOVES: u64 = 1_000_000;
/// Largest accepted move budget.
pub const MAX_MOVES: u64 = 200_000_000;
/// Default wall-clock cap of the search, in seconds.
pub const DEFAULT_SECONDS: f64 = 10.0;
/// Largest accepted wall-clock cap.
pub const MAX_SECONDS: f64 = 60.0;
/// Default number of missing combinations listed by `check`.
pub const DEFAULT_LIMIT: usize = 20;
/// Most t-way value combinations a model may ask for.
pub const MAX_TUPLES: u128 = 20_000_000;
/// Most (row, column set) lookups a `check` may cost.
pub const MAX_CHECK_WORK: u128 = 400_000_000;
/// Most constraints the unsatisfiable-core search looks at.
const MAX_CORE_CONSTRAINTS: usize = 200;
/// Most warnings listed.
const MAX_WARNINGS: usize = 50;
/// Same epoch length as the `covarr` CLI, so results match it move for move.
const EPOCH_MOVES: u64 = 1_000_000;

/// The tools of this bundle, in registration order.
pub fn tools() -> Vec<Tool> {
    vec![test_matrix()]
}

const DESCRIPTION: &str = "Builds or audits pairwise (t-wise) combinatorial test tables. Use it instead of \
writing a combination table by hand or judging by eye whether a test table covers every pair: hand-made \
pairwise tables routinely miss pairs, and the size of a good table is not guessable.\n\
mode=generate returns a small table in which every combination of values of every 2 (or `strength`) \
parameters appears in some row, every row satisfies the constraints, and existing_rows (if given) are kept \
as the first rows with the fewest rows found added after them. mode=check audits existing_rows: the \
combinations they miss (each one an object you can pass back as a partial existing row), the rows that break \
a constraint (they test nothing, so they do not count), and a lower bound on the rows any complete table needs.\n\
Describe the parameters either as PICT model text in `model` (`Browser: Chrome, Firefox, Safari` per line, \
`~Value` for an invalid value, `{A, B, C} @ 3` for a stronger sub-model, then constraints such as \
`IF [OS] = \"Linux\" THEN [Browser] <> \"Safari\";`) or as `parameters` {name: [values]} plus `constraints` \
in the same PICT syntax. Combinations that no valid row can contain are left out of the requirement. \
Every result is recounted before it is returned (`verified`). The same input, seed and move budget give the \
same table (`search.deterministic`); the wall-clock cap only matters for very large models.";

const INPUT_SCHEMA: &str = r#"{
  "type": "object",
  "properties": {
    "mode": {"type": "string", "enum": ["generate", "check"],
      "description": "generate: build a table (keeping existing_rows). check: audit existing_rows."},
    "model": {"type": "string", "minLength": 1, "maxLength": 1048576,
      "description": "PICT model text: one `Name: value, value, ...` line per parameter, optional `{A, B} @ 3` sub-models, then constraints. Use this or `parameters`."},
    "parameters": {"type": "object",
      "description": "Parameters in table column order: {\"Browser\": [\"Chrome\", \"Firefox\"], \"Retries\": [0, 1, 3]}. Prefix a value with ~ to mark it invalid (at most one invalid value per row). Use this or `model`."},
    "constraints": {"type": "array", "maxItems": 1000,
      "items": {"type": "string", "minLength": 1, "maxLength": 65536},
      "description": "PICT constraints, one statement per item, e.g. `IF [OS] = \"macOS\" THEN [Browser] <> \"Edge\";` or `[Min] <= [Max];`. Appended to `model` when both are given."},
    "strength": {"type": "integer", "minimum": 2, "maximum": 4,
      "description": "Cover every combination of this many parameters (default 2, pairwise)."},
    "existing_rows": {"type": "array", "maxItems": 100000, "items": {"type": "object"},
      "description": "Rows as {parameter: value} objects. generate keeps them (missing parameters are filled in); check audits them."},
    "case_sensitive": {"type": "boolean",
      "description": "Compare parameter and value names case-sensitively (PICT /c). Default false."},
    "limit": {"type": "integer", "minimum": 0, "maximum": 1000,
      "description": "check: how many missing combinations and parameter groups to list (default 20). Totals are always exact."},
    "budget": {"type": "object", "additionalProperties": false,
      "properties": {
        "moves": {"type": "integer", "minimum": 0, "maximum": 200000000,
          "description": "Search move budget (default 1000000). Larger can give fewer rows."},
        "seconds": {"type": "number", "minimum": 0.1, "maximum": 60,
          "description": "Wall-clock cap for the search (default 10). When it fires the table is still verified but may differ between runs."},
        "seed": {"type": "integer", "minimum": 0, "maximum": 9007199254740991,
          "description": "Random seed (default 1)."}
      }}
  },
  "required": ["mode"],
  "additionalProperties": false
}"#;

const OUTPUT_SCHEMA: &str = r#"{
  "type": "object",
  "properties": {
    "mode": {"type": "string", "enum": ["generate", "check"]},
    "strength": {"type": "integer", "minimum": 1},
    "parameters": {"type": "array", "items": {"type": "object",
      "properties": {"name": {"type": "string"}, "values": {"type": "array", "items": {"type": "string"}}},
      "required": ["name", "values"], "additionalProperties": false}},
    "constraints": {"type": "integer", "minimum": 0},
    "columns": {"type": "array", "items": {"type": "string"}},
    "rows": {"type": "array", "items": {"type": "array", "items": {"type": "string"}}},
    "row_count": {"type": "integer", "minimum": 0},
    "existing_rows": {"type": "integer", "minimum": 0},
    "added_rows": {"type": "integer", "minimum": 0},
    "coverage": {"type": "object",
      "properties": {
        "required": {"type": "integer", "minimum": 0},
        "covered": {"type": "integer", "minimum": 0},
        "missing": {"type": "integer", "minimum": 0},
        "excluded_by_constraints": {"type": "integer", "minimum": 0}
      },
      "required": ["required", "covered", "missing", "excluded_by_constraints"], "additionalProperties": false},
    "verified": {"type": "boolean"},
    "lower_bound": {"type": "integer", "minimum": 0},
    "warnings": {"type": "array", "items": {"type": "string"}},
    "missing": {"type": "array", "items": {"type": "object"}},
    "missing_by_parameters": {"type": "array", "items": {"type": "object",
      "properties": {
        "parameters": {"type": "array", "items": {"type": "string"}},
        "missing": {"type": "integer", "minimum": 0},
        "required": {"type": "integer", "minimum": 0}
      },
      "required": ["parameters", "missing", "required"], "additionalProperties": false}},
    "invalid_rows": {"type": "array", "items": {"type": "object",
      "properties": {"index": {"type": "integer", "minimum": 0}, "violates": {"type": "array", "items": {"type": "string"}}},
      "required": ["index", "violates"], "additionalProperties": false}},
    "incomplete_rows": {"type": "array", "items": {"type": "object",
      "properties": {"index": {"type": "integer", "minimum": 0}, "unset": {"type": "array", "items": {"type": "string"}}},
      "required": ["index", "unset"], "additionalProperties": false}},
    "search": {"type": "object",
      "properties": {
        "seed": {"type": "integer", "minimum": 0},
        "moves_budget": {"type": "integer", "minimum": 0},
        "moves_used": {"type": "integer", "minimum": 0},
        "seconds_limit": {"type": "number"},
        "elapsed_ms": {"type": "integer", "minimum": 0},
        "time_limit_reached": {"type": "boolean"},
        "deterministic": {"type": "boolean"},
        "start_rows": {"type": "integer", "minimum": 0},
        "start_method": {"type": "string"}
      },
      "required": ["seed", "moves_budget", "moves_used", "seconds_limit", "elapsed_ms", "time_limit_reached", "deterministic", "start_rows", "start_method"],
      "additionalProperties": false}
  },
  "required": ["mode", "strength", "parameters", "constraints", "columns", "row_count", "coverage", "verified", "lower_bound", "warnings"],
  "additionalProperties": false
}"#;

fn test_matrix() -> Tool {
    Tool::new("test_matrix", "Pairwise / t-wise test table (generate or check)", DESCRIPTION, INPUT_SCHEMA, run)
        .output_schema(OUTPUT_SCHEMA)
        .read_only()
        .idempotent()
}

// ---------------------------------------------------------------------------
// Input
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Generate,
    Check,
}

/// Where the model text came from, for error messages that point at the
/// caller's own input (`constraints[2]`, `parameters.Size`, `model line 7`).
struct Origin {
    /// Lines 1..=head_lines came from `model` (text) or from `parameters`.
    head_lines: usize,
    /// `Some(lines)` when the head is the caller's model text.
    model_lines: Option<Vec<String>>,
    /// Parameter names in line order when the head came from `parameters`.
    param_names: Vec<String>,
    /// First line of each `constraints[i]`.
    constraint_starts: Vec<usize>,
    /// `constraints[i]` as given.
    constraint_texts: Vec<String>,
}

impl Origin {
    fn place(&self, line: usize) -> String {
        if line > self.head_lines {
            let i = self.constraint_starts.iter().rposition(|&s| s <= line).unwrap_or(0);
            return format!("constraints[{i}]");
        }
        match &self.model_lines {
            Some(_) => format!("model line {line}"),
            None => match self.param_names.get(line.wrapping_sub(1)) {
                Some(name) => format!("parameters.{name}"),
                None => "parameters".to_string(),
            },
        }
    }

    /// Caller-facing name of the source of a model constraint.
    fn constraint_label(&self, text: &str) -> String {
        let Some(line) = text.strip_prefix("constraint at line ").and_then(|l| l.parse::<usize>().ok()) else {
            return text.to_string();
        };
        if line > self.head_lines {
            let i = self.constraint_starts.iter().rposition(|&s| s <= line).unwrap_or(0);
            return format!("constraints[{i}]: {}", self.constraint_texts[i].trim());
        }
        match &self.model_lines {
            Some(lines) => format!("model line {line}: {}", lines.get(line - 1).map(|l| l.trim()).unwrap_or("")),
            None => format!("line {line}"),
        }
    }

    fn model_error(&self, e: &ModelError) -> String {
        format!("{}: {}", self.place(e.line), e.msg)
    }
}

struct Input {
    mode: Mode,
    model: Model,
    origin: Origin,
    strength: usize,
    rows: Vec<Vec<Sym>>,
    limit: usize,
    seed: u64,
    moves: u64,
    seconds: f64,
}

fn run(args: &Json) -> ToolResult {
    let input = match read_input(args) {
        Ok(i) => i,
        Err(e) => return ToolResult::error(e),
    };
    let res = match input.mode {
        Mode::Generate => generate(&input),
        Mode::Check => check(&input),
    };
    match res {
        Ok(r) => r,
        Err(e) => ToolResult::error(e),
    }
}

fn read_input(args: &Json) -> Result<Input, String> {
    let mode = match json::get(args, "mode").and_then(json::as_str) {
        Some("check") => Mode::Check,
        _ => Mode::Generate,
    };
    let case_sensitive = json::get(args, "case_sensitive").and_then(json::as_bool).unwrap_or(false);
    let constraints: Vec<String> = match json::get(args, "constraints").and_then(json::as_array) {
        Some(items) => items.iter().filter_map(json::as_str).map(str::to_string).collect(),
        None => Vec::new(),
    };
    let (model, origin) = match (json::get(args, "model"), json::get(args, "parameters")) {
        (Some(_), Some(_)) => return Err("pass either `model` (PICT text) or `parameters` ({name: [values]}), not both".into()),
        (None, None) => {
            return Err("describe the parameters: `parameters` like {\"Browser\": [\"Chrome\", \"Firefox\"], \"OS\": [\"Linux\", \"macOS\"]}, or `model` as PICT text".into());
        }
        (Some(text), None) => model_from_text(json::as_str(text).unwrap_or(""), &constraints, case_sensitive)?,
        (None, Some(params)) => model_from_parameters(params, &constraints, case_sensitive)?,
    };
    let strength = json::get(args, "strength").and_then(json::as_u64).unwrap_or(2) as usize;
    let rows = match json::get(args, "existing_rows").and_then(json::as_array) {
        Some(items) => parse_rows(&model, items)?,
        None => Vec::new(),
    };
    if mode == Mode::Check && json::get(args, "existing_rows").is_none() {
        return Err("mode=check needs `existing_rows` (the test table to audit, as {parameter: value} objects)".into());
    }
    let limit = json::get(args, "limit").and_then(json::as_u64).map(|l| l as usize).unwrap_or(DEFAULT_LIMIT);
    let budget = json::get(args, "budget");
    let field = |k: &str| budget.and_then(|b| json::get(b, k));
    let moves = field("moves").and_then(json::as_u64).unwrap_or(DEFAULT_MOVES).min(MAX_MOVES);
    let seconds = field("seconds").and_then(json::as_f64).unwrap_or(DEFAULT_SECONDS).clamp(0.1, MAX_SECONDS);
    let seed = field("seed").and_then(json::as_u64).unwrap_or(1);
    Ok(Input { mode, model, origin, strength, rows, limit, seed, moves, seconds })
}

fn model_from_text(text: &str, constraints: &[String], cs: bool) -> Result<(Model, Origin), String> {
    let model_lines: Vec<String> = text.lines().map(str::to_string).collect();
    let mut full = text.to_string();
    if !full.is_empty() && !full.ends_with('\n') {
        full.push('\n');
    }
    let head_lines = model_lines.len();
    let constraint_starts = append_constraints(&mut full, head_lines, constraints);
    let origin = Origin { head_lines, model_lines: Some(model_lines), param_names: Vec::new(), constraint_starts, constraint_texts: constraints.to_vec() };
    let model = Model::parse(&full, ',', cs).map_err(|e| origin.model_error(&e))?;
    Ok((model, origin))
}

/// Appends each constraint on its own lines (terminated by `;`) and returns
/// the first line of each.
fn append_constraints(text: &mut String, mut line: usize, constraints: &[String]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(constraints.len());
    for c in constraints {
        let body = c.trim();
        starts.push(line + 1);
        text.push_str(body);
        if !body.ends_with(';') {
            text.push(';');
        }
        text.push('\n');
        line += body.lines().count().max(1);
    }
    starts
}

fn model_from_parameters(params: &Json, constraints: &[String], cs: bool) -> Result<(Model, Origin), String> {
    let pairs = json::as_object(params).unwrap_or(&[]);
    if pairs.is_empty() {
        return Err("`parameters` is empty: give at least one parameter, e.g. {\"Browser\": [\"Chrome\", \"Firefox\"]}".into());
    }
    let mut text = String::new();
    let mut given: Vec<(String, Vec<(String, bool)>)> = Vec::new();
    for (name, vals) in pairs {
        let at = format!("parameters.{name}");
        if name.is_empty() || name.trim() != name {
            return Err(format!("{at}: parameter names must be non-empty without leading or trailing spaces"));
        }
        if let Some(ch) = name.chars().find(|&c| matches!(c, ':' | '[' | ']' | '\t' | '\n' | '\r' | '"')) {
            return Err(format!("{at}: parameter name contains {ch:?}, which PICT models cannot express; rename the parameter"));
        }
        let Some(items) = json::as_array(vals) else {
            return Err(format!("{at}: expected an array of values, got {}", json::type_name(vals)));
        };
        if items.is_empty() {
            return Err(format!("{at}: needs at least one value"));
        }
        let mut values = Vec::with_capacity(items.len());
        for (j, v) in items.iter().enumerate() {
            let raw = match v {
                Json::String(s) => s.clone(),
                Json::Number(_) => json::to_string(v),
                Json::Bool(b) => b.to_string(),
                _ => return Err(format!("{at}[{j}]: values must be strings, numbers or booleans, got {}", json::type_name(v))),
            };
            let (negative, plain) = match raw.strip_prefix('~') {
                Some(rest) => (true, rest.to_string()),
                None => (false, raw.clone()),
            };
            if plain.is_empty() || plain.trim() != plain {
                return Err(format!("{at}[{j}]: value {raw:?} is empty or has leading or trailing spaces"));
            }
            if let Some(ch) = plain.chars().find(|&c| matches!(c, ',' | '|' | '\t' | '\n' | '\r')) {
                return Err(format!("{at}[{j}]: value {raw:?} contains {ch:?}, which PICT models cannot express; rename the value"));
            }
            values.push((plain, negative));
        }
        text.push_str(name);
        text.push_str(": ");
        for (j, (v, neg)) in values.iter().enumerate() {
            if j > 0 {
                text.push_str(", ");
            }
            if *neg {
                text.push('~');
            }
            text.push_str(v);
        }
        text.push('\n');
        given.push((name.clone(), values));
    }
    let head_lines = given.len();
    let constraint_starts = append_constraints(&mut text, head_lines, constraints);
    let origin = Origin {
        head_lines,
        model_lines: None,
        param_names: given.iter().map(|(n, _)| n.clone()).collect(),
        constraint_starts,
        constraint_texts: constraints.to_vec(),
    };
    let model = Model::parse(&text, ',', cs).map_err(|e| origin.model_error(&e))?;
    // The text form must say exactly what the JSON said (no value read as a
    // weight, alias or parameter reference).
    if model.params.len() != given.len() {
        return Err("parameters: a parameter name was read as a constraint or sub-model; rename it".into());
    }
    for (p, (name, values)) in model.params.iter().zip(&given) {
        let same = p.name == *name
            && p.values.len() == values.len()
            && p.values.iter().zip(values).all(|(a, (v, neg))| a.names.len() == 1 && a.names[0] == *v && a.negative == *neg);
        if !same {
            return Err(format!(
                "parameters.{name}: a value would be read as PICT syntax (a `(weight)` suffix or a `<Parameter>` reference); rename it"
            ));
        }
    }
    Ok((model, origin))
}

fn value_text(m: &Model, c: usize, x: Sym) -> String {
    let v = &m.params[c].values[x as usize];
    if v.negative { format!("~{}", v.names[0]) } else { v.names[0].clone() }
}

fn list_names<'a>(names: impl Iterator<Item = &'a str>) -> String {
    let all: Vec<&str> = names.collect();
    let shown: Vec<String> = all.iter().take(20).map(|n| format!("{n:?}")).collect();
    if all.len() > 20 { format!("{}, ... ({} in all)", shown.join(", "), all.len()) } else { shown.join(", ") }
}

fn parse_rows(m: &Model, items: &[Json]) -> Result<Vec<Vec<Sym>>, String> {
    let k = m.params.len();
    let mut rows = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let mut row = vec![UNSET; k];
        let mut named = vec![false; k];
        for (key, val) in json::as_object(item).unwrap_or(&[]) {
            let Some(c) = m.param_index(key.trim()) else {
                return Err(format!(
                    "existing_rows[{i}]: unknown parameter {key:?} (parameters: {})",
                    list_names(m.params.iter().map(|p| p.name.as_str()))
                ));
            };
            if named[c] {
                return Err(format!("existing_rows[{i}]: parameter {:?} given twice", m.params[c].name));
            }
            named[c] = true;
            let cell = match val {
                Json::Null => continue,
                Json::String(s) => s.clone(),
                Json::Number(_) => json::to_string(val),
                Json::Bool(b) => b.to_string(),
                _ => return Err(format!("existing_rows[{i}].{key}: expected a value name, got {}", json::type_name(val))),
            };
            let cell = cell.trim().trim_start_matches('~');
            if cell.is_empty() {
                continue;
            }
            match m.value_index(c, cell) {
                Some(x) => row[c] = x as Sym,
                None => {
                    return Err(format!(
                        "existing_rows[{i}].{}: unknown value {cell:?} (values: {})",
                        m.params[c].name,
                        list_names(m.params[c].values.iter().map(|v| v.names[0].as_str()))
                    ));
                }
            }
        }
        rows.push(row);
    }
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Size guards and preparation
// ---------------------------------------------------------------------------

/// Sum over all `t`-subsets of `levels` of the product of their sizes, and
/// the number of subsets.
fn tuples_and_sets(levels: &[u16], t: usize) -> (u128, u128) {
    let mut e = vec![0u128; t + 1];
    let mut c = vec![0u128; t + 1];
    e[0] = 1;
    c[0] = 1;
    for &v in levels {
        for j in (1..=t).rev() {
            e[j] = e[j].saturating_add(e[j - 1].saturating_mul(v as u128));
            c[j] = c[j].saturating_add(c[j - 1]);
        }
    }
    (e[t], c[t])
}

struct Size {
    tuples: u128,
    sets: u128,
}

fn size_of(p: &Problem) -> Size {
    let k = p.levels.len();
    let t = p.strength.clamp(1, k);
    let (mut tuples, mut sets) = tuples_and_sets(&p.levels, t);
    for (cols, st) in &p.submodels {
        let lv: Vec<u16> = cols.iter().filter_map(|&c| p.levels.get(c).copied()).collect();
        let (a, b) = tuples_and_sets(&lv, (*st).clamp(1, lv.len().max(1)));
        tuples = tuples.saturating_add(a);
        sets = sets.saturating_add(b);
    }
    Size { tuples, sets }
}

fn prepare(inp: &Input, p: &Problem) -> Result<Prepared, String> {
    let size = size_of(p);
    if size.tuples > MAX_TUPLES {
        return Err(format!(
            "the model asks for {} {}-way value combinations (limit {MAX_TUPLES}); lower `strength`, merge equivalent values, \
             or keep strength 2 and add a sub-model like `{{A, B, C}} @ 3` for the parameters that need more",
            size.tuples, inp.strength
        ));
    }
    p.prepare().map_err(|e| engine_error(inp, &e))
}

fn engine_error(inp: &Input, e: &EngineError) -> String {
    match e {
        EngineError::Unsatisfiable => unsatisfiable(inp),
        EngineError::TooLarge => format!("the model is too large for the engine ({e}); lower `strength` or split the model"),
        EngineError::BadSeed(i) => seed_problem(inp, *i).unwrap_or_else(|| format!("existing_rows[{i}] cannot be completed under the constraints")),
        EngineError::Invalid(s) => s.clone(),
    }
}

/// Names a smallest set of constraints that together exclude every row
/// (deletion filter: drop each constraint whose removal keeps the rest
/// unsatisfiable).
fn unsatisfiable(inp: &Input) -> String {
    let m = &inp.model;
    let levels = m.levels();
    let all = &m.constraints;
    let sat = |idx: &[usize]| {
        let cons = Constraints::new(&levels, idx.iter().map(|&i| all[i].clone()).collect());
        Feasibility::new(&cons).extendable(&[])
    };
    if all.len() > MAX_CORE_CONSTRAINTS {
        return format!("no row satisfies the constraints ({} constraints, too many to isolate the conflict; bisect them)", all.len());
    }
    let mut keep: Vec<usize> = (0..all.len()).collect();
    {
        let mut i = 0;
        while i < keep.len() {
            let trial: Vec<usize> = keep.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &x)| x).collect();
            if !sat(&trial) {
                keep = trial;
            } else {
                i += 1;
            }
        }
    }
    let labels: Vec<String> = keep.iter().map(|&i| inp.origin.constraint_label(&m.constraint_text[i])).collect();
    match labels.len() {
        0 => "no row satisfies the constraints".into(),
        1 => format!("no row satisfies the constraints: {} excludes every row on its own; fix or remove it", labels[0]),
        _ => format!(
            "no row satisfies the constraints: these {} contradict each other (removing any one of them makes a row possible): {}",
            labels.len(),
            labels.join(" | ")
        ),
    }
}

/// Labels of the constraints a complete row breaks.
fn violations(inp: &Input, row: &[Sym]) -> Vec<String> {
    let m = &inp.model;
    m.constraints.iter().zip(&m.constraint_text).filter(|(f, _)| f.eval(row) == Tri::False).map(|(_, t)| inp.origin.constraint_label(t)).collect()
}

/// Explains why existing row `i` cannot be kept, if it cannot.
fn seed_problem(inp: &Input, i: usize) -> Option<String> {
    let row = inp.rows.get(i)?;
    if !row.contains(&UNSET) {
        let v = violations(inp, row);
        return (!v.is_empty()).then(|| format!("existing_rows[{i}] breaks a constraint: {}; fix or drop that row", v.join(" | ")));
    }
    let cons = Constraints::new(&inp.model.levels(), inp.model.constraints.clone());
    let assign: Vec<(usize, Sym)> = row.iter().enumerate().filter(|&(_, &x)| x != UNSET).map(|(c, &x)| (c, x)).collect();
    (!Feasibility::new(&cons).extendable(&assign)).then(|| {
        let given: Vec<String> = assign.iter().map(|&(c, x)| format!("{}={}", inp.model.params[c].name, value_text(&inp.model, c, x))).collect();
        format!(
            "existing_rows[{i}] ({}) cannot be completed: no choice of the parameters it leaves out satisfies every constraint; fix or drop that row",
            given.join(", ")
        )
    })
}

/// Constraint mistakes that change the table without failing: a value the
/// parameter does not have named in a constraint, a value that
/// no valid row can hold (often a misspelled value in a constraint, or
/// constraints that together rule it out), and a constraint that excludes
/// nothing (often a misspelled value in its condition).
fn warnings(inp: &Input, prep: &Prepared) -> Vec<String> {
    let m = &inp.model;
    // The parser's own notes first: a constraint value the parameter does not
    // have, a value with a `#` in it (a comment on the wrong line).
    let mut out: Vec<String> = m.warnings.iter().take(MAX_WARNINGS).map(|(line, w)| format!("{}: {w}", inp.origin.place(*line))).collect();
    if prep.cons.is_empty() {
        return out;
    }
    let mut fz = Feasibility::new(&prep.cons);
    for (c, p) in m.params.iter().enumerate() {
        if !prep.cons.involves(c) {
            continue;
        }
        for x in 0..p.values.len() {
            if !fz.extendable(&[(c, x as Sym)]) && out.len() < MAX_WARNINGS {
                out.push(format!(
                    "{}={} can never appear: the constraints exclude it from every row (check the spelling of the values the constraints name)",
                    p.name,
                    value_text(m, c, x as Sym)
                ));
            }
        }
    }
    let levels = m.levels();
    for (f, text) in m.constraints.iter().zip(&m.constraint_text) {
        if out.len() >= MAX_WARNINGS || !text.starts_with("constraint at line ") {
            continue;
        }
        let negated = Constraints::new(&levels, vec![Formula::negate(f.clone())]);
        if !Feasibility::new(&negated).extendable(&[]) {
            out.push(format!(
                "{} excludes no row: it holds for every combination (is a value or parameter in its condition misspelled?)",
                inp.origin.constraint_label(text)
            ));
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Recount
// ---------------------------------------------------------------------------

/// Coverage of complete rows, recounted from scratch.
struct Recount {
    seen: Vec<u64>,
    required: u64,
    covered: u64,
}

impl Recount {
    fn new(prep: &Prepared, rows: &[&[Sym]]) -> Recount {
        let sp = &prep.space;
        let mut seen = vec![0u64; sp.total().div_ceil(64)];
        for row in rows {
            for s in 0..sp.num_sets() {
                let g = sp.index_of(s, row) as usize;
                seen[g >> 6] |= 1 << (g & 63);
            }
        }
        let (mut required, mut covered) = (0, 0);
        for g in 0..sp.total() {
            if Self::excluded(prep, g) {
                continue;
            }
            required += 1;
            covered += (seen[g >> 6] >> (g & 63) & 1) as u64;
        }
        Recount { seen, required, covered }
    }

    fn excluded(prep: &Prepared, g: usize) -> bool {
        !prep.excluded.is_empty() && prep.excluded[g]
    }

    fn missing(&self) -> u64 {
        self.required - self.covered
    }

    fn is_missing(&self, prep: &Prepared, g: usize) -> bool {
        !Self::excluded(prep, g) && self.seen[g >> 6] >> (g & 63) & 1 == 0
    }
}

/// Recounts with both checkers; they must agree.
fn recount(prep: &Prepared, levels: &[u16], rows: &[&[Sym]]) -> Result<Recount, String> {
    let rc = Recount::new(prep, rows);
    let mut a = Array::new(levels.to_vec());
    for r in rows {
        a.push_row(r);
    }
    let rep = verify_space(&a, &prep.space, |g| !Recount::excluded(prep, g as usize));
    if rep.required != rc.required || rep.missing != rc.missing() {
        return Err(format!(
            "internal error: coverage recounts disagree (verify_space {}/{}, recount {}/{})",
            rep.missing,
            rep.required,
            rc.missing(),
            rc.required
        ));
    }
    Ok(rc)
}

// ---------------------------------------------------------------------------
// Output helpers
// ---------------------------------------------------------------------------

fn params_json(m: &Model) -> Json {
    json::arr(
        m.params
            .iter()
            .enumerate()
            .map(|(c, p)| json::obj(vec![("name", json::s(&p.name)), ("values", json::strs((0..p.values.len()).map(|x| value_text(m, c, x as Sym))))]))
            .collect(),
    )
}

fn row_json(m: &Model, row: &[Sym]) -> Json {
    json::strs(row.iter().enumerate().map(|(c, &x)| value_text(m, c, x)))
}

fn coverage_json(rc: &Recount, excluded: usize) -> Json {
    json::obj(vec![
        ("required", json::n(rc.required)),
        ("covered", json::n(rc.covered)),
        ("missing", json::n(rc.missing())),
        ("excluded_by_constraints", json::n(excluded)),
    ])
}

fn warning_note(warns: &[String]) -> String {
    match warns.len() {
        0 => String::new(),
        1 => format!(" Warning: {}.", warns[0]),
        n => format!(" Warning: {} (and {} more in `warnings`).", warns[0], n - 1),
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

// ---------------------------------------------------------------------------
// generate
// ---------------------------------------------------------------------------

fn generate(inp: &Input) -> Result<ToolResult, String> {
    let m = &inp.model;
    let mut p = m.problem(inp.strength);
    p.seeds = inp.rows.clone();
    let prep = prepare(inp, &p)?;
    let warns = warnings(inp, &prep);
    for i in 0..inp.rows.len() {
        if let Some(e) = seed_problem(inp, i) {
            return Err(e);
        }
    }
    let opt = Options { seed: inp.seed, max_moves: inp.moves, structured_moves: inp.moves, ..Default::default() };
    let limit = Duration::from_secs_f64(inp.seconds);
    let po = ParOptions { threads: 1, time_limit: Some(limit), epoch_moves: EPOCH_MOVES };
    let t0 = Instant::now();
    let out = generate_parallel(&p, &opt, &po, &mut |_| {}).map_err(|e| engine_error(inp, &e))?;
    let elapsed = t0.elapsed();
    let time_limit_reached = elapsed >= limit;
    let a = &out.array;

    // Independent checks of the result.
    let rows: Vec<&[Sym]> = (0..a.rows()).map(|r| a.row(r)).collect();
    for (r, row) in rows.iter().enumerate() {
        if row.len() != m.params.len() || row.iter().zip(&m.levels()).any(|(&x, &v)| x >= v) {
            return Err(format!("internal error: generated row {r} is malformed"));
        }
        if !violations(inp, row).is_empty() {
            return Err(format!("internal error: generated row {r} breaks a constraint"));
        }
    }
    for (i, seed) in inp.rows.iter().enumerate() {
        let kept = rows.get(i).is_some_and(|row| seed.iter().zip(row.iter()).all(|(&s, &x)| s == UNSET || s == x));
        if !kept {
            return Err(format!("internal error: existing_rows[{i}] was not kept"));
        }
    }
    let rc = recount(&prep, &m.levels(), &rows)?;
    if rc.missing() != 0 {
        return Err(format!("internal error: generated table misses {} required combinations", rc.missing()));
    }

    let n = a.rows();
    let added = n - inp.rows.len();
    let t = inp.strength.min(m.params.len());
    let mut summary = if inp.rows.is_empty() {
        format!("{} cover", plural(n, "test row", "test rows"))
    } else {
        format!("Kept the {} and added {}; the {n} rows cover", plural(inp.rows.len(), "existing row", "existing rows"), plural(added, "row", "rows"))
    };
    summary.push_str(&format!(
        " all {} required {t}-way value combinations of {} (recounted: 0 missing, every row satisfies the constraints; no table can have fewer than {} rows).",
        rc.required,
        plural(m.params.len(), "parameter", "parameters"),
        prep.lower_bound
    ));
    if time_limit_reached {
        summary.push_str(" The time cap stopped the search early, so another run may return a different table.");
    }
    summary.push_str(&warning_note(&warns));
    let structured = json::obj(vec![
        ("mode", json::s("generate")),
        ("strength", json::n(t)),
        ("parameters", params_json(m)),
        ("constraints", json::n(m.constraints.len())),
        ("columns", json::strs(m.params.iter().map(|p| p.name.clone()))),
        ("rows", json::arr(rows.iter().map(|r| row_json(m, r)).collect())),
        ("row_count", json::n(n)),
        ("existing_rows", json::n(inp.rows.len())),
        ("added_rows", json::n(added)),
        ("coverage", coverage_json(&rc, prep.excluded_count())),
        ("verified", json::b(true)),
        ("lower_bound", json::n(prep.lower_bound)),
        ("warnings", json::strs(warns)),
        (
            "search",
            json::obj(vec![
                ("seed", json::n(inp.seed)),
                ("moves_budget", json::n(inp.moves)),
                ("moves_used", json::n(out.moves)),
                ("seconds_limit", json::n(inp.seconds)),
                ("elapsed_ms", json::n(elapsed.as_millis() as u64)),
                ("time_limit_reached", json::b(time_limit_reached)),
                ("deterministic", json::b(!time_limit_reached)),
                ("start_rows", json::n(out.start_rows)),
                ("start_method", json::s(&out.start_how)),
            ]),
        ),
    ]);
    Ok(ToolResult::ok(summary, structured))
}

// ---------------------------------------------------------------------------
// check
// ---------------------------------------------------------------------------

fn check(inp: &Input) -> Result<ToolResult, String> {
    let m = &inp.model;
    let p = m.problem(inp.strength);
    let size = size_of(&p);
    if size.sets.saturating_mul(inp.rows.len() as u128) > MAX_CHECK_WORK {
        return Err(format!(
            "checking {} rows against {} parameter groups is too much work for one call; check a slice of the rows or lower `strength`",
            inp.rows.len(),
            size.sets
        ));
    }
    let prep = prepare(inp, &p)?;
    let warns = warnings(inp, &prep);
    let mut complete: Vec<&[Sym]> = Vec::new();
    let mut invalid = Vec::new();
    let mut incomplete = Vec::new();
    for (i, row) in inp.rows.iter().enumerate() {
        if row.contains(&UNSET) {
            let unset: Vec<String> = row.iter().enumerate().filter(|&(_, &x)| x == UNSET).map(|(c, _)| m.params[c].name.clone()).collect();
            incomplete.push(json::obj(vec![("index", json::n(i)), ("unset", json::strs(unset))]));
            continue;
        }
        let v = violations(inp, row);
        if !v.is_empty() {
            // A row that cannot run tests nothing: unlike `covarr check`,
            // its combinations do not count, so `missing` is exactly what
            // the valid rows leave open (what generate would add once the
            // row is fixed or dropped).
            invalid.push(json::obj(vec![("index", json::n(i)), ("violates", json::strs(v))]));
            continue;
        }
        complete.push(row);
    }
    let rc = recount(&prep, &m.levels(), &complete)?;

    // Missing combinations, in model order, and per parameter group.
    let sp = &prep.space;
    let mut missing = Vec::new();
    let mut groups: Vec<(u64, u64, usize)> = Vec::new();
    let mut buf = Vec::new();
    for s in 0..sp.num_sets() {
        let off = sp.offset(s) as usize;
        let (mut miss, mut req) = (0u64, 0u64);
        for g in off..off + sp.set_size(s) as usize {
            if Recount::excluded(&prep, g) {
                continue;
            }
            req += 1;
            if rc.is_missing(&prep, g) {
                miss += 1;
                if missing.len() < inp.limit {
                    sp.decode(g as u32, &mut buf);
                    let combo = sp.set_cols(s).iter().zip(&buf).map(|(&c, &x)| (m.params[c as usize].name.clone(), json::s(value_text(m, c as usize, x)))).collect();
                    missing.push(Json::Object(combo));
                }
            }
        }
        if miss > 0 {
            groups.push((miss, req, s));
        }
    }
    groups.sort_by(|a, b| b.0.cmp(&a.0).then(a.2.cmp(&b.2)));
    let by_group: Vec<Json> = groups
        .iter()
        .take(inp.limit)
        .map(|&(miss, req, s)| {
            json::obj(vec![
                ("parameters", json::strs(sp.set_cols(s).iter().map(|&c| m.params[c as usize].name.clone()))),
                ("missing", json::n(miss)),
                ("required", json::n(req)),
            ])
        })
        .collect();

    let n = inp.rows.len();
    let t = inp.strength.min(m.params.len());
    let ok = rc.missing() == 0 && invalid.is_empty() && incomplete.is_empty();
    let summary = if ok {
        format!(
            "The {} cover all {} required {t}-way value combinations and every row satisfies the constraints (no complete table can have fewer than {} rows).",
            plural(n, "row", "rows"),
            rc.required,
            prep.lower_bound
        )
    } else {
        let mut parts = vec![format!("{} of {} required {t}-way value combinations are missing", rc.missing(), rc.required)];
        if !invalid.is_empty() {
            parts.push(format!("{} a constraint and {} not counted", plural(invalid.len(), "row breaks", "rows break"), if invalid.len() == 1 { "is" } else { "are" }));
        }
        if !incomplete.is_empty() {
            parts.push(format!("{} not counted because {} values", plural(incomplete.len(), "row is", "rows are"), if incomplete.len() == 1 { "it lacks" } else { "they lack" }));
        }
        let mut s = format!("The {} do not pass: {}.", plural(n, "row", "rows"), parts.join("; "));
        if rc.missing() > 0 {
            s.push_str(if invalid.is_empty() {
                " Call again with mode=generate and the same existing_rows to add the fewest rows that close the gaps."
            } else {
                " Fix or drop the rows in invalid_rows, then call mode=generate with the rest to add the fewest rows that close the gaps."
            });
        }
        s
    };
    let summary = summary + &warning_note(&warns);
    let structured = json::obj(vec![
        ("mode", json::s("check")),
        ("strength", json::n(t)),
        ("parameters", params_json(m)),
        ("constraints", json::n(m.constraints.len())),
        ("columns", json::strs(m.params.iter().map(|p| p.name.clone()))),
        ("row_count", json::n(n)),
        ("coverage", coverage_json(&rc, prep.excluded_count())),
        ("verified", json::b(ok)),
        ("lower_bound", json::n(prep.lower_bound)),
        ("warnings", json::strs(warns)),
        ("missing", json::arr(missing)),
        ("missing_by_parameters", json::arr(by_group)),
        ("invalid_rows", json::arr(invalid)),
        ("incomplete_rows", json::arr(incomplete)),
    ]);
    Ok(ToolResult::ok(summary, structured))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elementary_symmetric_counts() {
        // 3 parameters with 2, 3, 4 values: pairs 6 + 8 + 12 = 26 over 3 groups.
        assert_eq!(tuples_and_sets(&[2, 3, 4], 2), (26, 3));
        assert_eq!(tuples_and_sets(&[2, 3, 4], 3), (24, 1));
        assert_eq!(tuples_and_sets(&[3; 13], 2), (78 * 9, 78));
    }

    #[test]
    fn origin_places_lines() {
        let o = Origin {
            head_lines: 2,
            model_lines: None,
            param_names: vec!["A".into(), "B".into()],
            constraint_starts: vec![3, 5],
            constraint_texts: vec!["IF [A] = \"x\"\nTHEN [B] = \"y\";".into(), "[A] <> [B];".into()],
        };
        assert_eq!(o.place(1), "parameters.A");
        assert_eq!(o.place(2), "parameters.B");
        assert_eq!(o.place(3), "constraints[0]");
        assert_eq!(o.place(4), "constraints[0]");
        assert_eq!(o.place(5), "constraints[1]");
        assert_eq!(o.constraint_label("constraint at line 5"), "constraints[1]: [A] <> [B];");
        assert_eq!(o.constraint_label("(at most one negative value per row)"), "(at most one negative value per row)");
    }

    #[test]
    fn appended_constraints_get_semicolons_and_lines() {
        let mut text = String::from("A: 1, 2\n");
        let starts = append_constraints(&mut text, 1, &["[A] = 1".into(), "IF [A] = 1\nTHEN [A] = 1;".into(), "[A] <> 3;".into()]);
        assert_eq!(starts, vec![2, 3, 5]);
        assert_eq!(text, "A: 1, 2\n[A] = 1;\nIF [A] = 1\nTHEN [A] = 1;\n[A] <> 3;\n");
    }
}
