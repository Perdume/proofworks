//! Running a recipe on a table.

use crate::norm::{date, header_key, number, phone, zip5};
use crate::recipe::validate;
use crate::{ColRef, Recipe, RecipeError, RowStep, Step, Table, Test, Warning};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::cmp::Ordering;

/// Every source column a recipe reads, in first-use order (row steps first).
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

/// The column `c` names in `header` (data rows `width` wide): exact name, then the name
/// with spaces around ignored, then [`header_key`] (white space and decomposed Hangul).
fn resolve(c: &ColRef, header: &[String], keys: &[String], width: usize) -> Option<usize> {
    match c {
        ColRef::Index(i) => (*i < width).then_some(*i),
        ColRef::Name(n) => {
            header.iter().position(|h| h == n).or_else(|| header.iter().position(|h| h.trim() == n.trim())).or_else(
                || {
                    let k = header_key(n);
                    keys.iter().position(|h| *h == k)
                },
            )
        }
    }
}

fn label(c: &ColRef) -> String {
    match c {
        ColRef::Name(n) => n.clone(),
        ColRef::Index(i) => format!("#{}", i + 1),
    }
}

fn cell(row: &[String], i: usize) -> &str {
    row.get(i).map(String::as_str).unwrap_or("")
}

/// The number a sort compares, if the cell is one ([`number`]).
fn sort_number(v: &str) -> Option<f64> {
    number(v).and_then(|n| n.parse::<f64>().ok())
}

fn sort_rows(rows: Vec<Vec<String>>, i: usize, desc: bool) -> Vec<Vec<String>> {
    let keys: Vec<&str> = rows.iter().map(|r| cell(r, i).trim()).collect();
    let nums: Option<Vec<Option<f64>>> =
        keys.iter().map(|k| if k.is_empty() { Some(None) } else { sort_number(k).map(Some) }).collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    let cmp = |a: usize, b: usize| -> Ordering {
        match &nums {
            // empty first, then by value; total_cmp keeps the order total
            Some(n) => match (n[a], n[b]) {
                (None, None) => Ordering::Equal,
                (None, Some(_)) => Ordering::Less,
                (Some(_), None) => Ordering::Greater,
                (Some(x), Some(y)) => x.total_cmp(&y),
            },
            None => keys[a].cmp(keys[b]),
        }
    };
    // sort_by is stable: equal keys keep their order in both directions
    if desc {
        order.sort_by(|&a, &b| cmp(b, a));
    } else {
        order.sort_by(|&a, &b| cmp(a, b));
    }
    let mut taken: Vec<Option<Vec<String>>> = rows.into_iter().map(Some).collect();
    order.into_iter().filter_map(|k| taken[k].take()).collect()
}

fn explode(rows: Vec<Vec<String>>, i: usize, sep: &str) -> Vec<Vec<String>> {
    let mut out = Vec::with_capacity(rows.len());
    for mut r in rows {
        let parts: Vec<String> =
            cell(&r, i).split(sep).map(str::trim).filter(|p| !p.is_empty()).map(String::from).collect();
        match parts.len() {
            0 => out.push(r),
            1 => {
                if i < r.len() {
                    r[i] = parts.into_iter().next().unwrap_or_default();
                }
                out.push(r);
            }
            _ => {
                if r.len() <= i {
                    r.resize(i + 1, String::new());
                }
                let last = parts.len() - 1;
                for (k, p) in parts.into_iter().enumerate() {
                    if k == last {
                        r[i] = p;
                        out.push(r);
                        break;
                    }
                    let mut c = r.clone();
                    c[i] = p;
                    out.push(c);
                }
            }
        }
    }
    out
}

fn apply(
    s: &Step,
    v: String,
    row: &[String],
    idx: &dyn Fn(&ColRef) -> usize,
) -> Result<String, (String, &'static str)> {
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
            match usize::try_from(k).ok().and_then(|k| parts.get(k)) {
                Some(p) => String::from(p.trim()),
                None => String::new(),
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
                v
            } else {
                v.replace(find.as_str(), with)
            }
        }
        Step::Trim => String::from(v.trim()),
        Step::Upper => v.to_uppercase(),
        Step::Lower => v.to_lowercase(),
        Step::Phone(st) => match phone(&v, *st) {
            Some(x) => x,
            None => return Err((v, "phone")),
        },
        Step::Zip5 => match zip5(&v) {
            Some(x) => x,
            None => return Err((v, "zip5")),
        },
        Step::Date { from, to } => match date(&v, from, to) {
            Some(x) => x,
            None => return Err((v, "date")),
        },
        Step::Number => match number(&v) {
            Some(x) => x,
            None => return Err((v, "number")),
        },
        Step::IfEmpty(x) => {
            if v.trim().is_empty() {
                x.clone()
            } else {
                v
            }
        }
        Step::Lookup { map, default } => match map.iter().find(|(k, _)| k == v.trim()) {
            Some((_, x)) => x.clone(),
            None => match default {
                Some(d) => d.clone(),
                None => v,
            },
        },
    })
}

/// Run `recipe` on `table`: the row steps in order, then every output column for every
/// remaining row.
///
/// The table must have every column the recipe reads ([`sources`]); otherwise nothing
/// runs and [`RecipeError::MissingColumns`] lists them all. A value that `phone`, `zip5`,
/// `date` or `number` cannot normalize is kept as it was (the next steps see it
/// unchanged) and reported as a [`Warning`]. The result depends only on the recipe and
/// the table: same input, same output.
pub fn run(recipe: &Recipe, table: &Table) -> Result<(Table, Vec<Warning>), RecipeError> {
    validate(recipe)?;
    let width = table.rows.iter().map(Vec::len).max().unwrap_or(0).max(table.header.len());
    let keys: Vec<String> = table.header.iter().map(|h| header_key(h)).collect();
    let srcs = sources(recipe);
    let resolved: Vec<Option<usize>> = srcs.iter().map(|c| resolve(c, &table.header, &keys, width)).collect();
    let missing: Vec<String> = srcs.iter().zip(&resolved).filter(|(_, r)| r.is_none()).map(|(c, _)| label(c)).collect();
    if !missing.is_empty() {
        return Err(RecipeError::MissingColumns(missing));
    }
    let at: BTreeMap<&ColRef, usize> = srcs.iter().zip(&resolved).filter_map(|(c, r)| Some((c, (*r)?))).collect();
    let idx = |c: &ColRef| at.get(c).copied().unwrap_or(usize::MAX);
    let mut rows: Vec<Vec<String>> = table.rows.clone();
    for s in &recipe.rows {
        match s {
            RowStep::Filter { col, test, value } => {
                let i = idx(col);
                let want = value.trim();
                rows.retain(|r| {
                    let v = cell(r, i).trim();
                    match test {
                        Test::Eq => v == want,
                        Test::Ne => v != want,
                        Test::Contains => v.contains(want),
                        Test::NotContains => !v.contains(want),
                        Test::Empty => v.is_empty(),
                        Test::NotEmpty => !v.is_empty(),
                    }
                });
            }
            RowStep::Dedupe { cols } => {
                let is: Vec<usize> = cols.iter().map(idx).collect();
                let mut seen: BTreeSet<Vec<String>> = BTreeSet::new();
                rows.retain(|r| seen.insert(is.iter().map(|&i| String::from(cell(r, i).trim())).collect()));
            }
            RowStep::Explode { col, sep } => rows = explode(rows, idx(col), sep),
            RowStep::Sort { col, desc } => rows = sort_rows(rows, idx(col), *desc),
        }
    }
    let mut warnings = Vec::new();
    let mut out = Vec::with_capacity(rows.len());
    for (ri, r) in rows.iter().enumerate() {
        let mut o = Vec::with_capacity(recipe.columns.len());
        for (ci, c) in recipe.columns.iter().enumerate() {
            let mut v = String::new();
            for s in &c.steps {
                v = match apply(s, v, r, &idx) {
                    Ok(x) => x,
                    Err((kept, why)) => {
                        warnings.push(Warning { row: ri, col: ci, why });
                        kept
                    }
                };
            }
            o.push(v);
        }
        out.push(o);
    }
    Ok((Table { header: recipe.columns.iter().map(|c| c.name.clone()).collect(), rows: out }, warnings))
}
