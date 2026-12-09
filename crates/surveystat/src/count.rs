//! Counts, statistics, cross tables, grid tables and free answers.
use crate::choices::{natural_cmp, split_check};
use crate::kind::{Kind, is_nothing};
use crate::math::{mean_var, sqrt};
use crate::question::{Question, ym};
use crate::table::Table;
use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// Counts of one question.
///
/// Shares are taken over `answered` (respondents who answered the
/// question); `missing` is counted apart. For a checkbox question `counts`
/// are respondents who chose each option ("응답자 기준" = count /
/// answered) and `mentions` all chosen options and typed answers together
/// ("응답 기준" = count / mentions).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Freq {
    /// Respondents who answered.
    pub answered: usize,
    /// Respondents who left it empty.
    pub missing: usize,
    /// Count per option (checkbox: respondents who chose it).
    pub counts: Vec<usize>,
    /// Answers not in the option list, with counts, most frequent first
    /// (checkbox: typed `기타` answers).
    pub other: Vec<(String, usize)>,
    /// Respondents with at least one answer outside the list.
    pub other_respondents: usize,
    /// Checkbox: chosen options and typed answers in all (the denominator
    /// of "응답 기준").
    pub mentions: usize,
}

fn rows_or_all<'a>(table: &Table, rows: Option<&'a [usize]>, all: &'a mut Vec<usize>) -> &'a [usize] {
    match rows {
        Some(r) => r,
        None => {
            *all = (0..table.rows.len()).collect();
            all
        }
    }
}

/// Count the answers of `q` (rows `rows`, or every row).
pub fn frequency(table: &Table, q: &Question, rows: Option<&[usize]>) -> Freq {
    let mut all = Vec::new();
    let rows = rows_or_all(table, rows, &mut all);
    let mut f = Freq { counts: vec![0; q.choices.len()], ..Freq::default() };
    let mut other: BTreeMap<String, usize> = BTreeMap::new();
    for &r in rows {
        let v = table.cell(r, q.column).trim();
        if v.is_empty() {
            f.missing += 1;
            continue;
        }
        f.answered += 1;
        match q.kind {
            Kind::Check => {
                let (chosen, rest) = split_check(v, &q.choices);
                for k in &chosen {
                    f.counts[*k] += 1;
                }
                f.mentions += chosen.len() + rest.len();
                f.other_respondents += usize::from(!rest.is_empty());
                for p in rest {
                    *other.entry(p).or_default() += 1;
                }
            }
            Kind::Date | Kind::Timestamp if !q.given => {
                match ym(v).and_then(|m| q.choices.iter().position(|c| *c == m)) {
                    Some(k) => f.counts[k] += 1,
                    None => {
                        f.other_respondents += 1;
                        *other.entry(v.to_string()).or_default() += 1;
                    }
                }
            }
            _ => match q.choice_of(v) {
                Some(k) => f.counts[k] += 1,
                None => {
                    f.other_respondents += 1;
                    *other.entry(v.to_string()).or_default() += 1;
                }
            },
        }
    }
    let mut o: Vec<(String, usize)> = other.into_iter().collect();
    o.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| natural_cmp(&a.0, &b.0)));
    f.other = o;
    f
}

/// Mean, standard deviation (n - 1), median, smallest and largest score.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    /// Scored answers.
    pub n: usize,
    /// Mean (the `f64` nearest the exact mean of the answers as written).
    pub mean: f64,
    /// Sample standard deviation (n - 1, as pandas `std`); `None` under 2 answers.
    pub sd: Option<f64>,
    /// Median (the mean of the middle two for an even count).
    pub median: f64,
    /// Smallest.
    pub min: f64,
    /// Largest.
    pub max: f64,
}

/// Statistics of the scores in `xs`.
pub fn describe(xs: &[f64]) -> Option<Stats> {
    if xs.is_empty() || xs.iter().any(|x| !x.is_finite()) {
        return None;
    }
    let n = xs.len();
    let (mean, var) = mean_var(xs);
    let sd = var.map(|v| sqrt(if v < 0.0 { 0.0 } else { v }));
    let mut s = xs.to_vec();
    s.sort_by(f64::total_cmp);
    let median = if n % 2 == 1 { s[n / 2] } else { (s[n / 2 - 1] + s[n / 2]) / 2.0 };
    Some(Stats { n, mean, sd, median, min: s[0], max: s[n - 1] })
}

/// Statistics of a scored question (rows `rows`, or every row).
pub fn stats(table: &Table, q: &Question, rows: Option<&[usize]>) -> Option<Stats> {
    if !q.scored() {
        return None;
    }
    let mut all = Vec::new();
    let rows = rows_or_all(table, rows, &mut all);
    let xs: Vec<f64> = rows.iter().filter_map(|&r| q.score(table.cell(r, q.column))).collect();
    describe(&xs)
}

/// Free answers: not empty and not a "nothing" answer ([`is_nothing`]), as
/// (row, text), in row order or longest first (ties in row order).
pub fn texts(table: &Table, q: &Question, longest_first: bool) -> Vec<(usize, String)> {
    let mut v: Vec<(usize, String)> = (0..table.rows.len())
        .map(|r| (r, table.cell(r, q.column).trim().to_string()))
        .filter(|(_, t)| !is_nothing(t))
        .collect();
    if longest_first {
        v.sort_by(|a, b| b.1.chars().count().cmp(&a.1.chars().count()).then(a.0.cmp(&b.0)));
    }
    v
}

/// A cross table: the options of a group question down, a target across.
#[derive(Clone, Debug, PartialEq)]
pub struct Cross {
    /// Group labels (the group question's options in order).
    pub groups: Vec<String>,
    /// Rows of each group (respondents who gave that group answer).
    pub members: Vec<Vec<usize>>,
    /// Per group: respondents of the group who answered the target (the
    /// denominator of the row shares).
    pub base: Vec<usize>,
    /// Count per group and target option (checkbox: chose it).
    pub counts: Vec<Vec<usize>>,
    /// Mean score per group (scored targets).
    pub means: Vec<Option<Stats>>,
}

/// The rows of each option of a group question. Respondents whose group
/// answer is empty or outside its option list are left out (pandas
/// `crosstab` drops them too); a checkbox group puts a respondent in every
/// group they chose.
pub fn group_rows(table: &Table, group: &Question) -> Vec<Vec<usize>> {
    let mut members = vec![Vec::new(); group.choices.len()];
    for r in 0..table.rows.len() {
        let v = table.cell(r, group.column);
        match group.kind {
            Kind::Check => {
                for k in split_check(v, &group.choices).0 {
                    members[k].push(r);
                }
            }
            Kind::Date | Kind::Timestamp if !group.given => {
                if let Some(k) = ym(v).and_then(|m| group.choices.iter().position(|c| *c == m)) {
                    members[k].push(r);
                }
            }
            _ => {
                if let Some(k) = group.choice_of(v) {
                    members[k].push(r);
                }
            }
        }
    }
    members
}

/// Cross `target` by `group`.
pub fn crosstab(table: &Table, group: &Question, target: &Question) -> Cross {
    let members = group_rows(table, group);
    let mut base = Vec::new();
    let mut counts = Vec::new();
    let mut means = Vec::new();
    for m in &members {
        let f = frequency(table, target, Some(m));
        base.push(f.answered);
        counts.push(f.counts);
        means.push(stats(table, target, Some(m)));
    }
    Cross { groups: group.choices.clone(), members, base, counts, means }
}

/// The rows of one grid question (`질문 [행]` columns of one stem) as one
/// table: a line per row, the shared options across.
#[derive(Clone, Debug, PartialEq)]
pub struct GridTable {
    /// The question (`질문`).
    pub stem: String,
    /// Indices into the question list, one per grid row.
    pub members: Vec<usize>,
    /// Row names (`행`).
    pub rows: Vec<String>,
    /// The shared options.
    pub choices: Vec<String>,
    /// Counts per grid row.
    pub freq: Vec<Freq>,
    /// Statistics per grid row (scored options).
    pub stats: Vec<Option<Stats>>,
}

/// Group the grid questions of `qs` by stem, in column order, and count
/// each row as a question of its own.
pub fn grid_tables(table: &Table, qs: &[Question]) -> Vec<GridTable> {
    let mut out: Vec<GridTable> = Vec::new();
    for (i, q) in qs.iter().enumerate() {
        let Some((stem, row)) = q.grid.as_ref().filter(|_| q.kind == Kind::Grid) else { continue };
        let at = match out.iter().position(|g| g.stem == *stem) {
            Some(at) => at,
            None => {
                out.push(GridTable {
                    stem: stem.clone(),
                    members: Vec::new(),
                    rows: Vec::new(),
                    choices: q.choices.clone(),
                    freq: Vec::new(),
                    stats: Vec::new(),
                });
                out.len() - 1
            }
        };
        let g = &mut out[at];
        g.members.push(i);
        g.rows.push(row.clone());
        g.freq.push(frequency(table, q, None));
        g.stats.push(stats(table, q, None));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_match_pandas_conventions() {
        let st = describe(&[1.0, 2.0, 3.0, 4.0]).unwrap();
        assert_eq!(st.mean, 2.5);
        assert_eq!(st.median, 2.5);
        assert!((st.sd.unwrap() - 1.2909944487358056).abs() < 1e-12);
        assert_eq!(describe(&[3.0]).unwrap().sd, None);
        assert_eq!(describe(&[]), None);
    }
}
