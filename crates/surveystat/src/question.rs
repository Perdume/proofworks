//! Columns as questions: kind, options in order, scores.
use crate::choices::{learn_choices, natural_cmp};
use crate::kind::{Guess, Kind, SCALES, grid_parts, infer, is_int, number, parse_when, scale_cue, scale_of, squash};
use crate::table::Table;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

/// What the user set for a column (all optional).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ColumnOptions {
    /// Kind forced.
    pub kind: Option<Kind>,
    /// Option list (pasted from the form editor), in order.
    pub choices: Option<Vec<String>>,
    /// Scale labels, highest score first (`매우 그렇다 … 전혀 그렇지 않다` → n…1).
    pub scale: Option<Vec<String>>,
    /// Score the scale the other way (1…n).
    pub reverse: bool,
}

/// A column as a question: its kind, options in order and scores.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// Column index.
    pub column: usize,
    /// Title.
    pub title: String,
    /// Kind used.
    pub kind: Kind,
    /// What [`infer`] said.
    pub guess: Guess,
    /// The kind was set by the user.
    pub forced: bool,
    /// `질문 [행]` parts, for grids.
    pub grid: Option<(String, String)>,
    /// Options in order (counted kinds; a date question counts months).
    pub choices: Vec<String>,
    /// The options came from the user.
    pub given: bool,
    /// Learned checkbox options to check (joined by the follow rule only).
    pub unsure: Vec<String>,
    /// Score per option (scales); `None` for options without a score.
    pub scores: Vec<Option<f64>>,
}

impl Question {
    /// Has a mean (scales, numbers, scored grid rows).
    pub fn scored(&self) -> bool {
        self.kind == Kind::Number || self.scores.iter().any(Option::is_some)
    }

    /// Index of the option an answer is (squashed comparison for scales).
    pub fn choice_of(&self, v: &str) -> Option<usize> {
        let v = v.trim();
        if let Some(i) = self.choices.iter().position(|c| c == v) {
            return Some(i);
        }
        if matches!(self.kind, Kind::Likert | Kind::Grid | Kind::Scale) {
            let s = squash(v);
            return self.choices.iter().position(|c| squash(c) == s);
        }
        None
    }

    /// The score of an answer.
    pub fn score(&self, v: &str) -> Option<f64> {
        match self.kind {
            Kind::Number => number(v),
            _ => self.choice_of(v).and_then(|i| self.scores.get(i).copied().flatten()),
        }
    }
}

fn scored_labels(labels: Vec<String>, reverse: bool) -> (Vec<String>, Vec<Option<f64>>) {
    let n = labels.len();
    let scores = (0..n).map(|i| Some(if reverse { (i + 1) as f64 } else { (n - i) as f64 })).collect();
    (labels, scores)
}

fn distinct_sorted(vals: &[&str]) -> Vec<String> {
    let mut d: Vec<String> = vals.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).map(str::to_string).collect();
    d.sort_by(|a, b| natural_cmp(a, b));
    d.dedup();
    d
}

/// `2026-03` for a date answer (dates are counted by month).
pub(crate) fn ym(v: &str) -> Option<String> {
    parse_when(v).map(|((y, m, _), _)| format!("{y:04}-{m:02}"))
}

/// Build the questions of a table (one per column; `opts[c]` for column
/// `c`, missing entries mean nothing set). Grid rows of the same stem share
/// one option list (the union of their answers) and scale.
pub fn questions(table: &Table, opts: &[ColumnOptions]) -> Vec<Question> {
    let none = ColumnOptions::default();
    let mut qs: Vec<Question> = Vec::new();
    for c in 0..table.header.len() {
        let o = opts.get(c).unwrap_or(&none);
        let vals = table.column(c);
        let guess = infer(&table.header[c], &vals);
        let kind = o.kind.unwrap_or(guess.kind);
        let filled: Vec<&str> = vals.iter().map(|v| v.trim()).filter(|v| !v.is_empty()).collect();
        let mut q = Question {
            column: c,
            title: table.header[c].trim().to_string(),
            kind,
            guess,
            forced: o.kind.is_some(),
            grid: grid_parts(&table.header[c]),
            choices: Vec::new(),
            given: false,
            unsure: Vec::new(),
            scores: Vec::new(),
        };
        let clean = |l: &Vec<String>| -> Vec<String> {
            let mut out: Vec<String> = Vec::new();
            for x in l.iter().map(|x| x.trim()).filter(|x| !x.is_empty()) {
                if !out.iter().any(|y| y == x) {
                    out.push(x.to_string());
                }
            }
            out
        };
        if let Some(list) = o.scale.as_ref().map(clean).filter(|l| !l.is_empty()) {
            let (c, s) = scored_labels(list, o.reverse);
            q.choices = c;
            q.scores = s;
            q.given = true;
        } else if let Some(list) = o.choices.as_ref().map(clean).filter(|l| !l.is_empty()) {
            q.choices = list;
            q.given = true;
        }
        if !q.given {
            match kind {
                Kind::Check => {
                    let (c, u) = learn_choices(&filled);
                    q.choices = c;
                    q.unsure = u;
                }
                Kind::Likert | Kind::Grid => {
                    if let Some(s) = scale_of(filled.iter().copied()) {
                        let (c, s) = scored_labels(SCALES[s].iter().map(|x| x.to_string()).collect(), o.reverse);
                        q.choices = c;
                        q.scores = s;
                    } else {
                        q.choices = distinct_sorted(&filled);
                    }
                }
                Kind::Scale => {
                    let nums: Vec<i64> = filled.iter().filter_map(|x| x.trim().parse().ok()).collect();
                    let lo = nums.iter().copied().min().unwrap_or(1).min(1);
                    let cue = scale_cue(&q.title).filter(|&t| t > 0).map(i64::from);
                    let hi = nums.iter().copied().max().unwrap_or(5);
                    let top = cue
                        .unwrap_or(if hi <= 5 {
                            5
                        } else if hi <= 7 {
                            7
                        } else {
                            10
                        })
                        .max(hi);
                    if top - lo <= 20 {
                        q.choices = (lo..=top).map(|n| n.to_string()).collect();
                        q.scores = (lo..=top)
                            .map(|n| Some(if o.reverse { (top + lo - n) as f64 } else { n as f64 }))
                            .collect();
                    } else {
                        q.choices = distinct_sorted(&filled);
                        q.scores = q.choices.iter().map(|c| number(c)).collect();
                    }
                }
                Kind::Single => {
                    let all = distinct_sorted(&filled);
                    if all.len() > 12 && !q.forced {
                        // inferred with typed "기타" answers: options are the repeated values
                        let mut n: BTreeMap<&str, usize> = BTreeMap::new();
                        for v in &filled {
                            *n.entry(v).or_default() += 1;
                        }
                        q.choices = all.into_iter().filter(|c| n.get(c.as_str()).copied().unwrap_or(0) >= 2).collect();
                    } else {
                        q.choices = all;
                    }
                }
                Kind::Date | Kind::Timestamp => {
                    let mut months: Vec<String> = filled.iter().filter_map(|v| ym(v)).collect();
                    months.sort();
                    months.dedup();
                    q.choices = months;
                }
                Kind::Number | Kind::Text => {}
            }
        } else if q.scores.is_empty() && matches!(kind, Kind::Likert | Kind::Grid) {
            // a pasted list for a scale is the scale, highest first
            let (c, s) = scored_labels(q.choices.clone(), o.reverse);
            q.choices = c;
            q.scores = s;
        } else if q.scores.is_empty() && kind == Kind::Scale {
            q.scores = q.choices.iter().map(|c| number(c)).collect();
            if o.reverse {
                let nums: Vec<f64> = q.scores.iter().flatten().copied().collect();
                if let (Some(lo), Some(hi)) =
                    (nums.iter().copied().reduce(f64::min), nums.iter().copied().reduce(f64::max))
                {
                    q.scores = q.scores.iter().map(|s| s.map(|x| hi + lo - x)).collect();
                }
            }
        }
        qs.push(q);
    }
    // grid rows of one stem share the option list and scores
    let mut stems: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (i, q) in qs.iter().enumerate() {
        if q.kind == Kind::Grid {
            if let Some((stem, _)) = &q.grid {
                stems.entry(stem.clone()).or_default().push(i);
            }
        }
    }
    for members in stems.values() {
        if members.iter().any(|&i| qs[i].given) {
            let src = members.iter().copied().find(|&i| qs[i].given).unwrap_or(members[0]);
            let (c, s) = (qs[src].choices.clone(), qs[src].scores.clone());
            for &i in members {
                qs[i].choices = c.clone();
                qs[i].scores = s.clone();
            }
            continue;
        }
        let all: Vec<&str> =
            members.iter().flat_map(|&i| table.column(qs[i].column)).map(str::trim).filter(|v| !v.is_empty()).collect();
        let reverse = members.iter().any(|&i| opts.get(qs[i].column).is_some_and(|o| o.reverse));
        let (c, s) = match scale_of(all.iter().copied()) {
            Some(k) => scored_labels(SCALES[k].iter().map(|x| x.to_string()).collect(), reverse),
            None => {
                let c = distinct_sorted(&all);
                let s = if c.iter().all(|x| is_int(x)) {
                    c.iter().map(|x| number(x)).collect()
                } else {
                    vec![None; c.len()]
                };
                (c, s)
            }
        };
        for &i in members {
            qs[i].choices = c.clone();
            qs[i].scores = s.clone();
        }
    }
    qs
}
