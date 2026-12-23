//! Reading and writing: the fixture schools as workbooks written by openpyxl (an independent
//! writer), the template, pasted ranges and CP949 CSV; the Excel timetables read back; the
//! calendar files' line rules.

use proctor::json::{self, Json};
use proctor::problem;

fn dir() -> String {
    format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"))
}

fn read_op(bytes: &[u8], kind: Option<&str>) -> Json {
    let opts = kind.map_or(String::from("{}"), |k| format!("{{\"kind\":\"{k}\"}}"));
    let o = proctor::run("read", bytes, opts.as_bytes());
    let j = json::parse(&o.meta).unwrap();
    assert!(j.get("error").is_none(), "{}", o.meta);
    j
}

/// A problem from what `read` found, with the fixture's rules.
fn problem_from(found: &Json, rules: &Json, title: &str) -> String {
    let mut j = Json::Obj(vec![
        ("title".into(), Json::Str(title.into())),
        ("exams".into(), found.get("exams").unwrap().clone()),
        ("rooms".into(), found.get("rooms").unwrap().clone()),
        ("halls".into(), found.get("halls").unwrap().clone()),
        ("teachers".into(), found.get("teachers").unwrap().clone()),
        ("rules".into(), rules.clone()),
    ]);
    if let Json::Obj(o) = &mut j {
        o.push(("year".into(), Json::Num(2026.0)));
        if let Some(x) = found.get("parents") {
            o.push(("parents".into(), x.clone()));
        }
    }
    let mut s = String::new();
    json::write(&mut s, &j);
    s
}

#[test]
fn fixture_workbooks_read_as_their_json() {
    for name in ["easy", "tight"] {
        let xlsx = std::fs::read(format!("{}/{name}.xlsx", dir())).unwrap();
        let text = std::fs::read_to_string(format!("{}/{name}.json", dir())).unwrap();
        let fixture = json::parse(&text).unwrap();
        let found = read_op(&xlsx, None);
        let kinds: Vec<&str> = found.get("found").and_then(Json::as_arr).unwrap().iter().filter_map(|f| f.get("kind").and_then(Json::as_str)).collect();
        assert_eq!(kinds, vec!["timetable", "teachers", "rooms"], "{name}");
        let from_xlsx = problem_from(&found, fixture.get("rules").unwrap(), "x");
        let a = problem::from_json(&json::parse(&from_xlsx).unwrap()).unwrap();
        let b = problem::from_json(&fixture).unwrap();
        assert_eq!(a.days, b.days, "{name}: days");
        assert_eq!(a.rooms, b.rooms, "{name}: rooms");
        assert_eq!(a.halls, b.halls, "{name}: halls");
        assert_eq!(a.teachers, b.teachers, "{name}: teachers");
        // times come from the workbook's 시작/끝 columns
        let sa: Vec<_> = a.slots.iter().map(|s| (s.day, s.period, s.start, s.end, s.exams.clone())).collect();
        let sb: Vec<_> = b.slots.iter().map(|s| (s.day, s.period, s.start, s.end, s.exams.clone())).collect();
        assert_eq!(sa, sb, "{name}: slots");
        println!("io: {name}.xlsx (openpyxl) reads as {name}.json: {} slots, {} rooms, {} corridors, {} teachers", a.slots.len(), a.rooms.len(), a.halls.len(), a.teachers.len());
    }
}

#[test]
fn template_round_trip() {
    let o = proctor::run("template", b"", b"");
    assert!(o.data.starts_with(b"PK"));
    let found = read_op(&o.data, None);
    let n = |k: &str| found.get(k).and_then(Json::as_arr).map_or(0, <[Json]>::len);
    assert_eq!((n("exams"), n("teachers"), n("rooms"), n("halls")), (16, 6, 6, 2));
    // the parents' sheet is there, empty: no parents (and no key for them)
    let kinds: Vec<(String, usize)> = found.get("found").and_then(Json::as_arr).unwrap().iter().map(|f| (f.get("kind").and_then(Json::as_str).unwrap().to_string(), f.get("rows").and_then(Json::as_usize).unwrap())).collect();
    assert_eq!(kinds.last(), Some(&("parents".to_string(), 0)), "{kinds:?}");
    assert!(found.get("parents").is_none());
    let rules = json::parse("{\"own_subject\":\"slot\",\"homeroom\":true,\"max_per_day\":2}").unwrap();
    let text = problem_from(&found, &rules, "양식");
    let r = json::parse(&proctor::run("solve", text.as_bytes(), b"").meta).unwrap();
    // six teachers, one exempt, for six rooms and two corridors: a clash, named in words
    assert_eq!(r.get("status").and_then(Json::as_str), Some("conflict"), "{}", proctor::run("solve", text.as_bytes(), b"").meta);
    println!("io: template has 4 sheets + help; read back 16 exams, 6 teachers, 6 rooms, 2 corridors, no parents");
}

#[test]
fn pasted_and_csv() {
    let tsv = "이름\t과목\t담임\t감면\t제외\n김하늘\t국어\t1-1\t\t12/15\n이바다\t수학, 과학\t\t50%\t12/16 1,2교시\n";
    let r = read_op(tsv.as_bytes(), None);
    let t = r.get("teachers").and_then(Json::as_arr).unwrap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[1].get("subjects").and_then(Json::as_arr).unwrap().len(), 2);
    assert_eq!(t[1].get("reduce").and_then(Json::as_str), Some("50%"));
    // without headings, the kind says what the columns are
    let r = read_op("김하늘\t국어\t1-1\n이바다\t수학\t\n".as_bytes(), Some("teachers"));
    assert_eq!(r.get("teachers").and_then(Json::as_arr).unwrap().len(), 2);
    let r = read_op("12/15\t1\t국어\t수학\n\t2\t영어\t\n".as_bytes(), Some("timetable"));
    let e = r.get("exams").and_then(Json::as_arr).unwrap();
    assert_eq!(e.len(), 3, "{e:?}");
    assert_eq!(e[2].get("day").and_then(Json::as_str), Some("12/15"));
    // a long timetable in CP949 CSV
    let csv = "날짜,교시,학년,과목\n12월 15일,1교시,1,국어\n12월 15일,1교시,2,수학\n";
    let mut cp949 = Vec::new();
    for ch in csv.chars() {
        if ch.is_ascii() {
            cp949.push(ch as u8);
        } else {
            let e = hanenc_encode(ch);
            cp949.extend_from_slice(&e);
        }
    }
    let r = read_op(&cp949, None);
    assert_eq!(r.get("exams").and_then(Json::as_arr).unwrap().len(), 2, "{r:?}");
    println!("io: pasted ranges (with and without headings) and CP949 CSV read");
}

/// CP949 bytes of a Hangul syllable or the few symbols used above (a table small enough to
/// write here: the test only needs 날짜교시학년과목월일).
fn hanenc_encode(ch: char) -> Vec<u8> {
    let table: &[(char, [u8; 2])] = &[
        ('날', [0xB3, 0xAF]),
        ('짜', [0xC2, 0xA5]),
        ('교', [0xB1, 0xB3]),
        ('시', [0xBD, 0xC3]),
        ('학', [0xC7, 0xD0]),
        ('년', [0xB3, 0xE2]),
        ('과', [0xB0, 0xFA]),
        ('목', [0xB8, 0xF1]),
        ('월', [0xBF, 0xF9]),
        ('일', [0xC0, 0xCF]),
        ('국', [0xB1, 0xB9]),
        ('어', [0xBE, 0xEE]),
        ('수', [0xBC, 0xF6]),
    ];
    table.iter().find(|(c, _)| *c == ch).map_or_else(|| panic!("no CP949 for {ch}"), |(_, b)| b.to_vec())
}

#[test]
fn excel_and_calendar_files() {
    let text = std::fs::read_to_string(format!("{}/easy.json", dir())).unwrap();
    let r = json::parse(&proctor::run("solve", text.as_bytes(), b"").meta).unwrap();
    let mut duties = String::new();
    json::write(&mut duties, r.get("duties").unwrap());
    let body = format!("{{\"problem\":{text},\"duties\":{duties},\"title\":\"여유중학교 기말고사\",\"stamp\":\"20261201T000000Z\"}}");
    let x = proctor::run("xlsx", body.as_bytes(), b"");
    assert!(x.meta.contains("여유중학교 기말고사.xlsx"));
    // read the workbook back with xlsxread
    let ar = zipkit::read::Archive::open(&x.data[..]).unwrap();
    let parts: Vec<(String, Vec<u8>)> = ar.entries.iter().map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(&x.data[..], e, 1 << 26).unwrap())).collect();
    let get = |n: &str| parts.iter().find(|p| p.0 == n).map(|p| p.1.as_slice());
    let wb = xlsxread::Workbook::open(&get).unwrap();
    let names: Vec<&str> = wb.sheets().iter().map(|s| s.name.as_str()).collect();
    assert_eq!(names, vec!["교사별", "고사실별"]);
    let t = wb.read(0).unwrap();
    assert_eq!(t.rows[0][0].display, "여유중학교 기말고사");
    let header = t.rows.iter().find(|r| r.first().is_some_and(|c| c.display == "이름")).unwrap();
    assert_eq!(header[3].display, "12/14(월) 1교시");
    let p = problem::from_json(&json::parse(&text).unwrap()).unwrap();
    let rooms = wb.read(1).unwrap();
    let cells: usize = rooms.rows.iter().flatten().filter(|c| !c.display.is_empty()).count();
    assert!(cells > p.rooms.len() * 3);
    // one teacher's calendar: CRLF lines of at most 75 octets, one event per duty
    let t0 = (0..p.teachers.len()).find(|&t| r.get("tally").and_then(Json::as_arr).unwrap()[t].get("count").and_then(Json::as_usize).unwrap() >= 3).unwrap();
    let body1 = body.replacen("{\"problem\"", &format!("{{\"teacher\":{t0},\"problem\""), 1);
    let ics = proctor::run("ics", body1.as_bytes(), b"");
    let s = String::from_utf8(ics.data.clone()).unwrap();
    assert!(s.starts_with("BEGIN:VCALENDAR\r\n") && s.ends_with("END:VCALENDAR\r\n"));
    for line in s.split("\r\n") {
        assert!(line.len() <= 75, "{line}");
        assert!(!line.contains('\n'));
    }
    let events = s.matches("BEGIN:VEVENT").count();
    let want = r.get("tally").and_then(Json::as_arr).unwrap()[t0].get("count").and_then(Json::as_usize).unwrap();
    assert_eq!(events, want);
    assert!(s.contains("DTSTART:20261214T") || s.contains("DTSTART:2026121"));
    // everyone: a zip with one file per teacher on duty
    let all = proctor::run("ics", body.as_bytes(), b"");
    let z = zipkit::read::Archive::open(&all.data[..]).unwrap();
    let on_duty = r.get("tally").and_then(Json::as_arr).unwrap().iter().filter(|x| x.get("count").and_then(Json::as_usize).unwrap() > 0).count();
    assert_eq!(z.entries.len(), on_duty);
    println!("io: Excel timetables read back (교사별, 고사실별); {events} events for one teacher, lines ≤ 75 octets; {on_duty} calendars in the zip");
}

/// 고교학점제: students of one grade sit different electives in the same period, listed in
/// one cell (`물리학Ⅰ, 화학Ⅰ`, `생명과학Ⅰ/지구과학Ⅰ`) or a row each. Every elective's teacher
/// is kept out of that period (own subject by slot) or out of the grade's rooms (by grade),
/// and the timetables show the whole cell.
#[test]
fn electives_in_one_period() {
    let wide = "날짜\t교시\t2학년\n2027-07-06\t1\t문학\n2027-07-06\t2\t물리학Ⅰ, 화학Ⅰ\n2027-07-07\t1\t생명과학Ⅰ/지구과학Ⅰ\n2027-07-07\t2\t기술·가정\n";
    let long = "날짜\t교시\t학년\t과목\n2027-07-06\t1\t2\t문학\n2027-07-06\t2\t2\t물리학Ⅰ\n2027-07-06\t2\t2\t화학Ⅰ\n2027-07-07\t1\t2\t생명과학Ⅰ\n2027-07-07\t1\t2\t지구과학Ⅰ\n2027-07-07\t2\t2\t기술·가정\n";
    let a = read_op(wide.as_bytes(), Some("timetable"));
    let b = read_op(long.as_bytes(), Some("timetable"));
    let rows = |j: &Json| -> Vec<(String, f64, String)> {
        j.get("exams")
            .and_then(Json::as_arr)
            .unwrap()
            .iter()
            .map(|e| (e.get("day").and_then(Json::as_str).unwrap().to_string(), e.get("period").and_then(Json::as_f64).unwrap(), e.get("subject").and_then(Json::as_str).unwrap().to_string()))
            .collect()
    };
    assert_eq!(rows(&a), rows(&b), "a cell of electives reads as a row for each");
    assert_eq!(rows(&a).len(), 6, "기술·가정 is one subject");
    let teachers = "이름\t과목\n물리\t물리학\n화학\t화학\n생명\t생명과학\n지구\t지구과학\n국어\t국어\n기가\t기술·가정\n수학1\t수학\n수학2\t수학\n영어1\t영어\n영어2\t영어\n";
    let rooms = "고사실\t학년\t정감독\t부감독\n2-1\t2\t1\t0\n2-2\t2\t1\t0\n2-3\t2\t1\t0\n";
    let t = read_op(teachers.as_bytes(), None);
    let r = read_op(rooms.as_bytes(), None);
    for (own, joined) in [("slot", false), ("grade", true)] {
        // the JSON may also carry the cell as it was typed
        let exams = if joined {
            "[{\"day\":\"2027-07-06\",\"period\":1,\"grade\":2,\"subject\":\"문학\"},{\"day\":\"2027-07-06\",\"period\":2,\"grade\":2,\"subject\":\"물리학Ⅰ, 화학Ⅰ\"},{\"day\":\"2027-07-07\",\"period\":1,\"grade\":2,\"subject\":\"생명과학Ⅰ/지구과학Ⅰ\"},{\"day\":\"2027-07-07\",\"period\":2,\"grade\":2,\"subject\":\"기술·가정\"}]".to_string()
        } else {
            let mut s = String::new();
            json::write(&mut s, a.get("exams").unwrap());
            s
        };
        let (mut ts, mut rs) = (String::new(), String::new());
        json::write(&mut ts, t.get("teachers").unwrap());
        json::write(&mut rs, r.get("rooms").unwrap());
        let text = format!("{{\"title\":\"선택과목\",\"exams\":{exams},\"rooms\":{rs},\"halls\":[],\"teachers\":{ts},\"rules\":{{\"own_subject\":\"{own}\",\"homeroom\":false,\"max_per_day\":2,\"max_consecutive\":2}}}}");
        let p = problem::from_json(&json::parse(&text).unwrap()).unwrap();
        assert!(p.warnings.is_empty(), "{:?}", p.warnings);
        let cells: Vec<String> = (0..p.slots.len()).map(|s| p.subjects_of(s, 2)).collect();
        assert_eq!(cells, vec!["문학", "물리학Ⅰ, 화학Ⅰ", "생명과학Ⅰ, 지구과학Ⅰ", "기술·가정"]);
        let who = |n: &str| p.teachers.iter().position(|t| t.name == n).unwrap();
        for (s, names) in [(1, ["물리", "화학"]), (2, ["생명", "지구"])] {
            for n in names {
                let off = if own == "slot" { !p.can_work(who(n), s) } else { (0..p.rooms.len()).all(|r| !p.room_ok(who(n), s, r)) };
                assert!(off, "{own}: {n} may proctor {}", p.slot_label(s));
            }
            assert!(p.can_work(who("수학1"), s) && p.room_ok(who("수학1"), s, 0));
        }
        let o = proctor::run("solve", text.as_bytes(), b"");
        let j = json::parse(&o.meta).unwrap();
        assert_eq!(j.get("status").and_then(Json::as_str), Some("assigned"), "{}", o.meta);
        let duties = j.get("duties").and_then(Json::as_arr).unwrap();
        let name = |d: &Json| p.teachers[d.get("teacher").and_then(Json::as_usize).unwrap()].name.clone();
        for d in duties {
            let s = d.get("slot").and_then(Json::as_usize).unwrap();
            let who = name(d);
            let busy: &[&str] = match s {
                1 => &["물리", "화학"],
                2 => &["생명", "지구"],
                3 => &["기가"],
                _ => &[],
            };
            assert!(!busy.contains(&who.as_str()), "{own}: {who} proctors {} while their elective is sat", p.slot_label(s));
        }
        // the 고사실별 timetable shows the whole cell
        let mut ds = String::new();
        json::write(&mut ds, j.get("duties").unwrap());
        let x = proctor::run("xlsx", format!("{{\"problem\":{text},\"duties\":{ds}}}").as_bytes(), b"");
        let ar = zipkit::read::Archive::open(&x.data[..]).unwrap();
        let parts: Vec<(String, Vec<u8>)> = ar.entries.iter().map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(&x.data[..], e, 1 << 26).unwrap())).collect();
        let get = |n: &str| parts.iter().find(|p| p.0 == n).map(|p| p.1.as_slice());
        let wb = xlsxread::Workbook::open(&get).unwrap();
        let rooms = wb.read(1).unwrap();
        let row = rooms.rows.iter().find(|r| r.first().is_some_and(|c| c.display == "2학년 시험")).unwrap();
        let shown: Vec<&str> = row.iter().skip(1).map(|c| c.display.as_str()).collect();
        assert_eq!(shown, vec!["문학", "물리학Ⅰ, 화학Ⅰ", "생명과학Ⅰ, 지구과학Ⅰ", "기술·가정"]);
    }
    println!("io: electives in one period (a cell or a row each) keep every elective's teacher off duty, by slot and by grade");
}

/// A seating (students sit away from their own classrooms, 2026-11 대책): a `고사실 사용`
/// sheet gives each room's posts, exams and classes period by period. The rooms need no
/// grade, a room holds two grades' exams or only students studying, a homeroom teacher is
/// kept from every room their class sits in, and a teacher from a room sitting their
/// subject (by grade). The same sheet as the exam workbook writes it (`감독` alone: 정 1,
/// the rest 부) reads too; a list of students is not a teacher list.
#[test]
fn seated_rooms_from_a_room_use_sheet() {
    use ooxml::{SheetOptions, Value, WorkbookWriter};
    let sheet = |w: &mut WorkbookWriter, name: &str, rows: &[&[&str]]| {
        w.start_sheet(name, SheetOptions { header_rows: 1, text_columns: (0..10).collect(), autofilter: false });
        for r in rows {
            w.push_row(&r.iter().map(|c| if c.is_empty() { Value::Empty } else { Value::Text(c) }).collect::<Vec<_>>());
        }
    };
    let book = |uses: &[&[&str]]| -> Vec<u8> {
        let mut w = WorkbookWriter::new();
        sheet(&mut w, "시험 시간표", &[&["날짜", "교시", "1학년", "2학년"], &["2026-12-15", "1", "국어", "수학"], &["2026-12-15", "2", "영어", ""]]);
        sheet(&mut w, "교사 명단", &[&["이름", "과목", "담임"], &["국어1", "국어", "1-1"], &["수학1", "수학", "2-1"], &["영어1", "영어", "1-2"], &["과학1", "과학", ""], &["과학2", "과학", "2-2"], &["사회1", "사회", ""], &["음악1", "음악", ""]]);
        sheet(&mut w, "고사실 사용", uses);
        sheet(&mut w, "고사실 명단", &[&["날짜", "교시", "고사실", "좌석", "학번", "이름", "과목"], &["2026-12-15", "1", "1-1", "1", "20101", "김학생", "수학"]]);
        proctor::export::zip(&w.finish().parts.iter().map(|p| (p.name.clone(), p.data.clone())).collect::<Vec<_>>())
    };
    let uses: &[&[&str]] = &[
        &["날짜", "교시", "고사실", "정감독", "부감독", "과목", "반"],
        &["2026-12-15", "1", "1-1", "1", "1", "수학", "2-1, 2-2"],
        &["", "1", "2-1", "1", "1", "국어, 수학", "1-1, 2-2"],
        &["", "1", "시청각실", "1", "0", "자습", "1-2"],
        &["2026-12-15", "2", "1-1", "1", "1", "영어", "1-1"],
        &["2026-12-15", "2", "2-1", "1", "0", "", "2-1"],
    ];
    let found = read_op(&book(uses), None);
    let kinds: Vec<&str> = found.get("found").and_then(Json::as_arr).unwrap().iter().filter_map(|f| f.get("kind").and_then(Json::as_str)).collect();
    assert_eq!(kinds, vec!["timetable", "teachers", "uses"], "the list of students is no teacher list");
    let rules = json::parse("{\"own_subject\":\"grade\",\"homeroom\":true,\"max_per_day\":2}").unwrap();
    let text = problem_from(&found, &rules, "고사실 배정");
    let p = problem::from_json(&json::parse(&text).unwrap()).unwrap();
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    assert_eq!(p.rooms.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(), vec!["1-1", "2-1", "시청각실"]);
    assert!(p.seated() && p.rooms.iter().all(|r| r.grade == 0));
    assert_eq!((p.room_posts(0), p.room_posts(1)), (5, 3));
    assert_eq!(p.room_exams(0, 1), vec!["국어", "수학"]);
    assert!(p.room_exams(0, 2).is_empty(), "자습 is no exam");
    let who = |n: &str| p.teachers.iter().position(|t| t.name == n).unwrap();
    // by grade: 수학1 not in rooms sitting 수학, yes in the study room; homeroom 2-1 sits in 1-1 and 2-1
    assert!(!p.room_ok(who("수학1"), 0, 0) && !p.room_ok(who("수학1"), 0, 1) && p.room_ok(who("수학1"), 0, 2));
    assert!(p.is_homeroom(who("과학2"), 0, 0) && p.is_homeroom(who("과학2"), 0, 1) && !p.is_homeroom(who("과학2"), 0, 2));
    assert!(!p.is_homeroom(who("수학1"), 1, 0) && p.is_homeroom(who("수학1"), 1, 1), "1교시 2-1 sits in 1-1, 2교시 in 2-1");
    let o = proctor::run("solve", text.as_bytes(), b"");
    let j = json::parse(&o.meta).unwrap();
    assert_eq!(j.get("status").and_then(Json::as_str), Some("assigned"), "{}", o.meta);
    let duties = proctor::duties_from(j.get("duties").unwrap(), &p).unwrap();
    assert!(proctor::check::check(&p, &duties).ok());
    assert_eq!(duties.len(), 8);
    // a hand edit putting 과학2 (homeroom 2-2) in 1-1, where 2-2 sits: the checker says so
    let mut edited = duties.clone();
    let i = edited.iter().position(|d| d.slot == 0 && d.place == problem::Place::Room(0)).unwrap();
    let other = edited.iter().position(|d| d.slot == 0 && d.teacher == who("과학2"));
    if let Some(k) = other {
        edited[k].teacher = edited[i].teacher;
    }
    edited[i].teacher = who("과학2");
    let rep = proctor::check::check(&p, &edited);
    assert!(rep.violations.iter().any(|v| v.rule == "homeroom" && v.text.contains("담임 반(2-2) 학생이 시험 보는 1-1")), "{:?}", rep.violations);
    // the by-room sheet lists each room's exams period by period
    let mut ds = String::new();
    json::write(&mut ds, j.get("duties").unwrap());
    let x = proctor::run("xlsx", format!("{{\"problem\":{text},\"duties\":{ds}}}").as_bytes(), b"");
    let ar = zipkit::read::Archive::open(&x.data[..]).unwrap();
    let parts: Vec<(String, Vec<u8>)> = ar.entries.iter().map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(&x.data[..], e, 1 << 26).unwrap())).collect();
    let get = |n: &str| parts.iter().find(|p| p.0 == n).map(|p| p.1.as_slice());
    let wb = xlsxread::Workbook::open(&get).unwrap();
    let rooms = wb.read(1).unwrap();
    let row = |n: &str| rooms.rows.iter().find(|r| r.first().is_some_and(|c| c.display == n)).unwrap().iter().skip(1).map(|c| c.display.clone()).collect::<Vec<_>>();
    assert_eq!(row("고사실 배정"), vec!["고사실 3곳", "고사실 2곳"]);
    assert!(row("2-1")[0].starts_with("국어, 수학: ") && row("시청각실")[0].starts_with("자습: ") && row("시청각실")[1] == "-", "{:?}", row("2-1"));
    // the exam workbook's own 고사실 사용 sheet: one 감독 count, 시험·자습 인원 beside it
    let wide: &[&[&str]] = &[
        &["날짜", "교시", "고사실", "좌석", "시험 인원", "과목", "자습 인원", "감독"],
        &["2026-12-15", "1", "1-1", "30", "28", "수학 28명", "0", "2"],
        &["2026-12-15", "1", "2-1", "30", "30", "국어 28명, 수학 2명", "0", "2"],
        &["2026-12-15", "1", "시청각실", "40", "0", "", "12", "1"],
    ];
    let f = read_op(&book(wide), None);
    let rs = f.get("rooms").and_then(Json::as_arr).unwrap();
    let u = |i: usize| rs[i].get("uses").and_then(Json::as_arr).unwrap()[0].clone();
    assert_eq!((u(0).get("chief").and_then(Json::as_usize), u(0).get("assistant").and_then(Json::as_usize)), (Some(1), Some(1)));
    assert_eq!((u(2).get("chief").and_then(Json::as_usize), u(2).get("assistant").and_then(Json::as_usize)), (Some(1), Some(0)));
    let subjects = |j: Json| j.get("subjects").and_then(Json::as_arr).unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!((subjects(u(0)), subjects(u(1)), subjects(u(2))), (vec!["수학".to_string()], vec!["국어".to_string(), "수학".to_string()], vec![]), "sitters counted beside the exam");
    // a room without a grade: kept when the room use names it, else a warning
    let r = read_op("고사실\t정감독\n시청각실\t1\n도서실\t1\n".as_bytes(), Some("rooms"));
    assert!(r.get("rooms").and_then(Json::as_arr).unwrap().is_empty());
    assert_eq!(r.get("warnings").and_then(Json::as_arr).unwrap().len(), 2);
    println!("io: a 고사실 사용 sheet (rooms without grades, two grades or students studying in a room, homeroom by class) read, solved and checked; the exam workbook's sheet reads too");
}

#[test]
fn parents_from_a_sheet() {
    use ooxml::{SheetOptions, Value, WorkbookWriter};
    let sheet = |w: &mut WorkbookWriter, name: &str, rows: &[&[&str]]| {
        w.start_sheet(name, SheetOptions { header_rows: 1, text_columns: (0..10).collect(), autofilter: false });
        for r in rows {
            w.push_row(&r.iter().map(|c| if c.is_empty() { Value::Empty } else { Value::Text(c) }).collect::<Vec<_>>());
        }
    };
    let mut w = WorkbookWriter::new();
    sheet(&mut w, "시험 시간표", &[&["날짜", "교시", "1학년", "2학년"], &["2026-12-15", "1", "국어", "수학"], &["2026-12-15", "2", "영어", "과학"]]);
    sheet(&mut w, "교사 명단", &[&["이름", "과목", "담임"], &["국어1", "국어", "1-1"], &["수학1", "수학", "1-2"], &["영어1", "영어", "2-1"], &["과학1", "과학", "2-2"], &["사회1", "사회", ""], &["음악1", "음악", ""]]);
    sheet(&mut w, "고사실", &[&["고사실", "학년", "정감독", "부감독"], &["1-1", "1", "1", "1"], &["1-2", "1", "1", "1"], &["2-1", "2", "1", "1"], &["2-2", "2", "1", "1"]]);
    sheet(
        &mut w,
        "학부모 감독",
        &[&["이름", "자녀 반", "올 수 있는 날짜·교시", "횟수", "비고"], &["김민지", "1-1", "12/15", "", ""], &["이수진", "20203", "12/15 2교시", "", "학번"], &["박지훈", "", "", "1", "아무 때나"]],
    );
    let book = proctor::export::zip(&w.finish().parts.iter().map(|p| (p.name.clone(), p.data.clone())).collect::<Vec<_>>());
    let found = read_op(&book, None);
    let kinds: Vec<&str> = found.get("found").and_then(Json::as_arr).unwrap().iter().filter_map(|f| f.get("kind").and_then(Json::as_str)).collect();
    assert_eq!(kinds, vec!["timetable", "teachers", "rooms", "parents"]);
    let parents = found.get("parents").and_then(Json::as_arr).unwrap();
    assert_eq!(parents.len(), 3);
    assert_eq!(parents[1].get("child").and_then(Json::as_str), Some("20203"));
    assert_eq!(parents[2].get("duties").and_then(Json::as_str), Some("1"));
    // by grade: with the slot rule two teachers would sit out the first period, and six
    // people cannot fill its eight posts (the engine says so in words)
    let rules = json::parse("{\"own_subject\":\"grade\",\"homeroom\":true}").unwrap();
    let text = problem_from(&found, &rules, "학부모 감독");
    let p = problem::from_json(&json::parse(&text).unwrap()).unwrap();
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    let who = |n: &str| p.teachers.iter().position(|t| t.name == n).unwrap();
    let (kim, lee, park) = (who("김민지"), who("이수진"), who("박지훈"));
    assert!(p.teachers[kim].parent && kim == 6, "parents come after the teachers");
    assert_eq!(p.teachers[lee].class, Some((2, 2)), "a 학번 reads as the child's class");
    assert_eq!((p.need(kim), p.need(lee), p.need(park)), (2, 1, 1));
    // 8 posts a period, 6 teachers: the parents fill what the teachers cannot
    let o = proctor::run("solve", text.as_bytes(), b"");
    let j = json::parse(&o.meta).unwrap();
    assert_eq!(j.get("status").and_then(Json::as_str), Some("assigned"), "{}", o.meta);
    let duties = proctor::duties_from(j.get("duties").unwrap(), &p).unwrap();
    assert!(proctor::check::check(&p, &duties).ok());
    let theirs: Vec<&problem::Duty> = duties.iter().filter(|d| p.teachers[d.teacher].parent).collect();
    assert_eq!(theirs.len(), 4);
    assert!(theirs.iter().all(|d| d.role == problem::Role::Assistant), "parents only as 부감독");
    assert!(!theirs.iter().any(|d| d.teacher == kim && d.place == problem::Place::Room(0)), "not in the child's class's room");
    assert!(!theirs.iter().any(|d| d.teacher == lee && d.place == problem::Place::Room(3)));
    // a hand edit putting 김민지 in 1-1: the checker names the child's class
    let mut edited = duties.clone();
    let i = edited.iter().position(|d| d.teacher == kim).unwrap();
    let k = edited.iter().position(|d| d.slot == edited[i].slot && d.place == problem::Place::Room(0) && d.role == problem::Role::Assistant).unwrap();
    let (a, b) = (edited[i].teacher, edited[k].teacher);
    edited[i].teacher = b;
    edited[k].teacher = a;
    let rep = proctor::check::check(&p, &edited);
    assert!(rep.violations.iter().any(|v| v.rule == "child" && v.text.contains("김민지의 자녀 반(1-1)")), "{:?}", rep.violations);
    // the workbook marks them: 학부모 in the by-teacher sheet, (학부모) in the by-room sheet
    let mut ds = String::new();
    json::write(&mut ds, j.get("duties").unwrap());
    let x = proctor::run("xlsx", format!("{{\"problem\":{text},\"duties\":{ds}}}").as_bytes(), b"");
    let ar = zipkit::read::Archive::open(&x.data[..]).unwrap();
    let parts: Vec<(String, Vec<u8>)> = ar.entries.iter().map(|e| (String::from_utf8_lossy(&e.name).into_owned(), ar.extract(&x.data[..], e, 1 << 26).unwrap())).collect();
    let get = |n: &str| parts.iter().find(|p| p.0 == n).map(|p| p.1.as_slice());
    let wb = xlsxread::Workbook::open(&get).unwrap();
    let by_teacher = wb.read(0).unwrap();
    let row = by_teacher.rows.iter().find(|r| r.first().is_some_and(|c| c.display == "김민지")).unwrap();
    assert_eq!(row[1].display, "학부모");
    let by_room = wb.read(1).unwrap();
    assert!(by_room.rows.iter().flatten().any(|c| c.display.contains("김민지(학부모)")));
    // a pasted range, with and without its heading; a list of students is not a parents' list
    let r = read_op("이름\t자녀 반\t올 수 있는 날짜·교시\t횟수\n최하늘\t2-1\t12/15 1교시\t\n".as_bytes(), None);
    assert_eq!(r.get("parents").and_then(Json::as_arr).map(<[Json]>::len), Some(1));
    let r = read_op("최하늘\t2-1\t12/15 1교시\t1\n".as_bytes(), Some("parents"));
    let x = &r.get("parents").and_then(Json::as_arr).unwrap()[0];
    assert_eq!((x.get("child").and_then(Json::as_str), x.get("duties").and_then(Json::as_str)), (Some("2-1"), Some("1")));
    let o = proctor::run("read", "학번\t이름\t반\n20101\t김학생\t2-1\n".as_bytes(), b"{}");
    assert!(json::parse(&o.meta).unwrap().get("parents").is_none(), "{}", o.meta);
    println!("io: a 학부모 감독 sheet (class, 학번, count only) read, solved with the parents as 부감독 away from their children's rooms, checked, and marked in the workbook");
}

/// 지난 감독: a teacher list's `지난 감독` column (a number, `1+1`, blank), a stranger's
/// `합계` column not taken for it; the workbook of a timetable made with it carries
/// `지난 감독` and `누적`, and read back as a teacher list gives each teacher's 누적 (a blank
/// counted as the others' average); without any, its `합계` is what carries over.
#[test]
fn prior_duties_carry_over() {
    let tsv = "이름\t과목\t감면\t지난 감독\n김하늘\t국어\t\t3\n이바다\t수학\t\t\n박구름\t영어\t50\t1+1\n";
    let r = read_op(tsv.as_bytes(), None);
    let t = r.get("teachers").and_then(Json::as_arr).unwrap();
    let prior = |x: &Json| x.get("prior").and_then(Json::as_str).map(String::from);
    assert_eq!(t.iter().map(prior).collect::<Vec<_>>(), vec![Some("3".into()), None, Some("1+1".into())]);
    // as counted: written in any of these ways, or not at all
    for (cell, want) in [("3", Ok(Some(3.0))), ("3번", Ok(Some(3.0))), ("2 + 1회", Ok(Some(3.0))), ("없음", Ok(Some(0.0))), ("", Ok(None)), ("-", Ok(None)), ("셋", Err(())), ("-2", Err(()))] {
        assert_eq!(problem::parse_prior(Some(&Json::Str(cell.into()))).map_err(|_| ()), want, "{cell}");
    }
    // 합계 in someone else's list (시수, say) is not 지난 감독
    let r = read_op("이름\t과목\t합계\n김하늘\t국어\t18\n".as_bytes(), None);
    assert!(r.get("teachers").and_then(Json::as_arr).unwrap()[0].get("prior").is_none());
    // a school of six periods, two posts each: 12 duties for four teachers
    let exams: Vec<String> = (0..6).map(|s| format!("{{\"day\":\"2026-12-{}\",\"period\":{},\"grade\":1,\"subject\":\"국어\"}}", 14 + s / 3, s % 3 + 1)).collect();
    let school = |teachers: &str| {
        format!(
            "{{\"title\":\"누적\",\"exams\":[{}],\"rooms\":[{{\"name\":\"1-1\",\"grade\":1,\"chief\":1,\"assistant\":1}}],\"teachers\":[{teachers}],\"rules\":{{\"own_subject\":\"off\",\"homeroom\":false,\"max_per_day\":0,\"max_consecutive\":0}}}}",
            exams.join(",")
        )
    };
    let solve_and_read = |text: &str| -> (problem::Problem, Vec<usize>, Json) {
        let p = problem::from_json(&json::parse(text).unwrap()).unwrap();
        let o = proctor::run("solve", text.as_bytes(), b"");
        let j = json::parse(&o.meta).unwrap();
        assert_eq!(j.get("status").and_then(Json::as_str), Some("assigned"), "{}", o.meta);
        let duties = proctor::duties_from(j.get("duties").unwrap(), &p).unwrap();
        let counts: Vec<usize> = (0..p.teachers.len()).map(|t| duties.iter().filter(|d| d.teacher == t).count()).collect();
        let mut ds = String::new();
        json::write(&mut ds, j.get("duties").unwrap());
        let x = proctor::run("xlsx", format!("{{\"problem\":{text},\"duties\":{ds}}}").as_bytes(), b"");
        assert!(!x.data.is_empty(), "{}", x.meta);
        (p, counts, read_op(&x.data, None))
    };
    // 6, 2 and 4 duties before; none written for 최바람, counted as the others' 4: the year's
    // 28 duties (12 now) are 7 each
    let text = school("{\"name\":\"김하늘\",\"subjects\":[\"수학\"],\"prior\":6},{\"name\":\"이바다\",\"subjects\":[\"수학\"],\"prior\":\"2번\"},{\"name\":\"박구름\",\"subjects\":[\"수학\"],\"prior\":\"1+3\"},{\"name\":\"최바람\",\"subjects\":[\"수학\"]}");
    let (p, counts, back) = solve_and_read(&text);
    assert!(p.has_prior());
    assert_eq!(counts, vec![1, 5, 3, 3], "the fewer before, the more now");
    let t = back.get("teachers").and_then(Json::as_arr).unwrap();
    let year: Vec<(String, String)> = t.iter().map(|x| (x.get("name").and_then(Json::as_str).unwrap().to_string(), prior(x).unwrap_or_default())).collect();
    assert_eq!(year, vec![("김하늘".into(), "7".into()), ("이바다".into(), "7".into()), ("박구름".into(), "7".into()), ("최바람".into(), "7".into())], "누적 read back as 지난 감독");
    // the next exam with that list: the four alike again, three each
    let next = school(&t.iter().map(|x| format!("{{\"name\":\"{}\",\"subjects\":[\"수학\"],\"prior\":\"{}\"}}", x.get("name").and_then(Json::as_str).unwrap(), prior(x).unwrap())).collect::<Vec<_>>().join(","));
    let (_, counts, back) = solve_and_read(&next);
    assert_eq!(counts, vec![3, 3, 3, 3]);
    let t = back.get("teachers").and_then(Json::as_arr).unwrap();
    assert!(t.iter().all(|x| prior(x).as_deref() == Some("10")), "{t:?}");
    // no 지난 감독 anywhere: 합계 carries over (this tool's timetable: 끝 교시 beside it)
    let plain = school("{\"name\":\"김하늘\",\"subjects\":[\"수학\"]},{\"name\":\"이바다\",\"subjects\":[\"수학\"]},{\"name\":\"박구름\",\"subjects\":[\"수학\"]}");
    let (_, counts, back) = solve_and_read(&plain);
    let t = back.get("teachers").and_then(Json::as_arr).unwrap();
    assert_eq!(t.iter().map(|x| prior(x).unwrap()).collect::<Vec<_>>(), counts.iter().map(usize::to_string).collect::<Vec<_>>());
    println!("io: 지난 감독 read from a list (a number, 1+1, blank), the year's shares kept, 누적 read back from the timetable's workbook (합계 without any)");
}
