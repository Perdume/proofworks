//! Reading the exam timetable, the teacher list and the rooms: from an Excel workbook (every
//! visible sheet, each recognised by its headings), a CSV/TSV file in any Korean encoding,
//! or a range pasted from a spreadsheet. Also the template workbook ([`template`]).
//!
//! Timetable: `날짜 | 교시 | 1학년 | 2학년 | ...` (a column per grade holding the subject, or
//! the electives sat in that period as `물리학Ⅰ, 화학Ⅰ`), or `날짜 | 교시 | 학년 | 과목` (a row
//! per exam, several rows for a grade's electives); optional `시작`, `끝` or `시간`
//! (`09:00~09:50`). Dates left empty under a date (merged cells) carry down.
//! Teachers: `이름 | 과목 | 담임 | 감면 | 제외` (more `제외`-like columns are joined), and
//! optionally `지난 감독` (duties in earlier exams this year; `누적` of a timetable this
//! tool wrote, or its `합계` when it had no `누적`, reads as that).
//! Rooms: `고사실 | 학년 | 정감독 | 부감독`; a row named `...복도...` is a corridor duty.
//! Room use (a seating, students away from their own classrooms): `날짜 | 교시 | 고사실 |
//! 정감독 | 부감독 | 과목 | 반`, a row per room in use in a period (`감독` alone: 정 1, the
//! rest 부; 과목 empty or `자습`: students studying); a room named here needs no grade.
//! Parent proctors (학부모 감독, optional): `이름 | 자녀 반 | 올 수 있는 날짜·교시 | 횟수`
//! (자녀 반 as `2-3` or a 학번; 횟수 empty: every period they come).

use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

use crate::json::push_str;
use crate::text;

const MAX_INPUT: usize = 16 << 20;
const MAX_ROWS: usize = 3_000;

/// One exam row as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExamRow {
    /// Day as written (a date in `YYYY-MM-DD` when the cell was an Excel date).
    pub day: String,
    /// Period.
    pub period: u32,
    /// Grade.
    pub grade: u32,
    /// Subject.
    pub subject: String,
    /// Start `HH:MM` (empty if not given).
    pub start: String,
    /// End.
    pub end: String,
}

/// One teacher row as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TeacherRow {
    /// Name.
    pub name: String,
    /// Subjects.
    pub subjects: Vec<String>,
    /// Homeroom as written.
    pub homeroom: String,
    /// 감면 as written.
    pub reduce: String,
    /// Days off as written.
    pub off: String,
    /// 지난 감독 as written (empty: none written).
    pub prior: String,
}

/// One room (or corridor) row as read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RoomRow {
    /// Name.
    pub name: String,
    /// Grade (rooms) or grades (corridors).
    pub grades: Vec<u32>,
    /// 정감독 (or the number of corridor proctors).
    pub chief: usize,
    /// 부감독.
    pub assistant: usize,
    /// A corridor.
    pub hall: bool,
}

/// One room in use in one period, as read (a seating's rooms).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UseRow {
    /// Day as written (a date in `YYYY-MM-DD` when the cell was an Excel date).
    pub day: String,
    /// Period.
    pub period: u32,
    /// Room.
    pub room: String,
    /// 정감독.
    pub chief: usize,
    /// 부감독.
    pub assistant: usize,
    /// Exams sat there (empty: students studying).
    pub subjects: Vec<String>,
    /// Classes whose students sit there, as written (`1-3`).
    pub classes: Vec<String>,
}

/// One parent proctor row as read (학부모 감독).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ParentRow {
    /// Name.
    pub name: String,
    /// The child's class (or 학번) as written.
    pub child: String,
    /// The days and periods they come, as written.
    pub available: String,
    /// How many duties, as written (empty: one each period they come).
    pub duties: String,
}

/// Everything found in a file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Imported {
    /// `xlsx`, `csv`, `tsv`, `text`.
    pub format: &'static str,
    /// Exams.
    pub exams: Vec<ExamRow>,
    /// Teachers.
    pub teachers: Vec<TeacherRow>,
    /// Rooms and corridors.
    pub rooms: Vec<RoomRow>,
    /// Rooms in use period by period (a seating).
    pub uses: Vec<UseRow>,
    /// Parent proctors.
    pub parents: Vec<ParentRow>,
    /// `(sheet, kind, rows)` for each table used.
    pub found: Vec<(String, &'static str, usize)>,
    /// Notes.
    pub warnings: Vec<String>,
}

type Table = Vec<Vec<String>>;

/// Read a file (or pasted text). `kind` forces the table kind for text without headings:
/// `timetable`, `teachers`, `rooms`, `uses` or `parents`.
pub fn read(bytes: &[u8], kind: Option<&str>) -> Result<Imported, String> {
    if bytes.len() > MAX_INPUT {
        return Err("파일이 너무 커요(16 MB까지)".into());
    }
    if bytes.starts_with(&[0xD0, 0xCF, 0x11, 0xE0]) {
        return Err("옛 엑셀 파일(.xls)은 읽지 못해요. 엑셀에서 '다른 이름으로 저장'으로 .xlsx를 만들거나, 표를 복사해 붙여넣어 주세요".into());
    }
    let (tables, format): (Vec<(String, Table)>, &'static str) = if bytes.starts_with(b"PK\x03\x04") {
        (read_xlsx(bytes)?, "xlsx")
    } else {
        let t = decode(bytes);
        let (rows, f) = split_table(&t);
        (vec![(String::new(), rows)], f)
    };
    let mut out = Imported { format, ..Imported::default() };
    for (name, rows) in tables {
        let rows: Table = rows.into_iter().take(MAX_ROWS).collect();
        if rows.iter().all(|r| r.iter().all(String::is_empty)) {
            continue;
        }
        let forced = kind.filter(|k| matches!(*k, "timetable" | "teachers" | "rooms" | "uses" | "parents"));
        let (k, header) = match classify(&rows) {
            Some((k, h)) if forced.is_none_or(|f| f == k) => (k, Some(h)),
            _ => match forced {
                Some(f) => (["timetable", "teachers", "uses", "parents"].into_iter().find(|x| *x == f).unwrap_or("rooms"), None),
                None => continue,
            },
        };
        let before = (out.exams.len(), out.teachers.len(), out.rooms.len(), out.uses.len(), out.parents.len());
        match k {
            "timetable" => timetable(&rows, header, &mut out),
            "teachers" => teachers(&rows, header, &mut out),
            "uses" => uses(&rows, header, &mut out),
            "parents" => parents(&rows, header, &mut out),
            _ => rooms(&rows, header, &mut out),
        }
        let n = match k {
            "timetable" => out.exams.len() - before.0,
            "teachers" => out.teachers.len() - before.1,
            "uses" => out.uses.len() - before.3,
            "parents" => out.parents.len() - before.4,
            _ => out.rooms.len() - before.2,
        };
        out.found.push((name, k, n));
    }
    // a room without a grade is fine when the room use names it (a seating's room)
    let mut i = 0;
    while i < out.rooms.len() {
        let x = &out.rooms[i];
        if !x.hall && x.grades.is_empty() && !out.uses.iter().any(|u| u.room == x.name) {
            out.warnings.push(format!("고사실 {}의 학년을 모르겠어요: 학년 칸을 채워 주세요", x.name));
            out.rooms.remove(i);
        } else {
            i += 1;
        }
    }
    if out.found.is_empty() {
        return Err("시험 시간표, 교사 명단, 고사실 표를 찾지 못했어요. 첫 줄에 '날짜·교시·1학년', '이름·과목·담임', '고사실·학년·정감독' 같은 제목을 넣거나 양식을 받아 써 주세요".into());
    }
    Ok(out)
}

/// Text in UTF-8 (with or without BOM), UTF-16 or CP949, detected.
pub fn decode(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        if !bytes.contains(&0) {
            return s.strip_prefix('\u{feff}').unwrap_or(s).to_string();
        }
    }
    let d = hanenc::detect(bytes);
    let t = hanenc::decode_as(bytes, d.encoding).text;
    t.strip_prefix('\u{feff}').map(str::to_string).unwrap_or(t)
}

fn read_xlsx(bytes: &[u8]) -> Result<Vec<(String, Table)>, String> {
    let bad = || "엑셀 파일을 열지 못했어요(손상되었거나 암호가 걸린 파일일 수 있어요)".to_string();
    let lim = zipkit::read::Limits { max_entries: 10_000, max_central_dir: 16 << 20 };
    let ar = zipkit::read::Archive::open_with(bytes, &lim).map_err(|_| bad())?;
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let mut total = 0usize;
    for e in &ar.entries {
        let name = String::from_utf8_lossy(&e.name).into_owned();
        if e.is_dir() || !name.starts_with("xl/") || !(name.ends_with(".xml") || name.ends_with(".rels")) {
            continue;
        }
        if name.starts_with("xl/worksheets/") || name.starts_with("xl/_rels/") || name.matches('/').count() == 1 {
            let data = ar.extract(bytes, e, 64 << 20).map_err(|_| bad())?;
            total += data.len();
            if total > 160 << 20 {
                return Err("엑셀 파일이 너무 커요".into());
            }
            parts.push((name, data));
        }
    }
    let get = |n: &str| parts.iter().find(|p| p.0 == n).map(|p| p.1.as_slice());
    let wb = xlsxread::Workbook::open(&get).map_err(|_| bad())?;
    let mut out = Vec::new();
    for info in wb.sheets() {
        if info.state != xlsxread::SheetState::Visible {
            continue;
        }
        let Ok(t) = wb.read(info.index) else { continue };
        let mut rows: Table = t
            .rows
            .iter()
            .take(MAX_ROWS)
            .map(|r| {
                r.iter()
                    .map(|c| match &c.value {
                        xlsxread::Value::Date { iso, .. } => iso.clone(),
                        _ => c.display.trim().to_string(),
                    })
                    .collect()
            })
            .collect();
        // merged cells: the top-left value over the whole range
        for m in &t.merged {
            let v = rows.get(m.first_row).and_then(|r| r.get(m.first_col)).cloned().unwrap_or_default();
            for r in m.first_row..=m.last_row.min(rows.len().saturating_sub(1)) {
                for c in m.first_col..=m.last_col.min(200) {
                    if rows[r].len() <= c {
                        rows[r].resize(c + 1, String::new());
                    }
                    if rows[r][c].is_empty() {
                        rows[r][c] = v.clone();
                    }
                }
            }
        }
        out.push((info.name.clone(), rows));
    }
    Ok(out)
}

/// Split text into rows of cells: tab-separated (a pasted range), comma-separated with
/// quotes (CSV), or cells separated by runs of spaces.
pub fn split_table(text: &str) -> (Table, &'static str) {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(MAX_ROWS).collect();
    if lines.iter().any(|l| l.contains('\t')) {
        return (lines.iter().map(|l| l.split('\t').map(|c| unquote(c.trim())).collect()).collect(), "tsv");
    }
    if lines.iter().filter(|l| l.contains(',')).count() * 2 >= lines.len().max(1) && lines.iter().any(|l| l.contains(',')) {
        return (csv_rows(text), "csv");
    }
    (lines.iter().map(|l| l.split_whitespace().map(str::to_string).collect()).collect(), "text")
}

fn unquote(s: &str) -> String {
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') { s[1..s.len() - 1].replace("\"\"", "\"") } else { s.to_string() }
}

fn csv_rows(text: &str) -> Table {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut cell = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    cell.push('"');
                } else {
                    quoted = false;
                }
            } else {
                cell.push(c);
            }
            continue;
        }
        match c {
            '"' if cell.trim().is_empty() => {
                cell.clear();
                quoted = true;
            }
            ',' => row.push(std::mem::take(&mut cell).trim().to_string()),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut cell).trim().to_string());
                if row.iter().any(|c| !c.is_empty()) {
                    rows.push(std::mem::take(&mut row));
                } else {
                    row.clear();
                }
                if rows.len() >= MAX_ROWS {
                    return rows;
                }
            }
            c => cell.push(c),
        }
    }
    row.push(cell.trim().to_string());
    if row.iter().any(|c| !c.is_empty()) {
        rows.push(row);
    }
    rows
}

fn norm(h: &str) -> String {
    h.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_lowercase()
}

/// Role of a heading in a table of `kind`.
fn role(kind: &str, h: &str) -> Option<&'static str> {
    let h = norm(h);
    if h.is_empty() {
        return None;
    }
    let has = |ws: &[&str]| ws.iter().any(|w| h.contains(w));
    match kind {
        "timetable" => {
            if has(&["교시", "period"]) {
                Some("period")
            } else if has(&["날짜", "일자", "시험일", "date", "일시"]) || h == "날" || h == "일" || h == "요일" {
                Some("day")
            } else if h.contains("학년") && h.chars().any(|c| c.is_ascii_digit()) || (h.len() <= 4 && (h.starts_with('중') || h.starts_with('고')) && h.chars().any(|c| c.is_ascii_digit())) {
                Some("gradecol")
            } else if h == "학년" || h == "grade" {
                Some("grade")
            } else if has(&["과목", "교과", "subject"]) {
                Some("subject")
            } else if has(&["시작"]) {
                Some("start")
            } else if has(&["종료", "끝", "마침"]) {
                Some("end")
            } else if has(&["시간", "time"]) {
                Some("time")
            } else {
                None
            }
        }
        "teachers" => {
            if has(&["이름", "성명", "교사명", "선생님", "name"]) || h == "교사" || h == "교원" {
                Some("name")
            } else if has(&["담임"]) {
                Some("homeroom")
            } else if has(&["감면", "경감"]) {
                Some("reduce")
            } else if has(&["누적"]) {
                Some("cumul")
            } else if has(&["prior"]) || (has(&["지난", "이전", "앞선", "학기"]) && has(&["감독", "횟수"])) {
                Some("prior")
            } else if h == "합계" {
                Some("sum")
            } else if has(&["제외", "불가", "출장", "연수", "사정", "빠지"]) {
                Some("off")
            } else if has(&["과목", "교과", "subject"]) {
                Some("subjects")
            } else {
                None
            }
        }
        "parents" => {
            if has(&["이름", "성명", "name"]) || h == "학부모" || h == "보호자" {
                Some("name")
            } else if has(&["자녀", "아이", "child"]) || h == "반" || h == "학급" || h == "학생반" {
                Some("child")
            } else if has(&["횟수", "번수", "회수"]) || h == "번" || h == "회" {
                Some("duties")
            } else if has(&["가능", "오는", "올수", "참여", "날짜", "일시", "시간", "교시", "available"]) {
                Some("available")
            } else {
                None
            }
        }
        "uses" => {
            if has(&["교시", "period"]) {
                Some("period")
            } else if has(&["날짜", "일자", "시험일", "date"]) || h == "날" || h == "일" {
                Some("day")
            } else if has(&["고사실", "교실", "장소", "시험실"]) {
                Some("name")
            } else if has(&["정감독"]) || h == "정" {
                Some("chief")
            } else if has(&["부감독"]) || h == "부" {
                Some("assistant")
            } else if h == "감독" || has(&["감독수", "감독인원", "감독합계"]) {
                Some("staff")
            } else if has(&["과목", "교과", "subject"]) {
                Some("subjects")
            } else if h == "반" || has(&["학생반", "학급", "class"]) {
                Some("classes")
            } else {
                None
            }
        }
        _ => {
            if has(&["고사실", "교실", "장소", "시험실"]) {
                Some("name")
            } else if has(&["정감독"]) || h == "정" {
                Some("chief")
            } else if has(&["부감독"]) || h == "부" {
                Some("assistant")
            } else if has(&["인원", "감독수", "감독인원"]) {
                Some("count")
            } else if has(&["학년"]) {
                Some("grade")
            } else {
                None
            }
        }
    }
}

/// The kind of a table and its header row, from the headings in its first rows.
fn classify(rows: &Table) -> Option<(&'static str, usize)> {
    let mut best: Option<(&'static str, usize, usize)> = None;
    for (i, row) in rows.iter().enumerate().take(8) {
        // a list of students (학번) is none of these
        let students = row.iter().any(|c| norm(c) == "학번");
        for kind in ["timetable", "teachers", "rooms", "uses", "parents"] {
            let roles: Vec<&str> = row.iter().filter_map(|c| role(kind, c)).collect();
            let ok = match kind {
                "timetable" => roles.contains(&"period") && (roles.contains(&"gradecol") || (roles.contains(&"grade") && roles.contains(&"subject"))),
                "teachers" => !students && roles.contains(&"name") && roles.len() >= 2,
                // a list with subjects is the teachers' (this tool's timetable by teacher too,
                // its period columns looking like the days parents come)
                "parents" => !students && roles.contains(&"name") && roles.len() >= 2 && !row.iter().any(|c| role("teachers", c) == Some("subjects")),
                "uses" => ["name", "period", "day"].iter().all(|r| roles.contains(r)) && ["chief", "assistant", "staff"].iter().any(|r| roles.contains(r)),
                _ => roles.contains(&"name") && (roles.contains(&"chief") || roles.contains(&"assistant") || roles.contains(&"grade")),
            };
            if ok && best.is_none_or(|b| roles.len() > b.2) {
                best = Some((kind, i, roles.len()));
            }
        }
        if best.is_some() {
            break;
        }
    }
    best.map(|b| (b.0, b.1))
}

fn cell(row: &[String], i: Option<usize>) -> &str {
    i.and_then(|i| row.get(i)).map_or("", |s| s.as_str())
}

fn timetable(rows: &Table, header: Option<usize>, out: &mut Imported) {
    let (start_row, cols): (usize, Vec<Option<&str>>) = match header {
        Some(h) => (h + 1, rows[h].iter().map(|c| role("timetable", c)).collect()),
        None => {
            // no headings: 날짜 교시 then one column per grade
            let width = rows.iter().map(Vec::len).max().unwrap_or(0);
            (0, (0..width).map(|i| Some(match i { 0 => "day", 1 => "period", _ => "gradecol" })).collect())
        }
    };
    let find = |r: &str| cols.iter().position(|c| *c == Some(r));
    let (day_c, period_c, grade_c, subject_c, start_c, end_c, time_c) = (find("day"), find("period"), find("grade"), find("subject"), find("start"), find("end"), find("time"));
    let grade_cols: Vec<(usize, u32)> = cols
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == Some("gradecol"))
        .map(|(i, _)| (i, header.map_or(i as u32 - 1, |h| text::first_number(&rows[h][i]).unwrap_or(0))))
        .filter(|g| g.1 >= 1)
        .collect();
    let mut day = String::new();
    for (n, row) in rows.iter().enumerate().skip(start_row) {
        let d = cell(row, day_c).trim();
        if !d.is_empty() {
            day = d.to_string();
        }
        let Some(period) = text::first_number(cell(row, period_c)) else {
            if row.iter().any(|c| !c.is_empty()) && !cell(row, period_c).is_empty() {
                out.warnings.push(format!("시간표 {}번째 줄의 교시 '{}'을(를) 읽지 못했어요", n + 1, cell(row, period_c)));
            }
            continue;
        };
        if day.is_empty() {
            out.warnings.push(format!("시간표 {}번째 줄에 날짜가 없어요", n + 1));
            continue;
        }
        let (mut start, mut end) = (cell(row, start_c).to_string(), cell(row, end_c).to_string());
        let t = cell(row, time_c);
        if !t.is_empty() && start.is_empty() {
            let parts: Vec<&str> = t.split(['~', '-', '–', '∼']).collect();
            if parts.len() == 2 {
                start = parts[0].trim().to_string();
                end = parts[1].trim().to_string();
            }
        }
        let fmt = |s: &str| text::time_of(s).map(text::hhmm).unwrap_or_default();
        let (start, end) = (fmt(&start), fmt(&end));
        let mut push = |grade: u32, subject: &str| {
            let subject = subject.trim();
            if subject.is_empty() || matches!(subject, "-" | "–" | "없음" | "x" | "X") {
                return;
            }
            // electives sat in the same period: "물리학Ⅰ, 화학Ⅰ" is a row for each
            for subject in text::split_exams(subject) {
                out.exams.push(ExamRow { day: day.clone(), period, grade, subject, start: start.clone(), end: end.clone() });
            }
        };
        if !grade_cols.is_empty() {
            for &(c, g) in &grade_cols {
                push(g, row.get(c).map_or("", |s| s.as_str()));
            }
        } else if let Some(g) = text::first_number(cell(row, grade_c)) {
            push(g, cell(row, subject_c));
        }
    }
}

fn teachers(rows: &Table, header: Option<usize>, out: &mut Imported) {
    let (start_row, cols): (usize, Vec<Option<&str>>) = match header {
        Some(h) => (h + 1, rows[h].iter().map(|c| role("teachers", c)).collect()),
        None => (0, vec![Some("name"), Some("subjects"), Some("homeroom"), Some("reduce"), Some("off")]),
    };
    let find = |r: &str| cols.iter().position(|c| *c == Some(r));
    let offs: Vec<usize> = cols.iter().enumerate().filter(|(_, c)| **c == Some("off")).map(|(i, _)| i).collect();
    // 지난 감독: a timetable this tool wrote (its 끝 교시 column) carries the year's duties in
    // 누적, or in 합계 when it had none before
    let ours = header.is_some_and(|h| rows[h].iter().any(|c| norm(c) == "끝교시"));
    let prior = find("cumul").or(find("prior")).or(find("sum").filter(|_| ours));
    for row in rows.iter().skip(start_row) {
        let name = cell(row, find("name")).trim();
        if name.is_empty() || role("teachers", name) == Some("name") {
            continue;
        }
        let off: Vec<&str> = offs.iter().map(|&i| cell(row, Some(i)).trim()).filter(|s| !s.is_empty()).collect();
        out.teachers.push(TeacherRow {
            name: name.to_string(),
            subjects: text::split_list(cell(row, find("subjects"))),
            homeroom: cell(row, find("homeroom")).trim().to_string(),
            reduce: cell(row, find("reduce")).trim().to_string(),
            off: off.join(", "),
            prior: cell(row, prior).trim().to_string(),
        });
    }
}

fn parents(rows: &Table, header: Option<usize>, out: &mut Imported) {
    let (start_row, cols): (usize, Vec<Option<&str>>) = match header {
        Some(h) => (h + 1, rows[h].iter().map(|c| role("parents", c)).collect()),
        None => (0, vec![Some("name"), Some("child"), Some("available"), Some("duties")]),
    };
    let find = |r: &str| cols.iter().position(|c| *c == Some(r));
    // the days and periods may take several columns (날짜 | 교시): joined
    let when: Vec<usize> = cols.iter().enumerate().filter(|(_, c)| **c == Some("available")).map(|(i, _)| i).collect();
    for row in rows.iter().skip(start_row) {
        let name = cell(row, find("name")).trim();
        if name.is_empty() || role("parents", name) == Some("name") {
            continue;
        }
        let available: Vec<&str> = when.iter().map(|&i| cell(row, Some(i)).trim()).filter(|s| !s.is_empty()).collect();
        out.parents.push(ParentRow {
            name: name.to_string(),
            child: cell(row, find("child")).trim().to_string(),
            available: available.join(" "),
            duties: cell(row, find("duties")).trim().to_string(),
        });
    }
}

fn rooms(rows: &Table, header: Option<usize>, out: &mut Imported) {
    let (start_row, cols): (usize, Vec<Option<&str>>) = match header {
        Some(h) => (h + 1, rows[h].iter().map(|c| role("rooms", c)).collect()),
        None => (0, vec![Some("name"), Some("grade"), Some("chief"), Some("assistant")]),
    };
    let find = |r: &str| cols.iter().position(|c| *c == Some(r));
    for row in rows.iter().skip(start_row) {
        let name = cell(row, find("name")).trim();
        if name.is_empty() {
            continue;
        }
        let n = |c: Option<usize>, d: usize| {
            let s = cell(row, c).trim();
            if s.is_empty() { d } else { text::first_number(s).map_or(d, |x| x as usize) }
        };
        let hall = name.contains("복도");
        let grades: Vec<u32> = text::split_list(cell(row, find("grade"))).iter().filter_map(|x| text::first_number(x)).collect();
        // no grade: kept for now, a seating's room use may name it (see `read`)
        let grades = if grades.is_empty() && !hall { text::class_key(name).map(|k| vec![k.0]).unwrap_or_default() } else { grades };
        let chief = if hall { n(find("count").or(find("chief")), 1) } else { n(find("chief"), 1) };
        out.rooms.push(RoomRow { name: name.to_string(), grades, chief, assistant: if hall { 0 } else { n(find("assistant"), 0) }, hall });
    }
}

fn uses(rows: &Table, header: Option<usize>, out: &mut Imported) {
    let (start_row, cols): (usize, Vec<Option<&str>>) = match header {
        Some(h) => (h + 1, rows[h].iter().map(|c| role("uses", c)).collect()),
        None => (0, vec![Some("day"), Some("period"), Some("name"), Some("chief"), Some("assistant"), Some("subjects"), Some("classes")]),
    };
    let find = |r: &str| cols.iter().position(|c| *c == Some(r));
    let posts = find("chief").is_some() || find("assistant").is_some();
    let mut day = String::new();
    for (n, row) in rows.iter().enumerate().skip(start_row) {
        let d = cell(row, find("day")).trim();
        if !d.is_empty() {
            day = d.to_string();
        }
        let room = cell(row, find("name")).trim();
        if room.is_empty() {
            continue;
        }
        let Some(period) = text::first_number(cell(row, find("period"))) else {
            out.warnings.push(format!("고사실 사용 {}번째 줄의 교시 '{}'을(를) 읽지 못했어요", n + 1, cell(row, find("period"))));
            continue;
        };
        if day.is_empty() {
            out.warnings.push(format!("고사실 사용 {}번째 줄에 날짜가 없어요", n + 1));
            continue;
        }
        let num = |c: Option<usize>, d: usize| {
            let s = cell(row, c).trim();
            if s.is_empty() { d } else { text::first_number(s).map_or(d, |x| x as usize) }
        };
        // 정 and 부 as written, or one 감독 count: 정 1, the rest 부
        let (chief, assistant) = if posts {
            (num(find("chief"), if find("chief").is_some() { 0 } else { 1 }), num(find("assistant"), 0))
        } else {
            let all = num(find("staff"), 1);
            (all.min(1), all.saturating_sub(1))
        };
        // `국어 28명` (the exam workbook counts the sitters): the exam is `국어`
        let subjects: Vec<String> = text::split_exams(cell(row, find("subjects")))
            .into_iter()
            .map(|x| match x.strip_suffix('명').map(|y| y.trim_end_matches(|c: char| c.is_ascii_digit())) {
                Some(y) if y.len() < x.len() - '명'.len_utf8() && y.ends_with(' ') => y.trim_end().to_string(),
                _ => x,
            })
            .filter(|x| !matches!(x.as_str(), "자습" | "-" | "없음"))
            .collect();
        let classes = text::split_list(cell(row, find("classes")));
        out.uses.push(UseRow { day: day.clone(), period, room: room.to_string(), chief: chief.min(9), assistant: assistant.min(9), subjects, classes });
    }
}

fn use_json(m: &mut String, u: &UseRow) {
    m.push_str("{\"day\":");
    push_str(m, &u.day);
    m.push_str(&format!(",\"period\":{},\"chief\":{},\"assistant\":{},\"subjects\":[", u.period, u.chief, u.assistant));
    for (k, s) in u.subjects.iter().enumerate() {
        if k > 0 {
            m.push(',');
        }
        push_str(m, s);
    }
    m.push_str("],\"classes\":[");
    for (k, s) in u.classes.iter().enumerate() {
        if k > 0 {
            m.push(',');
        }
        push_str(m, s);
    }
    m.push_str("]}");
}

fn uses_json(m: &mut String, r: &Imported, room: &str) {
    m.push_str(",\"uses\":[");
    for (k, u) in r.uses.iter().filter(|u| u.room == room).enumerate() {
        if k > 0 {
            m.push(',');
        }
        use_json(m, u);
    }
    m.push(']');
}

/// What was read, as JSON in the problem's own shapes (`exams`, `teachers`, `rooms`,
/// `halls`), plus `found` and `warnings`. A room in the room use carries its `uses`.
pub fn to_json(r: &Imported) -> String {
    let mut m = String::from("{\"format\":");
    push_str(&mut m, r.format);
    m.push_str(",\"exams\":[");
    for (i, e) in r.exams.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"day\":");
        push_str(&mut m, &e.day);
        m.push_str(&format!(",\"period\":{},\"grade\":{},\"subject\":", e.period, e.grade));
        push_str(&mut m, &e.subject);
        if !e.start.is_empty() {
            m.push_str(",\"start\":");
            push_str(&mut m, &e.start);
        }
        if !e.end.is_empty() {
            m.push_str(",\"end\":");
            push_str(&mut m, &e.end);
        }
        m.push('}');
    }
    m.push_str("],\"teachers\":[");
    for (i, t) in r.teachers.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"name\":");
        push_str(&mut m, &t.name);
        m.push_str(",\"subjects\":[");
        for (k, s) in t.subjects.iter().enumerate() {
            if k > 0 {
                m.push(',');
            }
            push_str(&mut m, s);
        }
        m.push_str("],\"homeroom\":");
        push_str(&mut m, &t.homeroom);
        m.push_str(",\"reduce\":");
        push_str(&mut m, &t.reduce);
        m.push_str(",\"off\":");
        push_str(&mut m, &t.off);
        if !t.prior.is_empty() {
            m.push_str(",\"prior\":");
            push_str(&mut m, &t.prior);
        }
        m.push('}');
    }
    m.push_str("],\"rooms\":[");
    let mut first = true;
    for x in r.rooms.iter().filter(|x| !x.hall) {
        if !first {
            m.push(',');
        }
        first = false;
        m.push_str("{\"name\":");
        push_str(&mut m, &x.name);
        m.push_str(&format!(",\"grade\":{},\"chief\":{},\"assistant\":{}", x.grades.first().copied().unwrap_or(0), x.chief, x.assistant));
        if r.uses.iter().any(|u| u.room == x.name) {
            uses_json(&mut m, r, &x.name);
        }
        m.push('}');
    }
    // rooms named only in the room use, in the order they first appear
    let mut named: Vec<&str> = Vec::new();
    for u in &r.uses {
        if !named.contains(&u.room.as_str()) && !r.rooms.iter().any(|x| !x.hall && x.name == u.room) {
            named.push(&u.room);
        }
    }
    for name in named {
        if !first {
            m.push(',');
        }
        first = false;
        m.push_str("{\"name\":");
        push_str(&mut m, name);
        uses_json(&mut m, r, name);
        m.push('}');
    }
    m.push_str("],\"halls\":[");
    let mut first = true;
    for x in r.rooms.iter().filter(|x| x.hall) {
        if !first {
            m.push(',');
        }
        first = false;
        m.push_str("{\"name\":");
        push_str(&mut m, &x.name);
        m.push_str(",\"grades\":[");
        m.push_str(&x.grades.iter().map(|g| g.to_string()).collect::<Vec<_>>().join(","));
        m.push_str(&format!("],\"count\":{}}}", x.chief));
    }
    m.push(']');
    // parent proctors, when a table of them was read
    if !r.parents.is_empty() {
        m.push_str(",\"parents\":[");
        for (i, x) in r.parents.iter().enumerate() {
            if i > 0 {
                m.push(',');
            }
            m.push_str("{\"name\":");
            push_str(&mut m, &x.name);
            m.push_str(",\"child\":");
            push_str(&mut m, &x.child);
            m.push_str(",\"available\":");
            push_str(&mut m, &x.available);
            m.push_str(",\"duties\":");
            push_str(&mut m, &x.duties);
            m.push('}');
        }
        m.push(']');
    }
    m.push_str(",\"found\":[");
    for (i, (s, k, n)) in r.found.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        m.push_str("{\"sheet\":");
        push_str(&mut m, s);
        m.push_str(&format!(",\"kind\":\"{k}\",\"rows\":{n}}}"));
    }
    m.push_str("],\"warnings\":[");
    for (i, w) in r.warnings.iter().enumerate() {
        if i > 0 {
            m.push(',');
        }
        push_str(&mut m, w);
    }
    m.push_str("]}");
    m
}

/// The template workbook: `시험 시간표`, `교사 명단`, `고사실` with example rows, an empty
/// `학부모 감독` (optional: no example a school would have to delete), and `쓰는 법`.
pub fn template() -> Vec<u8> {
    let head = Look { fill: Fill::Changed, bold: true, text: true };
    let mut w = WorkbookWriter::new();
    let hdr = |w: &mut WorkbookWriter, cells: &[&str]| w.push_row_styled(&cells.iter().map(|c| (Value::Text(c), head)).collect::<Vec<_>>());
    w.start_sheet("시험 시간표", SheetOptions { header_rows: 1, text_columns: (0..8).collect(), autofilter: false });
    hdr(&mut w, &["날짜", "교시", "시작", "끝", "1학년", "2학년", "3학년"]);
    let rows: [[&str; 7]; 6] = [
        ["2026-12-15", "1", "09:00", "09:50", "국어", "수학", "영어"],
        ["2026-12-15", "2", "10:10", "11:00", "과학", "국어", "수학"],
        ["2026-12-15", "3", "11:20", "12:10", "도덕", "", "한국사"],
        ["2026-12-16", "1", "09:00", "09:50", "수학", "영어", "국어"],
        ["2026-12-16", "2", "10:10", "11:00", "영어", "과학", "과학"],
        ["2026-12-16", "3", "11:20", "12:10", "사회", "역사", ""],
    ];
    for r in rows {
        w.push_row(&r.iter().map(|c| if c.is_empty() { Value::Empty } else { Value::Text(c) }).collect::<Vec<_>>());
    }
    w.start_sheet("교사 명단", SheetOptions { header_rows: 1, text_columns: (0..6).collect(), autofilter: false });
    hdr(&mut w, &["이름", "과목", "담임", "감면(%)", "제외", "비고"]);
    let rows: [[&str; 6]; 6] = [
        ["김하늘", "국어", "1-1", "", "", ""],
        ["이바다", "수학", "1-2", "", "", ""],
        ["박산", "영어", "", "50", "", "교무부장"],
        ["최들", "과학", "2-1", "", "12/16", "연수"],
        ["정숲", "사회, 역사", "", "", "12/15 3교시", "출장"],
        ["강별", "도덕", "", "100", "", "감독 면제"],
    ];
    for r in rows {
        w.push_row(&r.iter().map(|c| if c.is_empty() { Value::Empty } else { Value::Text(c) }).collect::<Vec<_>>());
    }
    w.start_sheet("고사실", SheetOptions { header_rows: 1, text_columns: vec![0], autofilter: false });
    hdr(&mut w, &["고사실", "학년", "정감독", "부감독"]);
    for (name, g) in [("1-1", "1"), ("1-2", "1"), ("2-1", "2"), ("2-2", "2"), ("3-1", "3"), ("3-2", "3")] {
        w.push_row(&[Value::Text(name), Value::Number(g), Value::Number("1"), Value::Number("0")]);
    }
    w.push_row(&[Value::Text("1층 복도"), Value::Text("1, 2"), Value::Number("1"), Value::Empty]);
    w.push_row(&[Value::Text("2층 복도"), Value::Text("3"), Value::Number("1"), Value::Empty]);
    w.start_sheet("학부모 감독", SheetOptions { header_rows: 1, text_columns: (0..5).collect(), autofilter: false });
    hdr(&mut w, &["이름", "자녀 반", "올 수 있는 날짜·교시", "횟수", "비고"]);
    w.start_sheet("쓰는 법", SheetOptions::default());
    let help = [
        "시험 감독 배정 양식",
        "",
        "1. '시험 시간표': 날짜와 교시마다 학년별 시험 과목을 적어요. 시험이 없는 학년은 비워 두세요. 시작·끝 시간은 일정 파일(.ics)에 쓰여요.",
        "2. '교사 명단': 과목은 쉼표로 여럿 적을 수 있어요(예: 사회, 역사). 담임은 1-3처럼 적어요.",
        "   감면(%)은 평균보다 덜 맡을 비율이에요. 50이면 다른 선생님의 절반, 100이면 감독하지 않아요.",
        "   제외에는 감독할 수 없는 날짜나 교시를 적어요. 예: 12/16, 12/15 3교시, 12/15 1,2교시, 1교시(모든 날).",
        "3. '고사실': 고사실마다 정감독·부감독 수를 적어요. 이름에 '복도'가 들어간 줄은 복도 감독이에요(학년 칸: 맡는 학년, 정감독 칸: 인원).",
        "4. '학부모 감독'(쓰지 않으면 비워 두세요): 학부모는 부감독만 맡고, 자녀 반 학생이 시험 보는 고사실에는 들어가지 않아요.",
        "   자녀 반은 2-3처럼, 또는 학번(20315)으로 적어요. 올 수 있는 날짜·교시는 제외처럼 적어요. 예: 12/16, 12/15 1,2교시.",
        "   횟수를 비우면 오는 시간마다 한 번씩 맡아요. 횟수만 적으면 아무 때나 그만큼 맡아요. 학부모 감독은 선생님 몫에서 빠져요.",
        "5. 이 파일을 '시험 감독 배정' 화면에 놓으면 표를 한꺼번에 읽어요. 파일은 컴퓨터 밖으로 나가지 않아요.",
    ];
    for h in help {
        w.push_row(&[Value::Text(h)]);
    }
    crate::export::zip(&w.finish().parts.iter().map(|p| (p.name.clone(), p.data.clone())).collect::<Vec<_>>())
}
