//! The four methods side by side: the two optimal policies (choicealloc, minimum-cost flow
//! with a certificate) and the two school methods (1st-choice lottery then the seats left,
//! "Boston"; everyone picks in draw order, random serial dictatorship), all with the same
//! draw and the same conditions.

use choicealloc::cert::Certificate;
use choicealloc::prefs::{self, Instance, Outcome, Policy, Summary};

use crate::json::push_str;
use crate::survey::Problem;

/// One method's answer.
#[derive(Clone, Debug)]
pub struct Method {
    /// `min-unassigned`, `rank-maximal`, `boston` or `rsd`.
    pub id: &'static str,
    /// What the page calls it.
    pub label: &'static str,
    /// Places of each student (at most one).
    pub assign: Vec<Vec<u32>>,
    /// Counts.
    pub summary: Summary,
}

/// The answer: the chosen policy's outcome with its certificate, and all four methods.
#[derive(Clone, Debug)]
pub struct Answer {
    /// The chosen policy's outcome.
    pub out: Outcome,
    /// The four methods: min-unassigned, rank-maximal, boston, rsd.
    pub methods: Vec<Method>,
    /// The certificate (choicealloc/1 JSON).
    pub cert: String,
}

/// The plain words for a policy.
pub fn policy_words(p: Policy) -> (&'static str, &'static str) {
    match p {
        Policy::MinUnassigned => ("미배정 최소", "아무 데도 못 들어가는 학생을 최소로, 그다음 1지망을 최대로, 그다음 1·2지망을 최대로"),
        Policy::RankMaximal => ("1지망 최대", "1지망에 들어가는 학생을 최대로, 그다음 1·2지망을 최대로, 마지막에 배정되는 학생을 최대로"),
    }
}

/// Solve every method. The chosen policy's answer is checked against its own certificate
/// before it is returned.
pub fn solve(p: &Problem) -> Result<Answer, String> {
    let with = |policy: Policy| Instance { policy, ..p.inst.clone() };
    let mu = prefs::solve(&with(Policy::MinUnassigned))?;
    let rm = prefs::solve(&with(Policy::RankMaximal))?;
    let boston = prefs::boston(&p.inst);
    let rsd = prefs::serial_dictatorship(&p.inst);
    let out = if p.inst.policy == Policy::MinUnassigned { mu.clone() } else { rm.clone() };
    prefs::verify(&p.inst, &out.assign, &out.potentials, Some(out.cost)).map_err(|w| format!("증명서 확인에 실패했어요: {}", w.0))?;
    let cert = Certificate::choices(&p.inst, out.cost, &out.potentials).to_json();
    let methods = vec![
        Method { id: "min-unassigned", label: "미배정 최소", summary: mu.summary.clone(), assign: mu.assign },
        Method { id: "rank-maximal", label: "1지망 최대", summary: rm.summary.clone(), assign: rm.assign },
        Method { id: "boston", label: "1지망 추첨 후 남은 자리", summary: prefs::summarize(&p.inst, &boston), assign: boston },
        Method { id: "rsd", label: "추첨 순서대로 고르기", summary: prefs::summarize(&p.inst, &rsd), assign: rsd },
    ];
    Ok(Answer { out, methods, cert })
}

/// How a student's place reads: `Some(r)` the r-th choice (1-based), `Some(0)` fixed,
/// `None` none.
pub fn rank(p: &Problem, i: usize, assign: &[Vec<u32>]) -> Option<u32> {
    let j = *assign.get(i)?.first()?;
    if p.inst.fixed.iter().any(|&(a, b)| a as usize == i && b == j) {
        return Some(0);
    }
    p.inst.prefs[i].iter().position(|&x| x == j).map(|r| r as u32 + 1)
}

/// The words for [`rank`]: `1지망`, `고정`, `미배정`.
pub fn rank_words(r: Option<u32>) -> String {
    match r {
        Some(0) => "고정".into(),
        Some(r) => format!("{r}지망"),
        None => "미배정".into(),
    }
}

/// Students each club took.
pub fn loads(p: &Problem, assign: &[Vec<u32>]) -> Vec<u32> {
    let mut l = vec![0u32; p.places.len()];
    for a in assign {
        for &j in a {
            l[j as usize] += 1;
        }
    }
    l
}

/// Clubs with seats left that student `i` could still take (not last year's club): (club, seats).
pub fn open_for(p: &Problem, i: usize, load: &[u32]) -> Vec<(usize, u32)> {
    let mut v: Vec<(usize, u32)> = (0..p.places.len())
        .filter(|&j| load[j] < p.places[j].cap && !p.inst.forbid.contains(&(i as u32, j as u32)))
        .map(|j| (j, p.places[j].cap - load[j]))
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

/// Why a student got no place, in plain words.
pub fn why_unassigned(p: &Problem, i: usize) -> String {
    let choices = &p.inst.prefs[i];
    if choices.is_empty() {
        return "지망을 쓰지 않았어요".into();
    }
    let forbidden = choices.iter().filter(|&&j| p.inst.forbid.contains(&(i as u32, j))).count();
    let full = choices.len() - forbidden;
    match (forbidden, full) {
        (0, f) => format!("지망한 {f}곳이 모두 찼어요"),
        (b, 0) => format!("지망한 {b}곳이 모두 작년 동아리라 뺐어요"),
        (b, f) => format!("지망한 곳 중 {f}곳은 찼고 {b}곳은 작년 동아리예요"),
    }
}

fn nums(v: &[u32]) -> String {
    v.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

/// SHA-256 as hex.
pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The priority as words: `3학년 → 2학년 → 1학년`.
pub fn priority_words(v: &[u32]) -> String {
    v.iter().map(|g| format!("{g}학년")).collect::<Vec<_>>().join(" → ")
}

/// The page's answer: the four methods, clubs, every student, the unassigned with the seats
/// still open to them, notes, the draw.
pub fn answer_json(p: &Problem, a: &Answer) -> String {
    let k = p.survey.k.max(1);
    let mut o = format!(
        "{{\"ok\":true,\"students\":{},\"clubs\":{},\"seats\":{},\"k\":{k},\"policy\":",
        p.survey.students.len(),
        p.places.len(),
        p.places.iter().map(|x| u64::from(x.cap)).sum::<u64>()
    );
    push_str(&mut o, p.inst.policy.name());
    o.push_str(",\"methods\":[");
    for (x, m) in a.methods.iter().enumerate() {
        if x > 0 {
            o.push(',');
        }
        o.push_str("{\"id\":");
        push_str(&mut o, m.id);
        o.push_str(",\"label\":");
        push_str(&mut o, m.label);
        let mut by = m.summary.by_rank.clone();
        by.resize(k, 0);
        o.push_str(&format!(",\"by_rank\":[{}],\"fixed\":{},\"unassigned\":{}}}", nums(&by), m.summary.fixed, m.summary.unassigned));
    }
    let load = loads(p, &a.out.assign);
    o.push_str("],\"places\":[");
    for (j, pl) in p.places.iter().enumerate() {
        if j > 0 {
            o.push(',');
        }
        o.push_str("{\"name\":");
        push_str(&mut o, &pl.name);
        o.push_str(&format!(",\"cap\":{},\"load\":{},\"first\":{},\"total\":{}}}", pl.cap, load[j], pl.first, pl.total));
    }
    let mut pos = vec![0u32; p.draw.len()];
    for (r, &i) in p.draw.iter().enumerate() {
        pos[i as usize] = r as u32 + 1;
    }
    o.push_str("],\"rows\":[");
    for (i, s) in p.survey.students.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push_str(&format!("{{\"seq\":{},\"id\":", i + 1));
        push_str(&mut o, &s.id);
        o.push_str(",\"name\":");
        push_str(&mut o, &s.name);
        o.push_str(",\"grade\":");
        o.push_str(&s.grade.map_or("null".into(), |g| g.to_string()));
        o.push_str(",\"choices\":[");
        for (x, c) in s.choices.iter().enumerate() {
            if x > 0 {
                o.push(',');
            }
            push_str(&mut o, c);
        }
        o.push_str("],\"club\":");
        match a.out.assign[i].first() {
            Some(&j) => push_str(&mut o, &p.places[j as usize].name),
            None => o.push_str("null"),
        }
        o.push_str(",\"rank\":");
        o.push_str(&rank(p, i, &a.out.assign).map_or("null".into(), |r| r.to_string()));
        o.push_str(&format!(",\"draw\":{}}}", pos[i]));
    }
    o.push_str("],\"unassigned\":[");
    let mut first = true;
    for (i, s) in p.survey.students.iter().enumerate() {
        if !a.out.assign[i].is_empty() {
            continue;
        }
        if !first {
            o.push(',');
        }
        first = false;
        o.push_str(&format!("{{\"seq\":{},\"label\":", i + 1));
        push_str(&mut o, &s.label());
        o.push_str(",\"choices\":[");
        for (x, c) in s.choices.iter().enumerate() {
            if x > 0 {
                o.push(',');
            }
            push_str(&mut o, c);
        }
        o.push_str("],\"why\":");
        push_str(&mut o, &why_unassigned(p, i));
        o.push_str(",\"open\":[");
        for (x, (j, left)) in open_for(p, i, &load).into_iter().enumerate() {
            if x > 0 {
                o.push(',');
            }
            o.push('[');
            push_str(&mut o, &p.places[j].name);
            o.push_str(&format!(",{left}]"));
        }
        o.push_str("]}");
    }
    o.push_str("],\"notes\":[");
    for (x, n) in p.notes.iter().enumerate() {
        if x > 0 {
            o.push(',');
        }
        push_str(&mut o, n);
    }
    o.push_str("],\"seed\":");
    push_str(&mut o, &p.seed);
    o.push_str(",\"seed_sha256\":");
    push_str(&mut o, &hex(&p.seed_sha256));
    o.push_str(&format!(",\"fixed\":{},\"forbid\":{},\"priority\":", p.fixed, p.forbid));
    push_str(&mut o, &priority_words(&p.priority));
    o.push_str(&format!(",\"cost\":\"{}\",\"verified\":true}}", a.out.cost));
    o
}
