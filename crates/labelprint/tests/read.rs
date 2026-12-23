//! Reading address lists as offices and schools have them: the six fixtures (openpyxl
//! .xlsx, the same saved by LibreOffice as BIFF8 .xls, CP949 CSV, UTF-16 pasted rows, an
//! HTML table and Excel 2003 XML named .xls), heading variants, lists without headings,
//! postcodes written inside the address, the person's own column choice, refusals.

mod common;
use common::*;
use labelprint::jv;

fn read(input: &[u8], opts: &str) -> Value {
    let (v, _) = run("read", input, opts);
    assert_eq!(err(&v), None, "read failed");
    v
}

fn map(v: &Value) -> Vec<i64> {
    let m = jv::get(v, "map").unwrap();
    ["postcode", "address", "address2", "org", "name", "title"].iter().map(|k| n(m, k)).collect()
}

fn preview(v: &Value, i: usize) -> Value {
    jv::arr_of(v, "preview")[i].clone()
}

#[test]
fn the_workbook_and_its_xls_copy_read_the_same() {
    for (file, format) in [("주소록.xlsx", "xlsx"), ("주소록.xls", "xls")] {
        let v = read(&fixture(file), &format!("{{\"name\":\"{file}\"}}"));
        assert_eq!(s(&v, "format"), format);
        assert_eq!(jv::bool_of(&v, "header", false), true);
        // 번호 받는 분 직함 소속 우편번호 도로명주소 상세주소 연락처
        assert_eq!(map(&v), vec![4, 5, 6, 3, 1, 2], "{file}");
        assert_eq!(n(&v, "records"), 18, "{file}: 19 rows, one without an address");
        assert_eq!(n(&v, "skipped"), 1);
        let p = preview(&v, 0);
        assert_eq!((n(&p, "row"), s(&p, "postcode"), s(&p, "address"), s(&p, "address2")), (2, "04524".into(), "서울특별시 중구 세종대로 110".into(), "2층 민원실".into()));
        assert_eq!((s(&p, "name"), s(&p, "title"), s(&p, "org")), ("김민준".into(), "주무관".into(), "서울시청".into()));
        let want = vec![
            ("old-postcode".to_string(), 13),
            ("region-mismatch".into(), 14),
            ("area-moved".into(), 15),
            ("new-postcode-area".into(), 16),
            ("missing-address".into(), 18),
            ("renamed-area".into(), 7),
            ("lost-zero".into(), 12),
            ("duplicate".into(), 17),
        ];
        assert_eq!(rules(&v), want, "{file}");
    }
}

#[test]
fn a_postcode_inside_the_address_moves_out() {
    let (v, html) = run("layout", &fixture("주소록.xlsx"), "{\"name\":\"주소록.xlsx\",\"boxes\":true}");
    assert_eq!(err(&v), None);
    let html = String::from_utf8(html).unwrap();
    // row 19: no postcode cell, "(51154) 경상남도 …" in the address
    let b = jv::arr_of(&v, "boxes").iter().find(|b| n(b, "row") == 19).unwrap().clone();
    let lines: Vec<String> = jv::arr_of(&b, "lines").iter().map(|l| s(l, "text")).collect();
    assert_eq!(lines[0], "51154");
    assert!(lines[1].starts_with("경상남도 창원시"), "{lines:?}");
    assert!(html.contains(">51154</div>"));
    // row 12: the number 4524 printed as 04524
    let b = jv::arr_of(&v, "boxes").iter().find(|b| n(b, "row") == 12).unwrap().clone();
    assert_eq!(s(&jv::arr_of(&b, "lines")[0], "text"), "04524");
}

#[test]
fn text_files_in_korean_encodings() {
    let v = read(&fixture("학부모-cp949.csv"), "{\"name\":\"학부모-cp949.csv\"}");
    assert_eq!((s(&v, "format"), s(&v, "encoding")), ("csv".into(), "cp949".into()));
    assert_eq!(n(&v, "records"), 30);
    // 학생명 보호자 우편번호 주소 상세주소: the letter goes to 보호자
    assert_eq!(map(&v), vec![2, 3, 4, -1, 1, -1]);
    assert_eq!(s(&preview(&v, 0), "address2"), "101동 1001호");

    let v = read(&fixture("붙여넣기-utf16.txt"), "{\"name\":\"붙여넣기-utf16.txt\"}");
    assert_eq!((s(&v, "format"), s(&v, "encoding")), ("tsv".into(), "utf-16le".into()));
    assert_eq!(jv::bool_of(&v, "header", true), false, "no heading row: found from the values");
    assert_eq!(map(&v), vec![1, 2, -1, -1, 0, -1]);
    assert_eq!(n(&v, "records"), 8);
    assert_eq!(n(&preview(&v, 0), "row"), 1);
}

#[test]
fn old_excel_kinds() {
    let v = read(&fixture("은행-html.xls"), "{\"name\":\"은행-html.xls\"}");
    assert_eq!(s(&v, "format"), "xls");
    assert_eq!(map(&v), vec![1, 2, -1, -1, 0, -1]);
    assert_eq!(n(&v, "records"), 6);
    assert_eq!(s(&preview(&v, 0), "postcode"), "04524", "a text postcode keeps its 0");

    let v = read(&fixture("거래처-2003.xls"), "{\"name\":\"거래처-2003.xls\"}");
    assert_eq!(s(&v, "format"), "xls");
    // 거래처 담당자 직위 우편번호 주소
    assert_eq!(map(&v), vec![3, 4, -1, 0, 1, 2]);
    assert_eq!(n(&v, "records"), 6);
    assert_eq!(rules(&v), vec![]);
}

#[test]
fn heading_words() {
    let cases: &[(&[&str], [i64; 6])] = &[
        (&["수령인", "우편번호(5자리)", "배송지 주소", "배송지 상세"], [1, 2, 3, -1, 0, -1]),
        (&["고객명", "휴대폰", "Zip", "Address", "Address2", "Company"], [2, 3, 4, 5, 0, -1]),
        (&["성 명", "직 위", "기관명", "우 편 번 호", "주 소"], [3, 4, -1, 2, 0, 1]),
        (&["학생 이름", "학부모 성함", "연락처", "집주소", "동호수"], [-1, 3, 4, -1, 1, -1]),
        (&["받는 분", "보호자", "주소1", "주소2", "비고"], [-1, 2, 3, -1, 0, -1]),
    ];
    for (head, want) in cases {
        let mut rows: Vec<Vec<&str>> = vec![head.to_vec()];
        let body: Vec<&str> = head
            .iter()
            .map(|h| if h.contains("우") || h.eq_ignore_ascii_case(&"zip") { "06234" } else if h.contains("주소") || h.contains("배송지 주소") || *h == "Address" { "서울특별시 강남구 테헤란로 123" } else { "김민준" })
            .collect();
        rows.push(body);
        let v = read(&xlsx(&rows), "{\"name\":\"a.xlsx\"}");
        assert_eq!(map(&v), want.to_vec(), "{head:?}");
    }
}

#[test]
fn no_heading_row_is_found_from_values() {
    let rows: Vec<Vec<&str>> = vec![
        vec!["김민준", "06234", "서울특별시 강남구 테헤란로 123"],
        vec!["이서연", "48058", "부산광역시 해운대구 센텀중앙로 79"],
        vec!["박도윤", "35242", "대전광역시 서구 둔산로 100"],
    ];
    let v = read(&xlsx(&rows), "{\"name\":\"a.xlsx\"}");
    assert_eq!(jv::bool_of(&v, "header", true), false);
    assert_eq!(map(&v), vec![1, 2, -1, -1, 0, -1]);
    assert_eq!(n(&v, "records"), 3);
    // forced heading row: the first row is not a record
    let v = read(&xlsx(&rows), "{\"name\":\"a.xlsx\",\"header\":true}");
    assert_eq!(n(&v, "records"), 2);
}

#[test]
fn the_persons_column_choice_wins() {
    let rows: Vec<Vec<&str>> = vec![vec!["이름", "주소", "회사 주소"], vec!["김민준", "서울특별시 강남구 테헤란로 123", "부산광역시 해운대구 센텀중앙로 79"]];
    let v = read(&xlsx(&rows), "{}");
    assert_eq!(map(&v)[1], 1);
    let v = read(&xlsx(&rows), "{\"map\":{\"address\":2,\"name\":0}}");
    assert_eq!(map(&v), vec![-1, 2, -1, -1, 0, -1]);
    assert!(s(&preview(&v, 0), "address").starts_with("부산"));
    // fields left out are still found; a column given to one field leaves the other
    let v = read(&xlsx(&rows), "{\"map\":{\"name\":0}}");
    assert_eq!(map(&v), vec![-1, 1, -1, -1, 0, -1]);
    let v = read(&xlsx(&rows), "{\"map\":{\"org\":1}}");
    assert_eq!(map(&v)[1], -1);
    assert_eq!(map(&v)[3], 1);
    let v = read(&xlsx(&rows), "{\"map\":{\"org\":1,\"address\":1}}");
    assert_eq!((map(&v)[1], map(&v)[3]), (1, 1));
    // no address column: a note, no records
    let v = read(&xlsx(&rows), "{\"map\":{\"address\":-1}}");
    assert_eq!(rules(&v), vec![("no-address".to_string(), 0)]);
}

#[test]
fn pasted_lines_and_postcodes_in_addresses() {
    let text = "(06234) 서울특별시 강남구 테헤란로 123\n[48058] 부산광역시 해운대구 센텀중앙로 79\n우)35242 대전광역시 서구 둔산로 100\n대구광역시 중구 공평로 88 (41911)\n";
    let v = read(text.as_bytes(), "{}");
    assert_eq!(s(&v, "format"), "lines");
    assert_eq!(n(&v, "records"), 4);
    let (v, _) = run("layout", text.as_bytes(), "{\"boxes\":true,\"honorific\":\"\"}");
    let firsts: Vec<String> = jv::arr_of(&v, "boxes").iter().map(|b| s(&jv::arr_of(b, "lines")[0], "text")).collect();
    assert_eq!(firsts, vec!["06234", "48058", "35242", "41911"]);
    assert!(rules(&v).iter().all(|(r, _)| r == "missing-name"), "{:?}", rules(&v));
}

#[test]
fn refusals_in_words() {
    for (input, name, part) in [
        (&b"%PDF-1.7 ..."[..], "a.pdf", "주소 목록 파일이 아니에요"),
        (b"   \n", "a.csv", "내용이 없어요"),
        (b"PK\x03\x04garbage", "a.xlsx", "엑셀 파일을 열지 못했어요"),
        (b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1garbage", "a.xls", "옛 엑셀 파일(.xls)을 열지 못했어요"),
        (b"text", "a.hwp", "문서 파일은 읽지 못해요"),
    ] {
        let (v, _) = run("read", input, &format!("{{\"name\":\"{name}\"}}"));
        let e = err(&v).unwrap_or_default();
        assert!(e.contains(part), "{name}: {e}");
    }
    let (v, _) = run("read", b"a", "{bad");
    assert!(err(&v).is_some());
}

#[test]
fn rows_keep_their_spreadsheet_numbers() {
    // blank rows in between: notes name the row the person sees
    let csv = "이름,주소,우편번호\n\n김민준,서울특별시 강남구 테헤란로 123,135-080\n,,\n이서연,부산광역시 해운대구 센텀중앙로 79,06234\n";
    let v = read(csv.as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(rules(&v), vec![("old-postcode".to_string(), 3), ("region-mismatch".into(), 5)]);
    // a cell with a line break is one row in the spreadsheet, however many lines the file has
    let csv = "이름,주소\n\"김\n민준\",서울특별시 강남구 테헤란로 123\n이서연,제주특별자치도 제주시 문연로 6\n";
    let v = read(csv.as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(n(&preview(&v, 1), "row"), 3);
}

#[test]
fn headings_that_name_something_else() {
    const ADDR: &str = "서울특별시 중구 세종대로 110";
    const OTHER: &str = "부산광역시 연제구 중앙대로 1001";
    // (headings, one row, [postcode, address, address2, org, name, title])
    let cases: &[(&[&str], &[&str], [i64; 6])] = &[
        // the answers of a form: the e-mail address is no postal address
        (&["타임스탬프", "이메일 주소", "이름", "우편번호", "주소"], &["2026-12-01", "kim@example.com", "김민준", "04524", ADDR], [3, 4, -1, -1, 2, -1]),
        (&["성함", "배송지 연락처", "배송지", "우편번호"], &["김민준", "010-1111-2222", ADDR, "04524"], [3, 2, -1, -1, 0, -1]),
        (&["홈페이지 주소", "상호", "대표자", "주소"], &["https://www.example.com/kr", "한빛상사", "김민준", ADDR], [-1, 3, -1, 1, 2, -1]),
        (&["보내는 분", "보내는 분 주소", "받는 분", "받는 분 주소"], &["이서연", OTHER, "김민준", ADDR], [-1, 3, -1, -1, 2, -1]),
        // nor is the orderer's address the one of the person who gets it
        (&["주문자", "주문자 주소", "수령인", "수령인 주소"], &["이서연", OTHER, "김민준", ADDR], [-1, 3, -1, -1, 2, -1]),
        (&["배송지명", "배송지 주소", "이름"], &["우리집", ADDR, "김민준"], [-1, 1, -1, -1, 2, -1]),
        // answers, codes and kinds are not people
        (&["수신동의", "이름", "우편번호", "주소"], &["동의", "김민준", "04524", ADDR], [2, 3, -1, -1, 1, -1]),
        (&["고객코드", "고객명", "우편번호", "주소"], &["C0012", "김민준", "04524", ADDR], [2, 3, -1, -1, 1, -1]),
        (&["회원구분", "회원명", "우편번호", "주소"], &["정회원", "김민준", "04524", ADDR], [2, 3, -1, -1, 1, -1]),
        (&["보호자 관계", "보호자", "우편번호", "주소"], &["부", "김민준", "04524", ADDR], [2, 3, -1, -1, 1, -1]),
        (&["수령일(예정)", "수령일", "수령인", "주소"], &["3월 5일", "3월 5일", "김민준", ADDR], [-1, 3, -1, -1, 2, -1]),
        (&["우편물 수신 동의", "받는 분", "우편번호", "주소"], &["동의", "김민준", "04524", ADDR], [2, 3, -1, -1, 1, -1]),
        (&["주소 구분", "받는 분", "우편번호", "주소"], &["자택", "김민준", "04524", ADDR], [2, 3, -1, -1, 1, -1]),
        (&["거래처코드", "거래처명", "담당자", "주소"], &["T0012", "한빛상사", "김민준", ADDR], [-1, 3, -1, 1, 2, -1]),
        (&["수령 수량", "수령인", "주소", "상세 내용"], &["3", "김민준", ADDR, "봄 소식지"], [-1, 2, -1, -1, 1, -1]),
        (&["문자 수신", "회원명", "주소"], &["Y", "김민준", ADDR], [-1, 2, -1, -1, 1, -1]),
        // and these still are what they say
        (&["우편코드", "관계기관", "담당자", "우편물 수령지"], &["04524", "서울시청", "김민준", ADDR], [0, 3, -1, 1, 2, -1]),
        (&["Zip Code", "Hotel", "Guest Name", "Hotel Address"], &["04524", "한빛호텔", "김민준", ADDR], [0, 3, -1, -1, 2, -1]),
        (&["Name", "Mailing Address", "Email Address"], &["김민준", ADDR, "kim@example.com"], [-1, 1, -1, -1, 0, -1]),
        (&["고객사", "담당자", "우편 주소"], &["한빛상사", "김민준", ADDR], [-1, 2, -1, 0, 1, -1]),
        (&["받는 곳", "받는 분"], &[ADDR, "김민준"], [-1, 0, -1, -1, 1, -1]),
        (&["배송지(이름)", "배송지(우편번호)", "배송지(주소)", "배송지(상세주소)"], &["김민준", "04524", ADDR, "3층"], [1, 2, 3, -1, 0, -1]),
        (&["이름 (공문에 들어갈 이름을 적어 주세요)", "주소(우편번호 포함)"], &["김민준", ADDR], [-1, 1, -1, -1, 0, -1]),
    ];
    for (head, row, want) in cases {
        let v = read(&xlsx(&[head.to_vec(), row.to_vec()]), "{\"name\":\"a.xlsx\"}");
        assert_eq!(map(&v), want.to_vec(), "{head:?}");
    }
}

#[test]
fn title_rows_above_the_headings() {
    let list = "번호,이름,우편번호,주소\n1,김민준,04524,서울특별시 중구 세종대로 110\n2,이서연,47545,부산광역시 연제구 중앙대로 1001\n";
    for (title, row) in [
        ("3학년 2반 학부모 주소록,,,\n", 3),
        ("3학년 2반 학부모 주소록,,2026년 3월,담당: 김선생\n작성일,2026-03-05,학년도,2026\n\n", 5),
        ("서울특별시 중구 한빛초등학교 3학년 2반 주소록,,,\n", 3),
        ("주소록,,,담당자: 김선생\n", 3),
    ] {
        let v = read(format!("{title}{list}").as_bytes(), "{\"name\":\"a.csv\"}");
        assert_eq!(map(&v), vec![2, 3, -1, -1, 1, -1], "{title}");
        assert_eq!(n(&v, "records"), 2, "{title}: neither the title nor the headings are printed");
        assert_eq!((n(&preview(&v, 0), "row"), s(&preview(&v, 0), "address")), (row, "서울특별시 중구 세종대로 110".into()), "{title}");
        assert_eq!(n(&v, "header_row"), row - 1, "{title}");
        assert_eq!(rules(&v), vec![], "{title}");
    }
    // a person without an address right under the headings is still a person
    let v = read("학부모 주소록,,\n성함,사시는 곳 주소,비고\n김민준,,전학생\n이서연,부산광역시 연제구 중앙대로 1001,\n".as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!((n(&v, "header_row"), n(&v, "records"), n(&v, "skipped")), (2, 1, 1));
    // a title over a list without headings
    let v = read("3학년 2반 학부모 주소록,,\n김민준,04524,서울특별시 중구 세종대로 110\n이서연,47545,부산광역시 연제구 중앙대로 1001\n".as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(map(&v), vec![1, 2, -1, -1, 0, -1]);
    assert_eq!((jv::bool_of(&v, "header", true), n(&v, "header_row"), n(&v, "records")), (false, 0, 2));
    // years among the headings are no postcodes
    let v = read("이름,주소,2025,2026\n김민준,서울특별시 중구 세종대로 110,O,X\n".as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!((n(&v, "header_row"), n(&v, "records")), (1, 1));
    // a row above the headings that says whose the columns are
    let two = "이름,우편번호,주소,상세주소,이름,우편번호,주소\n이서연,47545,부산광역시 연제구 중앙대로 1001,3층,김민준,04524,서울특별시 중구 세종대로 110\n";
    for whose in ["보내는 분,,,,받는 분,,\n", "2026 택배,,,,,,\n보내는 사람,,,,받는 사람 정보,,\n", "주문자 정보,,,,배송지 정보,,\n", "주문자,,,,수령인,,\n"] {
        let v = read(format!("{whose}{two}").as_bytes(), "{\"name\":\"a.csv\"}");
        assert_eq!(map(&v), vec![5, 6, -1, -1, 4, -1], "{whose}");
        assert_eq!(n(&v, "records"), 1, "{whose}");
    }
    // which a title over the list does not
    let v = read("받는 분 주소록,,,2026년 3월\n이름,우편번호,주소,상세주소\n김민준,04524,서울특별시 중구 세종대로 110,3층\n".as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(map(&v), vec![1, 2, 3, -1, 0, -1]);
    // told there is no heading row, every row with an address is a row of the list
    let v = read(format!("주소록,,,\n{list}").as_bytes(), "{\"name\":\"a.csv\",\"header\":false}");
    assert_eq!((n(&v, "header_row"), n(&v, "records")), (0, 3));
}

#[test]
fn pasted_cells_with_line_breaks() {
    // Excel puts a cell with a line break in quotes; "" is a quote
    let text = "받는 분\t주소\t우편번호\r\n김민준\t\"서울특별시 강남구 테헤란로 123\n101동 202호 \"\"한빛\"\"\"\t06234\r\n이서연\t부산광역시 연제구 중앙대로 1001\t47545\r\n";
    let v = read(text.as_bytes(), "{}");
    assert_eq!((s(&v, "format"), n(&v, "records")), ("tsv".into(), 2));
    let p = preview(&v, 0);
    assert_eq!((s(&p, "address"), s(&p, "postcode")), ("서울특별시 강남구 테헤란로 123\n101동 202호 \"한빛\"".into(), "06234".into()));
    assert_eq!(n(&preview(&v, 1), "row"), 3);
    assert_eq!(rules(&v), vec![]);
    let (v, _) = run("layout", text.as_bytes(), "{\"boxes\":true}");
    let lines: Vec<String> = jv::arr_of(&jv::arr_of(&v, "boxes")[0], "lines").iter().map(|l| s(l, "text")).collect();
    assert_eq!(lines, vec!["06234", "서울특별시 강남구 테헤란로 123", "101동 202호 \"한빛\"", "김민준 귀하"]);
    // a quote that is only a character: an inch mark, a nickname in quotes
    let text = "\"한빛\" 상사\t서울특별시 강남구 테헤란로 123\n\"가온\t부산광역시 연제구 중앙대로 1001\n다온\t대전광역시 서구 둔산로 100 \"본관\"\n";
    let v = read(text.as_bytes(), "{\"map\":{\"org\":0,\"address\":1}}");
    assert_eq!(n(&v, "records"), 3);
    let got: Vec<(String, String)> = (0..3).map(|i| (s(&preview(&v, i), "org"), s(&preview(&v, i), "address"))).collect();
    assert_eq!(got[0].0, "\"한빛\" 상사");
    assert_eq!(got[1], ("\"가온".into(), "부산광역시 연제구 중앙대로 1001".into()));
    assert_eq!(got[2].1, "대전광역시 서구 둔산로 100 \"본관\"");
    // a tab inside one cell does not make a .csv a pasted table
    let csv = "받는 분,우편번호,주소\n김민준,06234,서울특별시 강남구 테헤란로\t123\n이서연,47545,부산광역시 연제구 중앙대로 1001\n";
    let v = read(csv.as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!((s(&v, "format"), n(&v, "records")), ("csv".into(), 2));
}

#[test]
fn the_rest_of_the_address() {
    const ROWS: &str = "김민준,06234,서울특별시 강남구 테헤란로 123,101동 202호\n이서연,47545,부산광역시 연제구 중앙대로 1001,3층\n";
    // 동/호수, 호수, and the second column under a merged 주소 heading (blank in the file)
    for head in ["이름,우편번호,주소,동/호수\n", "이름,우편번호,주소,\"동, 호수\"\n", "이름,우편번호,주소,호수\n", "이름,우편번호,주소,\n", ""] {
        let v = read(format!("{head}{ROWS}").as_bytes(), "{\"name\":\"a.csv\"}");
        assert_eq!(map(&v), vec![1, 2, 3, -1, 0, -1], "{head}");
        assert_eq!((n(&v, "records"), s(&preview(&v, 0), "address2")), (2, "101동 202호".into()), "{head}");
    }
    // 주소 merged over the postcode, the address and the rest of it
    let v = read(format!("이름,주소,,\n{ROWS}").as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(map(&v), vec![1, 2, 3, -1, 0, -1]);
    let v = read(format!("이름,우편번호,주소,주소\n{ROWS}").as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(map(&v), vec![1, 2, 3, -1, 0, -1]);
    // a remark next to the address is not part of it
    let v = read("이름,주소,\n김민준,서울특별시 강남구 테헤란로 123,확인함\n이서연,부산광역시 연제구 중앙대로 1001,반송됨\n".as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(map(&v), vec![-1, 1, -1, -1, 0, -1]);
}

#[test]
fn rows_past_the_limit_are_told() {
    let mut csv = String::from("이름,주소\n");
    for i in 0..20_004 {
        csv.push_str(&format!("사람{i},서울특별시 강남구 테헤란로 {i}\n"));
    }
    let v = read(csv.as_bytes(), "{\"name\":\"a.csv\"}");
    // the heading row is one of the 20,000 rows read
    assert_eq!(n(&v, "records"), 19_999);
    let f = &jv::arr_of(&v, "findings")[0];
    assert_eq!((s(f, "rule"), s(f, "severity")), ("labelprint/too-many-rows".into(), "high".into()));
    assert!(s(f, "message").contains("5줄"), "{}", s(f, "message"));
}

/// An .xlsx whose rows numbered in `hidden` (from 1) are hidden, as a filter leaves them.
fn filtered(rows: &[Vec<&str>], hidden: &[usize]) -> Vec<u8> {
    let whole = xlsx(rows);
    let ar = zipkit::read::Archive::open(&whole).unwrap();
    let mut z = zipkit::write::Writer::new();
    for e in &ar.entries {
        let mut data = ar.extract(&whole, e, 1 << 24).unwrap();
        if e.name.starts_with(b"xl/worksheets/sheet") {
            let mut xml = String::from_utf8(data).unwrap();
            for r in hidden {
                let tag = format!("<row r=\"{r}\"");
                assert!(xml.contains(&tag));
                xml = xml.replace(&tag, &format!("{tag} hidden=\"1\""));
            }
            data = xml.into_bytes();
        }
        z.add_file(&e.name, &data, &Default::default()).unwrap();
    }
    z.finish(b"")
}

#[test]
fn rows_a_filter_hides_are_told() {
    let rows: Vec<Vec<&str>> = vec![
        vec!["이름", "우편번호", "주소"],
        vec!["김민준", "06234", "서울특별시 강남구 테헤란로 123"],
        vec!["이서연", "48058", "부산광역시 해운대구 센텀중앙로 79"],
        vec!["박도윤", "35242", "대전광역시 서구 둔산로 100"],
    ];
    let v = read(&filtered(&rows, &[3, 4]), "{\"name\":\"a.xlsx\"}");
    assert_eq!(n(&v, "records"), 3);
    assert_eq!(rules(&v), vec![("hidden-rows".to_string(), 0)]);
    let f = &jv::arr_of(&v, "findings")[0];
    assert_eq!(s(f, "severity"), "medium");
    assert!(s(f, "message").contains("2줄") && s(f, "message").contains("3, 4행"), "{}", s(f, "message"));
    let v = read(&filtered(&rows, &[]), "{\"name\":\"a.xlsx\"}");
    assert_eq!(rules(&v), vec![]);
    // Excel 2003 XML
    let row = |r: &Vec<&str>, off: &str| format!("<Row{off}>{}</Row>", r.iter().map(|c| format!("<Cell><Data ss:Type=\"String\">{c}</Data></Cell>")).collect::<String>());
    let xml = format!(
        "<?xml version=\"1.0\"?>\n<Workbook xmlns=\"urn:schemas-microsoft-com:office:spreadsheet\" xmlns:ss=\"urn:schemas-microsoft-com:office:spreadsheet\"><Worksheet ss:Name=\"주소\"><Table>{}{}{}{}</Table></Worksheet></Workbook>",
        row(&rows[0], ""),
        row(&rows[1], ""),
        row(&rows[2], " ss:Hidden=\"1\""),
        row(&rows[3], " ss:Index=\"6\" ss:Hidden=\"1\"")
    );
    let v = read(xml.as_bytes(), "{\"name\":\"a.xls\"}");
    assert_eq!(rules(&v), vec![("hidden-rows".to_string(), 0)]);
    assert!(s(&jv::arr_of(&v, "findings")[0], "message").contains("3, 6행"));
}
