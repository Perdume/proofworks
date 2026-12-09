//! The problem a teacher describes: students, the room (seats) or the groups, and the rules.
//!
//! It arrives as JSON (from the page or a file) and is checked here once, so the model and
//! the checker can trust indices and sizes.

use crate::json::{self, Json};

/// Upper limits, so a hostile or mistaken input cannot exhaust memory.
pub const MAX_STUDENTS: usize = 200;
/// Rows or columns of a room.
pub const MAX_SIDE: usize = 30;
/// Groups.
pub const MAX_GROUPS: usize = 60;
/// Rules plus previous pairs.
pub const MAX_RULES: usize = 5_000;

/// Seats in a room, or groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// 자리 배치: every student gets a seat.
    Seats,
    /// 모둠 편성: every student gets a group.
    Groups,
}

impl Mode {
    /// `seats` or `groups`.
    pub fn name(self) -> &'static str {
        match self {
            Mode::Seats => "seats",
            Mode::Groups => "groups",
        }
    }
}

/// One student. Only the name is required.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Student {
    /// 이름.
    pub name: String,
    /// 번호 (as written; may be empty).
    pub number: String,
    /// 성별, normalised to `남` or `여` when recognised, else as written (may be empty).
    pub gender: String,
    /// 수준 (any short label such as 상/중/하; may be empty).
    pub level: String,
}

/// The room: `rows` × `cols` seats, desks of `pair` seats side by side, some seats unused.
/// Row 0 is the front row (by the teacher's desk); column 0 is the left side seen from the
/// students.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Rows, front to back.
    pub rows: usize,
    /// Columns.
    pub cols: usize,
    /// Seats per desk (1 = single desks, 2 = pairs, 3 = desks of three).
    pub pair: usize,
    /// Unused seats (row, col).
    pub empty: Vec<(usize, usize)>,
}

impl Layout {
    /// Is (r, c) a seat a student can sit in?
    pub fn is_seat(&self, r: usize, c: usize) -> bool {
        r < self.rows && c < self.cols && !self.empty.contains(&(r, c))
    }
    /// Seats in row-major order.
    pub fn seats(&self) -> Vec<(usize, usize)> {
        let mut v = Vec::new();
        for r in 0..self.rows {
            for c in 0..self.cols {
                if self.is_seat(r, c) {
                    v.push((r, c));
                }
            }
        }
        v
    }
}

/// A rule the teacher sets. Students are indices into [`Problem::students`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// Keep apart: not neighbours (seats: not in any of the eight seats around; groups: not
    /// in the same group).
    Apart(usize, usize),
    /// Keep together: desk partners (seats; side by side when desks are single) or the
    /// same group.
    Together(usize, usize),
    /// Seats only: sit in the first `rows` rows.
    Front { student: usize, rows: usize },
    /// Seats only: this seat.
    Seat { student: usize, row: usize, col: usize },
    /// Groups only: this group (0-based).
    Group { student: usize, group: usize },
}

/// How strictly to avoid last time's partners or group mates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Strength {
    /// Not at all.
    Off,
    /// Never together again (a rule like any other: it can be reported as clashing).
    Hard,
    /// As few repeats as possible.
    Soft,
}

/// A pair that was together last time (partners or group mates), resolved to the current
/// students.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrevPair {
    /// First student.
    pub a: usize,
    /// Second student.
    pub b: usize,
    /// Which record it came from (as the record calls itself).
    pub record: String,
}

/// Everything the solver and the checker need.
#[derive(Clone, Debug)]
pub struct Problem {
    /// Seats or groups.
    pub mode: Mode,
    /// The class.
    pub students: Vec<Student>,
    /// The room (seats mode).
    pub layout: Layout,
    /// Group sizes, group 0 first (groups mode).
    pub group_sizes: Vec<usize>,
    /// The rules, in the order given.
    pub rules: Vec<Rule>,
    /// Pairs to keep apart because they were together last time.
    pub previous: Vec<PrevPair>,
    /// How strictly.
    pub avoid_previous: Strength,
    /// Groups: spread boys and girls evenly; seats: desk partners of different gender.
    pub balance_gender: bool,
    /// Groups: spread levels evenly; seats: desk partners of different level.
    pub balance_level: bool,
    /// Seats: leave the unused seats at the back.
    pub fill_front: bool,
    /// Which of the many arrangements (같은 조건, 다른 배치).
    pub seed: u64,
    /// Work budget in solver conflicts.
    pub effort: u64,
    /// Names in previous records that match no current student, and similar notes.
    pub warnings: Vec<String>,
}

/// Default work budget (conflicts); the gate measures it on 4 vCPU.
pub const DEFAULT_EFFORT: u64 = 300_000;

/// Normalise a gender label: 남/여 when recognised, else trimmed as written.
pub fn normalize_gender(s: &str) -> String {
    let t = s.trim();
    let low = t.to_lowercase();
    match low.as_str() {
        "남" | "남자" | "남학생" | "남성" | "m" | "male" | "boy" | "b" => "남".into(),
        "여" | "여자" | "여학생" | "여성" | "f" | "female" | "girl" | "g" | "w" => "여".into(),
        _ => t.into(),
    }
}

fn err(m: impl Into<String>) -> String {
    m.into()
}

fn get_usize(o: &Json, k: &str) -> Result<Option<usize>, String> {
    match o.get(k) {
        None | Some(Json::Null) => Ok(None),
        Some(v) => v.as_usize().map(Some).ok_or_else(|| err(format!("{k}: 0 이상의 정수가 필요해요"))),
    }
}

fn get_str<'a>(o: &'a Json, k: &str) -> &'a str {
    o.get(k).and_then(Json::as_str).unwrap_or("")
}

fn text_of(v: Option<&Json>) -> String {
    match v {
        Some(Json::Str(s)) => s.trim().into(),
        Some(Json::Num(n)) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
        Some(Json::Num(n)) => format!("{n}"),
        _ => String::new(),
    }
}

/// Split `n` students into `g` groups as evenly as possible (larger groups first).
pub fn even_sizes(n: usize, g: usize) -> Vec<usize> {
    if g == 0 {
        return Vec::new();
    }
    let (q, r) = (n / g, n % g);
    (0..g).map(|i| q + usize::from(i < r)).collect()
}

/// Parse a problem from JSON text.
pub fn parse(text: &str) -> Result<Problem, String> {
    let j = json::parse(text)?;
    from_json(&j)
}

/// Parse a problem from a JSON value.
pub fn from_json(j: &Json) -> Result<Problem, String> {
    let mode = match get_str(j, "mode") {
        "" | "seats" => Mode::Seats,
        "groups" => Mode::Groups,
        m => return Err(format!("mode: '{m}' (seats 또는 groups)")),
    };
    let mut students = Vec::new();
    for (i, s) in j.get("students").and_then(Json::as_arr).unwrap_or(&[]).iter().enumerate() {
        let st = match s {
            Json::Str(name) => Student { name: name.trim().into(), ..Student::default() },
            Json::Obj(_) => Student {
                name: text_of(s.get("name")),
                number: text_of(s.get("number")),
                gender: normalize_gender(&text_of(s.get("gender"))),
                level: text_of(s.get("level")),
            },
            _ => return Err(format!("students[{i}]: 이름이나 객체가 필요해요")),
        };
        if st.name.is_empty() {
            return Err(format!("{}번째 학생의 이름이 비어 있어요", i + 1));
        }
        students.push(st);
    }
    if students.is_empty() {
        return Err(err("학생 명단이 비어 있어요"));
    }
    if students.len() > MAX_STUDENTS {
        return Err(format!("학생은 {MAX_STUDENTS}명까지 다룰 수 있어요"));
    }
    let n = students.len();

    let mut layout = Layout { rows: 0, cols: 0, pair: 2, empty: Vec::new() };
    if let Some(l) = j.get("layout") {
        layout.rows = get_usize(l, "rows")?.unwrap_or(0);
        layout.cols = get_usize(l, "cols")?.unwrap_or(0);
        layout.pair = get_usize(l, "pair")?.unwrap_or(2).max(1);
        for e in l.get("empty").and_then(Json::as_arr).unwrap_or(&[]) {
            let a = e.as_arr().unwrap_or(&[]);
            match (a.first().and_then(Json::as_usize), a.get(1).and_then(Json::as_usize)) {
                (Some(r), Some(c)) if !layout.empty.contains(&(r, c)) => layout.empty.push((r, c)),
                (Some(_), Some(_)) => {}
                _ => return Err(err("layout.empty: [줄, 칸] 쌍이 필요해요")),
            }
        }
    }
    let mut group_sizes = Vec::new();
    if mode == Mode::Seats {
        if layout.rows == 0 || layout.cols == 0 || layout.rows > MAX_SIDE || layout.cols > MAX_SIDE {
            return Err(format!("교실은 1~{MAX_SIDE}줄, 1~{MAX_SIDE}칸이어야 해요"));
        }
        if layout.pair > layout.cols {
            layout.pair = layout.cols;
        }
    } else {
        let g = j.get("groups");
        let count = g.map(|g| get_usize(g, "count")).transpose()?.flatten();
        let size = g.map(|g| get_usize(g, "size")).transpose()?.flatten();
        let sizes = g.and_then(|g| g.get("sizes")).and_then(Json::as_arr);
        if let Some(sz) = sizes {
            for v in sz {
                group_sizes.push(v.as_usize().ok_or_else(|| err("groups.sizes: 정수가 필요해요"))?);
            }
            if group_sizes.iter().sum::<usize>() != n {
                return Err(format!("모둠 인원의 합({})이 학생 수({n})와 달라요", group_sizes.iter().sum::<usize>()));
            }
        } else if let Some(c) = count.filter(|&c| c > 0) {
            group_sizes = even_sizes(n, c.min(n));
        } else if let Some(k) = size.filter(|&k| k > 0) {
            group_sizes = even_sizes(n, n.div_ceil(k));
        } else {
            return Err(err("모둠 수나 모둠당 인원을 정해 주세요"));
        }
        if group_sizes.is_empty() || group_sizes.len() > MAX_GROUPS || group_sizes.contains(&0) {
            return Err(format!("모둠은 1~{MAX_GROUPS}개, 모둠마다 1명 이상이어야 해요"));
        }
    }

    let mut warnings = Vec::new();
    let mut rules = Vec::new();
    let check = |s: usize| if s < n { Ok(s) } else { Err(format!("규칙의 학생 번호 {s}가 명단에 없어요")) };
    for (i, r) in j.get("rules").and_then(Json::as_arr).unwrap_or(&[]).iter().enumerate() {
        let ty = get_str(r, "type");
        let a = get_usize(r, "a")?;
        let b = get_usize(r, "b")?;
        let s = get_usize(r, "student")?;
        let rule = match ty {
            "apart" | "together" => {
                let (Some(a), Some(b)) = (a, b) else { return Err(format!("rules[{i}]: a와 b가 필요해요")) };
                let (a, b) = (check(a)?, check(b)?);
                if a == b {
                    return Err(format!("rules[{i}]: 같은 학생을 두 번 골랐어요"));
                }
                if ty == "apart" { Rule::Apart(a, b) } else { Rule::Together(a, b) }
            }
            "front" => {
                let st = check(s.ok_or_else(|| format!("rules[{i}]: student가 필요해요"))?)?;
                Rule::Front { student: st, rows: get_usize(r, "rows")?.unwrap_or(1).max(1) }
            }
            "seat" => {
                let st = check(s.ok_or_else(|| format!("rules[{i}]: student가 필요해요"))?)?;
                let (Some(row), Some(col)) = (get_usize(r, "row")?, get_usize(r, "col")?) else {
                    return Err(format!("rules[{i}]: row와 col이 필요해요"));
                };
                Rule::Seat { student: st, row, col }
            }
            "group" => {
                let st = check(s.ok_or_else(|| format!("rules[{i}]: student가 필요해요"))?)?;
                let g = get_usize(r, "group")?.ok_or_else(|| format!("rules[{i}]: group이 필요해요"))?;
                Rule::Group { student: st, group: g }
            }
            t => return Err(format!("rules[{i}]: 모르는 규칙 '{t}'")),
        };
        let fits = match (&rule, mode) {
            (Rule::Front { .. } | Rule::Seat { .. }, Mode::Groups) => false,
            (Rule::Group { .. }, Mode::Seats) => false,
            _ => true,
        };
        if fits {
            rules.push(rule);
        } else {
            warnings.push(format!("{}번째 규칙은 {}에는 쓰지 않아요", i + 1, if mode == Mode::Seats { "자리 배치" } else { "모둠 편성" }));
        }
    }

    let avoid_previous = match get_str(j, "avoid_previous") {
        "" | "hard" => Strength::Hard,
        "soft" => Strength::Soft,
        "off" => Strength::Off,
        s => return Err(format!("avoid_previous: '{s}' (hard, soft, off)")),
    };
    let mut previous = Vec::new();
    if avoid_previous != Strength::Off {
        for rec in j.get("previous").and_then(Json::as_arr).unwrap_or(&[]) {
            let label = get_str(rec, "label").to_string();
            let rec_mode = get_str(rec, "mode");
            if !rec_mode.is_empty() && rec_mode != mode.name() {
                warnings.push(format!(
                    "'{label}'은 {} 기록이라 이번 {}에는 쓰지 않았어요",
                    if rec_mode == "seats" { "자리 배치" } else { "모둠 편성" },
                    if mode == Mode::Seats { "자리 배치" } else { "모둠 편성" }
                ));
                continue;
            }
            let mut missing: Vec<String> = Vec::new();
            for p in rec.get("pairs").and_then(Json::as_arr).unwrap_or(&[]) {
                let two = p.as_arr().unwrap_or(&[]);
                if two.len() != 2 {
                    return Err(err("previous.pairs: 두 학생씩 묶어 주세요"));
                }
                let found: Vec<Option<usize>> = two.iter().map(|x| find_student(&students, x)).collect();
                match (found[0], found[1]) {
                    (Some(a), Some(b)) if a != b => {
                        let (a, b) = (a.min(b), a.max(b));
                        if !previous.iter().any(|q: &PrevPair| q.a == a && q.b == b) {
                            previous.push(PrevPair { a, b, record: label.clone() });
                        }
                    }
                    _ => {
                        for (k, f) in found.iter().enumerate() {
                            if f.is_none() {
                                let nm = text_of(two[k].get("name").or(Some(&two[k])));
                                if !missing.contains(&nm) {
                                    missing.push(nm);
                                }
                            }
                        }
                    }
                }
            }
            if !missing.is_empty() {
                warnings.push(format!("'{label}'의 {}은(는) 지금 명단에 없어서 뺐어요", missing.join(", ")));
            }
        }
    }
    if rules.len() + previous.len() > MAX_RULES {
        return Err(format!("규칙은 {MAX_RULES}개까지 다룰 수 있어요"));
    }
    let bal = j.get("balance");
    let flag = |o: Option<&Json>, k: &str, d: bool| o.and_then(|o| o.get(k)).and_then(Json::as_bool).unwrap_or(d);
    Ok(Problem {
        mode,
        students,
        layout,
        group_sizes,
        rules,
        previous,
        avoid_previous,
        balance_gender: flag(bal, "gender", false),
        balance_level: flag(bal, "level", false),
        fill_front: j.get("fill_front").and_then(Json::as_bool).unwrap_or(true),
        seed: j.get("seed").and_then(Json::as_f64).filter(|s| *s >= 0.0).map_or(1, |s| s as u64),
        effort: j.get("effort").and_then(Json::as_f64).filter(|s| *s >= 1.0).map_or(DEFAULT_EFFORT, |s| (s as u64).min(50_000_000)),
        warnings,
    })
}

/// Find a student named in a record: `{"name", "number"}` or a bare name. The number
/// decides between equal names; a name that is not unique and has no matching number is
/// not matched.
pub fn find_student(students: &[Student], who: &Json) -> Option<usize> {
    let (name, number) = match who {
        Json::Str(s) => (s.trim().to_string(), String::new()),
        _ => (text_of(who.get("name")), text_of(who.get("number"))),
    };
    let same: Vec<usize> = (0..students.len()).filter(|&i| students[i].name == name).collect();
    match same.len() {
        0 => None,
        1 => Some(same[0]),
        _ => same.into_iter().find(|&i| !number.is_empty() && students[i].number == number),
    }
}

impl Problem {
    /// How to name student `i` in a message: the name, with the number when the name is
    /// shared.
    pub fn who(&self, i: usize) -> String {
        let s = &self.students[i];
        let shared = self.students.iter().filter(|t| t.name == s.name).count() > 1;
        if shared && !s.number.is_empty() { format!("{}({}번)", s.name, s.number) } else { s.name.clone() }
    }

    /// Seats in the room (seats mode) or groups (groups mode).
    pub fn slots(&self) -> usize {
        match self.mode {
            Mode::Seats => self.layout.seats().len(),
            Mode::Groups => self.group_sizes.len(),
        }
    }

    /// Words for a rule, as the page and the report show it.
    pub fn rule_label(&self, r: &Rule) -> String {
        match *r {
            Rule::Apart(a, b) => format!("{}·{} 떨어뜨리기", self.who(a), self.who(b)),
            Rule::Together(a, b) => match self.mode {
                Mode::Groups => format!("{}·{} 같은 모둠", self.who(a), self.who(b)),
                Mode::Seats if self.layout.pair >= 2 => format!("{}·{} 짝으로", self.who(a), self.who(b)),
                Mode::Seats => format!("{}·{} 옆자리로", self.who(a), self.who(b)),
            },
            Rule::Front { student, rows } => format!("{} 앞쪽 {}줄 안", self.who(student), rows),
            Rule::Seat { student, row, col } => format!("{} 자리 고정 ({}줄 {}번째 칸)", self.who(student), row + 1, col + 1),
            Rule::Group { student, group } => format!("{} {}모둠에", self.who(student), group + 1),
        }
    }

    /// Words for a previous pair.
    pub fn previous_label(&self, p: &PrevPair) -> String {
        let what = match self.mode {
            Mode::Seats if self.layout.pair >= 2 => "짝",
            Mode::Seats => "옆자리",
            Mode::Groups => "같은 모둠",
        };
        format!("지난번 {what} {}·{} 피하기", self.who(p.a), self.who(p.b))
    }
}
