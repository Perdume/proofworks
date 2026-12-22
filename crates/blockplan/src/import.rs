//! Course registration results (수강신청 결과) from a table, in the shapes schools keep them:
//!
//! - **marks**: one row per student, one column per course, a mark where the student chose
//!   it (`O`, `○`, `V`, `✓`, `1`, `신청`; a number is read as a choice rank, so any number
//!   above 0 counts);
//! - **names**: one row per student, the chosen course names in the cells (`선택1`, `선택2`,
//!   ... or a Google Forms checkbox answer `물리학, 화학` in one cell);
//! - **rows**: one row per choice (학번, 과목), as registration systems export them.
//!
//! The student is named by a `학번` column, or 학년·반·번호 columns put together
//! (`2`, `3`, `7` → `20307`), or else the name. Course names that differ only in spaces
//! (`사회와 문화`, `사회와문화`) are one course, shown as most students wrote it.
//!
//! A marks table often has its courses under 선택군 labels (`1군(택1)` over 물리학Ⅰ, 화학Ⅰ,
//! ...): the labels in the header row with the course names in the row under it (학번 and
//! 이름 merged down over both), or in a row over the header row. Either way the courses are
//! read from their own row, the labels become [`Group`]s, and a student who did not pick as
//! many of a group as its label says (`택1`, `택1~2`, `2과목`) is reported. A names table
//! (a form's answers) has its 선택군 in the questions: a column headed `1군 (택1)` or
//! `[2군] 다음 중 2과목` holds the choices of that group.

use crate::table::{key, norm};

/// How the table holds the choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// A column per course, marks in the cells.
    Marks,
    /// Course names in the cells of each student's row.
    Names,
    /// A row per choice.
    Rows,
}

impl Layout {
    /// Short code: `marks`, `names`, `rows`.
    pub fn code(self) -> &'static str {
        match self {
            Layout::Marks => "marks",
            Layout::Names => "names",
            Layout::Rows => "rows",
        }
    }

    /// For people.
    pub fn words(self) -> &'static str {
        match self {
            Layout::Marks => "과목마다 한 열, 고른 과목에 표시",
            Layout::Names => "학생마다 한 줄, 고른 과목 이름을 칸마다",
            Layout::Rows => "선택 하나에 한 줄 (학번, 과목)",
        }
    }
}

/// One student's registration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Student {
    /// Student number (학번), or the name when the table has none.
    pub id: String,
    /// Name, if the table has one.
    pub name: String,
    /// Chosen courses, as shown in [`Registration::courses`], in table order.
    pub courses: Vec<String>,
}

/// A course somebody chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Course {
    /// Name as most students wrote it.
    pub name: String,
    /// Students who chose it.
    pub count: usize,
    /// Other spellings merged into it.
    pub variants: Vec<String>,
}

/// A 선택군: the courses under one label of the row over the course names (or, in a names
/// table, the courses named in the columns its question heads), and how many of them a
/// student picks when the label says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// The label, as written.
    pub name: String,
    /// How many of its courses a student picks, at least and at most, when the label says
    /// ([`pick_of`]).
    pub pick: Option<(u32, u32)>,
    /// Its courses that someone chose, as shown in [`Registration::courses`], in table order
    /// (in a names table, most chosen first, as [`Registration::courses`]).
    pub courses: Vec<String>,
}

/// What [`import`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Registration {
    /// The table's shape.
    pub layout: Layout,
    /// Header row (index into the table's rows).
    pub header: usize,
    /// Row of the course names: the header row, or the row under it when the header row holds
    /// 선택군 labels over them.
    pub course_row: usize,
    /// Row of the 선택군 labels over the course names, if any: the header row (also where a
    /// names table's questions are 선택군), or the row over it.
    pub group_row: Option<usize>,
    /// Columns that name the student: 학번, or 학년·반·번호, or the name.
    pub id_cols: Vec<usize>,
    /// Name column.
    pub name_col: Option<usize>,
    /// Columns read for choices.
    pub data_cols: Vec<usize>,
    /// 선택군 from the row of labels over the course names, or from the questions of a names
    /// table, in table order (none without them, or in a table of one row per choice).
    pub groups: Vec<Group>,
    /// Students with at least one choice, in table order.
    pub students: Vec<Student>,
    /// Courses, most chosen first (then by name).
    pub courses: Vec<Course>,
    /// Notes for the reader.
    pub warnings: Vec<String>,
}

fn is_one_of(h: &str, words: &[&str]) -> bool {
    let k = key(h);
    words.iter().any(|w| k == *w)
}

fn id_header(h: &str) -> bool {
    let k = key(h);
    is_one_of(h, &["학번", "수험번호", "학생번호", "학적번호", "id", "studentid"]) || k.ends_with("학번")
}

fn name_header(h: &str) -> bool {
    let k = key(h);
    is_one_of(h, &["이름", "성명", "학생명", "학생이름", "학생성명", "name"])
        || k.ends_with("이름")
        || k.ends_with("성명")
}

fn grade_header(h: &str) -> bool {
    is_one_of(h, &["학년"])
}

fn class_header(h: &str) -> bool {
    is_one_of(h, &["반", "학급"])
}

fn number_header(h: &str) -> bool {
    is_one_of(h, &["번호", "번", "출석번호", "no", "no."])
}

/// Columns a form adds that are not choices (and a table's totals).
fn ignored_header(h: &str) -> bool {
    let k = key(h);
    [
        "타임스탬프",
        "timestamp",
        "이메일",
        "email",
        "e-mail",
        "제출",
        "응답",
        "점수",
        "비고",
        "연락처",
        "전화",
        "성별",
        "순번",
        "연번",
        "합계",
        "총계",
        "소계",
        "신청수",
        "선택수",
        "과목수",
        "학점수",
        "총학점",
    ]
    .iter()
    .any(|w| k.contains(w))
        || k == "계"
}

/// How many courses a 선택군 label says a student picks, at least and at most: `택1`,
/// `택 2`, `택일`, `택1~2`, `2과목`, `1-2과목`; none when it does not say (`A군`, `선택1`).
pub fn pick_of(label: &str) -> Option<(u32, u32)> {
    let k: Vec<char> = key(label).chars().collect();
    let dash = |c: char| matches!(c, '~' | '-' | '–' | '∼' | '〜');
    // a number at `i`: its value and where it ends
    let num = |i: usize| -> Option<(u32, usize)> {
        let e = (i..k.len()).find(|&j| !k[j].is_ascii_digit()).unwrap_or(k.len());
        if e == i || e - i > 2 {
            return None;
        }
        Some((k[i..e].iter().collect::<String>().parse().ok()?, e))
    };
    // a number or a range of two at `i`, and where it ends
    let range = |i: usize| -> Option<(u32, u32, usize)> {
        let (a, j) = num(i)?;
        match k.get(j) {
            Some(&c) if dash(c) => num(j + 1).map_or(Some((a, a, j)), |(b, e)| Some((a, b, e))),
            _ => Some((a, a, j)),
        }
    };
    let fits = |(a, b): (u32, u32)| (1 <= a && a <= b && b <= 20).then_some((a, b));
    for i in 0..k.len() {
        // 택 of 선택 is no count
        if k[i] == '택' && (i == 0 || k[i - 1] != '선') {
            if k.get(i + 1) == Some(&'일') {
                return Some((1, 1));
            }
            if let Some((a, b, _)) = range(i + 1) {
                return fits((a, b));
            }
        }
    }
    for i in 0..k.len() {
        if k[i].is_ascii_digit() && (i == 0 || !(k[i - 1].is_ascii_digit() || dash(k[i - 1]))) {
            if let Some((a, b, e)) = range(i) {
                if k.get(e) == Some(&'과') && k.get(e + 1) == Some(&'목') {
                    return fits((a, b));
                }
            }
        }
    }
    None
}

/// A label of a row over course names that reads as a 선택군 (`1군`, `택2`, `2과목`).
fn group_like(label: &str) -> bool {
    key(label).contains('군') || pick_of(label).is_some()
}

fn course_header(h: &str) -> bool {
    let k = key(h);
    ["과목", "교과", "강좌", "course", "subject"].iter().any(|w| k.contains(w))
}

const POSITIVE: &[&str] =
    &["o", "○", "◯", "●", "◎", "v", "✓", "✔", "☑", "■", "y", "yes", "예", "신청", "선택", "수강", "희망", "true"];
const NEGATIVE: &[&str] = &["x", "×", "✕", "✗", "n", "no", "아니오", "아니요", "미신청", "미선택", "-", "－", "false"];
const NOTHING: &[&str] = &["없음", "-", "－", "미선택", "선택안함", "선택없음", "해당없음", "x"];

/// A cell of a marks table: `Some(true)` chosen, `Some(false)` not, `None` not a mark.
fn mark(cell: &str) -> Option<bool> {
    let k = key(cell);
    if k.is_empty() {
        return Some(false);
    }
    if POSITIVE.contains(&k.as_str()) {
        return Some(true);
    }
    if NEGATIVE.contains(&k.as_str()) {
        return Some(false);
    }
    // A number: 0 is no, a rank or a count above 0 is yes.
    if k.bytes().all(|b| b.is_ascii_digit()) && k.len() <= 3 {
        return Some(k.bytes().any(|b| b != b'0'));
    }
    None
}

/// Are 90% of the filled cells of `cols` in `rows` marks (and some filled, in two columns
/// or more)?
fn mostly_marks(rows: &[Vec<String>], cols: &[usize]) -> bool {
    let (mut marks, mut filled) = (0usize, 0usize);
    for r in rows {
        for &c in cols {
            let v = cell(r, c);
            if !v.trim().is_empty() {
                filled += 1;
                if mark(v).is_some() {
                    marks += 1;
                }
            }
        }
    }
    cols.len() >= 2 && filled > 0 && marks * 10 >= filled * 9
}

fn find_header(rows: &[Vec<String>]) -> Option<usize> {
    rows.iter().take(15).position(|r| r.iter().any(|c| id_header(c) || name_header(c)))
}

fn cell(row: &[String], c: usize) -> &str {
    row.get(c).map_or("", |s| s.as_str())
}

/// The columns that name a student, under the header row.
struct Who {
    header: usize,
    id_cols: Vec<usize>,
    name_col: Option<usize>,
    /// Every column read for who the student is (학번, 학년·반·번호, name).
    used: Vec<usize>,
}

fn who(rows: &[Vec<String>]) -> Result<Who, String> {
    let Some(header) = find_header(rows) else {
        return Err("머리글 줄을 찾지 못했어요: 표 위쪽에 '학번'이나 '이름' 칸이 있어야 해요".into());
    };
    let head = &rows[header];
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let h = |c: usize| cell(head, c);
    let id_col = (0..width).find(|&c| id_header(h(c)));
    let name_col = (0..width).find(|&c| name_header(h(c)));
    let grade_col = (0..width).find(|&c| grade_header(h(c)));
    let class_col = (0..width).find(|&c| class_header(h(c)));
    let number_col = (0..width).find(|&c| number_header(h(c)));
    let id_cols: Vec<usize> = match (id_col, grade_col, class_col, number_col) {
        (Some(c), ..) => vec![c],
        (None, g, Some(k), Some(n)) => g.into_iter().chain([k, n]).collect(),
        _ => Vec::new(),
    };
    if id_cols.is_empty() && name_col.is_none() {
        return Err("학번(또는 학년·반·번호)이나 이름 칸을 찾지 못했어요".into());
    }
    let used: Vec<usize> =
        id_cols.iter().copied().chain(name_col).chain(grade_col).chain(class_col).chain(number_col).collect();
    Ok(Who { header, id_cols, name_col, used })
}

impl Who {
    /// Is every cell of `row` that names a student blank, or a header word (the header row
    /// written again under a merged one)?
    fn blank(&self, row: &[String]) -> bool {
        self.used.iter().all(|&c| {
            let v = cell(row, c);
            v.trim().is_empty()
                || id_header(v)
                || name_header(v)
                || grade_header(v)
                || class_header(v)
                || number_header(v)
        })
    }

    /// The student's id: 학번, or 학년·반·번호 put together, or the name.
    fn id_of(&self, r: &[String]) -> String {
        match self.id_cols.len() {
            0 => norm(cell(r, self.name_col.unwrap_or(0))),
            1 => norm(cell(r, self.id_cols[0])),
            _ => {
                let parts: Vec<String> = self.id_cols.iter().map(|&c| norm(cell(r, c))).collect();
                if parts.iter().any(String::is_empty) {
                    return String::new();
                }
                let nums: Option<Vec<u32>> =
                    parts.iter().map(|p| p.trim_end_matches(['반', '번', '학']).parse().ok()).collect();
                match nums {
                    Some(n) if n.len() == 3 => format!("{}{:02}{:02}", n[0], n[1], n[2]),
                    Some(n) if n.len() == 2 => format!("{:02}{:02}", n[0], n[1]),
                    _ => parts.join("-"),
                }
            }
        }
    }

    fn name_of(&self, r: &[String]) -> String {
        self.name_col.map(|c| norm(cell(r, c))).unwrap_or_default()
    }
}

/// The row of the course names, and the row of 선택군 labels over them if any: the row
/// under the header row when the header row holds labels over names (a merged label over
/// several, or one that reads as a 선택군) and marks follow; else the header row, with the
/// row over it when it holds labels over the courses only (two or more, or one that says how
/// many to pick).
fn course_rows(rows: &[Vec<String>], w: &Who, width: usize) -> (usize, Option<usize>) {
    let header = w.header;
    let free: Vec<usize> = (0..width).filter(|c| !w.used.contains(c)).collect();
    if let Some(next) = rows.get(header + 1) {
        let filled: Vec<usize> = free.iter().copied().filter(|&c| !cell(next, c).trim().is_empty()).collect();
        let names = filled
            .iter()
            .filter(|&&c| mark(cell(next, c)).is_none() && cell(next, c).chars().any(char::is_alphabetic))
            .count();
        let labels = filled.iter().any(|&c| {
            let l = cell(&rows[header], c);
            l.trim().is_empty() || group_like(l)
        });
        if w.blank(next) && names >= 2 && names * 10 >= filled.len() * 9 && labels {
            let head = |c: usize| if cell(next, c).trim().is_empty() { cell(&rows[header], c) } else { cell(next, c) };
            let cols: Vec<usize> = free.iter().copied().filter(|&c| !ignored_header(head(c))).collect();
            if mostly_marks(rows.get(header + 2..).unwrap_or(&[]), &cols) {
                return (header + 1, Some(header));
            }
        }
    }
    if header > 0 {
        let over = &rows[header - 1];
        let labels: Vec<&str> = free.iter().map(|&c| cell(over, c)).filter(|l| !l.trim().is_empty()).collect();
        if w.used.iter().all(|&c| cell(over, c).trim().is_empty())
            && (labels.len() >= 2 || labels.iter().any(|l| pick_of(l).is_some()))
        {
            return (header, Some(header - 1));
        }
    }
    (header, None)
}

/// Read the registration from table rows.
pub fn import(rows: &[Vec<String>]) -> Result<Registration, String> {
    let w = who(rows)?;
    let header = w.header;
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let (course_row, group_row) = course_rows(rows, &w, width);
    // each column's header: its course name, from the row of the names when it has one
    let head: Vec<String> = (0..width)
        .map(|c| {
            let v = cell(&rows[course_row], c);
            if v.trim().is_empty() { cell(&rows[header], c).to_string() } else { v.to_string() }
        })
        .collect();
    let h = |c: usize| cell(&head, c);
    let data_all: Vec<usize> = (0..width).filter(|c| !w.used.contains(c) && !ignored_header(h(*c))).collect();
    let body = &rows[course_row + 1..];
    let mut warnings = Vec::new();
    let ids: Vec<String> = body.iter().map(|r| w.id_of(r)).collect();
    let nonempty = ids.iter().filter(|s| !s.is_empty()).count();
    let mut distinct: Vec<&str> = ids.iter().filter(|s| !s.is_empty()).map(String::as_str).collect();
    distinct.sort_unstable();
    distinct.dedup();
    let repeated = nonempty - distinct.len();

    // Shape.
    let marks_ok = mostly_marks(body, &data_all);
    let layout = if repeated * 10 > nonempty * 3 && !marks_ok {
        Layout::Rows
    } else if marks_ok {
        Layout::Marks
    } else {
        Layout::Names
    };
    let data_cols: Vec<usize> = match layout {
        Layout::Rows => {
            let c = data_all.iter().copied().find(|&c| course_header(h(c))).or_else(|| data_all.first().copied());
            c.into_iter().collect()
        }
        // a column of marks names its course in its header: one without is none (a count)
        Layout::Marks => data_all.iter().copied().filter(|&c| !h(c).trim().is_empty()).collect(),
        Layout::Names => data_all.clone(),
    };
    if data_cols.is_empty() {
        return Err("과목이 적힌 칸을 찾지 못했어요".into());
    }

    // Raw choices per student, in first-seen order of students.
    let mut order: Vec<String> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    let mut raw: Vec<Vec<String>> = Vec::new();
    let mut index: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let (mut no_id, mut replaced) = (0usize, 0usize);
    for (r, id) in body.iter().zip(&ids) {
        if id.is_empty() {
            if data_cols.iter().any(|&c| !cell(r, c).trim().is_empty()) {
                no_id += 1;
            }
            continue;
        }
        let mut picks: Vec<String> = Vec::new();
        for &c in &data_cols {
            let v = cell(r, c);
            match layout {
                Layout::Marks => {
                    if mark(v) == Some(true) {
                        picks.push(norm(h(c)));
                    }
                }
                _ => {
                    for part in v.split([',', ';', '\n']) {
                        let p = norm(part);
                        if !p.is_empty() && !NOTHING.contains(&key(&p).as_str()) {
                            picks.push(p);
                        }
                    }
                }
            }
        }
        let name = w.name_of(r);
        match index.get(id) {
            Some(&i) if layout == Layout::Rows => raw[i].extend(picks),
            Some(&i) => {
                // A second answer from the same student (a form sent twice): the later one wins.
                replaced += 1;
                raw[i] = picks;
                if !name.is_empty() {
                    names[i] = name;
                }
            }
            None => {
                index.insert(id.clone(), order.len());
                order.push(id.clone());
                names.push(name);
                raw.push(picks);
            }
        }
    }
    if no_id > 0 {
        warnings.push(format!("학번(또는 이름)이 비어 있는 줄 {no_id}개는 뺐어요"));
    }
    if replaced > 0 {
        warnings.push(format!("같은 학생이 두 번 나온 줄 {replaced}개는 뒤의 줄로 바꿨어요"));
    }

    // Course names: spellings that differ only in spaces are one course.
    let mut spell: Vec<(String, Vec<(String, usize)>)> = Vec::new(); // key -> spellings with counts
    let mut by_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for picks in &raw {
        for p in picks {
            let k = key(p);
            let i = *by_key.entry(k.clone()).or_insert_with(|| {
                spell.push((k, Vec::new()));
                spell.len() - 1
            });
            match spell[i].1.iter_mut().find(|(s, _)| s == p) {
                Some(x) => x.1 += 1,
                None => spell[i].1.push((p.clone(), 1)),
            }
        }
    }
    let shown: Vec<String> = spell
        .iter()
        .map(|(_, v)| {
            v.iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|x| x.0.clone()).unwrap_or_default()
        })
        .collect();
    let mut students = Vec::new();
    let (mut repeats, mut empty) = (0usize, 0usize);
    let mut counts = vec![0usize; spell.len()];
    for ((id, name), picks) in order.into_iter().zip(names).zip(raw) {
        let mut courses: Vec<String> = Vec::new();
        let mut seen: Vec<usize> = Vec::new();
        for p in &picks {
            let i = by_key[&key(p)];
            if seen.contains(&i) {
                repeats += 1;
                continue;
            }
            seen.push(i);
            counts[i] += 1;
            courses.push(shown[i].clone());
        }
        if courses.is_empty() {
            empty += 1;
            continue;
        }
        students.push(Student { id, name, courses });
    }
    if repeats > 0 {
        warnings.push(format!("한 학생이 같은 과목을 두 번 고른 {repeats}곳은 한 번으로 셌어요"));
    }
    if empty > 0 {
        warnings.push(format!("고른 과목이 없는 학생 {empty}명은 뺐어요"));
    }
    if students.is_empty() {
        return Err("고른 과목이 있는 학생을 찾지 못했어요".into());
    }
    let mut courses: Vec<Course> = spell
        .iter()
        .enumerate()
        .filter(|&(i, _)| counts[i] > 0)
        .map(|(i, (_, v))| Course {
            name: shown[i].clone(),
            count: counts[i],
            variants: v.iter().map(|x| x.0.clone()).filter(|s| *s != shown[i]).collect(),
        })
        .collect();
    courses.sort_by(|a, b| b.count.cmp(&a.count).then(a.name.cmp(&b.name)));
    let merged: Vec<String> = courses
        .iter()
        .filter(|c| !c.variants.is_empty())
        .map(|c| format!("{} ({})", c.name, c.variants.join(", ")))
        .collect();
    if !merged.is_empty() {
        warnings.push(format!("띄어쓰기만 다른 과목 이름을 합쳤어요: {}", merged.join("; ")));
    }

    // 선택군: each label over the course columns up to the next (a column that is no course,
    // or whose name is not in the row of names, ends it); in a names table without such a
    // row, each question that reads as one (`1군 (택1)`) over its own column.
    let mut label: Vec<Option<String>> = vec![None; width];
    let group_row = match (layout, group_row) {
        (Layout::Rows, _) => None,
        (_, Some(g)) => {
            let mut current: Option<String> = None;
            for (c, l) in label.iter_mut().enumerate() {
                let named = course_row == header || !cell(&rows[course_row], c).trim().is_empty();
                if !data_cols.contains(&c) || !named {
                    current = None;
                    continue;
                }
                let v = norm(cell(&rows[g], c));
                if !v.is_empty() {
                    current = Some(v);
                }
                l.clone_from(&current);
            }
            Some(g)
        }
        (Layout::Names, None) => {
            for &c in &data_cols {
                if group_like(h(c)) {
                    label[c] = Some(norm(h(c)));
                }
            }
            Some(header)
        }
        (Layout::Marks, None) => None,
    };
    let mut groups: Vec<Group> = Vec::new();
    let mut members: Vec<Vec<usize>> = Vec::new(); // per group, indices into `spell`
    for (c, l) in label.iter().enumerate() {
        let Some(l) = l else { continue };
        let i = groups.iter().position(|x| x.name == *l).unwrap_or_else(|| {
            groups.push(Group { pick: pick_of(l), name: l.clone(), courses: Vec::new() });
            members.push(Vec::new());
            groups.len() - 1
        });
        let mut add = |p: &str| {
            if let Some(&k) = by_key.get(&key(&norm(p))) {
                if counts[k] > 0 && !members[i].contains(&k) {
                    members[i].push(k);
                }
            }
        };
        match layout {
            Layout::Marks => add(h(c)),
            _ => {
                for r in body {
                    for part in cell(r, c).split([',', ';', '\n']) {
                        add(part);
                    }
                }
            }
        }
    }
    for (g, m) in groups.iter_mut().zip(&members) {
        g.courses = match layout {
            Layout::Names => {
                courses.iter().filter(|c| m.iter().any(|&k| shown[k] == c.name)).map(|c| c.name.clone()).collect()
            }
            _ => m.iter().map(|&k| shown[k].clone()).collect(),
        };
    }
    groups.retain(|x| !x.courses.is_empty());
    if groups.len() == 1 && groups[0].pick.is_none() {
        groups.clear();
    }
    for g in &groups {
        let Some((lo, hi)) = g.pick else { continue };
        let off: Vec<(&str, usize)> = students
            .iter()
            .map(|s| (s.id.as_str(), s.courses.iter().filter(|c| g.courses.contains(c)).count()))
            .filter(|&(_, n)| n < lo as usize || n > hi as usize)
            .collect();
        if !off.is_empty() {
            let want = if lo == hi { format!("{lo}과목") } else { format!("{lo}~{hi}과목") };
            let list: Vec<String> = off.iter().take(5).map(|(id, n)| format!("{id}({n}과목)")).collect();
            let more = if off.len() > 5 { format!(" 외 {}명", off.len() - 5) } else { String::new() };
            warnings.push(format!(
                "선택군 '{}'에서 {want}이 아닌 학생 {}명: {}{more}",
                g.name,
                off.len(),
                list.join(", ")
            ));
        }
    }
    Ok(Registration {
        layout,
        header,
        course_row,
        group_row: group_row.filter(|_| !groups.is_empty()),
        id_cols: w.id_cols,
        name_col: w.name_col,
        data_cols,
        groups,
        students,
        courses,
        warnings,
    })
}

/// A list of students (학생 명단): who each is, no courses. For a grade whose students all
/// sit the same exams (1학년's 공통과목), read for its exam week.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Roster {
    /// Header row (index into the table's rows).
    pub header: usize,
    /// Columns that name the student: 학번, or 학년·반·번호, or the name.
    pub id_cols: Vec<usize>,
    /// Name column.
    pub name_col: Option<usize>,
    /// `(id, name)` of each student, in table order, each once.
    pub students: Vec<(String, String)>,
    /// Notes for the reader.
    pub warnings: Vec<String>,
}

/// Read a list of students from table rows: the columns as [`import`] finds them, any other
/// column left alone.
pub fn roster(rows: &[Vec<String>]) -> Result<Roster, String> {
    let w = who(rows)?;
    let mut students: Vec<(String, String)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    let (mut no_id, mut twice) = (0usize, 0usize);
    for r in &rows[w.header + 1..] {
        let id = w.id_of(r);
        if id.is_empty() {
            if w.used.iter().any(|&c| !cell(r, c).trim().is_empty()) {
                no_id += 1;
            }
            continue;
        }
        if !seen.insert(id.clone()) {
            twice += 1;
            continue;
        }
        students.push((id, w.name_of(r)));
    }
    let mut warnings = Vec::new();
    if w.id_cols.is_empty() {
        warnings.push(String::from(
            "학번 칸이 없어 이름으로 학생을 구별해요: 고사실 배정에는 학번(또는 학년·반·번호)이 있어야 해요",
        ));
    }
    if no_id > 0 {
        warnings.push(format!("학번(또는 이름)이 비어 있는 줄 {no_id}개는 뺐어요"));
    }
    if twice > 0 {
        warnings.push(format!("같은 학생이 두 번 나온 줄 {twice}개는 한 번으로 셌어요"));
    }
    if students.is_empty() {
        return Err("학생을 찾지 못했어요".into());
    }
    Ok(Roster { header: w.header, id_cols: w.id_cols, name_col: w.name_col, students, warnings })
}
