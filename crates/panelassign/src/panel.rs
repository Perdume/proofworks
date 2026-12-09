//! Panel assignment (위원 배정): every applicant (or piece of work) gets `per` different
//! reviewers. A reviewer is excluded (제척) from an applicant of the same organisation, or
//! when the pair is listed in the conflict table. Each reviewer takes at most a quota
//! (정원; blank means "even": the seats left shared out). A reviewer's fit for an applicant
//! is a score 0..3: 3 when the applicant's field is the reviewer's first field, 2 when it is
//! another of the reviewer's fields, 1 when a reviewer field is a neighbour of it (the user's
//! neighbour table), else 0.
//!
//! The policy, most important first: fewest empty seats → fewest score-0 assignments →
//! largest score total → loads as even as they can be. [`crate::alloc`] solves it as one
//! minimum-cost flow with those layers as digits, and returns the potentials that prove it.

#![allow(clippy::needless_range_loop)] // parallel tables (applicants × reviewers) read clearer by index

use crate::alloc::{self, Cost, Instance, Solution};
use crate::json::{Json, push_str};
use crate::table::{cell, count, heading, norm};

/// What decides among assignments with no empty seat difference.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Policy {
    /// Fewest score-0 assignments, then the largest score total (기본).
    #[default]
    FitFirst,
    /// The largest score total only.
    ScoreOnly,
}

/// The user's input: four tables of cell text and the rules.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    /// Applicants: 번호, 소속, 분야 (and optionally 이름).
    pub applicants: Vec<Vec<String>>,
    /// Reviewers: 이름, 소속, 분야 1..3, 정원.
    pub reviewers: Vec<Vec<String>>,
    /// Conflicts (제척): applicant number + reviewer name per row.
    pub conflicts: Vec<Vec<String>>,
    /// Neighbouring fields: a field, then its neighbours, per row.
    pub neighbors: Vec<Vec<String>>,
    /// Reviewers per applicant.
    pub per: u32,
    /// Exclude reviewers of the applicant's own organisation.
    pub same_org: bool,
    /// Policy.
    pub policy: Policy,
}

/// One applicant.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Applicant {
    /// Number (or name when there is no number column).
    pub id: String,
    /// Name, if a separate column holds it.
    pub name: String,
    /// Organisation.
    pub org: String,
    /// Field.
    pub field: String,
    /// Row in the table (1-based, as the spreadsheet shows it).
    pub row: usize,
}

/// One reviewer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reviewer {
    /// Name.
    pub name: String,
    /// Organisation.
    pub org: String,
    /// Fields, first = main field.
    pub fields: Vec<String>,
    /// Quota given in the table.
    pub quota: Option<u32>,
    /// Row in the table (1-based).
    pub row: usize,
}

/// Why a reviewer may not review an applicant (bits).
pub const SAME_ORG: u8 = 1;
/// Listed in the conflict table.
pub const DECLARED: u8 = 2;

/// Which column holds what, for the page to show.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Columns {
    /// The first row was headings.
    pub header: bool,
    /// (role, column index, heading text or "").
    pub found: Vec<(&'static str, usize, String)>,
}

/// The problem as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Problem {
    /// Applicants in table order.
    pub applicants: Vec<Applicant>,
    /// Reviewers in table order.
    pub reviewers: Vec<Reviewer>,
    /// Effective quota of each reviewer.
    pub caps: Vec<u32>,
    /// Reviewers whose quota was blank (shared out evenly).
    pub auto_caps: usize,
    /// `excluded[i][j]`: [`SAME_ORG`] | [`DECLARED`] bits.
    pub excluded: Vec<Vec<u8>>,
    /// `score[i][j]`: 0..=3.
    pub score: Vec<Vec<u8>>,
    /// Fields are compared (both tables have them).
    pub fields_used: bool,
    /// Reviewers per applicant.
    pub per: u32,
    /// Policy.
    pub policy: Policy,
    /// Notes for the user (rows skipped, names not found, ...).
    pub notes: Vec<String>,
    /// Columns found in the applicant, reviewer and conflict tables.
    pub columns: [Columns; 3],
    /// Conflict rows used.
    pub declared_pairs: usize,
    /// Neighbour pairs used.
    pub neighbor_pairs: usize,
}

const MAX_APPLICANTS: usize = 10_000;
const MAX_REVIEWERS: usize = 1_000;
const MAX_PER: u32 = 20;

fn role_of(h: &str, roles: &[(&'static str, &[&str])]) -> Option<&'static str> {
    let h = heading(h);
    if h.is_empty() {
        return None;
    }
    roles.iter().find(|(_, ws)| ws.iter().any(|w| h.contains(w))).map(|(r, _)| *r)
}

const APPLICANT_ROLES: &[(&str, &[&str])] = &[
    ("name", &["이름", "성명", "지원자명", "학생명", "name"]),
    ("org", &["소속", "학교", "기관", "출신", "회사", "부서", "학과", "org"]),
    ("field", &["분야", "전공", "과목", "영역", "교과", "주제", "field"]),
    ("id", &["번호", "지원자", "작품", "논문", "과제", "코드", "id", "no"]),
];

const REVIEWER_ROLES: &[(&str, &[&str])] = &[
    ("cap", &["정원", "최대", "부담", "맡을", "배정수", "건수", "한도", "인원", "cap"]),
    ("org", &["소속", "학교", "기관", "회사", "부서", "학과", "org"]),
    ("field", &["분야", "전공", "과목", "영역", "교과", "주제", "field"]),
    ("name", &["이름", "성명", "위원", "심사", "면접관", "name"]),
];

fn find_columns(rows: &[Vec<String>], roles: &[(&'static str, &[&str])], multi: &str) -> Columns {
    let mut c = Columns::default();
    let Some(first) = rows.first() else { return c };
    let mut found: Vec<(&'static str, usize, String)> = Vec::new();
    for (k, h) in first.iter().enumerate() {
        if let Some(r) = role_of(h, roles) {
            if r == multi || !found.iter().any(|f| f.0 == r) {
                found.push((r, k, h.clone()));
            }
        }
    }
    // a heading row holds headings, not numbers
    let numeric = first.iter().filter(|x| count(x).is_some()).count();
    if !found.is_empty() && numeric * 2 < first.len().max(1) {
        c.header = true;
        c.found = found;
    }
    c
}

fn col(c: &Columns, role: &str) -> Option<usize> {
    c.found.iter().find(|f| f.0 == role).map(|f| f.1)
}

/// Field list in one cell: `국어, 문학` / `국어/문학` / `국어·문학`.
fn split_fields(s: &str) -> Vec<String> {
    s.split([',', '/', '·', ';', '|', '\n']).map(norm).filter(|x| !x.is_empty()).collect()
}

/// Read the four tables and the rules into a [`Problem`].
pub fn read(input: &Input) -> Result<Problem, String> {
    let mut p = Problem { per: input.per, policy: input.policy, ..Problem::default() };
    if input.per == 0 || input.per > MAX_PER {
        return Err(format!("지원자마다 위원 수는 1~{MAX_PER}명이어야 해요"));
    }
    // applicants
    let mut ac = find_columns(&input.applicants, APPLICANT_ROLES, "");
    if !ac.header {
        let w = input.applicants.iter().map(Vec::len).max().unwrap_or(0);
        let roles: &[&'static str] = match w {
            0 | 1 => &["id"],
            2 => &["id", "field"],
            _ => &["id", "org", "field"],
        };
        ac.found = roles.iter().enumerate().map(|(k, r)| (*r, k, String::new())).collect();
    }
    let (aid, aname, aorg, afield) = (col(&ac, "id"), col(&ac, "name"), col(&ac, "org"), col(&ac, "field"));
    let skip = usize::from(ac.header);
    for (r, row) in input.applicants.iter().enumerate().skip(skip) {
        let name = norm(cell(row, aname));
        let mut id = norm(cell(row, aid));
        if id.is_empty() {
            id = name.clone();
        }
        if id.is_empty() {
            if row.iter().all(|x| x.trim().is_empty()) {
                continue;
            }
            id = format!("{}번째", p.applicants.len() + 1);
        }
        p.applicants.push(Applicant { id, name, org: norm(cell(row, aorg)), field: norm(cell(row, afield)), row: r + 1 });
    }
    if p.applicants.is_empty() {
        return Err("지원자 명단이 비어 있어요".into());
    }
    if p.applicants.len() > MAX_APPLICANTS {
        return Err(format!("지원자는 {MAX_APPLICANTS}명까지 배정할 수 있어요"));
    }
    // reviewers
    let mut rc = find_columns(&input.reviewers, REVIEWER_ROLES, "field");
    if !rc.header {
        let w = input.reviewers.iter().map(Vec::len).max().unwrap_or(0);
        let mut f = vec![("name", 0, String::new())];
        if w >= 2 {
            f.push(("org", 1, String::new()));
        }
        // a last column of whole numbers (or blanks) is the quota
        let last_is_cap = w >= 3 && input.reviewers.iter().all(|r| r.get(w - 1).is_none_or(|x| x.trim().is_empty() || count(x).is_some()));
        let fields_end = if last_is_cap { w - 1 } else { w };
        for k in 2..fields_end {
            f.push(("field", k, String::new()));
        }
        if last_is_cap {
            f.push(("cap", w - 1, String::new()));
        }
        rc.found = f;
    }
    let (rname, rorg, rcap) = (col(&rc, "name"), col(&rc, "org"), col(&rc, "cap"));
    let rfields: Vec<usize> = rc.found.iter().filter(|f| f.0 == "field").map(|f| f.1).collect();
    let skip = usize::from(rc.header);
    for (r, row) in input.reviewers.iter().enumerate().skip(skip) {
        let name = norm(cell(row, rname));
        if name.is_empty() {
            if row.iter().any(|x| !x.trim().is_empty()) {
                p.notes.push(format!("위원 명단 {}번째 줄에 이름이 없어 뺐어요", r + 1));
            }
            continue;
        }
        let mut fields: Vec<String> = Vec::new();
        for &k in &rfields {
            for f in split_fields(cell(row, Some(k))) {
                if !fields.contains(&f) {
                    fields.push(f);
                }
            }
        }
        let qt = cell(row, rcap).trim();
        let quota = if qt.is_empty() {
            None
        } else {
            match count(qt) {
                Some(q) => Some(q),
                None => {
                    p.notes.push(format!("위원 '{name}'의 정원 '{qt}'을 숫자로 읽지 못해 빈칸(고르게)으로 했어요"));
                    None
                }
            }
        };
        p.reviewers.push(Reviewer { name, org: norm(cell(row, rorg)), fields, quota, row: r + 1 });
    }
    if p.reviewers.is_empty() {
        return Err("위원 명단이 비어 있어요".into());
    }
    if p.reviewers.len() > MAX_REVIEWERS {
        return Err(format!("위원은 {MAX_REVIEWERS}명까지 넣을 수 있어요"));
    }
    if (input.per as usize) > p.reviewers.len() {
        p.notes.push(format!("위원이 {}명뿐이라 지원자마다 {}명을 다 채울 수 없어요", p.reviewers.len(), input.per));
    }
    for (what, list) in [("지원자 번호", p.applicants.iter().map(|a| a.id.clone()).collect::<Vec<_>>()), ("위원 이름", p.reviewers.iter().map(|r| r.name.clone()).collect())] {
        let mut sorted = list.clone();
        sorted.sort();
        let dup: Vec<&String> = sorted.windows(2).filter(|w| w[0] == w[1]).map(|w| &w[0]).collect();
        if let Some(d) = dup.first() {
            p.notes.push(format!("같은 {what} '{d}'이(가) 두 번 이상 나와요. 제척 목록은 그 모두에 적용해요"));
        }
    }
    // quotas: blank ones share what is left evenly
    let (n, m) = (p.applicants.len(), p.reviewers.len());
    let seats = n as u64 * input.per as u64;
    let given: u64 = p.reviewers.iter().filter_map(|r| r.quota).map(u64::from).sum();
    p.auto_caps = p.reviewers.iter().filter(|r| r.quota.is_none()).count();
    let share = if p.auto_caps > 0 { seats.saturating_sub(given).div_ceil(p.auto_caps as u64) } else { 0 };
    p.caps = p.reviewers.iter().map(|r| r.quota.unwrap_or(share.min(u32::MAX as u64) as u32).min(n as u32)).collect();
    let total: u64 = p.caps.iter().map(|&c| c as u64).sum();
    if total < seats {
        p.notes.push(format!("위원 정원을 모두 더해도 {total}자리로, 필요한 {seats}자리보다 적어요"));
    }
    // exclusions
    p.excluded = vec![vec![0u8; m]; n];
    if input.same_org {
        for i in 0..n {
            if p.applicants[i].org.is_empty() {
                continue;
            }
            for j in 0..m {
                if p.reviewers[j].org == p.applicants[i].org {
                    p.excluded[i][j] |= SAME_ORG;
                }
            }
        }
    }
    let mut cc = Columns::default();
    read_conflicts(&mut p, &input.conflicts, &mut cc);
    // scores
    let has_afield = p.applicants.iter().any(|a| !a.field.is_empty());
    let has_rfield = p.reviewers.iter().any(|r| !r.fields.is_empty());
    p.fields_used = has_afield && has_rfield;
    if has_afield != has_rfield {
        p.notes.push(if has_afield { "위원 명단에 분야가 없어 분야 맞춤 없이 배정해요".into() } else { "지원자 명단에 분야가 없어 분야 맞춤 없이 배정해요".into() });
    }
    let near = read_neighbors(&mut p, &input.neighbors);
    p.score = vec![vec![0u8; m]; n];
    if p.fields_used {
        for i in 0..n {
            let f = &p.applicants[i].field;
            if f.is_empty() {
                continue;
            }
            for j in 0..m {
                let rf = &p.reviewers[j].fields;
                p.score[i][j] = if rf.first() == Some(f) {
                    3
                } else if rf.contains(f) {
                    2
                } else if rf.iter().any(|g| near.iter().any(|(a, b)| (a == f && b == g) || (a == g && b == f))) {
                    1
                } else {
                    0
                };
            }
        }
        let known: Vec<&String> = p.reviewers.iter().flat_map(|r| r.fields.iter()).collect();
        let mut unmatched: Vec<&str> = p.applicants.iter().map(|a| a.field.as_str()).filter(|f| !f.is_empty() && !known.iter().any(|k| k.as_str() == *f)).collect();
        unmatched.sort();
        unmatched.dedup();
        if !unmatched.is_empty() {
            let more = if unmatched.len() > 5 { format!(" 외 {}개", unmatched.len() - 5) } else { String::new() };
            p.notes.push(format!("위원 분야에 없는 지원 분야: {}{more}", unmatched.iter().take(5).copied().collect::<Vec<_>>().join(", ")));
        }
    }
    p.columns = [ac, rc, cc];
    Ok(p)
}

fn read_conflicts(p: &mut Problem, rows: &[Vec<String>], cc: &mut Columns) {
    if rows.is_empty() {
        return;
    }
    let ids: Vec<String> = p.applicants.iter().map(|a| a.id.clone()).collect();
    let names: Vec<String> = p.applicants.iter().map(|a| a.name.clone()).collect();
    let rnames: Vec<String> = p.reviewers.iter().map(|r| r.name.clone()).collect();
    let hits = |c: usize, list: &[String]| rows.iter().filter(|r| list.contains(&norm(cell(r, Some(c))))).count();
    // which column holds applicants and which reviewers: the one the names match
    let w = rows.iter().map(Vec::len).max().unwrap_or(0);
    let mut best = (0usize, 0usize, 1usize);
    for a in 0..w {
        for b in 0..w {
            if a == b {
                continue;
            }
            let s = hits(a, &ids).max(hits(a, &names)) + hits(b, &rnames);
            if s > best.0 {
                best = (s, a, b);
            }
        }
    }
    let (ac, rc) = if best.0 == 0 { (0, 1) } else { (best.1, best.2) };
    cc.found = vec![("applicant", ac, String::new()), ("reviewer", rc, String::new())];
    let mut missing_rows = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let a = norm(cell(row, Some(ac)));
        let b = norm(cell(row, Some(rc)));
        if a.is_empty() && b.is_empty() {
            continue;
        }
        let is: Vec<usize> = (0..ids.len()).filter(|&i| ids[i] == a || (!names[i].is_empty() && names[i] == a)).collect();
        let js: Vec<usize> = (0..rnames.len()).filter(|&j| rnames[j] == b).collect();
        if is.is_empty() || js.is_empty() {
            if r == 0 && (is.is_empty() && js.is_empty()) {
                cc.header = true;
                cc.found = vec![("applicant", ac, row.get(ac).cloned().unwrap_or_default()), ("reviewer", rc, row.get(rc).cloned().unwrap_or_default())];
                continue;
            }
            missing_rows.push((r + 1, if is.is_empty() { format!("지원자 '{a}'") } else { format!("위원 '{b}'") }));
            continue;
        }
        for &i in &is {
            for &j in &js {
                p.excluded[i][j] |= DECLARED;
            }
        }
        p.declared_pairs += 1;
    }
    if let Some((r, what)) = missing_rows.first() {
        let more = if missing_rows.len() > 1 { format!(" (모두 {}줄)", missing_rows.len()) } else { String::new() };
        p.notes.push(format!("제척 목록 {r}번째 줄: {what}을(를) 명단에서 찾지 못해 뺐어요{more}"));
    }
}

fn read_neighbors(p: &mut Problem, rows: &[Vec<String>]) -> Vec<(String, String)> {
    let mut known: Vec<&str> = p.applicants.iter().map(|a| a.field.as_str()).chain(p.reviewers.iter().flat_map(|r| r.fields.iter().map(String::as_str))).filter(|f| !f.is_empty()).collect();
    known.sort();
    known.dedup();
    let mut pairs: Vec<(String, String)> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for (r, row) in rows.iter().enumerate() {
        let cells: Vec<String> = row.iter().flat_map(|c| split_fields(c)).collect();
        if r == 0 && !cells.iter().any(|c| known.contains(&c.as_str())) && cells.iter().any(|c| c.contains("분야") || c.contains("이웃")) {
            continue; // headings
        }
        let Some(a) = cells.first() else { continue };
        for b in &cells[1..] {
            if a == b {
                continue;
            }
            for f in [a, b] {
                if !known.contains(&f.as_str()) && !unknown.contains(f) {
                    unknown.push(f.clone());
                }
            }
            let (x, y) = if a < b { (a.clone(), b.clone()) } else { (b.clone(), a.clone()) };
            if !pairs.contains(&(x.clone(), y.clone())) {
                pairs.push((x, y));
            }
        }
    }
    if !unknown.is_empty() {
        p.notes.push(format!("이웃 분야 표의 '{}'은(는) 두 명단 어디에도 없는 분야예요", unknown[0]));
    }
    p.neighbor_pairs = pairs.len();
    pairs
}

/// The flow instance of a problem: costs in lexicographic layers.
pub fn instance(p: &Problem) -> Result<Instance, String> {
    let (n, m) = (p.applicants.len(), p.reviewers.len());
    let units = n as Cost * p.per as Cost;
    let bal: Cost = p.caps.iter().map(|&c| c as Cost * (c as Cost - 1).max(0) / 2).sum();
    let fit = p.fields_used && p.policy == Policy::FitFirst;
    let maxes = [units, if fit { units } else { 0 }, if p.fields_used { 3 * units } else { 0 }, bal];
    let w = alloc::layer_weights(&maxes)?;
    let (w_miss, w_zero, w_def, w_bal) = (w[0], w[1], w[2], w[3]);
    let mut arcs = Vec::with_capacity(n);
    for i in 0..n {
        let mut a = Vec::new();
        for j in 0..m {
            if p.excluded[i][j] != 0 {
                continue;
            }
            let s = p.score[i][j] as Cost;
            let c = if p.fields_used { (if s == 0 && fit { w_zero } else { 0 }) + (3 - s) * w_def } else { 0 };
            a.push((j as u32, c));
        }
        arcs.push(a);
    }
    Ok(Instance { demand: vec![p.per; n], cap: p.caps.clone(), arcs, missing_cost: vec![w_miss; n], load_step: w_bal })
}

/// Why an applicant has empty seats.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unfilled {
    /// Applicant index.
    pub i: usize,
    /// Empty seats.
    pub missing: u32,
    /// Reviewers excluded for the same organisation.
    pub same_org: usize,
    /// Reviewers excluded by the conflict table.
    pub declared: usize,
    /// Reviewers allowed, not on this panel, and full.
    pub full: usize,
    /// Reviewers allowed at all.
    pub eligible: usize,
}

/// Numbers that describe an assignment.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Empty seats.
    pub missing: u64,
    /// Assignments by score 0..=3.
    pub by_score: [u64; 4],
    /// Score total.
    pub score_sum: u64,
    /// Load of each reviewer.
    pub loads: Vec<u32>,
}

impl Stats {
    /// Stats of `assign` (reviewers of each applicant).
    pub fn of(p: &Problem, assign: &[Vec<u32>]) -> Stats {
        let mut s = Stats { loads: vec![0; p.reviewers.len()], ..Stats::default() };
        for (i, a) in assign.iter().enumerate() {
            s.missing += (p.per as usize).saturating_sub(a.len()) as u64;
            for &j in a {
                let sc = p.score[i][j as usize];
                s.by_score[sc as usize] += 1;
                s.score_sum += sc as u64;
                s.loads[j as usize] += 1;
            }
        }
        s
    }
}

/// The solved assignment.
#[derive(Clone, Debug)]
pub struct Answer {
    /// Flow instance.
    pub inst: Instance,
    /// Its solution and certificate.
    pub sol: Solution,
    /// Stats of the answer.
    pub stats: Stats,
    /// Applicants with empty seats.
    pub unfilled: Vec<Unfilled>,
    /// The common hand method (front to back, best remaining reviewers) on the same rules.
    pub greedy: Stats,
}

/// Solve a problem.
pub fn solve(p: &Problem) -> Result<Answer, String> {
    let inst = instance(p)?;
    let sol = alloc::solve(&inst)?;
    let stats = Stats::of(p, &sol.assign);
    let m = p.reviewers.len();
    let mut unfilled = Vec::new();
    for (i, &x) in sol.missing.iter().enumerate() {
        if x == 0 {
            continue;
        }
        let ex = &p.excluded[i];
        let same_org = ex.iter().filter(|&&e| e & SAME_ORG != 0).count();
        let declared = ex.iter().filter(|&&e| e != 0 && e & SAME_ORG == 0).count();
        let eligible = m - ex.iter().filter(|&&e| e != 0).count();
        let full = (0..m).filter(|&j| ex[j] == 0 && !sol.assign[i].contains(&(j as u32)) && stats.loads[j] >= p.caps[j]).count();
        unfilled.push(Unfilled { i, missing: x, same_org, declared, full, eligible });
    }
    let greedy = Stats::of(p, &greedy(p));
    Ok(Answer { inst, sol, stats, unfilled, greedy })
}

/// The common hand method (P35): applicants front to back, each takes the `per` allowed
/// reviewers with room left and the best score, ties to the reviewer with fewer so far, then
/// to the one listed first.
pub fn greedy(p: &Problem) -> Vec<Vec<u32>> {
    let m = p.reviewers.len();
    let mut used = vec![0u32; m];
    let mut out = Vec::with_capacity(p.applicants.len());
    for i in 0..p.applicants.len() {
        let mut c: Vec<usize> = (0..m).filter(|&j| p.excluded[i][j] == 0 && used[j] < p.caps[j]).collect();
        c.sort_by_key(|&j| (std::cmp::Reverse(p.score[i][j]), used[j]));
        c.truncate(p.per as usize);
        c.sort_unstable();
        for &j in &c {
            used[j] += 1;
        }
        out.push(c.into_iter().map(|j| j as u32).collect());
    }
    out
}

/// The reason in words: `제척 2명(같은 소속 2명), 정원 찬 위원 5명`.
pub fn reason_words(u: &Unfilled, per: u32) -> String {
    let mut s = String::new();
    let ex = u.same_org + u.declared;
    if (u.eligible as u32) < per {
        s.push_str(&format!("제척되지 않은 위원이 {}명뿐이에요. ", u.eligible));
    }
    s.push_str(&format!("제척 {ex}명"));
    if ex > 0 {
        let mut parts = Vec::new();
        if u.same_org > 0 {
            parts.push(format!("같은 소속 {}명", u.same_org));
        }
        if u.declared > 0 {
            parts.push(format!("신고·지정 {}명", u.declared));
        }
        s.push_str(&format!("({})", parts.join(", ")));
    }
    s.push_str(&format!(", 정원 찬 위원 {}명", u.full));
    s
}

// ---- JSON ----

/// A table from JSON: an array of rows of cells (strings, numbers).
pub fn rows_of(j: Option<&Json>) -> Result<Vec<Vec<String>>, String> {
    let Some(j) = j else { return Ok(Vec::new()) };
    if matches!(j, Json::Null) {
        return Ok(Vec::new());
    }
    let arr = j.as_arr().ok_or("표는 [[칸, ...], ...] 모양이어야 해요")?;
    arr.iter()
        .map(|r| {
            r.as_arr()
                .ok_or_else(|| "표의 줄은 배열이어야 해요".to_string())
                .map(|cells| {
                    cells
                        .iter()
                        .map(|c| match c {
                            Json::Str(s) => s.clone(),
                            Json::Num(x) => {
                                if x.fract() == 0.0 && x.abs() < 1e15 {
                                    format!("{}", *x as i64)
                                } else {
                                    format!("{x}")
                                }
                            }
                            Json::Bool(b) => b.to_string(),
                            _ => String::new(),
                        })
                        .collect()
                })
        })
        .collect()
}

/// Input from the page's JSON: `{applicants, reviewers, conflicts, neighbors, per,
/// same_org, policy}` (tables as arrays of rows of cell text).
pub fn input_from_json(j: &Json) -> Result<Input, String> {
    let per = match j.get("per") {
        None => 3,
        Some(v) => v.as_usize().filter(|&x| x <= 1000).ok_or("per는 자연수여야 해요")? as u32,
    };
    let policy = match j.get("policy").and_then(Json::as_str).unwrap_or("fit-first") {
        "fit-first" => Policy::FitFirst,
        "score" => Policy::ScoreOnly,
        x => return Err(format!("모르는 우선순위: {x}")),
    };
    Ok(Input {
        applicants: rows_of(j.get("applicants"))?,
        reviewers: rows_of(j.get("reviewers"))?,
        conflicts: rows_of(j.get("conflicts"))?,
        neighbors: rows_of(j.get("neighbors"))?,
        per,
        same_org: j.get("same_org").and_then(Json::as_bool).unwrap_or(true),
        policy,
    })
}

fn cols_json(out: &mut String, c: &Columns) {
    out.push_str("{\"header\":");
    out.push_str(if c.header { "true" } else { "false" });
    out.push_str(",\"found\":[");
    for (k, (role, col, h)) in c.found.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        out.push_str("{\"role\":");
        push_str(out, role);
        out.push_str(&format!(",\"col\":{col},\"heading\":"));
        push_str(out, h);
        out.push('}');
    }
    out.push_str("]}");
}

fn strs(out: &mut String, v: &[String]) {
    out.push('[');
    for (k, s) in v.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        push_str(out, s);
    }
    out.push(']');
}

fn stats_json(out: &mut String, s: &Stats) {
    out.push_str(&format!(
        "{{\"missing\":{},\"by_score\":[{},{},{},{}],\"score_sum\":{},\"zero\":{}}}",
        s.missing, s.by_score[0], s.by_score[1], s.by_score[2], s.by_score[3], s.score_sum, s.by_score[0]
    ));
}

/// What the tables hold, before solving: counts, columns found, notes.
pub fn inspect_json(p: &Problem) -> String {
    let mut o = String::from("{");
    o.push_str(&format!(
        "\"applicant_count\":{},\"reviewer_count\":{},\"auto_caps\":{},\"declared_pairs\":{},\"neighbor_pairs\":{},\"fields_used\":{},\"seats\":{},\"cap_total\":{},",
        p.applicants.len(),
        p.reviewers.len(),
        p.auto_caps,
        p.declared_pairs,
        p.neighbor_pairs,
        p.fields_used,
        p.applicants.len() as u64 * p.per as u64,
        p.caps.iter().map(|&c| c as u64).sum::<u64>()
    ));
    o.push_str("\"columns\":[");
    for (k, c) in p.columns.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        cols_json(&mut o, c);
    }
    o.push_str("],\"notes\":");
    strs(&mut o, &p.notes);
    o.push('}');
    o
}

/// The answer as the page shows it.
pub fn answer_json(p: &Problem, a: &Answer) -> String {
    let mut o = inspect_json(p);
    o.pop(); // reopen the object
    o.push_str(",\"ok\":");
    o.push_str(if a.unfilled.is_empty() { "true" } else { "false" });
    o.push_str(&format!(",\"per\":{},\"policy\":", p.per));
    push_str(&mut o, if p.policy == Policy::FitFirst { "fit-first" } else { "score" });
    o.push_str(",\"stats\":");
    stats_json(&mut o, &a.stats);
    o.push_str(",\"greedy\":");
    stats_json(&mut o, &a.greedy);
    let (lo, hi) = (a.stats.loads.iter().min().copied().unwrap_or(0), a.stats.loads.iter().max().copied().unwrap_or(0));
    o.push_str(&format!(",\"load_min\":{lo},\"load_max\":{hi}"));
    o.push_str(",\"reviewers\":[");
    for (j, r) in p.reviewers.iter().enumerate() {
        if j > 0 {
            o.push(',');
        }
        o.push_str("{\"name\":");
        push_str(&mut o, &r.name);
        o.push_str(",\"org\":");
        push_str(&mut o, &r.org);
        o.push_str(",\"fields\":");
        strs(&mut o, &r.fields);
        o.push_str(&format!(",\"cap\":{},\"auto\":{},\"load\":{}}}", p.caps[j], r.quota.is_none(), a.stats.loads[j]));
    }
    o.push_str("],\"applicants\":[");
    for (i, ap) in p.applicants.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str("{\"id\":");
        push_str(&mut o, &ap.id);
        o.push_str(",\"name\":");
        push_str(&mut o, &ap.name);
        o.push_str(",\"org\":");
        push_str(&mut o, &ap.org);
        o.push_str(",\"field\":");
        push_str(&mut o, &ap.field);
        o.push_str(",\"panel\":[");
        for (k, &j) in a.sol.assign[i].iter().enumerate() {
            if k > 0 {
                o.push(',');
            }
            o.push_str(&format!("[{j},{}]", p.score[i][j as usize]));
        }
        o.push_str(&format!("],\"missing\":{}}}", a.sol.missing[i]));
    }
    o.push_str("],\"unfilled\":[");
    for (k, u) in a.unfilled.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str(&format!(
            "{{\"i\":{},\"missing\":{},\"same_org\":{},\"declared\":{},\"full\":{},\"eligible\":{},\"reason\":",
            u.i, u.missing, u.same_org, u.declared, u.full, u.eligible
        ));
        push_str(&mut o, &reason_words(u, p.per));
        o.push('}');
    }
    o.push_str("],");
    cert_json(&mut o, &a.sol);
    o.push('}');
    o
}

/// `"cert":{"cost":"..","potentials":[".."]}` (strings: the numbers pass 2^53).
pub fn cert_json(o: &mut String, sol: &Solution) {
    o.push_str("\"cert\":{\"cost\":");
    push_str(o, &sol.cost.to_string());
    o.push_str(",\"potentials\":[");
    for (k, x) in sol.potentials.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push('"');
        o.push_str(&x.to_string());
        o.push('"');
    }
    o.push_str("]}");
}

/// Read `assign`, `missing` and `potentials` back from a result's JSON.
pub fn claim_from_json(j: &Json) -> Result<(Vec<Vec<u32>>, Vec<u32>, Vec<Cost>), String> {
    let assign = j
        .get("assign")
        .and_then(Json::as_arr)
        .ok_or("assign이 없어요")?
        .iter()
        .map(|a| a.as_arr().ok_or("assign의 항목은 배열이어야 해요").and_then(|v| v.iter().map(|x| x.as_usize().map(|x| x as u32).ok_or("번호가 자연수가 아니에요")).collect::<Result<Vec<_>, _>>()))
        .collect::<Result<Vec<_>, _>>()?;
    let missing = j
        .get("missing")
        .and_then(Json::as_arr)
        .ok_or("missing이 없어요")?
        .iter()
        .map(|x| x.as_usize().map(|x| x as u32).ok_or("missing은 자연수여야 해요"))
        .collect::<Result<Vec<_>, _>>()?;
    let potentials = j
        .get("potentials")
        .and_then(Json::as_arr)
        .ok_or("potentials가 없어요")?
        .iter()
        .map(|x| x.as_str().and_then(|s| s.parse::<Cost>().ok()).ok_or("potentials는 정수 문자열이어야 해요"))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((assign, missing, potentials))
}
