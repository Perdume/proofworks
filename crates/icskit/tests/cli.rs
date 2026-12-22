//! The `icskit` command line: check, show, make, checks and exit codes.
mod common;

use common::data;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_icskit"))
}

fn run(args: &[&str], stdin: Option<&[u8]>) -> (i32, String, String) {
    let mut c = bin();
    c.args(args).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    if let Some(b) = stdin {
        use std::io::Write;
        // A run that refuses its arguments ends without reading its input.
        if let Err(e) = child.stdin.take().unwrap().write_all(b) {
            assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
        }
    }
    let o = child.wait_with_output().unwrap();
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into(), String::from_utf8_lossy(&o.stderr).into())
}

fn p(rel: &str) -> String {
    data(rel).to_string_lossy().into_owned()
}

#[test]
fn check_exit_codes_follow_fail_on() {
    let (code, out, _) = run(&["check", &p("export/google.ics")], None);
    assert_eq!(code, 0);
    assert!(out.contains("문제 없음 (달력 1개, 일정 3개)"));
    // Only low findings: passes at the default level, fails at low.
    assert_eq!(run(&["check", &p("export/school-site.ics")], None).0, 0);
    assert_eq!(run(&["check", "--fail-on", "low", &p("export/school-site.ics")], None).0, 1);
    let (code, out, _) = run(&["check", &p("lint/split-utf8.ics")], None);
    assert_eq!(code, 1);
    assert!(out.contains(":10: high: ") && out.contains("[icskit/split-utf8]"));
    assert_eq!(run(&["check", "--fail-on", "never", &p("lint/split-utf8.ics")], None).0, 0);
    assert_eq!(run(&["check", "--fail-on", "sometimes", &p("lint/split-utf8.ics")], None).0, 2);
    assert_eq!(run(&["check", "/no/such/file.ics"], None).0, 2);
    assert_eq!(run(&["check"], None).0, 2);
}

#[test]
fn check_json_is_one_line_per_file() {
    let (code, out, _) = run(&["check", "--json", &p("lint/structure.ics"), &p("export/apple.ics")], None);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[0].starts_with(&format!("{{\"input\":{:?},\"ok\":false,\"findings\":[{{\"rule\":\"icskit/missing-version\"", p("lint/structure.ics"))));
    assert!(lines[0].contains("\"line\":1,\"count\":1}"));
    assert!(lines[0].ends_with(",\"calendars\":1,\"events\":5,\"todos\":1,\"journals\":0}"));
    assert!(lines[1].contains("\"ok\":true,\"findings\":[],\"calendars\":1,\"events\":2"));
    // Standard input, and a file that cannot be read.
    let (code, out, _) = run(&["check", "--json", "-", "/no/such.ics"], Some(b"BEGIN:VCARD\r\nEND:VCARD\r\n"));
    assert_eq!(code, 2);
    assert!(out.lines().next().unwrap().starts_with("{\"input\":\"-\",\"ok\":false,\"findings\":[{\"rule\":\"icskit/no-calendar\""));
    assert!(out.lines().nth(1).unwrap().contains("\"error\":"));
}

#[test]
fn show_lists_events_by_their_last_day() {
    let (code, out, _) = run(&["show", &p("export/google.ics")], None);
    assert_eq!(code, 0);
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(rows[0], "2026-03-02\t2026-03-02\t개학식\t");
    assert_eq!(rows[1], "2026-03-09 15:00:00\t2026-03-09 16:30:00\t학부모 총회\t본관 3층 시청각실, 서울 중구");
    assert_eq!(rows[2], "2026-07-23\t2026-08-26\t여름방학\t");
    let (code, out, _) = run(&["show", "--json", &p("export/apple.ics")], None);
    assert_eq!(code, 0);
    assert!(out.starts_with("{\"input\":") && out.contains("\"calendars\":[{\"line\":1,\"name\":\"가족\""));
    assert!(out.contains("\"summary\":\"엄마 생신\"") && out.contains("\"categories\":[\"가족\",\"기념일\"]"));
    assert_eq!(out.lines().count(), 1);
    let (code, _, err) = run(&["show", &p("lint/not-calendar.ics")], None);
    assert_eq!(code, 1);
    assert!(err.contains("not an iCalendar file"));
}

#[test]
fn make_writes_what_check_passes() {
    let table = "시작\t끝\t제목\t장소\t메모\n\
2026-03-02\t2026-03-04\t입학식, 적응 주간\t강당\t첫째 줄\\n둘째 줄\n\
2026-03-09 15:00\t16:30\t학부모 총회\t본관\t\n\
2026-03-10 09:00\t\t시험 시작\t\t\n";
    let (code, ics, err) =
        run(&["make", "--name", "학사일정", "--stamp", "20261201T000000Z", "--alarm", "30", "-"], Some(table.as_bytes()));
    assert_eq!(code, 0, "{err}");
    for want in [
        "X-WR-CALNAME:학사일정\r\n",
        "DTSTART;VALUE=DATE:20260302\r\n",
        "DTEND;VALUE=DATE:20260305\r\n",
        "SUMMARY:입학식\\, 적응 주간\r\n",
        "DESCRIPTION:첫째 줄\\n둘째 줄\r\n",
        "DTEND;TZID=Asia/Seoul:20260309T163000\r\n",
        "TRIGGER:-PT30M\r\n",
        "DTSTAMP:20261201T000000Z\r\n",
    ] {
        assert!(ics.contains(want), "missing {want:?}");
    }
    let (code, out, _) = run(&["check", "--fail-on", "low", "-"], Some(ics.as_bytes()));
    assert_eq!(code, 0, "{out}");
    // Same input, same bytes.
    let again = run(&["make", "--name", "학사일정", "--stamp", "20261201T000000Z", "--alarm", "30"], Some(table.as_bytes())).1;
    assert_eq!(again, ics);
    // Bad rows are all reported, nothing is written.
    let bad = "start\tend\ttitle\n2026-02-30\t\t없는 날\n2026-03-05\t2026-03-04\t거꾸로\n2026-03-06 10:00\t09:00\t시각 거꾸로\n";
    let (code, out, err) = run(&["make", "--stamp", "20261201T000000Z"], Some(bad.as_bytes()));
    assert_eq!((code, out.as_str()), (1, ""));
    assert_eq!(err.lines().count(), 3, "{err}");
    assert!(err.contains("row 2: start") && err.contains("row 3: ") && err.contains("row 4: "));
    assert_eq!(run(&["make", "--tz", "Europe/Paris"], Some(table.as_bytes())).0, 2);
    assert_eq!(run(&["make", "--stamp", "20261201T000000"], Some(table.as_bytes())).0, 2);
    let (code, ics, _) = run(&["make", "--tz", "floating", "--stamp", "20261201T000000Z"], Some(table.as_bytes()));
    assert_eq!(code, 0);
    assert!(ics.contains("DTSTART:20260309T150000\r\n"));
}

/// `icskit make` on a table given as text: exit status, calendar, messages.
fn make(args: &[&str], table: &str) -> (i32, String, String) {
    let mut a = vec!["make", "--stamp", "20261201T000000Z"];
    a.extend_from_slice(args);
    run(&a, Some(table.as_bytes()))
}

#[test]
fn make_names_the_row_of_every_unreadable_date() {
    // A year is four digits, a month and a day one or two: anything else is
    // not cut down to a date that exists.
    let bad = [
        "26-03-02", "026-03-02", "02026-03-02", "65538-03-02", "2026-03-260", "2026-03-258", "2026-259-02", "2026-003-02",
        "2026-03-002", "2026-13-01", "2026-02-30", "2026-3-0", "2026-03-", "2026--02", "-2026-03-02", "+2026-03-02",
        "2026-03-+2", "２０２６-03-02", "4294969322-03-02", "2026-03-4294967298",
    ];
    let mut table = String::from("시작\t끝\t제목\n2026-3-9\t2026-12-31\t괜찮은 날\n");
    for d in bad {
        table.push_str(&format!("{d}\t\t시작\n2026-01-05\t{d}\t끝\n{d} 15:00\t16:00\t시각\n2026-01-05 15:00\t{d} 16:00\t끝 시각\n"));
    }
    let (code, ics, err) = make(&[], &table);
    assert_eq!((code, ics.as_str()), (1, ""), "{err}");
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(lines.len(), 4 * bad.len(), "{err}");
    for (i, l) in lines.iter().enumerate() {
        let (d, side) = (bad[i / 4], ["start", "end"][i % 2]);
        assert_eq!(*l, format!("icskit: -: row {}: {side} '{d}' is not a date like 2026-03-02", i + 3));
    }
    let (code, ics, err) = make(&[], "시작\t끝\t제목\n2026-3-9\t2026-12-31\t괜찮은 날\n");
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(ics.contains("DTSTART;VALUE=DATE:20260309\r\nDTEND;VALUE=DATE:20270101\r\n"), "{ics}");
}

#[test]
fn make_reads_the_usual_headings_and_names_the_columns_it_does_not_use() {
    let days = "DTSTART;VALUE=DATE:20260302\r\nDTEND;VALUE=DATE:20260305\r\n";
    for (start, end) in [
        ("시작", "끝"),
        ("시작", "종료"),
        ("시작일", "종료일"),
        ("시작 일시", "종료 일시"),
        ("시작날짜", "끝 날짜"),
        ("시작", "마침"),
        ("start", "end"),
        ("Start Date", "End Date"),
    ] {
        let (code, ics, err) = make(&[], &format!("{start}\t{end}\t제목\n2026-03-02\t2026-03-04\t입학식 주간\n"));
        assert_eq!((code, err.as_str()), (0, ""), "{start}, {end}");
        assert!(ics.contains(days), "{start}, {end}: {ics}");
    }
    // 비고 is a memo. What is left out is said: a heading that names nothing
    // known, a second memo, and a column without a heading that holds something.
    let table = "시작\t종료\t제목\t비고\t담당\t\t\t메모\n\
                 2026-03-02\t2026-03-04\t입학식 주간\t1학년만\t\t\t\t\n\
                 2026-03-09\t\t학부모 총회\t\t교무부\t\t강당\t실내화\t주차 안 됨\n";
    let (code, ics, err) = make(&[], table);
    assert_eq!(code, 0, "{err}");
    assert!(ics.contains(days) && ics.contains("DESCRIPTION:1학년만\r\n"), "{ics}");
    assert_eq!(
        err,
        "icskit: -: column '담당' is not used\n\
         icskit: -: column 7 has no name and is not used\n\
         icskit: -: column '메모' is not used\n\
         icskit: -: column 9 has no name and is not used\n"
    );
    // A date and its time in two columns: neither is dropped in silence.
    let table = "시작일\t시작시간\t종료일\t종료시간\t제목\n2026-03-09\t15:00\t2026-03-09\t16:00\t학부모 총회\n";
    let (code, ics, err) = make(&[], table);
    assert_eq!((code, ics.as_str()), (2, ""), "{err}");
    assert!(err.contains("'시작일'") && err.contains("'시작시간'"), "{err}");
}

#[test]
fn make_reads_cells_as_a_spreadsheet_quotes_them() {
    let table = "\u{feff}시작\t\"끝\"\t제목\t메모\r\n\
                 2026-03-02\t\t\"입학식, \"\"새\"\" 출발\"\t\"첫째 줄\n둘째 줄\"\r\n\
                 2026-03-03\t\t\"새 출발\" 개학식\t5\" 화면\r\n\
                 \r\n\
                 2026-03-04\t\t\"\"\"봄\"\"\"\t\"\"";
    let (code, ics, err) = make(&[], table);
    assert_eq!((code, err.as_str()), (0, ""), "{ics}");
    let texts: Vec<&str> = ics.lines().filter(|l| l.starts_with("SUMMARY") || l.starts_with("DESCRIPTION")).collect();
    assert_eq!(
        texts,
        [
            "SUMMARY:입학식\\, \"새\" 출발",
            "DESCRIPTION:첫째 줄\\n둘째 줄",
            "SUMMARY:\"새 출발\" 개학식",
            "DESCRIPTION:5\" 화면",
            "SUMMARY:\"봄\"",
        ]
    );
    // Rows are numbered as the spreadsheet numbers them.
    let (code, _, err) = make(&[], "시작\t제목\n2026-03-02\t\"두\n줄\"\n\n2026-03-99\t없는 날\n");
    assert_eq!((code, err.as_str()), (1, "icskit: -: row 4: start '2026-03-99' is not a date like 2026-03-02\n"));
    // A quote that is never closed does not swallow the rows below it.
    let (code, ics, err) = make(&[], "시작\t제목\n2026-03-02\t입학식\n2026-03-03\t\"개학식\n2026-03-04\t총회\n");
    assert_eq!((code, ics.as_str()), (1, ""), "{err}");
    assert_eq!(err, "icskit: -: row 3: a cell opens with a double quote that is never closed\n");
}

#[test]
fn make_refuses_a_table_that_is_not_utf8() {
    // 입학식 is not UTF-8 in CP949; 홍창호 is, by chance, and reads as other letters.
    for title in [&b"\xc0\xd4\xc7\xd0\xbd\xc4"[..], b"\xc8\xab\xc3\xa2\xc8\xa3"] {
        let table = [b"start\ttitle\n2026-03-02\t", title, b"\n"].concat();
        let (code, ics, err) = run(&["make"], Some(&table));
        assert_eq!((code, ics.as_str(), err.as_str()), (2, "", "icskit: -: the table is not UTF-8\n"));
    }
}

#[test]
fn checks_lists_every_check() {
    let (code, out, _) = run(&["checks"], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), icskit::Check::ALL.len());
    assert!(out.starts_with("high\ticskit/not-utf8\t"));
    assert_eq!(run(&["checks", "x"], None).0, 2);
    assert_eq!(run(&["frobnicate"], None).0, 2);
    assert_eq!(run(&["--no-such-option"], None).0, 2);
    let (code, out, _) = run(&["--help"], None);
    assert!(code == 0 && out.starts_with("usage:\n  icskit check"));
    println!("cli: check, show, make, checks, exit codes");
}
