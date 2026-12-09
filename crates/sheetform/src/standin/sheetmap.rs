//! Stand-in for the `sheetmap` engine (brief R2-05) with the API of its contract: a recipe
//! (JSON with a version) that turns one table into another, column by column, plus row
//! steps. Built so the product works before the engine merges; replace with `sheetmap`
//! when it lands (the recipe JSON below is the shape proposed to that thread).
//!
//! ```json
//! {"version":1,
//!  "columns":[{"name":"받는분","steps":[{"op":"col","col":"수령인"}]},
//!             {"name":"전화","steps":[{"op":"col","col":"휴대폰"},{"op":"phone","style":"hyphen"}]}],
//!  "rows":[{"op":"explode","col":"상품명","sep":"/"}]}
//! ```
//!
//! Column steps run left to right on one value: `col`, `const` and `join` produce a value,
//! the rest change it. Row steps run first, in order, on the source table.

use crate::json::{self, Json};
use std::fmt;

/// The recipe format version this reads and writes.
pub const VERSION: i64 = 1;

/// A source column: by header name or by 0-based position.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ColRef {
    /// The first column whose header is this (spaces around ignored).
    Name(String),
    /// Position from 0.
    Index(usize),
}

/// How `phone` writes a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhoneStyle {
    /// `010-1234-5678`
    Hyphen,
    /// `01012345678`
    Digits,
}

/// One step on a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// The value of a source column.
    Col(ColRef),
    /// A fixed value.
    Const(String),
    /// Non-empty values of several columns joined with `sep`.
    Join {
        /// Columns.
        cols: Vec<ColRef>,
        /// Between values.
        sep: String,
    },
    /// The `n`-th piece (from 0; negative counts from the end) after splitting on `sep`, trimmed.
    Split {
        /// Separator.
        sep: String,
        /// Which piece.
        n: i64,
    },
    /// Characters `start..start+len`.
    Substr {
        /// First character, from 0.
        start: usize,
        /// How many (all if none).
        len: Option<usize>,
    },
    /// Every `find` becomes `with` (plain text, not a pattern).
    Replace {
        /// Text to find.
        find: String,
        /// Replacement.
        with: String,
    },
    /// Spaces around removed.
    Trim,
    /// Upper case.
    Upper,
    /// Lower case.
    Lower,
    /// Korean phone number, normalized.
    Phone(PhoneStyle),
    /// Five-digit postal code, a lost leading zero restored.
    Zip5,
    /// A date read with the first matching `from` pattern, written as `to`.
    Date {
        /// Input patterns (`YYYY`, `YY`, `MM`, `M`, `DD`, `D`, `hh`, `mm`, `ss`; other
        /// characters match any separator). Empty: common forms and Excel serials.
        from: Vec<String>,
        /// Output pattern.
        to: String,
    },
    /// A plain number: thousands separators, spaces and `원` removed.
    Number,
    /// This when the value is empty.
    IfEmpty(String),
    /// A small table of replacements; others become `default` (kept if none).
    Lookup {
        /// Value → replacement.
        map: Vec<(String, String)>,
        /// For values not in the map.
        default: Option<String>,
    },
}

/// A condition for `filter`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Test {
    /// Equal to the value.
    Eq,
    /// Not equal.
    Ne,
    /// Contains it.
    Contains,
    /// Does not contain it.
    NotContains,
    /// Empty.
    Empty,
    /// Not empty.
    NotEmpty,
}

/// A step on rows (runs on the source table before the columns).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowStep {
    /// Keep rows whose `col` passes the test.
    Filter {
        /// Column.
        col: ColRef,
        /// Condition.
        test: Test,
        /// Compared value.
        value: String,
    },
    /// Keep the first row of each set of equal values in `cols`.
    Dedupe {
        /// Key columns.
        cols: Vec<ColRef>,
    },
    /// One row per piece of `col` split on `sep` (several items in one cell → several rows).
    Explode {
        /// Column.
        col: ColRef,
        /// Separator.
        sep: String,
    },
    /// Stable sort on `col` (as numbers when every value is one).
    Sort {
        /// Column.
        col: ColRef,
        /// Largest first.
        desc: bool,
    },
}

/// One output column.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    /// Header in the output.
    pub name: String,
    /// Steps, left to right (none: always empty).
    pub steps: Vec<Step>,
}

/// A whole recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    /// Format version ([`VERSION`]).
    pub version: i64,
    /// Output columns in order.
    pub columns: Vec<Column>,
    /// Row steps in order.
    pub rows: Vec<RowStep>,
}

/// A table of text: header and data rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Column names.
    pub header: Vec<String>,
    /// Data rows (may be shorter or longer than the header).
    pub rows: Vec<Vec<String>>,
}

/// A value a step could not normalize (it is left as it was).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// Output data row, from 0.
    pub row: usize,
    /// Output column, from 0.
    pub col: usize,
    /// `phone`, `zip5`, `date` or `number`.
    pub why: &'static str,
}

/// A recipe that cannot be read or run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecipeError {
    /// Not JSON, or not a recipe.
    Format(String),
    /// A version this does not read.
    Version(i64),
    /// Source columns the recipe names that the table lacks.
    MissingColumns(Vec<String>),
}

impl fmt::Display for RecipeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecipeError::Format(e) => write!(f, "레시피를 읽을 수 없어요: {e}"),
            RecipeError::Version(v) => write!(f, "이 프로그램이 모르는 레시피 버전이에요 ({v})"),
            RecipeError::MissingColumns(c) => write!(f, "원본에 이 열이 없어요: {}", c.join(", ")),
        }
    }
}

fn bad<T>(what: impl Into<String>) -> Result<T, RecipeError> {
    Err(RecipeError::Format(what.into()))
}

// ---------- JSON ----------

fn col_from(v: Option<&Json>) -> Result<ColRef, RecipeError> {
    match v {
        Some(Json::Str(s)) => Ok(ColRef::Name(s.clone())),
        Some(n @ Json::Num(_)) => match n.as_i64() {
            Some(i) if (0..16_384).contains(&i) => Ok(ColRef::Index(i as usize)),
            _ => bad("열 번호가 범위를 벗어남"),
        },
        _ => bad("열이 빠짐"),
    }
}

fn col_to(c: &ColRef) -> Json {
    match c {
        ColRef::Name(s) => json::s(s),
        ColRef::Index(i) => json::n(*i),
    }
}

fn cols_from(v: Option<&Json>) -> Result<Vec<ColRef>, RecipeError> {
    let a = v.and_then(Json::as_arr).ok_or_else(|| RecipeError::Format("열 목록이 빠짐".into()))?;
    a.iter().map(|x| col_from(Some(x))).collect()
}

fn text(v: &Json, key: &str) -> Result<String, RecipeError> {
    match v.get(key) {
        Some(Json::Str(s)) => Ok(s.clone()),
        _ => bad(format!("'{key}' 값이 빠짐")),
    }
}

fn step_from(v: &Json) -> Result<Step, RecipeError> {
    let op = v.get("op").and_then(Json::as_str).ok_or_else(|| RecipeError::Format("단계에 op가 없음".into()))?;
    Ok(match op {
        "col" => Step::Col(col_from(v.get("col"))?),
        "const" => Step::Const(text(v, "value")?),
        "join" => Step::Join { cols: cols_from(v.get("cols"))?, sep: text(v, "sep")? },
        "split" => Step::Split {
            sep: text(v, "sep")?,
            n: v.get("n").and_then(Json::as_i64).ok_or_else(|| RecipeError::Format("split에 n이 없음".into()))?,
        },
        "substr" => Step::Substr {
            start: v
                .get("start")
                .and_then(Json::as_i64)
                .filter(|n| *n >= 0)
                .ok_or_else(|| RecipeError::Format("substr에 start가 없음".into()))? as usize,
            len: match v.get("len") {
                None | Some(Json::Null) => None,
                Some(n) => Some(
                    n.as_i64().filter(|n| *n >= 0).ok_or_else(|| RecipeError::Format("substr len이 잘못됨".into()))?
                        as usize,
                ),
            },
        },
        "replace" => Step::Replace { find: text(v, "find")?, with: text(v, "with")? },
        "trim" => Step::Trim,
        "upper" => Step::Upper,
        "lower" => Step::Lower,
        "phone" => Step::Phone(match v.get("style").and_then(Json::as_str) {
            None | Some("hyphen") => PhoneStyle::Hyphen,
            Some("digits") => PhoneStyle::Digits,
            Some(s) => return bad(format!("phone style '{s}'")),
        }),
        "zip5" => Step::Zip5,
        "date" => Step::Date {
            from: match v.get("from") {
                None => Vec::new(),
                Some(a) => a
                    .as_arr()
                    .ok_or_else(|| RecipeError::Format("date from은 목록".into()))?
                    .iter()
                    .map(|x| x.as_str().map(String::from).ok_or_else(|| RecipeError::Format("date from".into())))
                    .collect::<Result<_, _>>()?,
            },
            to: text(v, "to")?,
        },
        "number" => Step::Number,
        "if_empty" => Step::IfEmpty(text(v, "value")?),
        "lookup" => Step::Lookup {
            map: v
                .get("map")
                .and_then(Json::as_obj)
                .ok_or_else(|| RecipeError::Format("lookup에 map이 없음".into()))?
                .iter()
                .map(|(k, x)| {
                    x.as_str()
                        .map(|s| (k.clone(), String::from(s)))
                        .ok_or_else(|| RecipeError::Format("lookup 값은 글자".into()))
                })
                .collect::<Result<_, _>>()?,
            default: match v.get("default") {
                None | Some(Json::Null) => None,
                Some(Json::Str(s)) => Some(s.clone()),
                _ => return bad("lookup default"),
            },
        },
        other => return bad(format!("모르는 단계 '{other}'")),
    })
}

fn step_to(s: &Step) -> Json {
    let op = |name: &str, mut rest: Vec<(&str, Json)>| {
        rest.insert(0, ("op", json::s(name)));
        json::obj(rest)
    };
    match s {
        Step::Col(c) => op("col", vec![("col", col_to(c))]),
        Step::Const(v) => op("const", vec![("value", json::s(v))]),
        Step::Join { cols, sep } => {
            op("join", vec![("cols", Json::Arr(cols.iter().map(col_to).collect())), ("sep", json::s(sep))])
        }
        Step::Split { sep, n } => op("split", vec![("sep", json::s(sep)), ("n", Json::Num(*n as f64))]),
        Step::Substr { start, len } => {
            let mut v = vec![("start", json::n(*start))];
            if let Some(l) = len {
                v.push(("len", json::n(*l)));
            }
            op("substr", v)
        }
        Step::Replace { find, with } => op("replace", vec![("find", json::s(find)), ("with", json::s(with))]),
        Step::Trim => op("trim", vec![]),
        Step::Upper => op("upper", vec![]),
        Step::Lower => op("lower", vec![]),
        Step::Phone(st) => {
            op("phone", vec![("style", json::s(if *st == PhoneStyle::Hyphen { "hyphen" } else { "digits" }))])
        }
        Step::Zip5 => op("zip5", vec![]),
        Step::Date { from, to } => op("date", vec![("from", json::strs(from)), ("to", json::s(to))]),
        Step::Number => op("number", vec![]),
        Step::IfEmpty(v) => op("if_empty", vec![("value", json::s(v))]),
        Step::Lookup { map, default } => {
            let mut v = vec![("map", Json::Obj(map.iter().map(|(k, x)| (k.clone(), json::s(x))).collect()))];
            if let Some(d) = default {
                v.push(("default", json::s(d)));
            }
            op("lookup", v)
        }
    }
}

fn test_name(t: Test) -> &'static str {
    match t {
        Test::Eq => "eq",
        Test::Ne => "ne",
        Test::Contains => "contains",
        Test::NotContains => "not_contains",
        Test::Empty => "empty",
        Test::NotEmpty => "not_empty",
    }
}

fn row_from(v: &Json) -> Result<RowStep, RecipeError> {
    let op = v.get("op").and_then(Json::as_str).ok_or_else(|| RecipeError::Format("줄 단계에 op가 없음".into()))?;
    Ok(match op {
        "filter" => RowStep::Filter {
            col: col_from(v.get("col"))?,
            test: match v.get("test").and_then(Json::as_str) {
                Some("eq") => Test::Eq,
                Some("ne") => Test::Ne,
                Some("contains") => Test::Contains,
                Some("not_contains") => Test::NotContains,
                Some("empty") => Test::Empty,
                Some("not_empty") => Test::NotEmpty,
                _ => return bad("filter test"),
            },
            value: match v.get("value") {
                None => String::new(),
                Some(Json::Str(s)) => s.clone(),
                _ => return bad("filter value"),
            },
        },
        "dedupe" => RowStep::Dedupe { cols: cols_from(v.get("cols"))? },
        "explode" => RowStep::Explode { col: col_from(v.get("col"))?, sep: text(v, "sep")? },
        "sort" => {
            RowStep::Sort { col: col_from(v.get("col"))?, desc: v.get("desc").and_then(Json::as_bool).unwrap_or(false) }
        }
        other => return bad(format!("모르는 줄 단계 '{other}'")),
    })
}

fn row_to(r: &RowStep) -> Json {
    match r {
        RowStep::Filter { col, test, value } => json::obj(vec![
            ("op", json::s("filter")),
            ("col", col_to(col)),
            ("test", json::s(test_name(*test))),
            ("value", json::s(value)),
        ]),
        RowStep::Dedupe { cols } => {
            json::obj(vec![("op", json::s("dedupe")), ("cols", Json::Arr(cols.iter().map(col_to).collect()))])
        }
        RowStep::Explode { col, sep } => {
            json::obj(vec![("op", json::s("explode")), ("col", col_to(col)), ("sep", json::s(sep))])
        }
        RowStep::Sort { col, desc } => {
            json::obj(vec![("op", json::s("sort")), ("col", col_to(col)), ("desc", Json::Bool(*desc))])
        }
    }
}

impl Recipe {
    /// Read a recipe from its JSON value.
    pub fn from_value(v: &Json) -> Result<Recipe, RecipeError> {
        let version =
            v.get("version").and_then(Json::as_i64).ok_or_else(|| RecipeError::Format("version이 없음".into()))?;
        if version != VERSION {
            return Err(RecipeError::Version(version));
        }
        let cols =
            v.get("columns").and_then(Json::as_arr).ok_or_else(|| RecipeError::Format("columns가 없음".into()))?;
        let mut columns = Vec::new();
        for c in cols {
            let steps = match c.get("steps") {
                None => Vec::new(),
                Some(s) => s
                    .as_arr()
                    .ok_or_else(|| RecipeError::Format("steps는 목록".into()))?
                    .iter()
                    .map(step_from)
                    .collect::<Result<_, _>>()?,
            };
            columns.push(Column { name: text(c, "name")?, steps });
        }
        let rows = match v.get("rows") {
            None => Vec::new(),
            Some(r) => r
                .as_arr()
                .ok_or_else(|| RecipeError::Format("rows는 목록".into()))?
                .iter()
                .map(row_from)
                .collect::<Result<_, _>>()?,
        };
        let r = Recipe { version, columns, rows };
        validate(&r)?;
        Ok(r)
    }

    /// Read a recipe from JSON text.
    pub fn from_json(s: &str) -> Result<Recipe, RecipeError> {
        Recipe::from_value(&json::parse(s).map_err(RecipeError::Format)?)
    }

    /// The recipe as a JSON value (canonical key order).
    pub fn to_value(&self) -> Json {
        json::obj(vec![
            ("version", Json::Num(self.version as f64)),
            (
                "columns",
                Json::Arr(
                    self.columns
                        .iter()
                        .map(|c| {
                            json::obj(vec![
                                ("name", json::s(&c.name)),
                                ("steps", Json::Arr(c.steps.iter().map(step_to).collect())),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("rows", Json::Arr(self.rows.iter().map(row_to).collect())),
        ])
    }

    /// The recipe as JSON text.
    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }
}

/// Structural checks: a known version, at least one column, column names present and
/// distinct, separators not empty where they split.
pub fn validate(r: &Recipe) -> Result<(), RecipeError> {
    if r.version != VERSION {
        return Err(RecipeError::Version(r.version));
    }
    if r.columns.is_empty() {
        return bad("출력 열이 하나도 없음");
    }
    if r.columns.len() > 16_384 {
        return bad("출력 열이 너무 많음");
    }
    for (i, c) in r.columns.iter().enumerate() {
        if c.name.trim().is_empty() {
            return bad(format!("{}번째 출력 열에 이름이 없음", i + 1));
        }
        if r.columns[..i].iter().any(|d| d.name == c.name) {
            return bad(format!("출력 열 이름 '{}'이 두 번 나옴", c.name));
        }
        for s in &c.steps {
            if let Step::Split { sep, .. } = s {
                if sep.is_empty() {
                    return bad("split 구분자가 비어 있음");
                }
            }
        }
    }
    for s in &r.rows {
        if let RowStep::Explode { sep, .. } = s {
            if sep.is_empty() {
                return bad("explode 구분자가 비어 있음");
            }
        }
    }
    Ok(())
}

// ---------- running ----------

fn resolve(c: &ColRef, header: &[String], width: usize) -> Option<usize> {
    match c {
        ColRef::Index(i) => (*i < width.max(header.len())).then_some(*i),
        ColRef::Name(n) => {
            let n = n.trim();
            header.iter().position(|h| h == n).or_else(|| header.iter().position(|h| h.trim() == n))
        }
    }
}

fn label(c: &ColRef) -> String {
    match c {
        ColRef::Name(n) => n.clone(),
        ColRef::Index(i) => format!("#{}", i + 1),
    }
}

/// Every column a recipe reads.
pub fn sources(r: &Recipe) -> Vec<ColRef> {
    let mut out: Vec<ColRef> = Vec::new();
    let mut add = |c: &ColRef| {
        if !out.contains(c) {
            out.push(c.clone());
        }
    };
    for s in &r.rows {
        match s {
            RowStep::Filter { col, .. } | RowStep::Explode { col, .. } | RowStep::Sort { col, .. } => add(col),
            RowStep::Dedupe { cols } => cols.iter().for_each(&mut add),
        }
    }
    for c in &r.columns {
        for s in &c.steps {
            match s {
                Step::Col(c) => add(c),
                Step::Join { cols, .. } => cols.iter().for_each(&mut add),
                _ => {}
            }
        }
    }
    out
}

fn cell(row: &[String], i: usize) -> &str {
    row.get(i).map(String::as_str).unwrap_or("")
}

/// Run `recipe` on `table`: row steps, then each output column. A value a step cannot
/// normalize is kept as it was and reported.
pub fn run(recipe: &Recipe, table: &Table) -> Result<(Table, Vec<Warning>), RecipeError> {
    validate(recipe)?;
    let width = table.rows.iter().map(Vec::len).max().unwrap_or(0).max(table.header.len());
    let missing: Vec<String> =
        sources(recipe).iter().filter(|c| resolve(c, &table.header, width).is_none()).map(label).collect();
    if !missing.is_empty() {
        return Err(RecipeError::MissingColumns(missing));
    }
    let idx = |c: &ColRef| resolve(c, &table.header, width).unwrap_or(usize::MAX);
    let mut rows: Vec<Vec<String>> = table.rows.clone();
    for s in &recipe.rows {
        match s {
            RowStep::Filter { col, test, value } => {
                let i = idx(col);
                rows.retain(|r| {
                    let v = cell(r, i).trim();
                    match test {
                        Test::Eq => v == value.trim(),
                        Test::Ne => v != value.trim(),
                        Test::Contains => v.contains(value.as_str()),
                        Test::NotContains => !v.contains(value.as_str()),
                        Test::Empty => v.is_empty(),
                        Test::NotEmpty => !v.is_empty(),
                    }
                });
            }
            RowStep::Dedupe { cols } => {
                let is: Vec<usize> = cols.iter().map(idx).collect();
                let mut seen = std::collections::HashSet::new();
                rows.retain(|r| {
                    let k: Vec<&str> = is.iter().map(|&i| cell(r, i).trim()).collect();
                    seen.insert(k.join("\u{1f}"))
                });
            }
            RowStep::Explode { col, sep } => {
                let i = idx(col);
                let mut out = Vec::with_capacity(rows.len());
                for r in rows {
                    let v = String::from(cell(&r, i));
                    let parts: Vec<&str> = v.split(sep.as_str()).map(str::trim).filter(|p| !p.is_empty()).collect();
                    if parts.len() <= 1 {
                        let mut r = r;
                        if let Some(p) = parts.first() {
                            if i < r.len() {
                                r[i] = String::from(*p);
                            }
                        }
                        out.push(r);
                        continue;
                    }
                    for p in parts {
                        let mut c = r.clone();
                        while c.len() <= i {
                            c.push(String::new());
                        }
                        c[i] = String::from(p);
                        out.push(c);
                    }
                }
                rows = out;
            }
            RowStep::Sort { col, desc } => {
                let i = idx(col);
                let nums: Option<Vec<f64>> = rows
                    .iter()
                    .map(|r| {
                        let v = cell(r, i).trim();
                        if v.is_empty() { Some(f64::NEG_INFINITY) } else { v.replace(',', "").parse::<f64>().ok() }
                    })
                    .collect();
                let mut order: Vec<usize> = (0..rows.len()).collect();
                match nums {
                    Some(n) => order.sort_by(|&a, &b| n[a].partial_cmp(&n[b]).unwrap_or(std::cmp::Ordering::Equal)),
                    None => order.sort_by(|&a, &b| cell(&rows[a], i).trim().cmp(cell(&rows[b], i).trim())),
                }
                if *desc {
                    // stable descending: reverse runs of equal keys back into input order
                    order.reverse();
                    let key = |k: usize| String::from(cell(&rows[k], i).trim());
                    let mut j = 0;
                    while j < order.len() {
                        let mut e = j + 1;
                        while e < order.len() && key(order[e]) == key(order[j]) {
                            e += 1;
                        }
                        order[j..e].reverse();
                        j = e;
                    }
                }
                let mut taken: Vec<Option<Vec<String>>> = rows.into_iter().map(Some).collect();
                rows = order.into_iter().map(|k| taken[k].take().unwrap_or_default()).collect();
            }
        }
    }
    let mut warnings = Vec::new();
    let mut out = Vec::with_capacity(rows.len());
    for (ri, r) in rows.iter().enumerate() {
        let mut o = Vec::with_capacity(recipe.columns.len());
        for (ci, c) in recipe.columns.iter().enumerate() {
            let mut v = String::new();
            for s in &c.steps {
                let res = apply(s, &v, r, &idx);
                match res {
                    Ok(x) => v = x,
                    Err(why) => warnings.push(Warning { row: ri, col: ci, why }),
                }
            }
            o.push(v);
        }
        out.push(o);
    }
    Ok((Table { header: recipe.columns.iter().map(|c| c.name.clone()).collect(), rows: out }, warnings))
}

fn apply(s: &Step, v: &str, row: &[String], idx: &dyn Fn(&ColRef) -> usize) -> Result<String, &'static str> {
    Ok(match s {
        Step::Col(c) => String::from(cell(row, idx(c))),
        Step::Const(x) => x.clone(),
        Step::Join { cols, sep } => {
            let parts: Vec<&str> = cols.iter().map(|c| cell(row, idx(c)).trim()).filter(|x| !x.is_empty()).collect();
            parts.join(sep)
        }
        Step::Split { sep, n } => {
            let parts: Vec<&str> = v.split(sep.as_str()).collect();
            let k = if *n < 0 { parts.len() as i64 + n } else { *n };
            if k < 0 {
                String::new()
            } else {
                parts.get(k as usize).map(|p| String::from(p.trim())).unwrap_or_default()
            }
        }
        Step::Substr { start, len } => {
            let it = v.chars().skip(*start);
            match len {
                Some(l) => it.take(*l).collect(),
                None => it.collect(),
            }
        }
        Step::Replace { find, with } => {
            if find.is_empty() {
                String::from(v)
            } else {
                v.replace(find.as_str(), with)
            }
        }
        Step::Trim => String::from(v.trim()),
        Step::Upper => v.to_uppercase(),
        Step::Lower => v.to_lowercase(),
        Step::Phone(st) => phone(v, *st).ok_or("phone")?,
        Step::Zip5 => zip5(v).ok_or("zip5")?,
        Step::Date { from, to } => date(v, from, to).ok_or("date")?,
        Step::Number => number(v).ok_or("number")?,
        Step::IfEmpty(x) => {
            if v.trim().is_empty() {
                x.clone()
            } else {
                String::from(v)
            }
        }
        Step::Lookup { map, default } => match map.iter().find(|(k, _)| k == v.trim()) {
            Some((_, x)) => x.clone(),
            None => default.clone().unwrap_or_else(|| String::from(v)),
        },
    })
}

/// A Korean phone number in one spelling: mobile (010, 011, 016-019), Seoul 02, area codes
/// 031-064, 070, 080, 050X safe numbers, and 15XX/16XX/18XX numbers; `+82` and a lost
/// leading zero (`1012345678` from a number cell) handled. Empty stays empty. `None`: not a
/// number of those shapes.
pub fn phone(v: &str, style: PhoneStyle) -> Option<String> {
    let t = v.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    if !t.chars().all(|c| c.is_ascii_digit() || matches!(c, ' ' | '-' | '.' | '(' | ')' | '+' | '\u{a0}')) {
        return None;
    }
    let plus = t.starts_with('+');
    let mut d: String = t.chars().filter(char::is_ascii_digit).collect();
    if (plus || d.len() >= 11) && d.starts_with("82") {
        d = format!("0{}", d[2..].trim_start_matches('0'));
    } else if plus {
        return None;
    }
    // a number cell drops the leading zero: 1012345678 (010), 112345678 (011-019)
    let lost_zero = (d.len() == 10 && d.starts_with("10"))
        || (d.len() == 9 && d.starts_with('1') && matches!(d.as_bytes()[1], b'1' | b'6' | b'7' | b'8' | b'9'));
    if lost_zero {
        d.insert(0, '0');
    }
    let n = d.len();
    let b = d.as_bytes();
    let parts: Option<(usize, usize)> = if d.starts_with("02") {
        match n {
            9 => Some((2, 3)),
            10 => Some((2, 4)),
            _ => None,
        }
    } else if d.starts_with("010") {
        (n == 11).then_some((3, 4))
    } else if b.len() >= 3 && b[0] == b'0' && b[1] == b'1' && matches!(b[2], b'1' | b'6' | b'7' | b'8' | b'9') {
        match n {
            10 => Some((3, 3)),
            11 => Some((3, 4)),
            _ => None,
        }
    } else if d.starts_with("050") && b.len() >= 4 && (b'2'..=b'8').contains(&b[3]) {
        match n {
            11 => Some((4, 3)),
            12 => Some((4, 4)),
            _ => None,
        }
    } else if b.len() >= 3
        && b[0] == b'0'
        && matches!(
            (b[1], b[2]),
            (b'3', b'1'..=b'3')
                | (b'4', b'1'..=b'4')
                | (b'5', b'1'..=b'5')
                | (b'6', b'1'..=b'4')
                | (b'7', b'0')
                | (b'8', b'0')
        )
    {
        match n {
            10 => Some((3, 3)),
            11 => Some((3, 4)),
            _ => None,
        }
    } else if n == 8 && b[0] == b'1' && matches!(b[1], b'5' | b'6' | b'8') {
        Some((4, 0))
    } else {
        None
    };
    let (a, m) = parts?;
    Some(match style {
        PhoneStyle::Digits => d,
        PhoneStyle::Hyphen if m == 0 => format!("{}-{}", &d[..a], &d[a..]),
        PhoneStyle::Hyphen => format!("{}-{}-{}", &d[..a], &d[a..a + m], &d[a + m..]),
    })
}

/// A five-digit Korean postal code (01000-63999): spaces and a trailing `.0` dropped, a
/// lost leading zero restored (`6236` → `06236`). Old six-digit codes cannot be converted
/// without the address and fail. Empty stays empty.
pub fn zip5(v: &str) -> Option<String> {
    let t = v.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let t = t.strip_suffix(".0").unwrap_or(t);
    if !t.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let z = match t.len() {
        5 => String::from(t),
        4 => format!("0{t}"),
        _ => return None,
    };
    let head: u32 = z[..2].parse().ok()?;
    (1..=63).contains(&head).then_some(z)
}

/// A plain decimal: `1,200원` → `1200`, `007` → `7`, `1.50` → `1.5`. `None` if not a number.
pub fn number(v: &str) -> Option<String> {
    let t: String = v.chars().filter(|c| !matches!(c, ',' | ' ' | '\u{a0}' | '원' | '₩' | '￦')).collect();
    if t.is_empty() {
        return if v.trim().is_empty() { Some(String::new()) } else { None };
    }
    let (neg, body) = match t.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, t.strip_prefix('+').unwrap_or(&t)),
    };
    let (int, frac) = body.split_once('.').unwrap_or((body, ""));
    if (int.is_empty() && frac.is_empty())
        || !int.bytes().all(|b| b.is_ascii_digit())
        || !frac.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    if body.contains('.') && frac.is_empty() {
        return None;
    }
    let int = int.trim_start_matches('0');
    let frac = frac.trim_end_matches('0');
    let int = if int.is_empty() { "0" } else { int };
    let mut s = String::from(int);
    if !frac.is_empty() {
        s.push('.');
        s.push_str(frac);
    }
    if neg && s != "0" {
        s.insert(0, '-');
    }
    Some(s)
}

#[derive(Clone, Copy, PartialEq)]
enum Tok {
    Y4,
    Y2,
    Mo,
    MoP,
    D,
    DP,
    H,
    Mi,
    S,
}

enum Item {
    T(Tok),
    Lit(String),
}

fn pattern(p: &str) -> Vec<Item> {
    let mut out = Vec::new();
    let mut lit = String::new();
    let mut rest = p;
    let mut seen_hour = false;
    while !rest.is_empty() {
        let toks: [(&str, Tok); 9] = [
            ("YYYY", Tok::Y4),
            ("YY", Tok::Y2),
            ("MM", Tok::MoP),
            ("M", Tok::Mo),
            ("DD", Tok::DP),
            ("D", Tok::D),
            ("hh", Tok::H),
            ("mm", Tok::Mi),
            ("ss", Tok::S),
        ];
        let mut hit = None;
        for (s, t) in toks {
            if rest.starts_with(s) {
                hit = Some((s.len(), t));
                break;
            }
        }
        match hit {
            Some((l, t)) => {
                if !lit.is_empty() {
                    out.push(Item::Lit(std::mem::take(&mut lit)));
                }
                let t = if t == Tok::MoP && seen_hour { Tok::Mi } else { t };
                if t == Tok::H {
                    seen_hour = true;
                }
                out.push(Item::T(t));
                rest = &rest[l..];
            }
            None => {
                let c = rest.chars().next().unwrap_or(' ');
                lit.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    if !lit.is_empty() {
        out.push(Item::Lit(lit));
    }
    out
}

fn days_in(y: i64, m: i64) -> i64 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 0,
    }
}

fn parse_with(v: &str, p: &[Item]) -> Option<[i64; 6]> {
    let b = v.as_bytes();
    let mut i = 0;
    let mut f = [0i64, 1, 1, 0, 0, 0];
    let mut have_y = false;
    for (k, it) in p.iter().enumerate() {
        match it {
            Item::Lit(_) => {
                while i < b.len() && !b[i].is_ascii_digit() {
                    i += 1;
                }
            }
            Item::T(t) => {
                let adjacent = matches!(p.get(k + 1), Some(Item::T(_)))
                    || matches!(k.checked_sub(1).and_then(|j| p.get(j)), Some(Item::T(_)));
                let (lo, hi) = match t {
                    Tok::Y4 => (4, 4),
                    Tok::Y2 => (2, 2),
                    _ if adjacent => (2, 2),
                    _ => (1, 2),
                };
                let st = i;
                while i < b.len() && b[i].is_ascii_digit() && i - st < hi {
                    i += 1;
                }
                if i - st < lo {
                    return None;
                }
                let n: i64 = v[st..i].parse().ok()?;
                match t {
                    Tok::Y4 => {
                        f[0] = n;
                        have_y = true;
                    }
                    Tok::Y2 => {
                        f[0] = if n < 70 { 2000 + n } else { 1900 + n };
                        have_y = true;
                    }
                    Tok::Mo | Tok::MoP => f[1] = n,
                    Tok::D | Tok::DP => f[2] = n,
                    Tok::H => f[3] = n,
                    Tok::Mi => f[4] = n,
                    Tok::S => f[5] = n,
                }
            }
        }
    }
    // anything left must not be digits
    if b[i..].iter().any(u8::is_ascii_digit) || !have_y {
        return None;
    }
    let ok =
        (1..=12).contains(&f[1]) && f[2] >= 1 && f[2] <= days_in(f[0], f[1]) && f[3] < 24 && f[4] < 60 && f[5] < 60;
    ok.then_some(f)
}

/// The date `v` read with the first pattern of `from` that matches all of it (default:
/// year-month-day with any separators, with or without a time, `YYYYMMDD`, two-digit
/// years, and Excel serial numbers 1..=99999), written with `to`. Empty stays empty.
pub fn date(v: &str, from: &[String], to: &str) -> Option<String> {
    let t = v.trim();
    if t.is_empty() {
        return Some(String::new());
    }
    let defaults = ["YYYY-MM-DD hh:mm:ss", "YYYY-MM-DD hh:mm", "YYYY-MM-DD", "YYYYMMDD", "YY-MM-DD"];
    let mut f = None;
    if from.is_empty() {
        for p in defaults {
            if let Some(x) = parse_with(t, &pattern(p)) {
                f = Some(x);
                break;
            }
        }
        if f.is_none() {
            if let Ok(serial) = t.parse::<f64>() {
                if (1.0..100_000.0).contains(&serial) {
                    let iso = super::xlsxread::iso_date(serial, false)?;
                    f = parse_with(&iso, &pattern("YYYY-MM-DD hh:mm:ss"))
                        .or_else(|| parse_with(&iso, &pattern("YYYY-MM-DD")));
                }
            }
        }
    } else {
        for p in from {
            if let Some(x) = parse_with(t, &pattern(p)) {
                f = Some(x);
                break;
            }
        }
    }
    let f = f?;
    let mut out = String::new();
    for it in pattern(to) {
        match it {
            Item::Lit(s) => out.push_str(&s),
            Item::T(Tok::Y4) => out.push_str(&format!("{:04}", f[0])),
            Item::T(Tok::Y2) => out.push_str(&format!("{:02}", f[0] % 100)),
            Item::T(Tok::MoP) => out.push_str(&format!("{:02}", f[1])),
            Item::T(Tok::Mo) => out.push_str(&f[1].to_string()),
            Item::T(Tok::DP) => out.push_str(&format!("{:02}", f[2])),
            Item::T(Tok::D) => out.push_str(&f[2].to_string()),
            Item::T(Tok::H) => out.push_str(&format!("{:02}", f[3])),
            Item::T(Tok::Mi) => out.push_str(&format!("{:02}", f[4])),
            Item::T(Tok::S) => out.push_str(&format!("{:02}", f[5])),
        }
    }
    Some(out)
}

// ---------- explain ----------

fn q(s: &str) -> String {
    format!("'{s}'")
}

fn qc(c: &ColRef) -> String {
    match c {
        ColRef::Name(n) => q(n),
        ColRef::Index(i) => format!("{}번째 열", i + 1),
    }
}

/// One line per row step and per output column, in plain Korean.
pub fn explain(r: &Recipe) -> String {
    let mut lines = Vec::new();
    for s in &r.rows {
        lines.push(match s {
            RowStep::Filter { col, test, value } => match test {
                Test::Eq => format!("{} 값이 {}인 줄만 남김", qc(col), q(value)),
                Test::Ne => format!("{} 값이 {}인 줄은 뺌", qc(col), q(value)),
                Test::Contains => format!("{}에 {}가 들어 있는 줄만 남김", qc(col), q(value)),
                Test::NotContains => format!("{}에 {}가 들어 있는 줄은 뺌", qc(col), q(value)),
                Test::Empty => format!("{}가 빈 줄만 남김", qc(col)),
                Test::NotEmpty => format!("{}가 빈 줄은 뺌", qc(col)),
            },
            RowStep::Dedupe { cols } => {
                format!("{} 값이 같은 줄은 처음 것만 남김", cols.iter().map(qc).collect::<Vec<_>>().join("·"))
            }
            RowStep::Explode { col, sep } => format!("{} 칸을 {}로 나눠 여러 줄로 펼침", qc(col), q(sep)),
            RowStep::Sort { col, desc } => {
                format!("{} 기준 {} 정렬", qc(col), if *desc { "내림차순" } else { "오름차순" })
            }
        });
    }
    for c in &r.columns {
        let mut parts = Vec::new();
        for s in &c.steps {
            parts.push(match s {
                Step::Col(x) => format!("원본 {}", qc(x)),
                Step::Const(v) => format!("항상 {}", q(v)),
                Step::Join { cols, sep } => {
                    format!("{}를 {}로 이어 붙임", cols.iter().map(qc).collect::<Vec<_>>().join(", "), q(sep))
                }
                Step::Split { sep, n } => format!(
                    "{}로 나눈 {}번째 조각",
                    q(sep),
                    if *n < 0 { format!("뒤에서 {}", -n) } else { (n + 1).to_string() }
                ),
                Step::Substr { start, len } => match len {
                    Some(l) => format!("{}번째 글자부터 {}글자", start + 1, l),
                    None => format!("{}번째 글자부터 끝까지", start + 1),
                },
                Step::Replace { find, with } => format!("{}를 {}로 바꿈", q(find), q(with)),
                Step::Trim => String::from("앞뒤 빈칸 지움"),
                Step::Upper => String::from("영문 대문자로"),
                Step::Lower => String::from("영문 소문자로"),
                Step::Phone(PhoneStyle::Hyphen) => String::from("전화번호 정리(010-1234-5678 꼴)"),
                Step::Phone(PhoneStyle::Digits) => String::from("전화번호 정리(숫자만)"),
                Step::Zip5 => String::from("우편번호 5자리로"),
                Step::Date { to, .. } => format!("날짜를 {} 꼴로", q(to)),
                Step::Number => String::from("숫자만 남김(쉼표·원 지움)"),
                Step::IfEmpty(v) => format!("비어 있으면 {}", q(v)),
                Step::Lookup { map, .. } => format!("대응표로 바꿈({}개)", map.len()),
            });
        }
        if parts.is_empty() {
            parts.push(String::from("빈칸"));
        }
        lines.push(format!("{} ← {}", c.name, parts.join(" → ")));
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn normalizers() {
        let h = PhoneStyle::Hyphen;
        assert_eq!(phone("01012345678", h).unwrap(), "010-1234-5678");
        assert_eq!(phone("1012345678", h).unwrap(), "010-1234-5678");
        assert_eq!(phone("+82 10-1234-5678", h).unwrap(), "010-1234-5678");
        assert_eq!(phone("+82-2-312-3456", h).unwrap(), "02-312-3456");
        assert_eq!(phone("02.3123.4567", h).unwrap(), "02-3123-4567");
        assert_eq!(phone("031 123 4567", h).unwrap(), "031-123-4567");
        assert_eq!(phone("0504-1234-5678", h).unwrap(), "0504-1234-5678");
        assert_eq!(phone("1588 1234", h).unwrap(), "1588-1234");
        assert_eq!(phone("011-234-5678", PhoneStyle::Digits).unwrap(), "0112345678");
        assert_eq!(phone("010-1234-567", h), None);
        assert_eq!(phone("없음", h), None);
        assert_eq!(phone("099-123-4567", h), None);
        assert_eq!(zip5("6236").unwrap(), "06236");
        assert_eq!(zip5(" 06236 ").unwrap(), "06236");
        assert_eq!(zip5("135-080"), None);
        assert_eq!(zip5("99999"), None);
        assert_eq!(number("1,200원").unwrap(), "1200");
        assert_eq!(number("-0.50").unwrap(), "-0.5");
        assert_eq!(number("abc"), None);
        assert_eq!(date("2026.12.9", &[], "YYYY-MM-DD").unwrap(), "2026-12-09");
        assert_eq!(date("2026년 12월 9일", &[], "YYYYMMDD").unwrap(), "20261209");
        assert_eq!(date("20261209", &[], "YYYY/MM/DD").unwrap(), "2026/12/09");
        assert_eq!(date("2026-12-09 14:05:00", &[], "YYYY-MM-DD hh:mm").unwrap(), "2026-12-09 14:05");
        assert_eq!(date("46000", &[], "YYYY-MM-DD").unwrap(), "2025-12-09");
        assert_eq!(date("12/09/2026", &["MM/DD/YYYY".into()], "YYYY-MM-DD").unwrap(), "2026-12-09");
        assert_eq!(date("2026-02-30", &[], "YYYY-MM-DD"), None);
    }

    #[test]
    fn json_round_trip_and_run() {
        let src = r#"{"version":1,"columns":[{"name":"받는분","steps":[{"op":"col","col":"수령인"}]},{"name":"전화","steps":[{"op":"col","col":1},{"op":"phone","style":"hyphen"}]},{"name":"주소","steps":[{"op":"join","cols":["주소","상세"],"sep":" "}]},{"name":"택배","steps":[{"op":"const","value":"CJ"}]},{"name":"품목","steps":[{"op":"col","col":"상품"},{"op":"lookup","map":{"사과":"APPLE"},"default":"기타"}]}],"rows":[{"op":"explode","col":"상품","sep":"/"},{"op":"filter","col":"상태","test":"ne","value":"취소"},{"op":"sort","col":"수령인","desc":false}]}"#;
        let r = Recipe::from_json(src).unwrap();
        assert_eq!(r.to_json(), src);
        let t = Table {
            header: ["수령인", "전화", "주소", "상세", "상품", "상태"].map(String::from).to_vec(),
            rows: vec![
                ["홍길동", "1012345678", "서울 중구", "1층", "사과 / 배", "정상"].map(String::from).to_vec(),
                ["김철수", "02-1234-567", "부산", "", "배", "취소"].map(String::from).to_vec(),
                ["강감찬", "010 9999 8888", "대전", "", "사과", ""].map(String::from).to_vec(),
            ],
        };
        let (o, w) = run(&r, &t).unwrap();
        assert_eq!(o.rows.len(), 3);
        assert_eq!(o.rows[0], ["강감찬", "010-9999-8888", "대전", "CJ", "APPLE"].map(String::from).to_vec());
        assert_eq!(o.rows[1][4], "APPLE");
        assert_eq!(o.rows[2][4], "기타");
        assert_eq!(o.rows[1][2], "서울 중구 1층");
        assert!(w.is_empty());
        assert!(Recipe::from_json(r#"{"version":2,"columns":[]}"#).is_err());
        let bad = Recipe::from_json(r#"{"version":1,"columns":[{"name":"a","steps":[{"op":"col","col":"없는열"}]}]}"#)
            .unwrap();
        assert_eq!(run(&bad, &t), Err(RecipeError::MissingColumns(vec!["없는열".into()])));
        assert!(explain(&r).contains("받는분 ← 원본 '수령인'"));
    }
}
