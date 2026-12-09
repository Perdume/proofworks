//! Time-slot assignment (시간 배정): interview or parent-conference times. Each person gives
//! 1st..kth choices (1~3지망), or ticks every time that suits them (a Google Forms checkbox
//! question: "가능한 시간을 모두 고르세요"); each time has a capacity (usually 1).
//!
//! Policies, as in the choice allocation app: fewest people without a time → most 1st
//! choices → most 1st-or-2nd → ... (`MinUnassigned`), or most 1st choices first
//! (`RankMaximal`). Among equal answers, the person listed earlier (who applied first) gets
//! the better choice. One minimum-cost flow ([`crate::alloc`]) with a certificate.

use crate::alloc::{self, Cost, Instance, Solution};
use crate::json::{Json, push_str};
use crate::table::{cell, count, heading, norm};

/// Policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// Fewest without a time, then most 1st choices, ... (미배정 최소).
    MinUnassigned,
    /// Most 1st choices, then most 1st-or-2nd, ..., then most with a time (1지망 최대).
    RankMaximal,
}

/// How the request table gives choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// Decide from the table.
    Auto,
    /// One column per choice, in order (1지망, 2지망, ...).
    Ranked,
    /// One cell lists every time that suits (checkbox answers, `a, b, c`).
    Checkbox,
}

/// The user's input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    /// Requests: 이름, 1~3지망 or 가능한 시간.
    pub requests: Vec<Vec<String>>,
    /// Times: 시간, 정원. Empty: the times named in the requests.
    pub slots: Vec<Vec<String>>,
    /// Capacity of a time whose 정원 is blank, or of every time taken from the requests.
    pub default_cap: u32,
    /// Format.
    pub format: Format,
    /// Policy.
    pub policy: Policy,
}

/// The problem as read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// People in table order.
    pub names: Vec<String>,
    /// Row of each person (1-based).
    pub rows: Vec<usize>,
    /// Choices of each person: (time index, rank 1..), rank order.
    pub prefs: Vec<Vec<(u32, u32)>>,
    /// Time names.
    pub slots: Vec<String>,
    /// Capacity per time.
    pub caps: Vec<u32>,
    /// The format used.
    pub format: Format,
    /// Ranks used (1 for checkbox answers).
    pub ranks: u32,
    /// Policy.
    pub policy: Policy,
    /// Times were taken from the requests (no time table).
    pub slots_from_requests: bool,
    /// Notes.
    pub notes: Vec<String>,
    /// Columns: name column and choice columns (index, heading).
    pub columns: Vec<(&'static str, usize, String)>,
}

const MAX_PEOPLE: usize = 10_000;
const MAX_SLOTS: usize = 2_000;
const MAX_RANKS: usize = 10;

fn has(h: &str, ws: &[&str]) -> bool {
    let h = heading(h);
    !h.is_empty() && ws.iter().any(|w| h.contains(w))
}

const NAME: &[&str] = &["이름", "성명", "학생", "학부모", "신청자", "보호자", "자녀", "지원자", "수험번호", "번호", "name"];
const IGNORE: &[&str] = &["타임스탬프", "timestamp", "이메일", "email", "연락처", "전화", "휴대폰"];
const RANKED: &[&str] = &["지망", "희망", "순위", "선택"];
const CHECKBOX: &[&str] = &["가능", "모두", "시간", "일정", "날짜", "일시", "언제"];
const SLOT_TIME: &[&str] = &["시간", "일시", "시각", "날짜", "슬롯", "면접", "상담", "time"];
const SLOT_CAP: &[&str] = &["정원", "인원", "최대", "명", "cap"];

/// Split a checkbox answer into known times (longest name first), and what was left over.
pub fn split_known(cell_text: &str, known: &[String]) -> (Vec<usize>, Vec<String>) {
    let s = norm(cell_text);
    let b = s.as_bytes();
    let mut found = Vec::new();
    let mut unknown = Vec::new();
    let mut p = 0;
    let sep = |c: u8| matches!(c, b',' | b';' | b'\n' | b' ');
    while p < b.len() {
        while p < b.len() && sep(b[p]) {
            p += 1;
        }
        if p >= b.len() {
            break;
        }
        let rest = &s[p..];
        let mut best: Option<usize> = None;
        for (k, name) in known.iter().enumerate() {
            if name.is_empty() || !rest.starts_with(name.as_str()) {
                continue;
            }
            // the name must end at the end or at a separator
            let after = rest[name.len()..].trim_start_matches(' ');
            if !(after.is_empty() || after.starts_with([',', ';', '\n'])) {
                continue;
            }
            if best.is_none_or(|x| known[x].len() < name.len()) {
                best = Some(k);
            }
        }
        match best {
            Some(k) => {
                found.push(k);
                p += known[k].len();
            }
            None => {
                let end = rest.find([',', ';', '\n']).map_or(b.len(), |e| p + e);
                let tok = s[p..end].trim();
                if !tok.is_empty() {
                    unknown.push(tok.to_string());
                }
                p = end;
            }
        }
    }
    (found, unknown)
}

#[allow(clippy::too_many_arguments)]
fn add(slots: &mut Vec<String>, caps: &mut Vec<u32>, cap0: u32, from_requests: bool, label: &str, rank: u32, p: &mut Vec<(u32, u32)>, unknown: &mut Vec<(usize, String)>, row: usize) {
    let k = match slots.iter().position(|s| s == label) {
        Some(k) => Some(k),
        None if from_requests => {
            slots.push(label.to_string());
            caps.push(cap0);
            Some(slots.len() - 1)
        }
        None => None,
    };
    match k {
        Some(k) if !p.iter().any(|x| x.0 == k as u32) => p.push((k as u32, rank)),
        Some(_) => {}
        None => unknown.push((row, label.to_string())),
    }
}

fn split_plain(s: &str) -> Vec<String> {
    s.split([',', ';', '\n']).map(norm).filter(|x| !x.is_empty()).collect()
}

/// Read the tables into a [`Problem`].
pub fn read(input: &Input) -> Result<Problem, String> {
    let mut notes = Vec::new();
    // time table
    let mut slots: Vec<String> = Vec::new();
    let mut caps: Vec<u32> = Vec::new();
    let srows = &input.slots;
    let header = srows.first().is_some_and(|r| r.iter().any(|c| has(c, SLOT_TIME) || has(c, SLOT_CAP)) && !r.iter().skip(1).any(|c| count(c).is_some()));
    let (tcol, ccol) = if header {
        let r = &srows[0];
        let t = r.iter().position(|c| has(c, SLOT_TIME) && !has(c, SLOT_CAP)).unwrap_or(0);
        (t, r.iter().position(|c| has(c, SLOT_CAP)).filter(|&c| c != t))
    } else {
        (0, srows.iter().any(|r| r.len() > 1).then_some(1))
    };
    for (r, row) in srows.iter().enumerate().skip(usize::from(header)) {
        let name = norm(cell(row, Some(tcol)));
        if name.is_empty() {
            continue;
        }
        let ct = cell(row, ccol).trim();
        let cap = if ct.is_empty() {
            input.default_cap
        } else {
            count(ct).unwrap_or_else(|| {
                notes.push(format!("시간 표 {}번째 줄의 정원 '{ct}'을 숫자로 읽지 못해 {}명으로 했어요", r + 1, input.default_cap));
                input.default_cap
            })
        };
        if let Some(k) = slots.iter().position(|s| *s == name) {
            notes.push(format!("시간 '{name}'이(가) 두 번 나와 정원을 더했어요"));
            caps[k] += cap;
            continue;
        }
        slots.push(name);
        caps.push(cap);
    }
    let slots_from_requests = slots.is_empty();
    // request table
    let rq = &input.requests;
    let first = rq.first().cloned().unwrap_or_default();
    let rheader = first.iter().any(|c| has(c, NAME) || has(c, RANKED) || has(c, CHECKBOX) || has(c, IGNORE));
    let mut columns: Vec<(&'static str, usize, String)> = Vec::new();
    let w = rq.iter().map(Vec::len).max().unwrap_or(0);
    let (name_col, choice_cols): (Option<usize>, Vec<usize>) = if rheader {
        let ignore = |k: usize| has(&first[k], IGNORE);
        let ranked: Vec<usize> = (0..first.len()).filter(|&k| !ignore(k) && has(&first[k], RANKED)).collect();
        let name = (0..first.len()).find(|&k| !ignore(k) && !ranked.contains(&k) && has(&first[k], &["이름", "성명"]))
            .or_else(|| (0..first.len()).find(|&k| !ignore(k) && !ranked.contains(&k) && has(&first[k], NAME)));
        let mut choice = ranked;
        if choice.is_empty() {
            choice = (0..first.len()).filter(|&k| Some(k) != name && !ignore(k) && has(&first[k], CHECKBOX)).collect();
        }
        if choice.is_empty() {
            choice = (0..w).filter(|&k| Some(k) != name && !(k < first.len() && ignore(k))).collect();
        }
        // ranked columns in the order their headings number them (2지망 before 3지망)
        let digit = |k: usize| first.get(k).and_then(|h| h.chars().find(|c| c.is_ascii_digit())).map(|c| c as u32);
        if choice.iter().all(|&k| digit(k).is_some()) {
            choice.sort_by_key(|&k| (digit(k), k));
        }
        (name, choice)
    } else {
        (Some(0), (1..w).collect())
    };
    if let Some(k) = name_col {
        columns.push(("name", k, if rheader { first[k].clone() } else { String::new() }));
    }
    for &k in &choice_cols {
        columns.push(("choice", k, if rheader { first.get(k).cloned().unwrap_or_default() } else { String::new() }));
    }
    let body: Vec<&Vec<String>> = rq.iter().skip(usize::from(rheader)).collect();
    // checkbox when one choice column holds lists
    let listy = |c: &str| {
        if slots_from_requests {
            split_plain(c).len() >= 2
        } else {
            let (f, u) = split_known(c, &slots);
            f.len() + u.len() >= 2
        }
    };
    let format = match input.format {
        Format::Auto if body.iter().any(|r| choice_cols.iter().any(|&k| listy(cell(r, Some(k))))) => Format::Checkbox,
        Format::Auto => Format::Ranked,
        f => f,
    };
    let mut names = Vec::new();
    let mut rows = Vec::new();
    let mut prefs = Vec::new();
    let mut unknown: Vec<(usize, String)> = Vec::new();
    let mut ranks = 0u32;
    let cap0 = input.default_cap;
    for (r, row) in rq.iter().enumerate().skip(usize::from(rheader)) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let mut name = norm(cell(row, name_col));
        if name.is_empty() {
            name = format!("{}번째", names.len() + 1);
        }
        let mut p: Vec<(u32, u32)> = Vec::new();
        match format {
            Format::Checkbox => {
                for &c in &choice_cols {
                    let text = cell(row, Some(c));
                    if slots_from_requests {
                        for t in split_plain(text) {
                            add(&mut slots, &mut caps, cap0, slots_from_requests, &t, 1, &mut p, &mut unknown, r + 1);
                        }
                    } else {
                        let (found, unk) = split_known(text, &slots);
                        for k in found {
                            if !p.iter().any(|x| x.0 == k as u32) {
                                p.push((k as u32, 1));
                            }
                        }
                        unknown.extend(unk.into_iter().map(|u| (r + 1, u)));
                    }
                }
                if !p.is_empty() {
                    ranks = ranks.max(1);
                }
            }
            _ => {
                for (x, &c) in choice_cols.iter().enumerate() {
                    let t = norm(cell(row, Some(c)));
                    if t.is_empty() {
                        continue;
                    }
                    let rank = x as u32 + 1;
                    let before = p.len();
                    add(&mut slots, &mut caps, cap0, slots_from_requests, &t, rank, &mut p, &mut unknown, r + 1);
                    if p.len() > before {
                        ranks = ranks.max(rank);
                    }
                }
            }
        }
        names.push(name);
        rows.push(r + 1);
        prefs.push(p);
    }
    if names.is_empty() {
        return Err("신청 표가 비어 있어요".into());
    }
    if names.len() > MAX_PEOPLE {
        return Err(format!("신청은 {MAX_PEOPLE}명까지 배정할 수 있어요"));
    }
    if slots.is_empty() {
        return Err("배정할 시간이 없어요. 시간 표를 넣거나 신청 표에 시간을 적어 주세요".into());
    }
    if slots.len() > MAX_SLOTS {
        return Err(format!("시간은 {MAX_SLOTS}칸까지 넣을 수 있어요"));
    }
    if ranks as usize > MAX_RANKS {
        return Err(format!("지망은 {MAX_RANKS}개까지 받아요"));
    }
    if let Some((r, u)) = unknown.first() {
        let more = if unknown.len() > 1 { format!(" (모두 {}개)", unknown.len()) } else { String::new() };
        notes.push(format!("신청 표 {r}번째 줄의 '{u}'은(는) 시간 표에 없는 시간이라 뺐어요{more}"));
    }
    let empty = prefs.iter().filter(|p| p.is_empty()).count();
    if empty > 0 {
        notes.push(format!("고른 시간이 없는 신청이 {empty}개 있어요"));
    }
    if slots_from_requests {
        notes.push(format!("시간 표가 없어 신청에 나온 시간 {}개를 정원 {}명으로 썼어요", slots.len(), input.default_cap));
    }
    let mut ns: Vec<&String> = names.iter().collect();
    ns.sort();
    if let Some(d) = ns.windows(2).find(|w| w[0] == w[1]) {
        notes.push(format!("같은 이름 '{}'이(가) 두 번 이상 나와요. 서로 다른 사람으로 배정해요", d[0]));
    }
    Ok(Problem { names, rows, prefs, slots, caps, format, ranks: ranks.max(1), policy: input.policy, slots_from_requests, notes, columns })
}

/// The flow instance: lexicographic layers, then "earlier in the list gets the better choice".
pub fn instance(p: &Problem) -> Result<Instance, String> {
    let n = p.names.len() as Cost;
    let k = p.ranks as usize;
    let tie_max = n * (n + 1) / 2 * k as Cost;
    // layers: [missing], D_1..D_{k-1} (MinUnassigned) or D_1..D_k (RankMaximal), tie
    let mut maxes: Vec<Cost> = Vec::new();
    let d_layers = if p.policy == Policy::MinUnassigned {
        maxes.push(n);
        k - 1
    } else {
        k
    };
    maxes.extend(std::iter::repeat_n(n, d_layers));
    maxes.push(tie_max);
    let w = alloc::layer_weights(&maxes)?;
    let off = usize::from(p.policy == Policy::MinUnassigned);
    let wd = |t: usize| w[off + t - 1]; // D_t, t = 1..
    let w_tie = w[w.len() - 1];
    // cost of rank r: one unit in every D_t with t < r
    let rank_cost = |r: usize| -> Cost { (1..r).map(wd).sum() };
    let mut arcs = Vec::with_capacity(p.names.len());
    let mut missing = Vec::with_capacity(p.names.len());
    for (i, pr) in p.prefs.iter().enumerate() {
        let early = n - i as Cost; // earlier people weigh more in the tie layer
        arcs.push(pr.iter().map(|&(s, r)| (s, rank_cost(r as usize) + w_tie * early * (r as Cost - 1))).collect());
        missing.push(match p.policy {
            Policy::MinUnassigned => w[0] + w_tie * early * k as Cost,
            Policy::RankMaximal => rank_cost(k + 1) + w_tie * early * k as Cost,
        });
    }
    Ok(Instance { demand: vec![1; p.names.len()], cap: p.caps.clone(), arcs, missing_cost: missing, load_step: 0 })
}

/// Counts of an assignment: people per rank (index 0 = 1st choice) and without a time.
pub fn tally(p: &Problem, assign: &[Option<u32>]) -> (Vec<u64>, u64) {
    let mut by = vec![0u64; p.ranks as usize];
    let mut none = 0;
    for (i, a) in assign.iter().enumerate() {
        match a.and_then(|s| p.prefs[i].iter().find(|x| x.0 == s)) {
            Some(&(_, r)) => by[r as usize - 1] += 1,
            None => none += 1,
        }
    }
    (by, none)
}

/// First come, first served (the common hand method): in list order, each person takes the
/// best choice with room left.
pub fn first_come(p: &Problem) -> Vec<Option<u32>> {
    let mut left = p.caps.clone();
    p.prefs
        .iter()
        .map(|pr| {
            let s = pr.iter().find(|x| left[x.0 as usize] > 0).map(|x| x.0);
            if let Some(s) = s {
                left[s as usize] -= 1;
            }
            s
        })
        .collect()
}

/// The solved assignment.
#[derive(Clone, Debug)]
pub struct Answer {
    /// Flow instance.
    pub inst: Instance,
    /// Solution and certificate.
    pub sol: Solution,
    /// Time of each person.
    pub assign: Vec<Option<u32>>,
    /// First come, first served on the same input.
    pub first_come: Vec<Option<u32>>,
}

/// Solve.
pub fn solve(p: &Problem) -> Result<Answer, String> {
    let inst = instance(p)?;
    let sol = alloc::solve(&inst)?;
    let assign = sol.assign.iter().map(|a| a.first().copied()).collect();
    Ok(Answer { inst, sol, assign, first_come: first_come(p) })
}

/// Fill a notice template: `{이름}`, `{시간}`.
pub fn notice(template: &str, name: &str, slot: &str) -> String {
    template.replace("{이름}", name).replace("{시간}", slot)
}

/// Default notice.
pub const DEFAULT_NOTICE: &str = "{이름} 학부모님, 상담 시간은 {시간}입니다.";

/// Input from JSON: `{requests, slots, default_cap, format, policy}`.
pub fn input_from_json(j: &Json) -> Result<Input, String> {
    let rows = |k: &str| crate::panel::rows_of(j.get(k));
    Ok(Input {
        requests: rows("requests")?,
        slots: rows("slots")?,
        default_cap: match j.get("default_cap") {
            None => 1,
            Some(v) => v.as_usize().filter(|&c| c <= 100_000).ok_or("default_cap은 자연수여야 해요")? as u32,
        },
        format: match j.get("format").and_then(Json::as_str).unwrap_or("auto") {
            "auto" => Format::Auto,
            "ranked" => Format::Ranked,
            "checkbox" => Format::Checkbox,
            x => return Err(format!("모르는 형식: {x}")),
        },
        policy: match j.get("policy").and_then(Json::as_str).unwrap_or("min-unassigned") {
            "min-unassigned" => Policy::MinUnassigned,
            "rank-maximal" => Policy::RankMaximal,
            x => return Err(format!("모르는 정책: {x}")),
        },
    })
}

fn format_name(f: Format) -> &'static str {
    match f {
        Format::Auto => "auto",
        Format::Ranked => "ranked",
        Format::Checkbox => "checkbox",
    }
}

/// What the tables hold.
pub fn inspect_json(p: &Problem) -> String {
    let mut o = format!(
        "{{\"people_count\":{},\"slot_count\":{},\"cap_total\":{},\"format\":\"{}\",\"ranks\":{},\"slots_from_requests\":{},\"columns\":[",
        p.names.len(),
        p.slots.len(),
        p.caps.iter().map(|&c| c as u64).sum::<u64>(),
        format_name(p.format),
        p.ranks,
        p.slots_from_requests
    );
    for (k, (role, c, h)) in p.columns.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str("{\"role\":");
        push_str(&mut o, role);
        o.push_str(&format!(",\"col\":{c},\"heading\":"));
        push_str(&mut o, h);
        o.push('}');
    }
    o.push_str("],\"notes\":[");
    for (k, s) in p.notes.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        push_str(&mut o, s);
    }
    o.push_str("]}");
    o
}

fn tally_json(o: &mut String, p: &Problem, a: &[Option<u32>]) {
    let (by, none) = tally(p, a);
    o.push_str("{\"by_rank\":[");
    o.push_str(&by.iter().map(u64::to_string).collect::<Vec<_>>().join(","));
    o.push_str(&format!("],\"unassigned\":{none}}}"));
}

/// The answer as the page shows it.
pub fn answer_json(p: &Problem, a: &Answer, template: &str) -> String {
    let mut o = inspect_json(p);
    o.pop();
    let (_, none) = tally(p, &a.assign);
    o.push_str(&format!(",\"ok\":{},\"policy\":", none == 0));
    push_str(&mut o, if p.policy == Policy::MinUnassigned { "min-unassigned" } else { "rank-maximal" });
    o.push_str(",\"result\":");
    tally_json(&mut o, p, &a.assign);
    o.push_str(",\"first_come\":");
    tally_json(&mut o, p, &a.first_come);
    let mut load = vec![0u32; p.slots.len()];
    for s in a.assign.iter().flatten() {
        load[*s as usize] += 1;
    }
    o.push_str(",\"times\":[");
    for (k, s) in p.slots.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str("{\"name\":");
        push_str(&mut o, s);
        o.push_str(&format!(",\"cap\":{},\"load\":{}}}", p.caps[k], load[k]));
    }
    o.push_str("],\"people\":[");
    for (i, n) in p.names.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str("{\"name\":");
        push_str(&mut o, n);
        let rank = a.assign[i].and_then(|s| p.prefs[i].iter().find(|x| x.0 == s)).map_or(0, |x| x.1);
        match a.assign[i] {
            Some(s) => o.push_str(&format!(",\"slot\":{s},\"rank\":{rank},\"notice\":")),
            None => o.push_str(",\"slot\":null,\"rank\":0,\"notice\":"),
        }
        let text = a.assign[i].map(|s| notice(template, n, &p.slots[s as usize])).unwrap_or_default();
        push_str(&mut o, &text);
        o.push_str(",\"choices\":");
        o.push_str(&format!("{}", p.prefs[i].len()));
        if a.assign[i].is_none() {
            o.push_str(",\"reason\":");
            push_str(&mut o, &unassigned_reason(p, i));
        }
        o.push('}');
    }
    o.push_str("],");
    crate::panel::cert_json(&mut o, &a.sol);
    o.push('}');
    o
}

/// Why a person got no time.
pub fn unassigned_reason(p: &Problem, i: usize) -> String {
    let k = p.prefs[i].len();
    if k == 0 { "고른 시간이 없어요".into() } else { format!("고른 시간 {k}개가 모두 찼어요") }
}
