//! Recipe JSON: reading, the canonical writing, and structural checks.

use crate::json::{self, Value};
use crate::norm::{date_pattern_ok, out_pattern_ok};
use crate::{ColRef, Column, PhoneStyle, Recipe, RecipeError, RowStep, Step, Test, VERSION};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Most output columns, and the largest column number + 1 a recipe may name
/// (Excel's limit, 16,384 columns).
pub const MAX_COLUMNS: usize = 16_384;

fn bad<T>(what: impl Into<String>) -> Result<T, RecipeError> {
    Err(RecipeError::Format(what.into()))
}

/// The object's pairs, refusing keys outside `allowed` and keys given twice.
fn object<'a>(v: &'a Value, allowed: &[&str], what: &str) -> Result<&'a [(String, Value)], RecipeError> {
    let o = match v.as_obj() {
        Some(o) => o,
        None => return bad(format!("{what}: {{...}} 모양이어야 해요")),
    };
    for (i, (k, _)) in o.iter().enumerate() {
        if !allowed.contains(&k.as_str()) {
            return bad(format!("{what}: 모르는 키 '{k}'"));
        }
        if o[..i].iter().any(|(j, _)| j == k) {
            return bad(format!("{what}: 키 '{k}'가 두 번 나와요"));
        }
    }
    Ok(o)
}

fn col_from(v: Option<&Value>, what: &str) -> Result<ColRef, RecipeError> {
    match v {
        Some(Value::Str(s)) => Ok(ColRef::Name(s.clone())),
        Some(n @ (Value::Int(_) | Value::Float(_))) => match n.as_i64() {
            Some(i) if (0..MAX_COLUMNS as i64).contains(&i) => Ok(ColRef::Index(i as usize)),
            _ => bad(format!("{what}: 열 번호는 0부터 {} 사이의 정수여야 해요", MAX_COLUMNS - 1)),
        },
        Some(_) => bad(format!("{what}: 열은 이름(글자)이나 번호(숫자)여야 해요")),
        None => bad(format!("{what}: 열이 빠졌어요")),
    }
}

fn col_to(c: &ColRef) -> Value {
    match c {
        ColRef::Name(s) => Value::str(s),
        ColRef::Index(i) => Value::Int(*i as i64),
    }
}

fn cols_from(v: Option<&Value>, what: &str) -> Result<Vec<ColRef>, RecipeError> {
    match v.and_then(Value::as_arr) {
        Some(a) => a.iter().map(|x| col_from(Some(x), what)).collect(),
        None => bad(format!("{what}: 'cols'는 열 목록 [...]이어야 해요")),
    }
}

fn cols_to(c: &[ColRef]) -> Value {
    Value::Arr(c.iter().map(col_to).collect())
}

fn text(v: &Value, key: &str, what: &str) -> Result<String, RecipeError> {
    match v.get(key) {
        Some(Value::Str(s)) => Ok(s.clone()),
        Some(_) => bad(format!("{what}: '{key}'는 글자여야 해요")),
        None => bad(format!("{what}: '{key}'가 빠졌어요")),
    }
}

fn text_or(v: &Value, key: &str, what: &str, default: &str) -> Result<String, RecipeError> {
    match v.get(key) {
        None => Ok(String::from(default)),
        Some(_) => text(v, key, what),
    }
}

fn whole(v: &Value, key: &str, what: &str, min: i64) -> Result<i64, RecipeError> {
    match v.get(key).map(|x| (x, x.as_i64())) {
        Some((_, Some(n))) if n >= min && n <= i64::from(i32::MAX) && n >= -i64::from(i32::MAX) => Ok(n),
        Some(_) => bad(format!("{what}: '{key}'는 {min} 이상의 정수여야 해요")),
        None => bad(format!("{what}: '{key}'가 빠졌어요")),
    }
}

fn op_of<'a>(v: &'a Value, what: &str) -> Result<&'a str, RecipeError> {
    match v.get("op") {
        Some(Value::Str(s)) => Ok(s),
        _ => bad(format!("{what}: 'op'(단계 이름)가 빠졌어요")),
    }
}

fn step_from(v: &Value, what: &str) -> Result<Step, RecipeError> {
    let op = op_of(v, what)?;
    let what = &format!("{what}({op})");
    let keys = |k: &[&str]| object(v, k, what).map(|_| ());
    Ok(match op {
        "col" => {
            keys(&["op", "col"])?;
            Step::Col(col_from(v.get("col"), what)?)
        }
        "const" => {
            keys(&["op", "value"])?;
            Step::Const(text(v, "value", what)?)
        }
        "join" => {
            keys(&["op", "cols", "sep"])?;
            Step::Join { cols: cols_from(v.get("cols"), what)?, sep: text(v, "sep", what)? }
        }
        "split" => {
            keys(&["op", "sep", "n"])?;
            Step::Split { sep: text(v, "sep", what)?, n: whole(v, "n", what, -i64::from(i32::MAX))? }
        }
        "substr" => {
            keys(&["op", "start", "len"])?;
            Step::Substr {
                start: whole(v, "start", what, 0)? as usize,
                len: match v.get("len") {
                    None | Some(Value::Null) => None,
                    Some(_) => Some(whole(v, "len", what, 0)? as usize),
                },
            }
        }
        "replace" => {
            keys(&["op", "find", "with"])?;
            Step::Replace { find: text(v, "find", what)?, with: text(v, "with", what)? }
        }
        "trim" | "upper" | "lower" | "zip5" | "number" => {
            keys(&["op"])?;
            match op {
                "trim" => Step::Trim,
                "upper" => Step::Upper,
                "lower" => Step::Lower,
                "zip5" => Step::Zip5,
                _ => Step::Number,
            }
        }
        "phone" => {
            keys(&["op", "style"])?;
            Step::Phone(match text_or(v, "style", what, "hyphen")?.as_str() {
                "hyphen" => PhoneStyle::Hyphen,
                "digits" => PhoneStyle::Digits,
                s => return bad(format!("{what}: style은 \"hyphen\" 또는 \"digits\"예요('{s}')")),
            })
        }
        "date" => {
            keys(&["op", "from", "to"])?;
            let from = match v.get("from") {
                None => Vec::new(),
                Some(a) => match a.as_arr() {
                    Some(a) => a
                        .iter()
                        .map(|x| match x {
                            Value::Str(s) => Ok(s.clone()),
                            _ => bad(format!("{what}: 'from'은 글자 목록이어야 해요")),
                        })
                        .collect::<Result<_, _>>()?,
                    None => return bad(format!("{what}: 'from'은 글자 목록이어야 해요")),
                },
            };
            Step::Date { from, to: text(v, "to", what)? }
        }
        "if_empty" => {
            keys(&["op", "value"])?;
            Step::IfEmpty(text(v, "value", what)?)
        }
        "lookup" => {
            keys(&["op", "map", "default"])?;
            let map = match v.get("map").and_then(Value::as_obj) {
                Some(m) => m
                    .iter()
                    .map(|(k, x)| match x {
                        Value::Str(s) => Ok((k.clone(), s.clone())),
                        _ => bad(format!("{what}: 대응표 '{k}'의 값은 글자여야 해요")),
                    })
                    .collect::<Result<_, _>>()?,
                None => return bad(format!("{what}: 'map'(대응표 {{...}})이 빠졌어요")),
            };
            let default = match v.get("default") {
                None | Some(Value::Null) => None,
                Some(Value::Str(s)) => Some(s.clone()),
                Some(_) => return bad(format!("{what}: 'default'는 글자여야 해요")),
            };
            Step::Lookup { map, default }
        }
        other => return bad(format!("{what}: 모르는 단계 '{other}'")),
    })
}

fn op(name: &str, mut rest: Vec<(&str, Value)>) -> Value {
    rest.insert(0, ("op", Value::str(name)));
    Value::obj(rest)
}

fn step_to(s: &Step) -> Value {
    match s {
        Step::Col(c) => op("col", vec![("col", col_to(c))]),
        Step::Const(v) => op("const", vec![("value", Value::str(v))]),
        Step::Join { cols, sep } => op("join", vec![("cols", cols_to(cols)), ("sep", Value::str(sep))]),
        Step::Split { sep, n } => op("split", vec![("sep", Value::str(sep)), ("n", Value::Int(*n))]),
        Step::Substr { start, len } => {
            let mut v = vec![("start", Value::Int(*start as i64))];
            if let Some(l) = len {
                v.push(("len", Value::Int(*l as i64)));
            }
            op("substr", v)
        }
        Step::Replace { find, with } => op("replace", vec![("find", Value::str(find)), ("with", Value::str(with))]),
        Step::Trim => op("trim", vec![]),
        Step::Upper => op("upper", vec![]),
        Step::Lower => op("lower", vec![]),
        Step::Phone(st) => {
            op("phone", vec![("style", Value::str(if *st == PhoneStyle::Hyphen { "hyphen" } else { "digits" }))])
        }
        Step::Zip5 => op("zip5", vec![]),
        Step::Date { from, to } => {
            op("date", vec![("from", Value::Arr(from.iter().map(|s| Value::str(s)).collect())), ("to", Value::str(to))])
        }
        Step::Number => op("number", vec![]),
        Step::IfEmpty(v) => op("if_empty", vec![("value", Value::str(v))]),
        Step::Lookup { map, default } => {
            let mut v = vec![("map", Value::Obj(map.iter().map(|(k, x)| (k.clone(), Value::str(x))).collect()))];
            if let Some(d) = default {
                v.push(("default", Value::str(d)));
            }
            op("lookup", v)
        }
    }
}

pub(crate) fn test_name(t: Test) -> &'static str {
    match t {
        Test::Eq => "eq",
        Test::Ne => "ne",
        Test::Contains => "contains",
        Test::NotContains => "not_contains",
        Test::Empty => "empty",
        Test::NotEmpty => "not_empty",
    }
}

fn row_from(v: &Value, what: &str) -> Result<RowStep, RecipeError> {
    let op = op_of(v, what)?;
    let what = &format!("{what}({op})");
    let keys = |k: &[&str]| object(v, k, what).map(|_| ());
    Ok(match op {
        "filter" => {
            keys(&["op", "col", "test", "value"])?;
            let t = text(v, "test", what)?;
            let test = [Test::Eq, Test::Ne, Test::Contains, Test::NotContains, Test::Empty, Test::NotEmpty]
                .into_iter()
                .find(|x| test_name(*x) == t)
                .ok_or_else(|| {
                    RecipeError::Format(format!(
                        "{what}: test는 eq, ne, contains, not_contains, empty, not_empty 중 하나예요('{t}')"
                    ))
                })?;
            RowStep::Filter { col: col_from(v.get("col"), what)?, test, value: text_or(v, "value", what, "")? }
        }
        "dedupe" => {
            keys(&["op", "cols"])?;
            RowStep::Dedupe { cols: cols_from(v.get("cols"), what)? }
        }
        "explode" => {
            keys(&["op", "col", "sep"])?;
            RowStep::Explode { col: col_from(v.get("col"), what)?, sep: text(v, "sep", what)? }
        }
        "sort" => {
            keys(&["op", "col", "desc"])?;
            RowStep::Sort {
                col: col_from(v.get("col"), what)?,
                desc: match v.get("desc") {
                    None => false,
                    Some(Value::Bool(b)) => *b,
                    Some(_) => return bad(format!("{what}: 'desc'는 true 또는 false예요")),
                },
            }
        }
        other => return bad(format!("{what}: 모르는 줄 단계 '{other}'")),
    })
}

fn row_to(r: &RowStep) -> Value {
    match r {
        RowStep::Filter { col, test, value } => op(
            "filter",
            vec![("col", col_to(col)), ("test", Value::str(test_name(*test))), ("value", Value::str(value))],
        ),
        RowStep::Dedupe { cols } => op("dedupe", vec![("cols", cols_to(cols))]),
        RowStep::Explode { col, sep } => op("explode", vec![("col", col_to(col)), ("sep", Value::str(sep))]),
        RowStep::Sort { col, desc } => op("sort", vec![("col", col_to(col)), ("desc", Value::Bool(*desc))]),
    }
}

fn list<'a>(v: Option<&'a Value>, key: &str) -> Result<&'a [Value], RecipeError> {
    match v {
        None => Ok(&[]),
        Some(Value::Arr(a)) => Ok(a),
        Some(_) => bad(format!("'{key}'는 목록 [...]이어야 해요")),
    }
}

impl Recipe {
    /// Read a recipe from a parsed JSON value. The version is checked first, so a recipe
    /// from a newer program is reported as [`RecipeError::Version`] whatever else it holds.
    pub fn from_value(v: &Value) -> Result<Recipe, RecipeError> {
        if v.as_obj().is_none() {
            return bad("레시피는 {...} 모양이어야 해요");
        }
        let version = match v.get("version") {
            Some(x) => match x.as_i64() {
                Some(n) => n,
                None => return bad("'version'은 정수여야 해요"),
            },
            None => return bad("'version'이 빠졌어요"),
        };
        if version != VERSION {
            return Err(RecipeError::Version(version));
        }
        object(v, &["version", "columns", "rows"], "레시피")?;
        let mut columns = Vec::new();
        match v.get("columns") {
            Some(Value::Arr(a)) => {
                for (i, c) in a.iter().enumerate() {
                    let what = format!("{}번째 출력 열", i + 1);
                    object(c, &["name", "steps"], &what)?;
                    let name = text(c, "name", &what)?;
                    let what = format!("{what} '{name}'");
                    let mut steps = Vec::new();
                    for (j, s) in list(c.get("steps"), "steps")?.iter().enumerate() {
                        steps.push(step_from(s, &format!("{what}의 {}번째 단계", j + 1))?);
                    }
                    columns.push(Column { name, steps });
                }
            }
            Some(_) => return bad("'columns'는 목록 [...]이어야 해요"),
            None => return bad("'columns'(출력 열 목록)가 빠졌어요"),
        }
        let mut rows = Vec::new();
        for (j, s) in list(v.get("rows"), "rows")?.iter().enumerate() {
            rows.push(row_from(s, &format!("{}번째 줄 단계", j + 1))?);
        }
        let r = Recipe { version, columns, rows };
        validate(&r)?;
        Ok(r)
    }

    /// Read a recipe from JSON text (a leading byte order mark is ignored).
    pub fn from_json(text: &str) -> Result<Recipe, RecipeError> {
        let v = json::parse(text.strip_prefix('\u{feff}').unwrap_or(text)).map_err(RecipeError::Format)?;
        Recipe::from_value(&v)
    }

    /// The recipe as a JSON value, in the canonical key order.
    pub fn to_value(&self) -> Value {
        Value::obj(vec![
            ("version", Value::Int(self.version)),
            (
                "columns",
                Value::Arr(
                    self.columns
                        .iter()
                        .map(|c| {
                            Value::obj(vec![
                                ("name", Value::str(&c.name)),
                                ("steps", Value::Arr(c.steps.iter().map(step_to).collect())),
                            ])
                        })
                        .collect(),
                ),
            ),
            ("rows", Value::Arr(self.rows.iter().map(row_to).collect())),
        ])
    }

    /// The recipe as compact JSON text. For any recipe `r` that [`validate`]s,
    /// `Recipe::from_json(&r.to_json()) == Ok(r)`.
    pub fn to_json(&self) -> String {
        self.to_value().to_string()
    }
}

/// Structural checks, also run by [`Recipe::from_json`] and [`run`](crate::run): a known
/// version; 1 to [`MAX_COLUMNS`] output columns with names that are present and distinct
/// (spaces around ignored); column numbers below [`MAX_COLUMNS`]; separators of `split`
/// and `explode` not empty; `join` and `dedupe` name at least one column; every `date`
/// input pattern has a year, month and day and the output pattern at least one field.
pub fn validate(r: &Recipe) -> Result<(), RecipeError> {
    if r.version != VERSION {
        return Err(RecipeError::Version(r.version));
    }
    if r.columns.is_empty() {
        return bad("출력 열이 하나도 없어요");
    }
    if r.columns.len() > MAX_COLUMNS {
        return bad(format!("출력 열이 너무 많아요({}개, 최대 {MAX_COLUMNS}개)", r.columns.len()));
    }
    let col_ok = |c: &ColRef, what: &str| match c {
        ColRef::Index(i) if *i >= MAX_COLUMNS => bad(format!("{what}: 열 번호 {i}가 너무 커요")),
        _ => Ok(()),
    };
    for (i, c) in r.columns.iter().enumerate() {
        let what = format!("{}번째 출력 열", i + 1);
        if c.name.trim().is_empty() {
            return bad(format!("{what}에 이름이 없어요"));
        }
        if r.columns[..i].iter().any(|d| d.name.trim() == c.name.trim()) {
            return bad(format!("출력 열 이름 '{}'이 두 번 나와요", c.name.trim()));
        }
        for (j, s) in c.steps.iter().enumerate() {
            let what = format!("{what} '{}'의 {}번째 단계", c.name, j + 1);
            match s {
                Step::Col(x) => col_ok(x, &what)?,
                Step::Join { cols, .. } => {
                    if cols.is_empty() {
                        return bad(format!("{what}(join): 이어 붙일 열이 없어요"));
                    }
                    for x in cols {
                        col_ok(x, &what)?;
                    }
                }
                Step::Split { sep, .. } if sep.is_empty() => {
                    return bad(format!("{what}(split): 구분자가 비어 있어요"));
                }
                Step::Date { from, to } => {
                    for p in from {
                        if !date_pattern_ok(p) {
                            return bad(format!(
                                "{what}(date): 입력 형식 '{p}'에 연(YYYY 또는 YY)·월(MM 또는 M)·일(DD 또는 D)이 다 있어야 해요"
                            ));
                        }
                    }
                    if !out_pattern_ok(to) {
                        return bad(format!("{what}(date): 출력 형식 '{to}'에 YYYY·MM·DD 같은 칸이 하나도 없어요"));
                    }
                }
                _ => {}
            }
        }
    }
    for (j, s) in r.rows.iter().enumerate() {
        let what = format!("{}번째 줄 단계", j + 1);
        match s {
            RowStep::Filter { col, .. } | RowStep::Sort { col, .. } => col_ok(col, &what)?,
            RowStep::Explode { col, sep } => {
                col_ok(col, &what)?;
                if sep.is_empty() {
                    return bad(format!("{what}(explode): 구분자가 비어 있어요"));
                }
            }
            RowStep::Dedupe { cols } => {
                if cols.is_empty() {
                    return bad(format!("{what}(dedupe): 비교할 열이 없어요"));
                }
                for x in cols {
                    col_ok(x, &what)?;
                }
            }
        }
    }
    Ok(())
}
