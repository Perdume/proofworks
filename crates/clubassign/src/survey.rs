//! Reading the request survey (희망 조사): which columns hold the student number, the name, the
//! grade and the 1st..kth choices; Google Forms grid questions (`희망 동아리 [1지망]`, or one
//! column per club holding `1지망`); spelling variants of one club; the capacity table; fixed
//! places, last year's clubs, priority by grade; the public seed that orders the draw.
//!
//! Students are kept in school-list order (student number, else name), not in the order the
//! answers arrived, so the draw and every file depend only on who asked for what.

use std::collections::HashMap;

use choicealloc::prefs::{Instance, Policy};

use crate::json::{Json, push_str};
use crate::names::{distance, is_rank_word, key, natural, norm, rank_of};
use crate::table::{cell, count, heading};

/// How the choices are laid out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Layout {
    /// One column per rank (`1지망`, `2지망`, or a grid question `희망 [1지망]`), each holding a
    /// club.
    #[default]
    Ranked,
    /// One column per club (a grid question `순위 [코딩반]`), each holding a rank (`1지망`).
    ByClub,
}

/// Which columns hold what (0-based).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Columns {
    /// Student number (학번).
    pub id: Option<usize>,
    /// Name.
    pub name: Option<usize>,
    /// Grade (학년).
    pub grade: Option<usize>,
    /// Class (반), to build a student number with grade and number.
    pub class: Option<usize>,
    /// Number in class (번호).
    pub number: Option<usize>,
    /// Choice columns: in rank order ([`Layout::Ranked`]) or one per club ([`Layout::ByClub`]).
    pub choices: Vec<usize>,
    /// The layout.
    pub layout: Layout,
}

/// One student as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Student {
    /// Student number, or "" when the survey has none.
    pub id: String,
    /// Name.
    pub name: String,
    /// Grade, if known.
    pub grade: Option<u32>,
    /// Row in the survey (1-based, the header is row 1).
    pub row: usize,
    /// Choices as written, best first.
    pub written: Vec<String>,
    /// Choices as club names (variants merged, repeats dropped), best first.
    pub choices: Vec<String>,
}

impl Student {
    /// Student number and name, as shown in messages.
    pub fn label(&self) -> String {
        match (self.id.is_empty(), self.name.is_empty()) {
            (false, false) => format!("{} {}", self.id, self.name),
            (false, true) => self.id.clone(),
            _ => self.name.clone(),
        }
    }
}

/// A club as found in the survey.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Club {
    /// The name used (the most common spelling).
    pub name: String,
    /// Students with it as 1st choice.
    pub first: u32,
    /// Students with it among their choices.
    pub total: u32,
    /// Spellings merged into it, with counts (the name first).
    pub spellings: Vec<(String, u32)>,
}

/// Spellings that differ only in spaces, case or width: merged unless the user keeps them apart.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The name the group goes by.
    pub name: String,
    /// The spellings and their counts, most common first.
    pub spellings: Vec<(String, u32)>,
    /// Whether they are merged.
    pub merged: bool,
}

/// Two club names one letter apart, one of them rare (at most 2 students or a tenth of the
/// other): a suggestion, merged only when the user says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Near {
    /// The less common name.
    pub from: String,
    /// The more common name.
    pub to: String,
    /// Counts of each.
    pub counts: (u32, u32),
    /// Whether the user merged them.
    pub merged: bool,
}

/// The user's input (the page's problem JSON, or the command line's files).
#[derive(Clone, Debug, Default)]
pub struct Input {
    /// The survey table.
    pub survey: Vec<Vec<String>>,
    /// Columns chosen by the user; `None` finds them.
    pub columns: Option<Columns>,
    /// Capacity table: club, 정원.
    pub caps: Vec<Vec<String>>,
    /// Groups of spellings to keep apart (by group name).
    pub separate: Vec<String>,
    /// Further merges: (from, to) club names.
    pub merges: Vec<(String, String)>,
    /// Fixed places: 학번 or 이름, 동아리.
    pub fixed: Vec<Vec<String>>,
    /// Last year's clubs, not to be given again: 학번 or 이름, 동아리.
    pub forbid: Vec<Vec<String>>,
    /// Grades served first, in order (e.g. 3, 2, 1); empty: no priority.
    pub priority: Vec<u32>,
    /// The policy.
    pub policy: Policy,
    /// The public seed of the draw.
    pub seed: String,
    /// Title of the files.
    pub title: String,
}

/// The survey as read.
#[derive(Clone, Debug, Default)]
pub struct Survey {
    /// The header row (empty when the table has none).
    pub header: Vec<String>,
    /// Columns used.
    pub columns: Columns,
    /// How the student number was found: `학번`, `학년·반·번호` or "".
    pub id_from: &'static str,
    /// How the grade was found: `학년 열`, `학번 첫 자리` or "".
    pub grade_from: &'static str,
    /// Students in school-list order.
    pub students: Vec<Student>,
    /// Clubs named in the survey, 가나다 order.
    pub clubs: Vec<Club>,
    /// Spelling groups.
    pub groups: Vec<Group>,
    /// Near names.
    pub near: Vec<Near>,
    /// Most choices of one student.
    pub k: usize,
    /// Notes for the user.
    pub notes: Vec<String>,
}

/// A place: a club with its capacity.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    /// Club name.
    pub name: String,
    /// Capacity.
    pub cap: u32,
    /// Students with it as 1st choice.
    pub first: u32,
    /// Students with it among their choices.
    pub total: u32,
}

/// The whole problem: students, places and the settings, as a choice allocation instance.
#[derive(Clone, Debug, Default)]
pub struct Problem {
    /// The survey.
    pub survey: Survey,
    /// Places, 가나다 order (the place index of the instance).
    pub places: Vec<Place>,
    /// The instance (people = students in school-list order).
    pub inst: Instance,
    /// The public seed as written.
    pub seed: String,
    /// SHA-256 of the seed text the draw uses.
    pub seed_sha256: [u8; 32],
    /// Draw order: students (school-list index) in the order drawn.
    pub draw: Vec<u32>,
    /// Grades served first.
    pub priority: Vec<u32>,
    /// Fixed places read.
    pub fixed: usize,
    /// Last-year pairs read.
    pub forbid: usize,
    /// Notes for the user (the survey's first).
    pub notes: Vec<String>,
    /// Title.
    pub title: String,
}

/// Most students.
pub const MAX_STUDENTS: usize = 20_000;
/// Most clubs.
pub const MAX_CLUBS: usize = 2_000;
/// Most choices per student.
pub const MAX_RANKS: usize = 10;

fn has(h: &str, ws: &[&str]) -> bool {
    let h = heading(h);
    !h.is_empty() && ws.iter().any(|w| h.contains(w))
}

fn is(h: &str, ws: &[&str]) -> bool {
    let h = heading(h);
    ws.iter().any(|w| h == *w)
}

const IGNORE: &[&str] = &["타임스탬프", "timestamp", "이메일", "email", "연락처", "전화", "휴대", "동의", "개인정보", "메모", "비고", "사유", "이유", "점수"];
const ID: &[&str] = &["학번", "학생번호", "수험번호", "studentid", "studentno"];
const NAME: &[&str] = &["이름", "성명", "학생명", "name"];
const CHOICE: &[&str] = &["지망", "순위", "희망", "선택", "choice"];

/// A Google Forms grid heading `질문 [행]`: (question, row label).
fn bracket(h: &str) -> Option<(String, String)> {
    let h = h.trim();
    let inner = h.strip_suffix(']')?;
    let open = inner.rfind('[')?;
    let q = inner[..open].trim();
    let label = inner[open + 1..].trim();
    (!label.is_empty()).then(|| (q.to_string(), label.to_string()))
}

fn looks_like_header(row: &[String]) -> bool {
    row.iter().any(|c| has(c, ID) || has(c, NAME) || has(c, CHOICE) || has(c, IGNORE) || has(c, &["학년"]) || is(c, &["반", "번호"]))
}

/// Find the columns of a survey table. Returns the columns and whether the first row is a header.
pub fn detect(rows: &[Vec<String>]) -> (Columns, bool) {
    let first = rows.first().cloned().unwrap_or_default();
    let w = rows.iter().map(Vec::len).max().unwrap_or(0);
    if !looks_like_header(&first) {
        // no header: 학번 (if numbers), 이름, then choices
        let numeric = |c: usize| rows.iter().all(|r| cell(r, Some(c)).chars().all(|x| x.is_ascii_digit()));
        let mut c = Columns::default();
        let mut at = 0;
        if w > 1 && numeric(0) {
            c.id = Some(0);
            at = 1;
        }
        if w > at + 1 {
            c.name = Some(at);
            at += 1;
        }
        c.choices = (at..w).collect();
        return (c, false);
    }
    let ignore = |k: usize| has(&first[k], IGNORE);
    let mut c = Columns::default();
    let mut used = vec![false; first.len()];
    let take = |pred: &dyn Fn(&str) -> bool, used: &mut Vec<bool>| -> Option<usize> {
        let k = (0..first.len()).find(|&k| !used[k] && !ignore(k) && pred(&first[k]))?;
        used[k] = true;
        Some(k)
    };
    // grid by club: `질문 [클럽]` columns sharing the question, holding rank words
    let mut by_q: Vec<(String, Vec<usize>)> = Vec::new();
    for (k, h) in first.iter().enumerate() {
        if let Some((q, label)) = bracket(h) {
            if is_rank_word(&label) {
                continue;
            }
            match by_q.iter_mut().find(|(x, _)| *x == q) {
                Some((_, v)) => v.push(k),
                None => by_q.push((q, vec![k])),
            }
        }
    }
    let rank_cells = |cols: &[usize]| {
        let (mut yes, mut all) = (0, 0);
        for r in rows.iter().skip(1) {
            for &k in cols {
                let v = cell(r, Some(k)).trim();
                if !v.is_empty() {
                    all += 1;
                    yes += usize::from(is_rank_word(v));
                }
            }
        }
        all > 0 && yes * 10 >= all * 9
    };
    let grid = by_q.into_iter().filter(|(_, v)| v.len() >= 2 && rank_cells(v)).max_by_key(|(_, v)| v.len());
    if let Some((_, cols)) = &grid {
        for &k in cols {
            used[k] = true;
        }
    }
    c.id = take(&|h| has(h, ID), &mut used);
    c.name = take(&|h| has(h, NAME), &mut used);
    c.grade = take(&|h| has(h, &["학년", "grade"]), &mut used);
    c.class = take(&|h| is(h, &["반", "학급", "class"]) || has(h, &["학급"]), &mut used);
    c.number = take(&|h| is(h, &["번호", "번", "출석번호", "no", "no."]), &mut used);
    if let Some((_, cols)) = grid {
        c.choices = cols;
        c.layout = Layout::ByClub;
        return (c, true);
    }
    let mut choice: Vec<usize> = (0..first.len())
        .filter(|&k| !used[k] && !ignore(k) && has(&first[k], CHOICE))
        .filter(|&k| bracket(&first[k]).is_none_or(|(_, l)| is_rank_word(&l)))
        .collect();
    if choice.is_empty() {
        choice = (0..w).filter(|&k| !(k < used.len() && used[k]) && !(k < first.len() && ignore(k))).collect();
    }
    let rank = |k: usize| {
        let h = first.get(k).map_or("", String::as_str);
        bracket(h).and_then(|(_, l)| rank_of(&l)).or_else(|| rank_of(h))
    };
    if choice.iter().all(|&k| rank(k).is_some()) {
        choice.sort_by_key(|&k| (rank(k), k));
    }
    c.choices = choice;
    (c, true)
}

fn grade_of(s: &str) -> Option<u32> {
    let t = s.trim();
    let digits: String = t.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    let n: u32 = digits.parse().ok()?;
    (1..=12).contains(&n).then_some(n)
}

/// Read the survey: students in school-list order with their choices, clubs, spelling groups.
pub fn survey(input: &Input) -> Result<Survey, String> {
    let rows = &input.survey;
    if rows.is_empty() {
        return Err("희망 조사 표가 비어 있어요".into());
    }
    let (auto, header) = detect(rows);
    let columns = input.columns.clone().unwrap_or(auto);
    let header_row = if header { rows[0].clone() } else { Vec::new() };
    if columns.choices.is_empty() {
        return Err("지망이 적힌 열을 찾지 못했어요. 열 짝짓기에서 1지망 열을 골라 주세요".into());
    }
    let mut notes = Vec::new();
    let composed = columns.id.is_none() && columns.grade.is_some() && columns.class.is_some() && columns.number.is_some();
    let id_from = if columns.id.is_some() {
        "학번"
    } else if composed {
        "학년·반·번호"
    } else {
        ""
    };
    let mut students: Vec<Student> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    for (r, row) in rows.iter().enumerate().skip(usize::from(header)) {
        if row.iter().all(|c| c.trim().is_empty()) {
            continue;
        }
        let name = norm(cell(row, columns.name));
        let mut id = norm(cell(row, columns.id));
        let grade_cell = cell(row, columns.grade);
        if composed {
            let g = grade_of(grade_cell);
            let cl = grade_of(cell(row, columns.class)).or_else(|| cell(row, columns.class).trim().parse().ok());
            let nu: Option<u32> = cell(row, columns.number).trim().trim_end_matches('번').parse().ok();
            if let (Some(g), Some(cl), Some(nu)) = (g, cl, nu) {
                id = format!("{g}{cl:02}{nu:02}");
            }
        }
        let mut written: Vec<String> = Vec::new();
        match columns.layout {
            Layout::Ranked => {
                for &k in &columns.choices {
                    let v = norm(cell(row, Some(k)));
                    if !v.is_empty() {
                        written.push(v);
                    }
                }
            }
            Layout::ByClub => {
                let mut got: Vec<(u32, usize, String)> = Vec::new();
                for &k in &columns.choices {
                    let v = cell(row, Some(k));
                    if let Some(rk) = rank_of(v) {
                        let club = header_row.get(k).and_then(|h| bracket(h)).map(|(_, l)| l).unwrap_or_default();
                        got.push((rk, k, norm(&club)));
                    }
                }
                got.sort();
                written = got.into_iter().map(|x| x.2).filter(|x| !x.is_empty()).collect();
            }
        }
        if written.len() > MAX_RANKS {
            written.truncate(MAX_RANKS);
        }
        if name.is_empty() && id.is_empty() && written.is_empty() {
            continue;
        }
        let st = Student {
            id: id.clone(),
            name: if name.is_empty() && id.is_empty() { format!("{}번째 줄", r + 1) } else { name },
            grade: grade_of(grade_cell),
            row: r + 1,
            written,
            choices: Vec::new(),
        };
        if !id.is_empty() {
            if let Some(&at) = by_id.get(&id) {
                notes.push(format!(
                    "학번 {id}이(가) 두 번 응답해 뒤의 응답({}번째 줄)을 썼어요 ({}번째 줄은 뺐어요)",
                    r + 1,
                    students[at].row
                ));
                students[at] = st;
                continue;
            }
            by_id.insert(id, students.len());
        }
        students.push(st);
        if students.len() > MAX_STUDENTS {
            return Err(format!("학생이 너무 많아요 ({MAX_STUDENTS}명까지)"));
        }
    }
    if students.is_empty() {
        return Err("희망 조사 표에 학생이 없어요".into());
    }
    let missing_id = students.iter().filter(|s| s.id.is_empty()).count();
    if !id_from.is_empty() && missing_id > 0 {
        notes.push(format!("학번이 비어 있는 학생이 {missing_id}명 있어요. 이름으로 구분해요"));
    }
    // grade
    let mut grade_from = if columns.grade.is_some() && students.iter().any(|s| s.grade.is_some()) { "학년 열" } else { "" };
    if grade_from.is_empty() && students.iter().all(|s| s.id.len() == 5 && s.id.bytes().all(|b| b.is_ascii_digit()) && (b'1'..=b'6').contains(&s.id.as_bytes()[0])) {
        for s in &mut students {
            s.grade = Some(u32::from(s.id.as_bytes()[0] - b'0'));
        }
        grade_from = "학번 첫 자리";
    }
    // school-list order: student number, else name; ties keep the survey order
    students.sort_by(|a, b| {
        let ka = if a.id.is_empty() { &a.name } else { &a.id };
        let kb = if b.id.is_empty() { &b.name } else { &b.id };
        a.id.is_empty().cmp(&b.id.is_empty()).then_with(|| natural(ka, kb)).then_with(|| a.row.cmp(&b.row))
    });
    if id_from.is_empty() {
        let mut dup: Vec<&str> = Vec::new();
        for w in students.windows(2) {
            if w[0].name == w[1].name && !dup.contains(&w[0].name.as_str()) {
                dup.push(&w[0].name);
            }
        }
        if !dup.is_empty() {
            notes.push(format!(
                "같은 이름이 둘 이상인 학생이 있어요 ({}). 학번 열이 있으면 더 정확해요",
                dup.iter().take(5).copied().collect::<Vec<_>>().join(", ")
            ));
        }
    }
    let (clubs, groups, near, map) = clubs(&students, &input.separate, &input.merges);
    let mut k = 0;
    for s in &mut students {
        let mut c: Vec<String> = Vec::new();
        for w in &s.written {
            let name = resolve(&map, w);
            if !c.contains(&name) {
                c.push(name);
            }
        }
        k = k.max(c.len());
        s.choices = c;
    }
    let none = students.iter().filter(|s| s.choices.is_empty()).count();
    if none > 0 {
        notes.push(format!("지망을 하나도 쓰지 않은 학생이 {none}명 있어요 (배정되지 않아요)"));
    }
    if clubs.len() > MAX_CLUBS {
        return Err(format!("동아리가 너무 많아요 ({MAX_CLUBS}곳까지). 지망 열을 바르게 골랐는지 확인해 주세요"));
    }
    Ok(Survey { header: header_row, columns, id_from, grade_from, students, clubs, groups, near, k, notes })
}

/// A spelling → club name map.
type NameMap = Vec<(String, String)>;

fn resolve(map: &NameMap, s: &str) -> String {
    let mut cur = norm(s);
    for _ in 0..8 {
        match map.binary_search_by(|(a, _)| a.as_str().cmp(&cur)) {
            Ok(i) if map[i].1 != cur => cur = map[i].1.clone(),
            _ => break,
        }
    }
    cur
}

fn clubs(students: &[Student], separate: &[String], merges: &[(String, String)]) -> (Vec<Club>, Vec<Group>, Vec<Near>, NameMap) {
    // spellings in order of first appearance, with counts
    let mut sp: Vec<(String, u32)> = Vec::new(); // spelling, students naming it
    let mut at: HashMap<&str, usize> = HashMap::new();
    for s in students {
        let mut seen: Vec<&str> = Vec::new();
        for w in &s.written {
            if seen.contains(&w.as_str()) {
                continue;
            }
            seen.push(w);
            match at.get(w.as_str()) {
                Some(&k) => sp[k].1 += 1,
                None => {
                    at.insert(w, sp.len());
                    sp.push((w.clone(), 1));
                }
            }
        }
    }
    // spelling groups by key
    let mut groups: Vec<(String, Vec<(String, u32)>)> = Vec::new();
    for (w, n) in &sp {
        let kk = key(w);
        match groups.iter_mut().find(|g| g.0 == kk) {
            Some(g) => g.1.push((w.clone(), *n)),
            None => groups.push((kk, vec![(w.clone(), *n)])),
        }
    }
    let mut map: NameMap = Vec::new();
    let mut out_groups = Vec::new();
    for (_, mut v) in groups {
        // most common first; ties: the shorter spelling (a stray space is the usual slip),
        // then one without full-width letters, then the one seen first
        let order: Vec<String> = v.iter().map(|x| x.0.clone()).collect();
        let at = |w: &str| order.iter().position(|x| x == w);
        let wide = |w: &str| w.chars().any(|c| ('\u{FF01}'..='\u{FF5E}').contains(&c));
        v.sort_by(|a, b| {
            b.1.cmp(&a.1)
                .then_with(|| a.0.chars().count().cmp(&b.0.chars().count()))
                .then_with(|| wide(&a.0).cmp(&wide(&b.0)))
                .then_with(|| at(&a.0).cmp(&at(&b.0)))
        });
        if v.len() < 2 {
            continue;
        }
        let name = v[0].0.clone();
        let merged = !separate.iter().any(|s| norm(s) == name);
        if merged {
            for (w, _) in &v[1..] {
                map.push((w.clone(), name.clone()));
            }
        }
        out_groups.push(Group { name, spellings: v, merged });
    }
    map.sort();
    // club totals after the spelling merges
    let tally = |map: &NameMap| {
        let mut cl: Vec<(String, u32, u32)> = Vec::new();
        let mut at: HashMap<String, usize> = HashMap::new();
        for s in students {
            let mut seen: Vec<String> = Vec::new();
            for w in &s.written {
                let name = resolve(map, w);
                if seen.contains(&name) {
                    continue;
                }
                let first = u32::from(seen.is_empty());
                match at.get(&name) {
                    Some(&k) => {
                        cl[k].1 += 1;
                        cl[k].2 += first;
                    }
                    None => {
                        at.insert(name.clone(), cl.len());
                        cl.push((name.clone(), 1, first));
                    }
                }
                seen.push(name);
            }
        }
        cl
    };
    let before = tally(&map);
    // names one letter apart (keys of 3 or more letters): suggestions
    let mut near = Vec::new();
    if before.len() <= 400 {
        for a in 0..before.len() {
            for b in a + 1..before.len() {
                let (ka, kb) = (key(&before[a].0), key(&before[b].0));
                if ka.chars().count() < 3 || kb.chars().count() < 3 || distance(&ka, &kb, 1) != 1 {
                    continue;
                }
                let (small, big) = if before[a].1 < before[b].1 { (a, b) } else { (b, a) };
                // a slip is rare next to the name everyone else wrote; two real clubs are both chosen
                if before[small].1 > 2.max(before[big].1 / 10) {
                    continue;
                }
                let from = before[small].0.clone();
                let to = before[big].0.clone();
                let merged = merges.iter().any(|(f, t)| norm(f) == from && norm(t) == to);
                near.push(Near { from, to, counts: (before[small].1, before[big].1), merged });
            }
        }
        near.sort_by(|x, y| x.counts.0.cmp(&y.counts.0).then_with(|| x.from.cmp(&y.from)));
        near.truncate(30);
    }
    for (f, t) in merges {
        let (f, t) = (resolve(&map, f), resolve(&map, t));
        if f != t && !f.is_empty() && !t.is_empty() {
            map.retain(|(a, _)| *a != f);
            map.push((f, t));
            map.sort();
        }
    }
    let after = tally(&map);
    let mut clubs: Vec<Club> = after
        .into_iter()
        .map(|(name, total, first)| {
            let mut spellings: Vec<(String, u32)> = sp.iter().filter(|x| resolve(&map, &x.0) == name).map(|x| (x.0.clone(), x.1)).collect();
            spellings.sort_by(|a, b| (b.0 == name).cmp(&(a.0 == name)).then_with(|| b.1.cmp(&a.1)));
            Club { name, first, total, spellings }
        })
        .collect();
    clubs.sort_by(|a, b| natural(&a.name, &b.name));
    (clubs, out_groups, near, map)
}

/// Read everything into a [`Problem`]: the survey, the capacity table, fixed places, last year's
/// clubs, the priority and the draw.
pub fn problem(input: &Input) -> Result<Problem, String> {
    let sv = survey(input)?;
    let mut notes = sv.notes.clone();
    let map: NameMap = {
        let mut m: NameMap = Vec::new();
        for c in &sv.clubs {
            for (w, _) in &c.spellings {
                if *w != c.name {
                    m.push((w.clone(), c.name.clone()));
                }
            }
        }
        m.sort();
        m
    };
    // places: every club in the survey, plus clubs of the capacity table nobody chose
    let mut places: Vec<Place> = sv.clubs.iter().map(|c| Place { name: c.name.clone(), cap: 0, first: c.first, total: c.total }).collect();
    let mut have = vec![false; places.len()];
    let crows = &input.caps;
    let cheader = crows.first().is_some_and(|r| {
        r.iter().any(|c| is(c, &["동아리", "동아리명", "동아리이름", "부서", "강좌", "과목", "반", "이름", "club", "capacity", "name"]) || has(c, &["정원", "인원", "모집"]))
            && !r.iter().skip(1).any(|c| count(c).is_some())
    });
    let ccol = |r: &Vec<String>| r.iter().skip(1).position(|c| count(c).is_some()).map(|k| k + 1);
    for (r, row) in crows.iter().enumerate().skip(usize::from(cheader)) {
        let name = norm(cell(row, Some(0)));
        if name.is_empty() {
            continue;
        }
        let at = find_place(&places, &map, &name);
        let text = cell(row, ccol(row).or(Some(1))).trim();
        let cap = count(text).ok_or_else(|| {
            if text.is_empty() {
                format!("'{name}'의 정원을 채워 주세요")
            } else {
                format!("정원 표 {}번째 줄 '{name}': 정원 '{text}'을(를) 숫자로 읽지 못했어요", r + 1)
            }
        })?;
        match at {
            Some(j) => {
                if have[j] {
                    notes.push(format!("정원 표에 '{}'이(가) 두 번 나와 뒤의 정원({cap}명)을 썼어요", places[j].name));
                }
                places[j].cap = cap;
                have[j] = true;
            }
            None => {
                places.push(Place { name, cap, first: 0, total: 0 });
                have.push(true);
            }
        }
    }
    let missing: Vec<&str> = places.iter().zip(&have).filter(|(_, h)| !**h).map(|(p, _)| p.name.as_str()).collect();
    if !missing.is_empty() {
        let more = if missing.len() > 8 { format!(" 외 {}곳", missing.len() - 8) } else { String::new() };
        return Err(format!("정원이 없는 동아리가 있어요: {}{more}", missing.iter().take(8).copied().collect::<Vec<_>>().join(", ")));
    }
    if places.len() > MAX_CLUBS {
        return Err(format!("동아리가 너무 많아요 ({MAX_CLUBS}곳까지)"));
    }
    // 가나다 order
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by(|&a, &b| natural(&places[a].name, &places[b].name));
    let places: Vec<Place> = order.into_iter().map(|j| places[j].clone()).collect();
    let idx = |name: &str| places.iter().position(|p| p.name == name).map(|j| j as u32);
    let prefs: Vec<Vec<u32>> = sv.students.iter().map(|s| s.choices.iter().filter_map(|c| idx(c)).collect()).collect();
    // fixed places and last year's clubs
    let (fixed, mut fnotes) = pairs(&input.fixed, &sv.students, &places, &map, "고정 배정");
    notes.append(&mut fnotes);
    let (forbid, mut bnotes) = pairs(&input.forbid, &sv.students, &places, &map, "작년 명단");
    notes.append(&mut bnotes);
    let mut fixed_dedup: Vec<(u32, u32)> = Vec::new();
    for (i, j) in fixed {
        if let Some(x) = fixed_dedup.iter_mut().find(|x| x.0 == i) {
            notes.push(format!("고정 배정에 {}이(가) 두 번 나와 뒤의 동아리를 썼어요", sv.students[i as usize].label()));
            x.1 = j;
        } else {
            fixed_dedup.push((i, j));
        }
    }
    fixed_dedup.sort();
    let mut forbid = forbid;
    forbid.sort();
    forbid.dedup();
    // a student with a fixed place is placed whatever last year's club was
    forbid.retain(|f| !fixed_dedup.iter().any(|x| x.0 == f.0));
    // fixed places over a club's capacity
    for (j, p) in places.iter().enumerate() {
        let n = fixed_dedup.iter().filter(|x| x.1 as usize == j).count() as u32;
        if n > p.cap {
            return Err(format!("'{}'에 고정 배정한 학생이 {n}명인데 정원이 {}명이에요", p.name, p.cap));
        }
    }
    // priority by grade
    let priority: Vec<u32> = {
        let mut v: Vec<u32> = Vec::new();
        for &g in &input.priority {
            if !v.contains(&g) {
                v.push(g);
            }
        }
        v
    };
    let tier: Vec<u32> = if priority.is_empty() {
        Vec::new()
    } else {
        if sv.students.iter().all(|s| s.grade.is_none()) {
            return Err("학년 우선을 쓰려면 학년 열(또는 다섯 자리 학번)이 필요해요".into());
        }
        sv.students
            .iter()
            .map(|s| s.grade.and_then(|g| priority.iter().position(|&x| x == g)).unwrap_or(priority.len()) as u32)
            .collect()
    };
    // the draw
    let (seed_sha256, draw) = draw(&input.seed, sv.students.len());
    let mut lottery = vec![0u32; sv.students.len()];
    for (r, &i) in draw.iter().enumerate() {
        lottery[i as usize] = r as u32;
    }
    if input.seed.trim().is_empty() {
        notes.push("공개 시드를 정하지 않았어요. 빈 시드로 추첨했어요 (누구나 같은 결과를 얻지만, 미리 알 수 있어요)".into());
    }
    let inst = Instance {
        cap: places.iter().map(|p| p.cap).collect(),
        prefs,
        demand: Vec::new(),
        fixed: fixed_dedup.clone(),
        forbid: forbid.clone(),
        tier,
        lottery,
        policy: input.policy,
        strict_lottery: false,
    };
    let seats: u64 = places.iter().map(|p| u64::from(p.cap)).sum();
    if seats < sv.students.len() as u64 {
        notes.push(format!(
            "정원 합({seats}명)이 학생 수({}명)보다 적어요. 적어도 {}명은 배정되지 않아요",
            sv.students.len(),
            sv.students.len() as u64 - seats
        ));
    }
    let title = match input.title.trim() {
        "" => "동아리 배정 결과".to_string(),
        t => t.chars().take(80).collect(),
    };
    Ok(Problem {
        survey: sv,
        places,
        inst,
        seed: input.seed.clone(),
        seed_sha256,
        draw,
        priority,
        fixed: fixed_dedup.len(),
        forbid: forbid.len(),
        notes,
        title,
    })
}

fn find_place(places: &[Place], map: &NameMap, name: &str) -> Option<usize> {
    let n = resolve(map, name);
    if let Some(j) = places.iter().position(|p| p.name == n) {
        return Some(j);
    }
    let k = key(name);
    let hits: Vec<usize> = (0..places.len()).filter(|&j| key(&places[j].name) == k).collect();
    (hits.len() == 1).then(|| hits[0])
}

/// Text that the draw starts from: `clubassign/1`, a line feed, the seed as a name ([`norm`]).
pub const SEED_PREFIX: &str = "clubassign/1\n";

/// The draw: SHA-256 of [`SEED_PREFIX`] + the seed, then drawproof's Fisher–Yates over the
/// students in school-list order (rejection sampling on a SHA-256 counter stream, drawproof
/// SPEC.md 7). Returns the hash and the students in the order drawn.
pub fn draw(seed: &str, n: usize) -> ([u8; 32], Vec<u32>) {
    let text = format!("{SEED_PREFIX}{}", norm(seed));
    let h = drawproof::sha256(text.as_bytes());
    match drawproof::run(&drawproof::Kind::Order, n, 0, h) {
        drawproof::Outcome::Ranked(v) => (h, v),
        _ => (h, (0..n as u32).collect()),
    }
}

fn pairs(rows: &[Vec<String>], students: &[Student], places: &[Place], map: &NameMap, what: &str) -> (Vec<(u32, u32)>, Vec<String>) {
    let mut out = Vec::new();
    let mut notes = Vec::new();
    if rows.is_empty() {
        return (out, notes);
    }
    let first = &rows[0];
    let header = first.iter().any(|c| has(c, ID) || has(c, NAME) || has(c, &["동아리", "배정", "부서", "club", "학년"]) || is(c, &["반", "번호"]));
    let w = rows.iter().map(Vec::len).max().unwrap_or(0);
    let (idc, namec, clubc, gc, cc, nc) = if header {
        let f = |pred: &dyn Fn(&str) -> bool| first.iter().position(|h| pred(h));
        let club = f(&|h| has(h, &["동아리", "배정", "부서", "club", "활동", "과목", "강좌"]) && !has(h, ID));
        (f(&|h| has(h, ID)), f(&|h| has(h, NAME)), club, f(&|h| has(h, &["학년"])), f(&|h| is(h, &["반", "학급"])), f(&|h| is(h, &["번호", "번"])))
    } else if w >= 3 {
        (Some(0), Some(1), Some(2), None, None, None)
    } else {
        (None, Some(0), Some(1), None, None, None)
    };
    let Some(clubc) = clubc.or(if w >= 2 { Some(w - 1) } else { None }) else {
        notes.push(format!("{what}: 동아리 열을 찾지 못했어요"));
        return (out, notes);
    };
    let (mut unknown_who, mut unknown_club, mut ambiguous) = (Vec::new(), Vec::new(), Vec::new());
    let mut ids: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut names: HashMap<&str, Vec<usize>> = HashMap::new();
    for (i, s) in students.iter().enumerate() {
        if !s.id.is_empty() {
            ids.entry(&s.id).or_default().push(i);
        }
        names.entry(&s.name).or_default().push(i);
    }
    for row in rows.iter().skip(usize::from(header)) {
        let club = norm(cell(row, Some(clubc)));
        if club.is_empty() {
            continue;
        }
        let mut id = norm(cell(row, idc));
        if id.is_empty() && gc.is_some() && cc.is_some() && nc.is_some() {
            if let (Some(g), Ok(c), Ok(n)) = (grade_of(cell(row, gc)), cell(row, cc).trim().parse::<u32>(), cell(row, nc).trim().trim_end_matches('번').parse::<u32>()) {
                id = format!("{g}{c:02}{n:02}");
            }
        }
        let name = norm(cell(row, namec));
        // without a header, a lone first column may hold a number or a name
        let who: Vec<usize> = match ids.get(id.as_str()) {
            Some(v) if !id.is_empty() => v.clone(),
            _ => {
                let n = if name.is_empty() { &id } else { &name };
                let mut v = names.get(n.as_str()).cloned().unwrap_or_default();
                if v.is_empty() {
                    v = ids.get(n.as_str()).cloned().unwrap_or_default();
                }
                v
            }
        };
        let label = if name.is_empty() { id.clone() } else if id.is_empty() { name.clone() } else { format!("{id} {name}") };
        let i = match who.as_slice() {
            [i] => *i,
            [] => {
                unknown_who.push(label);
                continue;
            }
            _ => {
                ambiguous.push(label);
                continue;
            }
        };
        let Some(j) = find_place(places, map, &club) else {
            unknown_club.push(club);
            continue;
        };
        out.push((i as u32, j as u32));
    }
    let list = |v: &[String]| {
        let more = if v.len() > 5 { format!(" 외 {}", v.len() - 5) } else { String::new() };
        format!("{}{more}", v.iter().take(5).cloned().collect::<Vec<_>>().join(", "))
    };
    if !unknown_who.is_empty() {
        notes.push(format!("{what}: 희망 조사에 없는 학생 {}명은 뺐어요 ({})", unknown_who.len(), list(&unknown_who)));
    }
    if !ambiguous.is_empty() {
        notes.push(format!("{what}: 같은 이름이 여럿이라 누군지 정하지 못해 뺐어요 ({}). 학번을 함께 적어 주세요", list(&ambiguous)));
    }
    if !unknown_club.is_empty() {
        unknown_club.sort();
        unknown_club.dedup();
        notes.push(format!("{what}: 정원 표에 없는 동아리라 뺐어요 ({})", list(&unknown_club)));
    }
    (out, notes)
}

// ---- JSON

fn opt(o: &mut String, k: &str, v: Option<usize>) {
    o.push_str(&format!(",\"{k}\":"));
    match v {
        Some(x) => o.push_str(&x.to_string()),
        None => o.push_str("null"),
    }
}

/// Columns as JSON (`{"id":0,"name":1,...,"choices":[3,4,5],"layout":"ranked"}`).
pub fn columns_json(c: &Columns) -> String {
    let mut o = String::from("{\"layout\":");
    push_str(&mut o, if c.layout == Layout::ByClub { "by-club" } else { "ranked" });
    opt(&mut o, "id", c.id);
    opt(&mut o, "name", c.name);
    opt(&mut o, "grade", c.grade);
    opt(&mut o, "class", c.class);
    opt(&mut o, "number", c.number);
    o.push_str(&format!(",\"choices\":[{}]}}", c.choices.iter().map(usize::to_string).collect::<Vec<_>>().join(",")));
    o
}

fn columns_from_json(j: &Json) -> Option<Columns> {
    let col = |k: &str| j.get(k).and_then(Json::as_usize);
    let choices: Vec<usize> = j.get("choices")?.as_arr()?.iter().filter_map(Json::as_usize).collect();
    Some(Columns {
        id: col("id"),
        name: col("name"),
        grade: col("grade"),
        class: col("class"),
        number: col("number"),
        choices,
        layout: if j.get("layout").and_then(Json::as_str) == Some("by-club") { Layout::ByClub } else { Layout::Ranked },
    })
}

fn rows_of(j: Option<&Json>) -> Vec<Vec<String>> {
    let cellv = |c: &Json| match c {
        Json::Str(s) => s.clone(),
        Json::Num(_) => {
            let mut s = String::new();
            crate::json::write(&mut s, c);
            s
        }
        _ => String::new(),
    };
    j.and_then(Json::as_arr)
        .map(|rows| rows.iter().map(|r| r.as_arr().map(|cs| cs.iter().map(cellv).collect()).unwrap_or_default()).collect())
        .unwrap_or_default()
}

/// The page's problem JSON as [`Input`].
pub fn input_from_json(j: &Json) -> Result<Input, String> {
    let survey = rows_of(j.get("survey"));
    let policy = match j.get("policy").and_then(Json::as_str).unwrap_or("min-unassigned") {
        p => Policy::parse(p).ok_or_else(|| format!("모르는 정책: {p}"))?,
    };
    let strs = |k: &str| -> Vec<String> { j.get(k).and_then(Json::as_arr).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default() };
    let merges = j
        .get("merges")
        .and_then(Json::as_arr)
        .map(|a| {
            a.iter()
                .filter_map(|p| match p.as_arr() {
                    Some([f, t]) => Some((f.as_str()?.to_string(), t.as_str()?.to_string())),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let priority = match j.get("priority") {
        Some(Json::Arr(a)) => a.iter().filter_map(|x| x.as_usize().map(|v| v as u32)).collect(),
        Some(Json::Str(s)) => parse_priority(s)?,
        _ => Vec::new(),
    };
    Ok(Input {
        survey,
        columns: j.get("columns").and_then(columns_from_json),
        caps: rows_of(j.get("caps")),
        separate: strs("separate"),
        merges,
        fixed: rows_of(j.get("fixed")),
        forbid: rows_of(j.get("forbid")),
        priority,
        policy,
        seed: j.get("seed").and_then(Json::as_str).unwrap_or("").to_string(),
        title: j.get("title").and_then(Json::as_str).unwrap_or("").to_string(),
    })
}

/// `3,2,1` or `3학년, 2학년` as grades in order.
pub fn parse_priority(s: &str) -> Result<Vec<u32>, String> {
    let mut v = Vec::new();
    for part in s.split([',', ' ', '>', '→', '/']).map(str::trim).filter(|x| !x.is_empty()) {
        match grade_of(part) {
            Some(g) => v.push(g),
            None => return Err(format!("학년 우선 순서 '{part}'을(를) 읽지 못했어요 (예: 3,2,1)")),
        }
    }
    Ok(v)
}

/// What the page shows after reading a survey: columns, students, clubs, groups, notes.
pub fn inspect_json(s: &Survey) -> String {
    let mut o = String::from("{\"header\":[");
    for (k, h) in s.header.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        push_str(&mut o, h);
    }
    o.push_str("],\"columns\":");
    o.push_str(&columns_json(&s.columns));
    o.push_str(",\"id_from\":");
    push_str(&mut o, s.id_from);
    o.push_str(",\"grade_from\":");
    push_str(&mut o, s.grade_from);
    let grades: Vec<u32> = {
        let mut g: Vec<u32> = s.students.iter().filter_map(|x| x.grade).collect();
        g.sort();
        g.dedup();
        g
    };
    o.push_str(&format!(
        ",\"students\":{},\"k\":{},\"grades\":[{}],\"no_choice\":{}",
        s.students.len(),
        s.k,
        grades.iter().map(u32::to_string).collect::<Vec<_>>().join(","),
        s.students.iter().filter(|x| x.choices.is_empty()).count()
    ));
    o.push_str(",\"clubs\":[");
    for (k, c) in s.clubs.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str("{\"name\":");
        push_str(&mut o, &c.name);
        o.push_str(&format!(",\"first\":{},\"total\":{},\"spellings\":[", c.first, c.total));
        for (x, (w, n)) in c.spellings.iter().enumerate() {
            if x > 0 {
                o.push(',');
            }
            o.push('[');
            push_str(&mut o, w);
            o.push_str(&format!(",{n}]"));
        }
        o.push_str("]}");
    }
    o.push_str("],\"groups\":[");
    for (k, g) in s.groups.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str("{\"name\":");
        push_str(&mut o, &g.name);
        o.push_str(&format!(",\"merged\":{},\"spellings\":[", g.merged));
        for (x, (w, n)) in g.spellings.iter().enumerate() {
            if x > 0 {
                o.push(',');
            }
            o.push('[');
            push_str(&mut o, w);
            o.push_str(&format!(",{n}]"));
        }
        o.push_str("]}");
    }
    o.push_str("],\"near\":[");
    for (k, n) in s.near.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        o.push_str("{\"from\":");
        push_str(&mut o, &n.from);
        o.push_str(",\"to\":");
        push_str(&mut o, &n.to);
        o.push_str(&format!(",\"counts\":[{},{}],\"merged\":{}}}", n.counts.0, n.counts.1, n.merged));
    }
    o.push_str("],\"notes\":[");
    for (k, n) in s.notes.iter().enumerate() {
        if k > 0 {
            o.push(',');
        }
        push_str(&mut o, n);
    }
    o.push_str("]}");
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(t: &str) -> Vec<Vec<String>> {
        crate::table::split_table(t).0
    }

    #[test]
    fn google_grid_by_rank() {
        let t = "타임스탬프,이메일 주소,학번,이름,희망 동아리 [1지망],희망 동아리 [2지망],희망 동아리 [3지망]\n\
                 2026. 3. 5 오후 2:07:33,a@x,10102,김가,코딩반,댄스부,밴드부\n\
                 2026. 3. 5 오후 2:08:01,b@x,10101,이나,코딩 반,밴드부,\n";
        let (c, h) = detect(&rows(t));
        assert!(h);
        assert_eq!((c.id, c.name, c.choices.clone(), c.layout), (Some(2), Some(3), vec![4, 5, 6], Layout::Ranked));
        let s = survey(&Input { survey: rows(t), ..Input::default() }).unwrap();
        assert_eq!(s.students[0].id, "10101", "school-list order");
        assert_eq!(s.students[0].choices, vec!["코딩반", "밴드부"]);
        assert_eq!(s.groups.len(), 1);
        assert_eq!(s.clubs.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), vec!["댄스부", "밴드부", "코딩반"]);
        assert_eq!(s.grade_from, "학번 첫 자리");
        // kept apart when the user says so
        let s = survey(&Input { survey: rows(t), separate: vec!["코딩반".into()], ..Input::default() }).unwrap();
        assert_eq!(s.clubs.len(), 4);
    }

    #[test]
    fn google_grid_by_club_and_composed_id() {
        let t = "학년,반,번호,이름,순위 [코딩반],순위 [댄스부],순위 [밴드부]\n1,2,3,김가,2지망,1지망,3지망\n1,2,4,이나,1지망,,2지망\n";
        let (c, _) = detect(&rows(t));
        assert_eq!(c.layout, Layout::ByClub);
        let s = survey(&Input { survey: rows(t), ..Input::default() }).unwrap();
        assert_eq!(s.id_from, "학년·반·번호");
        assert_eq!(s.students[0].id, "10203");
        assert_eq!(s.students[0].choices, vec!["댄스부", "코딩반", "밴드부"]);
        assert_eq!(s.students[1].choices, vec!["코딩반", "밴드부"]);
    }

    #[test]
    fn duplicates_and_caps() {
        let t = "학번,이름,1지망,2지망\n10101,김가,코딩반,댄스부\n10102,이나,댄스부,코딩반\n10101,김가,댄스부,코딩반\n";
        let mut inp = Input { survey: rows(t), caps: rows("동아리,정원\n코딩 반,1\n댄스부,1\n탁구부,0\n"), seed: "x".into(), ..Input::default() };
        let p = problem(&inp).unwrap();
        assert_eq!(p.survey.students.len(), 2);
        assert!(p.notes.iter().any(|n| n.contains("두 번 응답")));
        assert_eq!(p.places.iter().map(|x| (x.name.as_str(), x.cap)).collect::<Vec<_>>(), vec![("댄스부", 1), ("코딩반", 1), ("탁구부", 0)]);
        assert_eq!(p.inst.prefs, vec![vec![0, 1], vec![0, 1]]);
        inp.caps = rows("동아리,정원\n코딩반,1\n");
        assert!(problem(&inp).unwrap_err().contains("댄스부"));
    }

    #[test]
    fn conditions() {
        let t = "학번,이름,1지망,2지망\n30101,김가,코딩반,댄스부\n10102,이나,댄스부,코딩반\n20103,박다,코딩반,댄스부\n";
        let inp = Input {
            survey: rows(t),
            caps: rows("코딩반,2\n댄스부,2\n"),
            fixed: rows("학번,이름,동아리\n20103,박다,댄스부\n"),
            forbid: rows("이름,동아리\n김가,코딩반\n홍길동,코딩반\n"),
            priority: vec![3, 2, 1],
            seed: "2026-03-05 7".into(),
            ..Input::default()
        };
        let p = problem(&inp).unwrap();
        // school-list order: 10102 이나, 20103 박다, 30101 김가
        assert_eq!(p.inst.fixed, vec![(1, 0)]);
        assert_eq!(p.inst.forbid, vec![(2, 1)]);
        assert_eq!(p.inst.tier, vec![2, 1, 0]);
        assert!(p.notes.iter().any(|n| n.contains("홍길동")));
        let (h1, d1) = draw("2026-03-05 7", 3);
        let (h2, d2) = draw(" 2026-03-05  7 ", 3);
        assert_eq!((h1, d1.clone()), (h2, d2));
        let mut s = d1.clone();
        s.sort();
        assert_eq!(s, vec![0, 1, 2]);
    }

    #[test]
    fn near_names() {
        let t = "이름,1지망\n가,로봇공학부\n나,로봇공학부\n다,로봇공학반\n라,탁구부\n마,탁구부\n바,탁구부\n사,축구부\n아,축구부\n자,축구부\n";
        let s = survey(&Input { survey: rows(t), ..Input::default() }).unwrap();
        assert_eq!(s.near.len(), 1);
        assert_eq!((s.near[0].from.as_str(), s.near[0].to.as_str()), ("로봇공학반", "로봇공학부"));
        assert_eq!(s.clubs.len(), 4, "탁구부 (3) and 축구부 (3): both chosen, not suggested");
        let s = survey(&Input { survey: rows(t), merges: vec![("로봇공학반".into(), "로봇공학부".into())], ..Input::default() }).unwrap();
        assert_eq!(s.clubs.len(), 3);
        assert_eq!(s.clubs.iter().find(|c| c.name == "로봇공학부").unwrap().total, 3);
    }
}
