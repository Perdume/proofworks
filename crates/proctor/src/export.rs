//! Files to take away: the timetables as an Excel workbook (two sheets to print: by teacher
//! and by room), and each teacher's duties as a calendar file (RFC 5545 `.ics`), one or all
//! of them in a `.zip`.
#![allow(clippy::needless_range_loop)] // index loops over parallel tables read clearer here

use ooxml::{Fill, Look, SheetOptions, Value, WorkbookWriter};

use crate::problem::{Duty, Place, Problem, Role};
use crate::text;

/// A file name from a title (no characters Windows refuses, at most 80 characters).
pub fn file_stem(title: &str) -> String {
    let s: String = title.chars().map(|c| if "\\/:*?\"<>|".contains(c) || c.is_control() { '_' } else { c }).collect();
    let s = s.trim().trim_matches('.').to_string();
    if s.is_empty() { "시험 감독 배정표".into() } else { s.chars().take(80).collect() }
}

/// Zip a set of named files (deflate).
pub fn zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut z = zipkit::write::Writer::new();
    let fo = zipkit::write::FileOptions { method: zipkit::write::Method::Auto(6), ..Default::default() };
    for (name, data) in files {
        z.add_file(name.as_bytes(), data, &fo).expect("file names are short");
    }
    z.finish(b"")
}

fn package(pkg: &ooxml::Package) -> Vec<u8> {
    let files: Vec<(String, Vec<u8>)> = pkg.parts.iter().map(|p| (p.name.clone(), p.data.clone())).collect();
    zip(&files)
}

/// What a teacher does in a slot, as shown in the by-teacher sheet.
fn cell_of(p: &Problem, d: &Duty) -> String {
    crate::duty_cell(p, d)
}

/// The timetables as an `.xlsx`: `교사별` (a row per teacher, a column per exam period, and
/// their totals) and `고사실별` (a row per room and corridor, the subject each grade sits
/// above its rooms; a seating's rooms with the exams sat in each room that period); when
/// the problem changes a previous timetable (바뀐 곳만 고치기), `바뀐 곳` (a row per post that
/// changed hands: when, where, who before, who now).
pub fn xlsx(p: &Problem, duties: &[Duty], title: &str) -> Vec<u8> {
    let bold = Look { bold: true, ..Look::default() };
    let head = Look { fill: Fill::Changed, bold: true, text: true };
    let shade = Look { fill: Fill::Added, bold: true, text: true };
    let plain = Look { text: true, ..Look::default() };
    let away = Look { fill: Fill::Removed, text: true, ..Look::default() };
    let ns = p.slots.len();
    let labels: Vec<String> = (0..ns).map(|s| p.slot_label(s)).collect();
    let mut rules = crate::rules_words(p).join(" · ");
    // 지난 감독 left blank: counted as the others' average (said above the table, where a
    // reading of this sheet as a teacher list does not take it for a teacher)
    let guessed: Vec<&str> = p.teachers.iter().filter(|x| !x.parent && x.prior.is_none()).map(|x| x.name.as_str()).collect();
    if p.has_prior() && !guessed.is_empty() {
        rules.push_str(&format!(" (지난 감독 빈 칸은 다른 선생님 평균으로: {})", guessed.join(", ")));
    }

    let mut w = WorkbookWriter::new();
    // ---- by teacher
    w.start_sheet("교사별", SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
    w.push_row_styled(&[(Value::Text(title), bold)]);
    if !rules.is_empty() {
        w.push_row_styled(&[(Value::Text(&rules), Look::default())]);
    }
    w.push_row(&[]);
    let mut header: Vec<String> = vec!["이름".into(), "과목".into(), "담임".into()];
    header.extend(labels.iter().cloned());
    for h in ["합계", "1교시", "끝 교시", "정", "부", "복도"] {
        header.push(h.into());
    }
    // 지난 감독: the duties before this exam as counted, and the year's so far (누적: what the
    // next exam's 지난 감독 is)
    let year = p.has_prior();
    let prior = if year { crate::model::priors(p) } else { Vec::new() };
    if year {
        header.push("지난 감독".into());
        header.push("누적".into());
    }
    w.push_row_styled(&header.iter().map(|h| (Value::Text(h), head)).collect::<Vec<_>>());
    let report = crate::check::check(p, duties);
    let cells: Vec<Vec<String>> = (0..p.teachers.len())
        .map(|t| {
            (0..ns)
                .map(|s| {
                    let mine: Vec<String> = duties.iter().filter(|d| d.teacher == t && d.slot == s).map(|d| cell_of(p, d)).collect();
                    if !mine.is_empty() {
                        mine.join(", ")
                    } else if p.away(t, s) && !p.teachers[t].parent {
                        "제외".into()
                    } else {
                        String::new()
                    }
                })
                .collect()
        })
        .collect();
    let numbers: Vec<[String; 6]> = report
        .tally
        .iter()
        .map(|x| [x.count.to_string(), x.first.to_string(), x.last.to_string(), x.chief.to_string(), x.assistant.to_string(), x.hall.to_string()])
        .collect();
    for (t, x) in p.teachers.iter().enumerate() {
        // a parent (listed after the teachers): no subject, and their child's class not shown
        let subjects = if x.parent { "학부모".to_string() } else { x.subjects.join(", ") };
        // with a seating the class is what counts, room or not
        let homeroom = if x.parent { String::new() } else { x.homeroom.map(|r| p.rooms[r].name.clone()).or_else(|| x.class.filter(|_| p.seated()).map(text::class_name)).unwrap_or_default() };
        let mut row: Vec<(Value, Look)> = vec![(Value::Text(&x.name), plain), (Value::Text(&subjects), plain), (Value::Text(&homeroom), plain)];
        for s in 0..ns {
            let c = &cells[t][s];
            let look = if c == "제외" { away } else { plain };
            row.push((if c.is_empty() { Value::Empty } else { Value::Text(c) }, look));
        }
        for n in &numbers[t] {
            row.push((Value::Number(n), Look::default()));
        }
        let year_cells = if year && !x.parent { [crate::fmt_f(prior[t]), crate::fmt_f(prior[t] + report.tally[t].count as f64)] } else { Default::default() };
        for n in &year_cells {
            if !n.is_empty() {
                row.push((Value::Number(n), Look::default()));
            }
        }
        w.push_row_styled(&row);
    }

    // ---- by room
    w.start_sheet("고사실별", SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
    w.push_row_styled(&[(Value::Text(title), bold)]);
    w.push_row(&[]);
    let mut header: Vec<String> = vec!["고사실".into()];
    header.extend(labels.iter().cloned());
    w.push_row_styled(&header.iter().map(|h| (Value::Text(h), head)).collect::<Vec<_>>());
    let names = |s: usize, place: Place| -> String {
        let mut here: Vec<&Duty> = duties.iter().filter(|d| d.slot == s && d.place == place).collect();
        here.sort_by_key(|d| (d.role, d.teacher));
        here.iter()
            .map(|d| {
                let n = &p.teachers[d.teacher].name;
                if p.teachers[d.teacher].parent {
                    format!("{n}(학부모)")
                } else if d.role == Role::Assistant {
                    format!("{n}(부)")
                } else {
                    n.clone()
                }
            })
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut grades: Vec<u32> = p.rooms.iter().filter(|r| r.uses.is_empty()).map(|r| r.grade).collect();
    grades.sort();
    grades.dedup();
    for g in grades {
        let subj: Vec<String> = (0..ns).map(|s| p.subjects_of(s, g)).collect();
        let gl = format!("{g}학년 시험");
        let mut row: Vec<(Value, Look)> = vec![(Value::Text(&gl), shade)];
        for s in 0..ns {
            row.push((Value::Text(&subj[s]), shade));
        }
        w.push_row_styled(&row);
        for (r, room) in p.rooms.iter().enumerate().filter(|(_, x)| x.uses.is_empty() && x.grade == g) {
            let cells: Vec<String> = (0..ns).map(|s| if p.room_active(s, r) { names(s, Place::Room(r)) } else { "-".into() }).collect();
            let mut row: Vec<(Value, Look)> = vec![(Value::Text(&room.name), bold)];
            for c in &cells {
                row.push((Value::Text(c), plain));
            }
            w.push_row_styled(&row);
        }
    }
    // rooms of a seating: the exams sat in each room that period, then who watches it
    if p.seated() {
        let mut row: Vec<(Value, Look)> = vec![(Value::Text("고사실 배정"), shade)];
        let used: Vec<String> = (0..ns).map(|s| format!("고사실 {}곳", (0..p.rooms.len()).filter(|&r| !p.rooms[r].uses.is_empty() && p.room_active(s, r)).count())).collect();
        for c in &used {
            row.push((Value::Text(c), shade));
        }
        w.push_row_styled(&row);
        for (r, room) in p.rooms.iter().enumerate().filter(|(_, x)| !x.uses.is_empty()) {
            let cells: Vec<String> = (0..ns)
                .map(|s| {
                    if !p.room_active(s, r) {
                        return "-".into();
                    }
                    let exams = p.room_exams(s, r);
                    let what = if exams.is_empty() { "자습".to_string() } else { exams.join(", ") };
                    format!("{what}: {}", names(s, Place::Room(r)))
                })
                .collect();
            let mut row: Vec<(Value, Look)> = vec![(Value::Text(&room.name), bold)];
            for c in &cells {
                row.push((Value::Text(c), plain));
            }
            w.push_row_styled(&row);
        }
    }
    if !p.halls.is_empty() {
        let mut row: Vec<(Value, Look)> = vec![(Value::Text("복도 감독"), shade)];
        for _ in 0..ns {
            row.push((Value::Empty, shade));
        }
        w.push_row_styled(&row);
        for (h, hall) in p.halls.iter().enumerate() {
            let cells: Vec<String> = (0..ns).map(|s| if p.hall_need(s, h) > 0 { names(s, Place::Hall(h)) } else { "-".into() }).collect();
            let mut row: Vec<(Value, Look)> = vec![(Value::Text(&hall.name), bold)];
            for c in &cells {
                row.push((Value::Text(c), plain));
            }
            w.push_row_styled(&row);
        }
    }
    // ---- 바뀐 곳만 고치기: the posts that changed hands, to tell the people concerned
    if p.repairing() {
        let rows = crate::change_rows(p, duties);
        w.start_sheet("바뀐 곳", SheetOptions { header_rows: 0, text_columns: Vec::new(), autofilter: false });
        w.push_row_styled(&[(Value::Text(title), bold)]);
        let mut people: Vec<&str> = Vec::new();
        for n in rows.iter().flat_map(|r| [r[2].as_str(), r[3].as_str()]) {
            if n != "-" && !people.contains(&n) {
                people.push(n);
            }
        }
        let line = if rows.is_empty() { "지난 배정에서 바뀐 곳이 없어요".to_string() } else { format!("지난 배정에서 바뀐 감독 {}자리 · 알릴 사람 {}명", rows.len(), people.len()) };
        w.push_row_styled(&[(Value::Text(&line), Look::default())]);
        w.push_row(&[]);
        w.push_row_styled(&["날짜·교시", "고사실·복도", "전", "후"].map(|h| (Value::Text(h), head)));
        for r in &rows {
            w.push_row_styled(&r.iter().map(|c| (Value::Text(c), plain)).collect::<Vec<_>>());
        }
    }
    package(&w.finish())
}

// ------------------------------------------------------------------ calendar

fn ics_escape(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            ';' => o.push_str("\\;"),
            ',' => o.push_str("\\,"),
            '\n' => o.push_str("\\n"),
            '\r' => {}
            c => o.push(c),
        }
    }
    o
}

/// A content line folded at 75 octets (RFC 5545 §3.1), never inside a character.
fn fold(out: &mut String, line: &str) {
    let mut n = 0;
    for c in line.chars() {
        let len = c.len_utf8();
        if n + len > 75 {
            out.push_str("\r\n ");
            n = 1;
        }
        out.push(c);
        n += len;
    }
    out.push_str("\r\n");
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Start and end of slot `s` (minutes), the period's times or 9:00 + 60 min per period.
fn times(p: &Problem, s: usize) -> (u32, u32) {
    let sl = &p.slots[s];
    let start = sl.start.unwrap_or(9 * 60 + (sl.period.saturating_sub(1)) * 60);
    let end = sl.end.filter(|&e| e > start).unwrap_or(start + 50);
    (start, end)
}

/// One teacher's duties as an iCalendar file. `stamp` is the DTSTAMP (UTC, `YYYYMMDDTHHMMSSZ`).
pub fn ics(p: &Problem, duties: &[Duty], t: usize, title: &str, stamp: &str) -> Result<Vec<u8>, String> {
    let stamp: String = stamp.chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    let mut out = String::new();
    fold(&mut out, "BEGIN:VCALENDAR");
    fold(&mut out, "VERSION:2.0");
    fold(&mut out, &format!("PRODID:-//proofworks//proctor {}//KO", env!("CARGO_PKG_VERSION")));
    fold(&mut out, "CALSCALE:GREGORIAN");
    fold(&mut out, &format!("X-WR-CALNAME:{}", ics_escape(&format!("{title} - {}", p.teachers[t].name))));
    let mut mine: Vec<&Duty> = duties.iter().filter(|d| d.teacher == t).collect();
    mine.sort();
    for d in mine {
        let day = &p.days[p.slots[d.slot].day];
        let date = day.date.ok_or_else(|| format!("{}이(가) 날짜가 아니라서 일정 파일을 만들 수 없어요", day.label))?;
        let year = date.year.or(p.year).ok_or("시험 날짜에 연도가 없어요: 연도를 정해 주세요")?;
        let (a, b) = times(p, d.slot);
        let ymd = format!("{year:04}{:02}{:02}", date.month, date.day);
        let where_ = p.place_name(d.place).to_string();
        let what = match d.place {
            Place::Room(_) => format!("시험 감독 {where_} ({})", d.role.word()),
            Place::Hall(_) => format!("시험 감독 {where_}"),
        };
        let exams: Vec<String> = p.slots[d.slot].exams.iter().map(|e| format!("{}학년 {}", e.0, e.1)).collect();
        let uid = format!("{:016x}@proctor.proofworks", fnv(&format!("{title}\u{1}{}\u{1}{}\u{1}{}\u{1}{}", p.teachers[t].name, ymd, a, where_)));
        fold(&mut out, "BEGIN:VEVENT");
        fold(&mut out, &format!("UID:{uid}"));
        fold(&mut out, &format!("DTSTAMP:{stamp}"));
        fold(&mut out, &format!("DTSTART:{ymd}T{:02}{:02}00", a / 60, a % 60));
        fold(&mut out, &format!("DTEND:{ymd}T{:02}{:02}00", b / 60, b % 60));
        fold(&mut out, &format!("SUMMARY:{}", ics_escape(&what)));
        fold(&mut out, &format!("LOCATION:{}", ics_escape(&where_)));
        fold(&mut out, &format!("DESCRIPTION:{}", ics_escape(&format!("{} · {} · {title}", p.slot_label(d.slot), exams.join(", ")))));
        fold(&mut out, "BEGIN:VALARM");
        fold(&mut out, "ACTION:DISPLAY");
        fold(&mut out, &format!("DESCRIPTION:{}", ics_escape(&what)));
        fold(&mut out, "TRIGGER:-PT10M");
        fold(&mut out, "END:VALARM");
        fold(&mut out, "END:VEVENT");
    }
    fold(&mut out, "END:VCALENDAR");
    Ok(out.into_bytes())
}

/// Every teacher with a duty: `이름.ics` in one `.zip`.
pub fn ics_zip(p: &Problem, duties: &[Duty], title: &str, stamp: &str) -> Result<Vec<u8>, String> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for t in 0..p.teachers.len() {
        if !duties.iter().any(|d| d.teacher == t) {
            continue;
        }
        let mut name = format!("{}.ics", file_stem(&p.teachers[t].name));
        let mut k = 2;
        while files.iter().any(|f| f.0 == name) {
            name = format!("{} ({k}).ics", file_stem(&p.teachers[t].name));
            k += 1;
        }
        files.push((name, ics(p, duties, t, title, stamp)?));
    }
    Ok(zip(&files))
}

/// `HH:MM` of a slot's start (for the page).
pub fn start_of(p: &Problem, s: usize) -> String {
    text::hhmm(times(p, s).0)
}
