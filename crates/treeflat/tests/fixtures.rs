//! Synthetic answers in the shapes public data APIs send give exactly the
//! reviewed reports and tables in tests/data/*/NAME.expected.
//! TREEFLAT_BLESS=1 rewrites them (then review the diff).
mod common;

use common::{answers_in, data, opts_for};
use std::collections::BTreeSet;
use treeflat::{Check, ColumnKind, Merged, Options, Report, Table, TextWhy};

/// At most this many rows of a table are written to an expected file.
const SHOWN: usize = 15;

/// The checks only several files can show (`pages_merge_into_one_table`).
const OF_PAGES: [Check; 2] = [Check::RepeatedPage, Check::DifferentPaths];

fn table(t: &Table) -> String {
    let mut s = String::new();
    for c in &t.columns {
        let kind = match (c.kind, c.why) {
            (ColumnKind::Number, _) => "number".to_string(),
            (ColumnKind::Text, None) => "text".to_string(),
            (ColumnKind::Text, Some(w)) => format!("text ({})", w.id()),
        };
        s.push_str(&format!("  {}\t{kind}\n", c.name));
    }
    s.push_str(&format!("rows: {}\n", t.rows.len()));
    let mut short = t.clone();
    short.rows.truncate(SHOWN);
    for line in short.to_tsv().lines() {
        s.push_str("| ");
        s.push_str(line);
        s.push('\n');
    }
    if t.rows.len() > SHOWN {
        s.push_str(&format!("| ... {} more rows\n", t.rows.len() - SHOWN));
    }
    s
}

fn describe(r: &Report) -> String {
    let mut s = String::from("findings:\n");
    for f in &r.findings {
        s.push_str(&format!(
            "  {} {} line {} x{}: {}\n",
            f.severity().as_str(),
            f.check.id(),
            f.line,
            f.count,
            f.message
        ));
    }
    s.push_str(&format!(
        "format: {}\nencoding: {}\ndeclared: {}\nrecord path: {}\nrecords: {}\n",
        r.format.map_or("-", |f| f.as_str()),
        r.encoding.map_or("-", |e| e.as_str()),
        r.declared_encoding.as_deref().unwrap_or("-"),
        r.record_path.as_deref().unwrap_or("-"),
        r.records
    ));
    let h = &r.header;
    let f = |v: &Option<String>| v.clone().unwrap_or_else(|| "-".to_string());
    s.push_str(&format!(
        "header: resultCode={} resultMsg={} totalCount={} pageNo={} numOfRows={}\n",
        f(&h.result_code),
        f(&h.result_msg),
        f(&h.total_count),
        f(&h.page_no),
        f(&h.num_of_rows)
    ));
    if let Some(e) = &r.api_error {
        s.push_str(&format!("api error: {} | {} | {}\n", e.code, e.message, e.explain));
    }
    if !r.candidates.is_empty() {
        let c: Vec<String> = r.candidates.iter().map(|(p, n)| format!("{p} ({n})")).collect();
        s.push_str(&format!("lists: {}\n", c.join(", ")));
    }
    if !r.namespaces.is_empty() {
        let c: Vec<String> = r.namespaces.iter().map(|(p, u)| format!("{p}={u}")).collect();
        s.push_str(&format!("namespaces: {}\n", c.join(", ")));
    }
    s.push_str("columns:\n");
    s.push_str(&table(&r.table));
    s
}

fn check(name: &str, got: &str, expected: &std::path::Path, failures: &mut Vec<String>) {
    if std::env::var_os("TREEFLAT_BLESS").is_some() {
        std::fs::write(expected, got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(expected).unwrap_or_default();
    if want != got {
        let line = want
            .lines()
            .zip(got.lines())
            .position(|(a, b)| a != b)
            .unwrap_or(want.lines().count().min(got.lines().count()));
        failures.push(format!(
            "{name}: differs from {} at line {}:\n  want: {:?}\n  got:  {:?}",
            expected.display(),
            line + 1,
            want.lines().nth(line).unwrap_or(""),
            got.lines().nth(line).unwrap_or("")
        ));
    }
}

#[test]
fn fixtures_give_the_reviewed_reports() {
    let mut seen: BTreeSet<Check> = BTreeSet::new();
    let mut failures = Vec::new();
    let (mut files, mut rows) = (0, 0);
    for dir in ["answers", "edge"] {
        for p in answers_in(dir) {
            let r = treeflat::read(&std::fs::read(&p).unwrap(), &opts_for(&p));
            seen.extend(r.findings.iter().map(|f| f.check));
            let name = p.file_name().unwrap().to_string_lossy().into_owned();
            check(&name, &describe(&r), &p.with_file_name(format!("{name}.expected")), &mut failures);
            files += 1;
            rows += r.table.rows.len();
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    let missing: Vec<&str> =
        Check::ALL.iter().filter(|c| !seen.contains(c) && !OF_PAGES.contains(c)).map(|c| c.id()).collect();
    assert!(missing.is_empty(), "no fixture shows {missing:?}");
    println!(
        "fixtures: {files} answers give the reviewed reports and tables ({rows} rows); every check about one answer shown"
    );
}

fn page(name: &str) -> Report {
    treeflat::read(&std::fs::read(data(&format!("pages/{name}"))).unwrap(), &Options::default())
}

#[test]
fn pages_merge_into_one_table() {
    let merge = |names: &[&str]| {
        let mut m = Merged::new();
        for n in names {
            m.add(page(n));
        }
        let (t, per_page, run) = m.finish();
        let mut s = String::new();
        for (i, f) in &per_page {
            s.push_str(&format!("  page {} {} {}: {}\n", names[*i], f.severity().as_str(), f.check.id(), f.message));
        }
        for f in &run {
            s.push_str(&format!("  run {} {}: {}\n", f.severity().as_str(), f.check.id(), f.message));
        }
        format!("== {}\nfindings:\n{s}columns:\n{}", names.join(" + "), table(&t))
    };
    let got = [
        merge(&["page1.json"]),
        merge(&["page1.json", "page2.json"]),
        merge(&["page1.json", "page2.xml"]),
        merge(&["page1.json", "page1.json"]),
        merge(&["page1.json", "other.json"]),
    ]
    .join("\n");
    let mut failures = Vec::new();
    check("pages", &got, &data("pages/merged.expected"), &mut failures);
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(got.contains("run medium partial-page"), "one page of two is partial");
    for c in OF_PAGES {
        assert!(got.contains(c.id()), "{}", c.id());
    }
    // Two pages of one answer make the table one page of all of it makes.
    let (one, _, _) = {
        let mut m = Merged::new();
        m.add(page("page1.json"));
        m.add(page("page2.json"));
        m.finish()
    };
    let mut whole = page("page1.json").table;
    whole.append(page("page2.json").table);
    assert_eq!(one, whole);
    println!(
        "fixtures: 2 pages (JSON + JSON, JSON + XML) merge into one 12-row table; a missing page, one page twice and another answer are reported"
    );
}

/// A data.go.kr page: the records numbered `ids` of a list of `total`.
fn list_page(ids: std::ops::Range<u32>, total: u32, page_no: &str) -> Report {
    let items: Vec<String> = ids.map(|i| format!("{{\"no\":\"{i}\"}}")).collect();
    let page_no = if page_no.is_empty() { String::new() } else { format!(",\"pageNo\":{page_no}") };
    let body = format!("{{\"items\":{{\"item\":[{}]}}{page_no},\"totalCount\":{total}}}", items.join(","));
    let doc = format!("{{\"response\":{{\"header\":{{\"resultCode\":\"00\"}},\"body\":{body}}}}}");
    treeflat::read(doc.as_bytes(), &Options::default())
}

#[test]
fn pages_are_judged_list_by_list() {
    let judge = |pages: &[(std::ops::Range<u32>, u32, &str)]| -> Vec<String> {
        let mut m = Merged::new();
        for (ids, total, no) in pages {
            m.add(list_page(ids.clone(), *total, no));
        }
        let (_, per_page, run) = m.finish();
        let per_page = per_page.iter().map(|(i, f)| format!("{i} {}", f.check.id()));
        per_page.chain(run.iter().map(|f| format!("run {}", f.check.id()))).collect()
    };
    let none: [&str; 0] = [];
    // Two requests (two months, say), each cut short: 200 rows are more than either total.
    assert_eq!(judge(&[(0..100, 120, "1"), (500..600, 130, "1")]), ["0 partial-page", "1 partial-page"]);
    // One page saved twice, with or without a pageNo: 6 rows for a total of 6, 3 of them new.
    assert_eq!(judge(&[(0..3, 6, "1"), (0..3, 6, "1")]), ["1 repeated-page", "run partial-page"]);
    assert_eq!(judge(&[(0..3, 6, ""), (0..3, 6, "")]), ["1 repeated-page", "run partial-page"]);
    assert_eq!(judge(&[(0..3, 9, "1"), (0..3, 9, "1"), (3..6, 9, "2")]), ["1 repeated-page", "run partial-page"]);
    // A whole list saved twice.
    assert_eq!(judge(&[(0..6, 6, "1"), (0..6, 6, "1")]), ["1 repeated-page"]);
    // The first halves of two requests whose totals happen to be equal.
    assert_eq!(judge(&[(0..60, 120, "1"), (500..560, 120, "1")]), ["run repeated-page"]);
    // Page 2 asked for with a smaller numOfRows: rows 50 to 100 come twice.
    assert_eq!(judge(&[(0..100, 120, "1"), (50..100, 120, "2")]), ["run repeated-page"]);
    assert_eq!(judge(&[(0..100, 120, ""), (50..100, 120, "")]), ["run repeated-page"]);

    // Nothing is missing or doubled: the pages of one request, two whole requests with other
    // totals, with equal totals, and with equal totals in two pages each.
    assert_eq!(judge(&[(0..3, 6, "1"), (3..6, 6, "2")]), none);
    assert_eq!(judge(&[(0..24, 24, "1"), (500..530, 30, "1")]), none);
    assert_eq!(judge(&[(0..24, 24, "1"), (500..524, 24, "1")]), none);
    for (one, two) in [("1", "2"), ("", "")] {
        let years = [(0..100, 120, one), (100..120, 120, two), (500..600, 120, one), (600..620, 120, two)];
        assert_eq!(judge(&years), none);
    }
}

#[test]
fn counts_and_pages_go_by_other_names_too() {
    // The shapes of DART, 식품안전나라, 국가법령정보 and 온통청년, and one with other common names: 2 of 3 records.
    for (doc, header) in [
        (
            r#"{"status":"000","message":"정상","page_no":1,"page_count":2,"total_count":3,"total_page":2,"list":[{"corp_name":"가"},{"corp_name":"나"}]}"#,
            "3 1 ",
        ),
        (
            r#"{"I0000":{"total_count":"3","row":[{"업소명":"가"},{"업소명":"나"}],"RESULT":{"MSG":"정상처리되었습니다.","CODE":"INFO-000"}}}"#,
            "3  ",
        ),
        ("<Search><totalCnt>3</totalCnt><page>1</page><law><이름>가</이름></law><law><이름>나</이름></law></Search>", "3  "),
        (
            r#"{"result":{"pagging":{"totCount":3,"pageNum":1,"pageSize":2},"policyList":[{"plcyNo":"0001"},{"plcyNo":"0002"}]}}"#,
            "3 1 2",
        ),
        (r#"{"common":{"totalCount":"3","currentPage":"1","countPerPage":"2"},"data":[{"zip":"03187"},{"zip":"03188"}]}"#, "3 1 2"),
    ] {
        let r = treeflat::read(doc.as_bytes(), &Options::default());
        let h = [&r.header.total_count, &r.header.page_no, &r.header.num_of_rows].map(|x| x.clone().unwrap_or_default());
        assert_eq!((h.join(" ").as_str(), r.records), (header, 2), "{doc}");
        assert!(r.findings.iter().any(|f| f.check.id() == "partial-page"), "{doc}");
    }
}

/// Path, column names, and the message about values left out of the table.
fn found(doc: &str) -> (Option<String>, Vec<String>, Option<String>) {
    let r = treeflat::read(doc.as_bytes(), &Options::default());
    let outside = r.findings.iter().find(|f| f.check.id() == "outside-list").map(|f| f.message.clone());
    (r.record_path.clone(), r.table.columns.iter().map(|c| c.name.clone()).collect(), outside)
}

#[test]
fn no_value_is_left_out_unsaid() {
    // One library with its opening hours: the hours are a list, not the whole answer.
    let (path, _, outside) = found(
        r#"{"id":"0001","name":"가 도서관","hours":[{"day":"월","open":"0900"},{"day":"화","open":"0900"}],"tel":"02-0000-0000"}"#,
    );
    assert_eq!(path.as_deref(), Some("hours"));
    let outside = outside.expect("id, name and tel are not in the table");
    assert!(outside.contains("id, name, tel") && outside.contains('$'), "{outside}");

    // Plain values are not records: one row holds them all.
    let (path, columns, outside) = found(r#"{"id":"00123","name":"서울","tags":["a","b"]}"#);
    assert_eq!((path.as_deref(), outside), (Some("$"), None));
    assert_eq!(columns, ["id", "name", "tags[0]", "tags[1]"]);
    // Unless there is nothing else.
    let (path, columns, outside) = found(r#"{"totalCount":2,"names":["a","b"]}"#);
    assert_eq!((path.as_deref(), columns, outside), (Some("names"), vec!["names".to_string()], None));

    // data.go.kr's standard data files: the records, not the longer list of field names.
    let fields = r#""fields":[{"id":"도서관명"},{"id":"시도명"},{"id":"휴관일"}]"#;
    let (path, columns, outside) =
        found(&format!(r#"{{{fields},"records":[{{"도서관명":"가 도서관","시도명":"서울","휴관일":"월"}}]}}"#));
    assert_eq!(path.as_deref(), Some("records"));
    assert_eq!(columns, ["도서관명", "시도명", "휴관일"]);
    assert!(outside.unwrap().contains("fields(3개)"));
    // No records: not the field names either.
    let (path, columns, outside) = found(&format!(r#"{{{fields},"records":[]}}"#));
    assert_eq!((path, columns), (None, vec![]));
    assert!(outside.unwrap().contains("fields(3개)"));
    // A record-like name deep in something else does not win over the records.
    let (path, _, _) = found(r#"{"meta":{"data":[{"v":1}]},"stores":[{"a":1},{"a":2}]}"#);
    assert_eq!(path.as_deref(), Some("stores"));

    // What an answer says about itself is no loss; its base date is.
    let page = r#"{"page":1,"perPage":10,"totalCount":1,"currentCount":1,"status":"OK","data":[{"n":1}]"#;
    assert_eq!(found(&format!("{page}}}")).2, None);
    let page = format!(r#"{page},"baseDate":"20240101"}}"#);
    assert!(found(&page).2.unwrap().contains("baseDate"));
    // Several pages say it once.
    let mut m = Merged::new();
    for n in ["1", "2", "3"] {
        m.add(treeflat::read(page.replace(r#""n":1"#, &format!(r#""n":{n}"#)).as_bytes(), &Options::default()));
    }
    let (_, per_page, run) = m.finish();
    let run: Vec<&str> = run.iter().map(|f| f.message.as_str()).collect();
    assert!(per_page.is_empty(), "{per_page:?}");
    assert!(run.len() == 1 && run[0].starts_with("파일 3개에서 목록(data) 밖의 값은 표에 없어요: baseDate."), "{run:?}");
}

#[test]
fn one_record_is_found_where_a_list_would_be() {
    // KOPIS sends <dbs><db>...</db></dbs>: one performance with two pictures, or two performances.
    let one = "<dbs><db><mt20id>PF1</mt20id><prfnm>가</prfnm><styurls><styurl>1.jpg</styurl><styurl>2.jpg</styurl></styurls></db></dbs>";
    let (path, columns, outside) = found(one);
    assert_eq!((path.as_deref(), outside), (Some("dbs.db"), None));
    assert_eq!(columns, ["mt20id", "prfnm", "styurls.styurl[0]", "styurls.styurl[1]"]);
    let two = "<dbs><db><mt20id>PF1</mt20id><prfnm>가</prfnm></db><db><mt20id>PF2</mt20id><prfnm>나</prfnm></db></dbs>";
    assert_eq!(found(two).0.as_deref(), Some("dbs.db"));
}

#[test]
fn a_body_without_items_is_searched_too() {
    let answer = |body: &str| {
        let header = r#""header":{"resultCode":"00","resultMsg":"NORMAL SERVICE."}"#;
        treeflat::read(format!(r#"{{"response":{{{header},{body}}}}}"#).as_bytes(), &Options::default())
    };
    let path = |body: &str| (answer(body).record_path, answer(body).table.rows.len());
    // Another name for the list, or none.
    let list = r#""body":{"dataList":[{"a":1},{"a":2},{"a":3}],"totalCount":3}"#;
    assert_eq!(path(list), (Some("response.body.dataList".to_string()), 3));
    assert!(answer(list).findings.is_empty(), "{:?}", answer(list).findings);
    assert_eq!(path(r#""body":[{"a":1},{"a":2}]"#), (Some("response.body".to_string()), 2));
    // One record, below another key or in the body itself; also without a body.
    assert_eq!(path(r#""body":{"result":{"a":1,"b":2}}"#), (Some("response.body.result".to_string()), 1));
    assert_eq!(path(r#""body":{"totalCount":1,"a":1,"b":2}"#), (Some("response.body".to_string()), 1));
    assert_eq!(path(r#""data":{"a":1,"b":2}"#), (Some("response.data".to_string()), 1));
    // Counts and nothing else: no results.
    for none in [r#""body":{"totalCount":0,"pageNo":1}"#, r#""body":{"dataList":[]}"#, r#""body":"""#, r#""data":"""#] {
        let r = answer(none);
        assert_eq!((r.record_path, r.records), (None, 0), "{none}");
        assert_eq!(r.findings.len(), 1, "{:?}", r.findings);
    }
}

#[test]
fn head_and_row_in_an_array_are_a_header_and_records() {
    // NEIS, 경기데이터드림, 열린국회정보: {ServiceName: [{head: [...]}, {row: [...]}]}
    let head = |total: u32| {
        format!(r#"{{"head":[{{"list_total_count":{total}}},{{"RESULT":{{"CODE":"INFO-000","MESSAGE":"정상 처리되었습니다."}}}},{{"api_version":"1.0"}}]}}"#)
    };
    let page = |total: u32, names: &[&str]| {
        let rows: Vec<String> = names.iter().map(|n| format!(r#"{{"SCHUL_NM":"{n}"}}"#)).collect();
        let doc = format!(r#"{{"schoolInfo":[{},{{"row":[{}]}}]}}"#, head(total), rows.join(","));
        treeflat::read(doc.as_bytes(), &Options::default())
    };
    let r = page(2, &["가 학교", "나 학교"]);
    assert_eq!(r.record_path.as_deref(), Some("schoolInfo[1].row"));
    assert_eq!(r.table.rows.len(), 2);
    assert_eq!(r.table.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["SCHUL_NM"]);
    assert_eq!((r.header.result_code.as_deref(), r.header.total()), (Some("INFO-000"), Some(2)));
    assert!(r.findings.is_empty(), "{:?}", r.findings);
    // Two of three schools: a page is missing. Two pages of the same service make a table.
    let r = page(3, &["가 학교", "나 학교"]);
    assert_eq!(r.findings.iter().map(|f| f.check).collect::<Vec<_>>(), [Check::PartialPage]);
    let mut m = Merged::new();
    m.add(r);
    m.add(page(3, &["다 학교"]));
    let (table, per_page, run) = m.finish();
    assert_eq!((table.rows.len(), per_page.len(), run.len()), (3, 0, 0));
    // No rows, and records that have a field named row.
    let none = treeflat::read(format!(r#"{{"schoolInfo":[{}]}}"#, head(0)).as_bytes(), &Options::default());
    assert_eq!((none.record_path, none.records), (None, 0));
    assert_eq!(found(r#"{"seats":[{"row":1,"no":"가1"},{"row":2,"no":"가2"}]}"#).0.as_deref(), Some("seats"));
}

#[test]
fn a_result_code_is_read_wherever_it_stands() {
    let read = |doc: &str| treeflat::read(doc.as_bytes(), &Options::default());
    let error = |doc: &str| {
        let r = read(doc);
        assert_eq!((r.records, r.record_path), (0, None), "{doc}");
        assert_eq!(r.findings.iter().map(|f| f.check).collect::<Vec<_>>(), [Check::ApiError], "{doc}");
        let e = r.api_error.unwrap();
        (e.code, e.message, e.explain)
    };
    // Without response and header around it.
    let (code, message, why) = error(r#"{"resultCode":"30","resultMsg":"SERVICE_KEY_IS_NOT_REGISTERED_ERROR"}"#);
    assert_eq!((code.as_str(), message.as_str()), ("30", "SERVICE_KEY_IS_NOT_REGISTERED_ERROR"));
    assert!(why.contains("등록되지 않은 인증키"), "{why}");
    // Under other names: odcloud, the subway in Seoul, city buses.
    let (code, message, _) = error(r#"{"code":-401,"msg":"유효하지 않은 인증키 입니다."}"#);
    assert_eq!((code.as_str(), message.as_str()), ("-401", "유효하지 않은 인증키 입니다."));
    let subway = r#"{"status":500,"code":"ERROR-337","message":"일별 트래픽 제한을 넘은 호출입니다.","link":"","total":0}"#;
    assert_eq!(error(subway).0, "ERROR-337");
    let bus = |code: &str, msg: &str, body: &str| {
        format!("<ServiceResult><comMsgHeader/><msgHeader><headerCd>{code}</headerCd><headerMsg>{msg}</headerMsg><itemCount>0</itemCount></msgHeader><msgBody>{body}</msgBody></ServiceResult>")
    };
    let (code, _, why) = error(&bus("7", "Key인증실패: SERVICE KEY IS NOT REGISTERED ERROR.[인증모듈 에러코드(30)]", ""));
    assert!(code == "7" && why.contains("등록되지 않은 인증키"), "{why}");
    // 020 is the daily limit in DART: the numbers of data.go.kr mean nothing there.
    let (code, _, why) = error(r#"{"status":"020","message":"요청 제한을 초과하였습니다."}"#);
    assert!(code == "020" && !why.contains("인증키"), "{why}");

    // No data, said in words: DART, KOSIS, buses in 경기 and Seoul.
    let gbis = r#"{"response":{"comMsgHeader":"","msgHeader":{"queryTime":"2025-01-15 10:00:00.000","resultCode":4,"resultMessage":"결과가 존재하지 않습니다."}}}"#;
    let none = [
        (r#"{"status":"013","message":"조회된 데이타가 없습니다."}"#, "013"),
        (r#"{"err":"30","errMsg":"데이터가 존재하지 않습니다."}"#, "30"),
        (gbis, "4"),
        (&bus("4", "결과가 없습니다.", ""), "4"),
        (r#"{"resultCode":"99","resultMsg":"No data found"}"#, "99"),
    ];
    for (doc, code) in none {
        let r = read(doc);
        assert_eq!((r.records, r.record_path, r.api_error), (0, None, None), "{doc}");
        let said: Vec<_> = r.findings.iter().map(|f| (f.check, f.message.as_str())).collect();
        assert!(matches!(said[..], [(Check::NoData, m)] if m.contains(&format!("결과 코드 {code}: "))), "{said:?}");
    }

    // 200 is no error, and a code that is data stays data.
    let r = read(r#"{"resultCode":200,"resultMessage":"성공적으로 데이터를 가지고 왔습니다.","result":{"totCount":2,"youthPolicyList":[{"plcyNm":"가"},{"plcyNm":"나"}]}}"#);
    assert_eq!((r.table.rows.len(), r.api_error, r.findings.len()), (2, None, 0));
    let r = read(&bus("0", "정상적으로 처리되었습니다.", "<itemList><rtNm>753</rtNm></itemList>"));
    assert_eq!((r.record_path.as_deref(), r.api_error, r.findings.len()), (Some("ServiceResult.msgBody.itemList"), None, 0));
    let r = read(r#"{"code":"00123","name":"가 병원","status":"영업"}"#);
    assert_eq!((r.table.columns.len(), r.table.rows.len(), r.findings.len()), (3, 1, 0));
    // A code nobody knows does not cost the record its values.
    let r = read(r#"{"resultCode":"S","resultMsg":"정상","name":"가 병원"}"#);
    assert_eq!((r.table.columns.len(), r.table.rows.len(), r.api_error.unwrap().code.as_str()), (3, 1, "S"));

    // An error that has the word data in it is one.
    let r = read(r#"{"resultCode":"99","resultMsg":"NO DATABASE CONNECTION"}"#);
    assert!(r.api_error.is_some());
    // No results, and the values beside that are named; asked for, they are there.
    let nothing = r#"{"resultCode":"99","resultMsg":"검색 결과가 없습니다.","query":"가"}"#;
    let r = read(nothing);
    assert_eq!((r.records, r.record_path), (0, None));
    assert_eq!(r.findings.iter().map(|f| f.check).collect::<Vec<_>>(), [Check::OutsideList, Check::NoData]);
    let r = treeflat::read(nothing.as_bytes(), &Options { path: Some("$".into()), ..Options::default() });
    assert_eq!((r.table.rows.len(), r.table.columns.len(), r.findings.len()), (1, 3, 0));

    // An error among the pages of a request is not a record of it.
    let mut m = Merged::new();
    m.add(read(r#"{"page":1,"perPage":2,"totalCount":2,"data":[{"n":1},{"n":2}]}"#));
    m.add(read(r#"{"code":-401,"msg":"유효하지 않은 인증키 입니다."}"#));
    let (table, _, _) = m.finish();
    assert_eq!((table.rows.len(), table.columns.len()), (2, 1));
}

#[test]
fn quoted_text_a_number_would_rewrite_stays_text() {
    let kind = |name: &str, values: &str| {
        let rows: Vec<String> = values.split(' ').map(|v| format!(r#"{{"{name}":{v}}}"#)).collect();
        let r = treeflat::read(format!("[{}]", rows.join(",")).as_bytes(), &Options::default());
        let c = r.table.columns[0].clone();
        (c.kind, c.why)
    };
    let text = |why| (ColumnKind::Text, Some(why));
    // October 2024 is not 2024.1, a country is not 82, and buses 140, 144 and 145 are not 140 million.
    assert_eq!(kind("월", r#""2024.08" "2024.09" "2024.10""#), text(TextWhy::AsWritten));
    assert_eq!(kind("월", r#""2024.9" "2024.10" "2025.1""#), text(TextWhy::AsWritten));
    assert_eq!(kind("country", r#""+82" "82" "+1""#), text(TextWhy::AsWritten));
    assert_eq!(kind("경유노선", r#""140,144,145" "100,102" "9401""#), text(TextWhy::AsWritten));
    // Unit 1E5 of a building is no 100,000.
    assert_eq!(kind("unit", r#""101" "102" "1E5" "10E1""#), text(TextWhy::Mixed));
    assert_eq!(kind("unit", r#""1E5" "10E1""#), (ColumnKind::Text, None));
    // Names of versions and months.
    assert_eq!(kind("version", r#""1.9" "1.10" "1.20""#), text(TextWhy::CodeLike));
    assert_eq!(kind("기준년월", r#""2024.08" "2024.09""#), text(TextWhy::CodeLike));
    assert_eq!(kind("dealYm", "202408 202409"), text(TextWhy::CodeLike));

    // Quantities, however an API writes them.
    let number = (ColumnKind::Number, None);
    for values in [
        r#""82,500" "185,000" "9,800" "500""#,
        r#""1,234.50" "12.00""#,
        r#""0.030" "0.025" "-""#,
        r#""37.5600" "37.561101""#,
        r#""+300" "-150" "0""#,
        r#""1.2345678E7" "123456.0" "1.0E-4""#,
        r#""1e+07" "1.5e-05""#,
        r#""2024.10" "2024.75""#,
        r#""1895.10" "2024.10""#,
        "2024.09 2024.10",
        "1E5 10E1",
        "1234 \"5,678\"",
    ] {
        assert_eq!(kind("값", values), number, "{values}");
    }
    // XML has no quotes: its text is read the same way.
    let r = treeflat::read(b"<r><i><m>2024.10</m><v>0.10</v></i><i><m>2024.11</m><v>0.25</v></i></r>", &Options::default());
    assert_eq!(r.table.columns.iter().map(|c| c.kind).collect::<Vec<_>>(), [ColumnKind::Text, ColumnKind::Number]);
}

#[test]
fn a_csv_for_excel_runs_no_formula() {
    let runs = ["=1+1", "=cmd|' /C calc'!A0", "@SUM(1,1)", "+82-10-0000-0000", "-1+1", "--1", "\t=1+1", "\r=1+1"];
    let stays = ["-3", "+82", "-1,234.50", "-5%", "-.43", "-1e-5", "-", "+", "1+1", " =1+1", "가=나", "'=1", ""];
    for (values, guard) in [(&runs[..], "'"), (&stays[..], "")] {
        for v in values {
            let doc = format!("[{{\"이름\":{}}}]", treeflat::json_str(v));
            let t = treeflat::read(doc.as_bytes(), &Options::default()).table;
            let field = |s: String| if s.contains([',', '"', '\r']) { format!("\"{s}\"") } else { s };
            assert_eq!(t.to_csv(), format!("\u{FEFF}이름\r\n{}\r\n", field(format!("{guard}{v}"))), "{v:?}");
            // The other forms are for programs: as written.
            assert!(t.to_tsv().ends_with(&format!("{}\n", if v.contains(['\t', '\r']) { format!("\"{v}\"") } else { v.to_string() })));
            assert!(t.to_json().contains(&treeflat::json_str(v)));
        }
    }
    // A name comes from the answer as well.
    let t = treeflat::read(br#"[{"=1+1":"a"}]"#, &Options::default()).table;
    assert_eq!(t.to_csv(), "\u{FEFF}'=1+1\r\na\r\n");
}

#[test]
fn explain_covers_the_gateway_codes() {
    // data.go.kr's gateway table (selectErrCodePopupView.do, 2026-12-18): 23 and 29, and the
    // three names code 20 comes with.
    let per_second = treeflat::explain("23", "LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR");
    assert!(per_second.contains("1초에"), "{per_second}");
    assert!(treeflat::explain("LIMITED_NUMBER_OF_SERVICE_REQUESTS_PER_SECOND_EXCEEDS_ERROR", "").contains("1초에"));
    assert!(treeflat::explain("22", "").contains("하루"));
    assert!(treeflat::explain("29", "").contains("차단된 IP"));
    assert!(treeflat::explain("20", "SERVICE_KEY_IS_NULL").contains("인증키가 없어요"));
    assert!(treeflat::explain("20", "PERMISSION_DENIED").contains("접근 권한"));
    let plain = treeflat::explain("20", "SERVICE ERROR");
    assert!(plain.contains("serviceKey") && plain.contains("활용 신청"), "{plain}");
    assert_eq!(treeflat::explain("05", ""), treeflat::explain("SERVICETIMEOUT_ERROR", ""));
    // 01 is the gateway's as well as the providers'; 04 asks for the method and the address first.
    assert!(treeflat::explain("01", "").contains("활용지원센터"));
    let http = treeflat::explain("04", "HTTP_ERROR");
    assert!(http.contains("요청 방식") && http.contains("요청 주소"), "{http}");
    // NEIS's list (selectOpenApiMeta.do, 2026-12-22): a bad key and the daily limit are no
    // server error and no bad request value.
    assert!(treeflat::explain("ERROR-290", "").contains("인증키"));
    assert!(treeflat::explain("ERROR-337", "").contains("하루"));
    assert!(treeflat::explain("ERROR-336", "").contains("요청 주소의 값"));
    assert!(treeflat::explain("ERROR-500", "").contains("서버 오류"));
    // A name written with spaces is the same name.
    assert_eq!(treeflat::explain("7", "SERVICE KEY IS NOT REGISTERED ERROR."), treeflat::explain("30", ""));
    assert_eq!(treeflat::explain("20", "SERVICE KEY IS NULL"), treeflat::explain("SERVICE_KEY_IS_NULL", ""));
}
