//! The `vcardkit` command line: check, show, make, checks and exit codes.
mod common;

use common::{Rng, data, text};
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_vcardkit"))
}

fn run(args: &[&str], stdin: Option<&[u8]>) -> (i32, String, String) {
    let mut c = bin();
    c.args(args).stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    c.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = c.spawn().unwrap();
    if let Some(b) = stdin {
        use std::io::Write;
        // A run that refuses its options never reads its input and may close
        // the pipe first: the exit code is its answer.
        if let Err(e) = child.stdin.take().unwrap().write_all(b) {
            assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
        }
    }
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

fn p(rel: &str) -> String {
    data(rel).to_string_lossy().into_owned()
}

#[test]
fn check_exit_codes_follow_fail_on() {
    let (code, out, _) = run(&["check", &p("export/google.vcf")], None);
    assert_eq!(code, 0);
    assert_eq!(out, format!("{}: 문제 없음 (연락처 3개, 전화번호 4개)\n", p("export/google.vcf")));
    // Only low findings: passes at the default level, fails at low.
    assert_eq!(run(&["check", &p("export/samsung.vcf")], None).0, 0);
    assert_eq!(run(&["check", "--fail-on", "low", &p("export/samsung.vcf")], None).0, 1);
    let (code, out, _) = run(&["check", &p("lint/split-utf8.vcf")], None);
    assert_eq!(code, 1);
    assert!(out.contains(":6: high: ") && out.contains("[vcardkit/split-utf8]"), "{out}");
    assert_eq!(run(&["check", "--fail-on", "never", &p("lint/split-utf8.vcf")], None).0, 0);
    assert_eq!(run(&["check", "--fail-on", "high", &p("lint/phones.vcf")], None).0, 0);
    assert_eq!(run(&["check", "--fail-on", "medium", &p("lint/phones.vcf")], None).0, 1);
    assert_eq!(run(&["check", "--fail-on", "sometimes", &p("lint/split-utf8.vcf")], None).0, 2);
    assert_eq!(run(&["check", "/no/such/file.vcf"], None).0, 2);
    assert_eq!(run(&["check"], None).0, 2);
}

#[test]
fn check_json_is_one_line_per_file() {
    let (code, out, _) = run(&["check", "--json", &p("lint/structure.vcf"), &p("export/apple.vcf")], None);
    assert_eq!(code, 1);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 2);
    let head = format!(
        "{{\"input\":{:?},\"ok\":false,\"findings\":[{{\"rule\":\"vcardkit/unbalanced\"",
        p("lint/structure.vcf")
    );
    assert!(lines[0].starts_with(&head), "{}", lines[0]);
    assert!(lines[0].contains("\"line\":2,\"count\":1}"));
    assert!(lines[0].ends_with(",\"contacts\":4,\"phones\":3,\"emails\":0,\"photos\":0}"), "{}", lines[0]);
    assert!(lines[1].ends_with("\"ok\":true,\"findings\":[],\"contacts\":3,\"phones\":6,\"emails\":3,\"photos\":1}"));
    // Standard input, and a file that cannot be read.
    let (code, out, _) = run(&["check", "--json", "-", "/no/such.vcf"], Some(b"BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n"));
    assert_eq!(code, 2);
    let first = out.lines().next().unwrap();
    assert!(
        first.starts_with("{\"input\":\"-\",\"ok\":false,\"findings\":[{\"rule\":\"vcardkit/no-vcard\""),
        "{first}"
    );
    assert!(out.lines().nth(1).unwrap().contains("\"error\":"));
}

#[test]
fn show_lists_contacts_with_numbers_as_people_dial_them() {
    let (code, out, _) = run(&["show", &p("export/google.vcf")], None);
    assert_eq!(code, 0);
    let rows: Vec<&str> = out.lines().collect();
    assert_eq!(
        rows,
        [
            "김민지\t010-3456-7890, 031-123-4567\tminji.kim@example.com\t나래중학교 2학년 3반 담임\tmyContacts, 학교",
            "이서준\t010-4567-8901\tseojun.lee@example.org\t\tmyContacts, starred",
            "John Smith\t+12025550123\tjohn.smith@example.com\tExample Corp.\tmyContacts",
        ]
    );
    // +82 10-9876-5432 is shown as it is dialled in Korea.
    let (_, out, _) = run(&["show", &p("export/apple.vcf")], None);
    assert!(out.lines().nth(1).unwrap().starts_with("남궁민수\t010-9876-5432\t"));
    let (code, out, _) = run(&["show", "--json", &p("export/apple.vcf")], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), 1);
    assert!(out.starts_with("{\"input\":") && out.contains("\"contacts\":[{\"line\":1,\"version\":\"3.0\""));
    assert!(out.contains("{\"value\":\"010-1234-5678\",\"phone\":\"010-1234-5678\",\"class\":\"mobile\",\"types\":[\"PREF\"],\"label\":\"학교\"}"));
    assert!(out.contains("\"photos\":1,\"photo_bytes\":160"));
    let (code, _, err) = run(&["show", &p("lint/not-vcard.vcf")], None);
    assert_eq!(code, 1);
    assert!(err.contains("not a vCard file"));
    // Standard input when FILE is absent.
    let (code, out, _) =
        run(&["show"], Some("BEGIN:VCARD\nVERSION:3.0\nFN:홍길동\nN:홍;길동;;;\nEND:VCARD\n".as_bytes()));
    assert_eq!((code, out.as_str()), (0, "홍길동\t\t\t\t\n"));
    assert_eq!(run(&["show", "a.vcf", "b.vcf"], None).0, 2);
}

/// A table as a spreadsheet copies it: Korean headings, a cell in quotes
/// with a line break and doubled quotes, numbers typed every which way.
const TABLE: &str = "이름\t휴대폰\t집 전화\t이메일\t회사\t부서\t직책\t메모\t생일\t그룹\t담당 선생님\n\
홍길동\t010 1234 5678\t02)123-4567\thong@example.com\t가람초등학교\t교무부\t교사\t\"상담은 화요일\n오후 3시, \"\"급하면\"\" 문자\"\t1990.5.15\t학부모, 1반\t김\n\
남궁민수\t+82 10-9876-5432 / 010.1111.2222\t\t\t\t\t\t\t5월 3일\t\t\n\
\t\t\t\t다솜치과\t\t\t\t\t\t\n";

#[test]
fn make_writes_what_check_passes() {
    let (code, vcf, err) = run(&["make", "-"], Some(TABLE.as_bytes()));
    assert_eq!(code, 0, "{err}");
    assert_eq!(err, "vcardkit: -: column '담당 선생님' is not used\n");
    for want in [
        "BEGIN:VCARD\r\nVERSION:3.0\r\nPRODID:-//proofworks//vcardkit 0.1.0//KO\r\nN:홍;길동;;;\r\nFN:홍길동\r\n",
        "ORG:가람초등학교;교무부\r\nTITLE:교사\r\nTEL;TYPE=CELL:010-1234-5678\r\nTEL;TYPE=HOME:02-123-4567\r\n",
        "EMAIL;TYPE=INTERNET:hong@example.com\r\n",
        "NOTE:상담은 화요일\\n오후 3시\\, \"급하면\" 문자\r\n",
        "BDAY:1990-05-15\r\nCATEGORIES:학부모,1반\r\n",
        "N:남궁;민수;;;\r\nFN:남궁민수\r\nTEL;TYPE=CELL:010-9876-5432\r\nTEL;TYPE=CELL:010-1111-2222\r\nBDAY:--05-03\r\n",
        "N:;;;;\r\nFN:다솜치과\r\nORG:다솜치과\r\n",
    ] {
        assert!(vcf.contains(want), "missing {want:?} in\n{vcf}");
    }
    assert_eq!(vcf.matches("\r\nUID:").count(), 3);
    let (code, out, _) = run(&["check", "--fail-on", "low", "-"], Some(vcf.as_bytes()));
    assert_eq!(code, 0, "{out}");
    // Same input, same bytes (UIDs included).
    assert_eq!(run(&["make"], Some(TABLE.as_bytes())).1, vcf);
}

#[test]
fn make_writes_every_version_and_style() {
    let (code, v21, _) = run(&["make", "--vcard", "2.1"], Some(TABLE.as_bytes()));
    assert_eq!(code, 0);
    assert!(v21.starts_with(
        "BEGIN:VCARD\r\nVERSION:2.1\r\nN;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=ED=99=8D;=EA=B8=B8=EB=8F=99;;;\r\n"
    ));
    assert!(v21.contains("TEL;CELL:010-1234-5678\r\n") && !v21.contains("PRODID"));
    assert!(v21.split("\r\n").all(|l| l.is_ascii() && l.len() <= 75));
    let (code, out, _) = run(&["check", "--fail-on", "low", "-"], Some(v21.as_bytes()));
    assert_eq!(code, 0, "{out}");
    let (code, v40, _) = run(&["make", "--vcard", "4.0", "--intl"], Some(TABLE.as_bytes()));
    assert_eq!(code, 0);
    assert!(v40.contains("VERSION:4.0\r\n") && v40.contains("TEL;TYPE=cell:+82-10-1234-5678\r\n"));
    assert!(v40.contains("TEL;TYPE=home:+82-2-123-4567\r\n") && v40.contains("BDAY:19900515\r\n"));
    assert!(v40.contains("\r\nUID:urn:uuid:"));
    assert_eq!(run(&["check", "--fail-on", "low", "-"], Some(v40.as_bytes())).0, 0);
    let (_, plain, _) = run(&["make", "--no-uid"], Some(TABLE.as_bytes()));
    assert!(!plain.contains("UID:"));
    // -o writes the file and nothing to standard output.
    let dir = std::env::temp_dir().join(format!("vcardkit-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let out = dir.join("연락처.vcf");
    let table = dir.join("table.tsv");
    std::fs::write(&table, format!("\u{feff}{TABLE}")).unwrap();
    let (code, stdout, _) = run(&["make", "-o", &out.to_string_lossy(), &table.to_string_lossy()], None);
    assert_eq!((code, stdout.as_str()), (0, ""));
    assert_eq!(std::fs::read_to_string(&out).unwrap(), run(&["make"], Some(TABLE.as_bytes())).1);
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(run(&["make", "--vcard", "5.0"], Some(TABLE.as_bytes())).0, 2);
    assert_eq!(run(&["make", "--vcard"], Some(TABLE.as_bytes())).0, 2);
    assert_eq!(run(&["make", "a.tsv", "b.tsv"], None).0, 2);
}

#[test]
fn make_does_not_dial_row_numbers() {
    let table = "번호\t이름\t휴대폰\t집 우편번호\n\
1\t홍길동\t010-1234-5678\t06164\n\
114\t이영희\t010-2222-3333\t\n";
    let (code, vcf, err) = run(&["make"], Some(table.as_bytes()));
    assert_eq!(code, 0, "{err}");
    assert_eq!(vcf.matches("\r\nTEL").count(), 2, "{vcf}");
    assert_eq!(
        err,
        "vcardkit: -: column '번호' is not used (row numbers? name it 전화번호 if it holds phone numbers)\n\
vcardkit: -: column '집 우편번호' is not used\n"
    );
}

#[test]
fn make_does_not_write_lunar_birthdays_as_solar() {
    let table = "이름\t음력 생일\t생일\n홍길동\t1990-05-15\t1990-06-07\n이영희\t5월 15일\t\n";
    let (code, vcf, err) = run(&["make"], Some(table.as_bytes()));
    assert_eq!(code, 0, "{err}");
    assert_eq!(vcf.matches("BDAY").count(), 1, "{vcf}");
    assert!(vcf.contains("BDAY:1990-06-07\r\n"), "{vcf}");
    assert_eq!(
        err,
        "vcardkit: -: column '음력 생일' is not used (BDAY is a solar date; a lunar one would show on the wrong day)\n"
    );
}

#[test]
fn make_tells_what_it_leaves_out() {
    let table = "이름\t보호자 이름\t직책\t직급\t생일\t생년월일\t집 주소\t회사 주소\t\t휴대폰\n\
홍길동\t홍판서\t교사\t1급\t1990-05-15\t1990-06-15\t가람시 나래로 1\t다솜시 마루로 2\t3반\t010-1234-5678\n\
이영희\t이순신\t교사\t교사\t\t1991-01-02\t\t\t\t010-2222-3333\t넘친 칸\n\
박지우\t\t\t2급\t\t\t\t\t\t\n";
    let (code, vcf, err) = run(&["make"], Some(table.as_bytes()));
    assert_eq!(code, 0, "{err}");
    // 직급 is the title where 직책 is empty, and nothing is lost where both say 교사.
    assert!(vcf.contains("TITLE:2급\r\n") && vcf.contains("BDAY:1991-01-02\r\n"), "{vcf}");
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(
        lines,
        [
            "vcardkit: -: column 2 '보호자 이름' is not used where column 1 '이름' is filled in (2 rows)",
            "vcardkit: -: column 4 '직급' is not used where column 3 '직책' is filled in (1 row)",
            "vcardkit: -: column 6 '생년월일' is not used where column 5 '생일' is filled in (1 row)",
            "vcardkit: -: column 9 has no heading and is not used (1 row)",
            "vcardkit: -: column 11 has no heading and is not used (1 row)",
        ]
    );
}

#[test]
fn make_reads_the_tables_excel_saves() {
    let want = run(&["make"], Some("이름\t휴대폰\t메모\n홍길동\t010-1234-5678\t상담, 화요일\n".as_bytes())).1;
    assert!(want.contains("FN:홍길동\r\n") && want.contains("NOTE:상담\\, 화요일\r\n"));
    // CSV UTF-8 (a byte order mark, CRLF, a quoted cell with a comma).
    let csv = "\u{feff}이름,휴대폰,메모\r\n홍길동,010-1234-5678,\"상담, 화요일\"\r\n";
    assert_eq!(run(&["make"], Some(csv.as_bytes())).1, want);
    // 유니코드 텍스트: UTF-16 little-endian with a byte order mark.
    let text = "이름\t휴대폰\t메모\r\n홍길동\t010-1234-5678\t상담, 화요일\r\n";
    let mut u16 = vec![0xff, 0xfe];
    u16.extend(text.encode_utf16().flat_map(u16::to_le_bytes));
    assert_eq!(run(&["make"], Some(&u16)).1, want);
    // Excel's 텍스트 (CP949) cannot be read: say how to save it.
    let (code, _, err) = run(&["make"], Some(b"\xc0\xcc\xb8\xa7\n\xc8\xab\xb1\xe6\xb5\xbf\n"));
    assert_eq!(code, 2);
    assert!(err.contains("CSV UTF-8"), "{err}");
    // 홍창호 in CP949 is valid UTF-8 as well (ȫâȣ).
    let (code, _, err) = run(&["make"], Some(b"name,phone\n\xc8\xab\xc3\xa2\xc8\xa3,010-1234-5678\n"));
    assert_eq!(code, 2);
    assert!(err.contains("CSV UTF-8"), "{err}");
}

#[test]
fn make_refuses_a_quote_that_does_not_close() {
    let refused = |table: &str, row: usize| {
        let (code, out, err) = run(&["make"], Some(table.as_bytes()));
        assert_eq!((code, out.as_str()), (2, ""), "{table}\n{err}");
        assert!(err.starts_with(&format!("vcardkit: -: row {row}: a cell starts with a quote")), "{table}\n{err}");
    };
    // Every row after it would go into the note of 홍길동.
    refused("이름\t메모\n홍길동\t\"월요일에 전화\n이영희\t\n박지우\t\n", 2);
    refused("이름,메모\r\n홍길동,\r\n이영희,\"월요일에 전화\r\n박지우,\r\n", 3);
    // A second stray quote closes the first one a row later.
    refused("이름\t메모\n홍길동\t\"월요일에 전화\n이영희\t\"급함\n박지우\t\n", 2);
    // Quotes a cell holds: copied as they are, or quoted and doubled.
    let table = "이름\t메모\t휴대폰\n\
홍길동\t\"급함\" 표시\t010-1234-5678\n\
이영희\t\"\"\"급함\"\" 표시\" \t010-2222-3333\n\
박지우\t키 5\"\t010-4444-5555";
    let (code, vcf, err) = run(&["make"], Some(table.as_bytes()));
    assert_eq!((code, err.as_str()), (0, ""));
    assert_eq!(vcf.matches("NOTE:\"급함\" 표시\r\n").count(), 2, "{vcf}");
    assert!(vcf.contains("NOTE:키 5\"\r\n") && vcf.matches("TEL;").count() == 3, "{vcf}");
}

/// Notes with every separator, line break and quote, saved as a spreadsheet
/// saves them and read back out of the card.
#[test]
fn make_reads_cells_as_the_spreadsheet_saved_them() {
    let mut rng = Rng(17);
    for sep in ['\t', ','] {
        let notes: Vec<String> = (0..400).map(|_| text(&mut rng, 12)).collect();
        let mut table = format!("이름{sep}메모{sep}부서\r\n");
        for n in &notes {
            let cell =
                if n.contains([sep, '"', '\r', '\n']) { format!("\"{}\"", n.replace('"', "\"\"")) } else { n.clone() };
            table += &format!("홍길동{sep}{cell}{sep}끝\r\n");
        }
        let (code, vcf, err) = run(&["make"], Some(table.as_bytes()));
        assert_eq!((code, err.as_str()), (0, ""));
        let r = vcardkit::read(vcf.as_bytes());
        assert_eq!(r.contacts.len(), notes.len());
        for (c, n) in r.contacts.iter().zip(&notes) {
            assert_eq!((c.notes.as_slice(), c.org[1].as_str()), (&[n.replace("\r\n", "\n")][..], "끝"));
        }
    }
}

#[test]
fn make_counts_rows_as_the_spreadsheet_does() {
    // Row 2 holds a line break and row 3 is blank.
    let table = "이름\t메모\t휴대폰\n홍길동\t\"두 줄\n메모\"\t010-1234-5678\n\t\t\n이영희\t\t모름\n";
    let (code, _, err) = run(&["make"], Some(table.as_bytes()));
    assert_eq!(code, 1);
    assert!(err.starts_with("vcardkit: -: row 4: 전화번호로 읽을 수 없어요(값: 모름)"), "{err}");
    // A heading with a line break, first in a CSV.
    let csv = "\"이름\n(한글)\",휴대폰\r\n홍길동,010-1234-5678\r\n";
    let (code, vcf, err) = run(&["make"], Some(csv.as_bytes()));
    assert_eq!((code, err.as_str()), (0, ""));
    assert!(vcf.contains("FN:홍길동\r\nTEL;TYPE=CELL:010-1234-5678\r\n"), "{vcf}");
}

#[test]
fn make_lists_every_problem_and_writes_nothing() {
    let bad = "name\tmobile\temail\tbirthday\n\
김철수\t모름\t\t\n\
\t010-1234-5678\t\t\n\
이영희\t010-123-456\tnot-an-email\t1990-02-30\n\
박지우\t010-2222-3333\tjiwoo@example.com\t\n";
    let (code, out, err) = run(&["make"], Some(bad.as_bytes()));
    assert_eq!((code, out.as_str()), (1, ""));
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(
        lines,
        [
            "vcardkit: -: row 2: 전화번호로 읽을 수 없어요(값: 모름): 숫자가 아닌 글자가 있어요",
            "vcardkit: -: row 3: 이름이 없어요(이름이나 회사를 적어 주세요)",
            "vcardkit: -: row 4: 전화번호로 읽을 수 없어요(값: 010-123-456): 010 휴대폰 번호는 11자리여야 해요",
            "vcardkit: -: row 4: 이메일 주소가 아니에요(값: not-an-email): '@'가 없어요",
            "vcardkit: -: row 4: 생일을 읽을 수 없어요(값: 1990-02-30). 1990-05-15처럼 적어 주세요",
        ]
    );
    // A table make cannot use at all.
    let (code, _, err) = run(&["make"], Some("전화\n010-1234-5678\n".as_bytes()));
    assert_eq!(code, 2);
    assert!(err.contains("name column"));
    assert_eq!(run(&["make"], Some("이름\n\n".as_bytes())).0, 2);
}

#[test]
fn checks_lists_every_check() {
    let (code, out, _) = run(&["checks"], None);
    assert_eq!(code, 0);
    assert_eq!(out.lines().count(), vcardkit::Check::ALL.len());
    assert!(out.starts_with("high\tvcardkit/utf16\t"));
    assert!(out.lines().all(|l| l.split('\t').count() == 3));
    assert_eq!(run(&["checks", "x"], None).0, 2);
    assert_eq!(run(&["frobnicate"], None).0, 2);
    assert_eq!(run(&["--no-such-option"], None).0, 2);
    let (code, out, _) = run(&["--help"], None);
    assert!(code == 0 && out.starts_with("usage:\n  vcardkit check"));
    let (code, out, _) = run(&["--version"], None);
    assert_eq!((code, out.as_str()), (0, "vcardkit 0.1.0\n"));
    println!(
        "cli: check, show, make (Korean headings; TSV, CSV and UTF-16 tables; 2.1/3.0/4.0; -o), checks, exit codes"
    );
}
