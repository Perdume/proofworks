//! Files in and out: class lists in every form, the Excel chart, the record file and its
//! round trip into "not last time's partners", and inputs that must not panic.

use seatplan::json::{self, Json};
use seatplan::model::Rng;

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/seatplan/tests/fixtures/");

fn meta(op: &str, input: &[u8]) -> Json {
    let o = seatplan::run(op, input, b"");
    json::parse(&o.meta).unwrap()
}

fn names(j: &Json) -> Vec<String> {
    j.get("students").unwrap().as_arr().unwrap().iter().map(|s| s.get("name").unwrap().as_str().unwrap().to_string()).collect()
}

fn field(j: &Json, k: &str) -> Vec<String> {
    j.get("students").unwrap().as_arr().unwrap().iter().map(|s| s.get(k).unwrap().as_str().unwrap().to_string()).collect()
}

const NAMES: [&str; 12] = ["김민준", "이서연", "박지호", "최유나", "정도윤", "강하은", "조시우", "윤지아", "장예준", "임수아", "한주원", "오채원"];
const GENDERS: [&str; 12] = ["남", "여", "남", "여", "남", "여", "남", "여", "남", "여", "남", "여"];
// scores 92 85 71 64 88 77 59 95 81 68 73 90 in thirds (4 each)
const LEVELS: [&str; 12] = ["상", "중", "하", "하", "상", "중", "하", "상", "중", "하", "중", "상"];

#[test]
fn class_lists_in_every_form() {
    for (file, format, levels) in [
        ("roster-openpyxl.xlsx", "xlsx", true),
        ("roster-cp949.csv", "csv", true),
        ("roster-paste.tsv", "tsv", false),
        ("roster-lines.txt", "lines", false),
    ] {
        let bytes = std::fs::read(format!("{FIX}{file}")).unwrap();
        let j = meta("roster", &bytes);
        assert!(j.get("error").is_none(), "{file}: {j:?}");
        assert_eq!(names(&j), NAMES, "{file}");
        assert_eq!(j.get("format").unwrap().as_str(), Some(format), "{file}");
        if format != "lines" {
            assert_eq!(field(&j, "gender"), GENDERS, "{file}");
            assert_eq!(field(&j, "number"), (1..=12).map(|i| i.to_string()).collect::<Vec<_>>(), "{file}");
        }
        if levels {
            assert_eq!(field(&j, "level"), LEVELS, "{file}");
            let w = j.get("warnings").unwrap().as_arr().unwrap();
            assert!(w.iter().any(|w| w.as_str().unwrap().contains("상·중·하")), "{file}");
        }
    }
    // pasted "번호 이름 성별" lines with spaces, and duplicate names
    let j = meta("roster", "1 김민준 남\n2 이서연 여\n3 김민준 여\n".as_bytes());
    assert_eq!(names(&j), ["김민준", "이서연", "김민준"]);
    assert_eq!(field(&j, "gender"), ["남", "여", "여"]);
    assert!(j.get("warnings").unwrap().as_arr().unwrap()[0].as_str().unwrap().contains("이름이 같은"));
    // refusals in words
    for (input, says) in [(&b"\xD0\xCF\x11\xE0rest"[..], ".xls"), (b"", "이름"), (b"PK\x03\x04broken", "엑셀")] {
        let j = meta("roster", input);
        assert!(j.get("error").unwrap().as_str().unwrap().contains(says), "{j:?}");
    }
}

fn class(n: usize) -> String {
    let mut s = String::from("[");
    for i in 0..n {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"name\":\"학생{i}\",\"number\":\"{}\",\"gender\":\"{}\"}}", i + 1, if i % 2 == 0 { "남" } else { "여" }));
    }
    s + "]"
}

#[test]
fn record_brings_back_last_time() {
    for (mode, shape) in [("seats", r#""layout":{"rows":4,"cols":6,"pair":2}"#), ("groups", r#""groups":{"size":4}"#)] {
        let problem = format!(r#"{{"mode":"{mode}","students":{},{shape},"seed":5,"rules":[{{"type":"apart","a":0,"b":1}}]}}"#, class(20));
        let first = seatplan::run("solve", problem.as_bytes(), b"");
        let res = json::parse(&first.meta).unwrap();
        assert_eq!(res.get("status").unwrap().as_str(), Some("placed"));
        let body = format!(r#"{{"problem":{problem},"result":{},"title":"3월 {mode}","saved":"2026-03-02"}}"#, first.meta);
        let rec = seatplan::run("record", body.as_bytes(), b"");
        assert!(rec.meta.contains(".seatplan.json"), "{}", rec.meta);
        let loaded = meta("load", &rec.data);
        assert_eq!(loaded.get("title").unwrap().as_str(), Some(format!("3월 {mode}").as_str()));
        let pairs = loaded.get("pairs").unwrap().as_arr().unwrap().to_vec();
        assert!(pairs.len() >= 9, "{mode}: {} pairs", pairs.len());
        // the record keeps the class, room and rules
        let again = loaded.get("problem").unwrap();
        assert_eq!(again.get("students").unwrap().as_arr().unwrap().len(), 20);
        // next time: none of those pairs together again, for several shuffles
        for seed in 0..5 {
            let mut p = again.clone();
            if let Json::Obj(o) = &mut p {
                o.retain(|(k, _)| k != "seed");
                o.push(("seed".into(), Json::Num(seed as f64)));
                o.push(("previous".into(), Json::Arr(vec![Json::Obj(vec![
                    ("label".into(), Json::Str("3월".into())),
                    ("mode".into(), Json::Str(mode.into())),
                    ("pairs".into(), Json::Arr(pairs.clone())),
                ])])));
            }
            let mut t = String::new();
            json::write(&mut t, &p);
            let r = meta("solve", t.as_bytes());
            assert_eq!(r.get("status").unwrap().as_str(), Some("placed"), "{mode} seed {seed}: {r:?}");
            assert_eq!(r.get("repeats").unwrap().as_f64(), Some(0.0));
            let prev_checks = r.get("checks").unwrap().as_arr().unwrap().iter().filter(|c| c.get("kind").unwrap().as_str() == Some("previous")).count();
            assert_eq!(prev_checks, pairs.len());
        }
        // a record of the other kind is set aside with a note
        let other = if mode == "seats" { r#""mode":"groups","groups":{"count":5}"# } else { r#""mode":"seats","layout":{"rows":4,"cols":6}"# };
        let p = format!(r#"{{{other},"students":{},"previous":[{{"label":"3월","mode":"{mode}","pairs":{}}}]}}"#, class(20), {
            let mut t = String::new();
            json::write(&mut t, &Json::Arr(pairs.clone()));
            t
        });
        let r = meta("solve", p.as_bytes());
        assert!(r.get("warnings").unwrap().as_arr().unwrap()[0].as_str().unwrap().contains("쓰지 않았어요"));
    }
    // students who left are named in a note; the rest still count
    let p = format!(
        r#"{{"mode":"groups","groups":{{"count":5}},"students":{},"previous":[{{"label":"지난번","mode":"groups","pairs":[[{{"name":"학생0"}},{{"name":"전학간 학생"}}],[{{"name":"학생1"}},{{"name":"학생3"}}]]}}]}}"#,
        class(20)
    );
    let r = meta("solve", p.as_bytes());
    assert!(r.get("warnings").unwrap().as_arr().unwrap()[0].as_str().unwrap().contains("전학간 학생"));
    assert_eq!(r.get("checks").unwrap().as_arr().unwrap().len(), 1);
}

#[test]
fn excel_chart_reads_back() {
    for (mode, shape, sheet) in [("seats", r#""layout":{"rows":3,"cols":6,"pair":2}"#, "자리표"), ("groups", r#""groups":{"count":4}"#, "모둠")] {
        for desk in ["top", "bottom"] {
            let problem = format!(r#"{{"mode":"{mode}","students":{},{shape},"seed":9}}"#, class(16));
            let res = seatplan::run("solve", problem.as_bytes(), b"");
            let body = format!(r#"{{"problem":{problem},"result":{},"desk":"{desk}","title":"2학기 {mode}"}}"#, res.meta);
            let x = seatplan::run("xlsx", body.as_bytes(), b"");
            assert!(x.meta.contains(&format!("2학기 {mode}.xlsx")), "{}", x.meta);
            let ar = zipkit::read::Archive::open(&x.data).unwrap();
            let parts: Vec<(String, Vec<u8>)> = ar.entries.iter().map(|e| (String::from_utf8(e.name.clone()).unwrap(), ar.extract(&x.data, e, 1 << 24).unwrap())).collect();
            let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
            let sheets = ooxml::reader::read(&refs).unwrap();
            assert_eq!(sheets[0].name, sheet);
            assert_eq!(sheets[1].name, "명단");
            let text: Vec<String> = sheets[0].rows.iter().flatten().filter_map(|c| if let ooxml::reader::Cell::Text(s) = c { Some(s.clone()) } else { None }).collect();
            for i in 0..16 {
                assert!(text.contains(&format!("{} 학생{i}", i + 1)), "{mode} {desk}: 학생{i} missing");
            }
            if mode == "seats" {
                // 교탁 above the first row (top) or below the last (bottom)
                let desk_row = sheets[0].rows.iter().position(|r| r.iter().any(|c| *c == ooxml::reader::Cell::Text("교탁".into()))).unwrap();
                let first_name = sheets[0].rows.iter().position(|r| r.iter().any(|c| matches!(c, ooxml::reader::Cell::Text(s) if s.contains("학생")))).unwrap();
                assert_eq!(desk == "top", desk_row < first_name, "{desk}");
            }
            assert_eq!(sheets[1].rows.len(), 17);
        }
    }
}

#[test]
fn hand_edits_are_checked() {
    let problem = format!(r#"{{"mode":"seats","students":{},"layout":{{"rows":2,"cols":4,"pair":2}},"rules":[{{"type":"together","a":0,"b":1}},{{"type":"front","student":2,"rows":1}}]}}"#, class(8));
    let r = meta("check", format!(r#"{{"problem":{problem},"result":{{"seats":[[0,0],[0,1],[1,0],[0,2],[0,3],[1,1],[1,2],[1,3]]}}}}"#).as_bytes());
    let checks = r.get("checks").unwrap().as_arr().unwrap();
    assert_eq!(checks[0].get("ok").unwrap().as_bool(), Some(true));
    assert_eq!(checks[1].get("ok").unwrap().as_bool(), Some(false));
    assert_eq!(r.get("hard_ok").unwrap().as_bool(), Some(false));
    // two students in one seat is a broken arrangement, said in words
    let r = meta("check", format!(r#"{{"problem":{problem},"result":{{"seats":[[0,0],[0,0],[1,0],[0,2],[0,3],[1,1],[1,2],[1,3]]}}}}"#).as_bytes());
    assert!(r.get("structure").unwrap().as_arr().unwrap()[0].as_str().unwrap().contains("같은 자리"));
}

#[test]
fn bad_inputs_never_panic() {
    let seeds: Vec<Vec<u8>> = vec![
        format!(r#"{{"mode":"seats","students":{},"layout":{{"rows":3,"cols":4,"pair":2,"empty":[[0,1]]}},"rules":[{{"type":"apart","a":0,"b":1}},{{"type":"seat","student":2,"row":0,"col":0}}],"balance":{{"gender":true}},"previous":[{{"label":"x","pairs":[["학생0","학생1"]]}}],"avoid_previous":"soft"}}"#, class(9)).into_bytes(),
        format!(r#"{{"mode":"groups","students":{},"groups":{{"count":3}},"rules":[{{"type":"group","student":0,"group":2}},{{"type":"together","a":3,"b":4}}],"balance":{{"gender":true,"level":true}}}}"#, class(9)).into_bytes(),
        std::fs::read(format!("{FIX}roster-openpyxl.xlsx")).unwrap(),
        std::fs::read(format!("{FIX}roster-cp949.csv")).unwrap(),
    ];
    let mut r = Rng::new(1);
    let ops = ["solve", "roster", "check", "xlsx", "record", "load", "nope"];
    let mut n = 0;
    for round in 0..3_000 {
        let mut b = seeds[round % seeds.len()].clone();
        for _ in 0..1 + r.below(6) {
            if b.is_empty() {
                break;
            }
            let i = r.below(b.len());
            match r.below(4) {
                0 => b[i] = r.next_u64() as u8,
                1 => {
                    b.remove(i);
                }
                2 => b.insert(i, b"0123456789,[]{}\"-"[r.below(17)]),
                _ => b.truncate(i),
            }
        }
        let op = ops[r.below(ops.len())];
        let out = seatplan::run(op, &b, b"");
        assert!(json::parse(&out.meta).is_ok(), "{op}: meta is not JSON: {}", out.meta);
        n += 1;
    }
    // big numbers do not allocate the world
    for p in [
        r#"{"mode":"seats","students":["a","b"],"layout":{"rows":1e9,"cols":3}}"#,
        r#"{"mode":"groups","students":["a","b"],"groups":{"count":1e12}}"#,
        r#"{"mode":"seats","students":["a","b"],"layout":{"rows":2,"cols":2},"rules":[{"type":"seat","student":0,"row":1e15,"col":0}]}"#,
        r#"{"mode":"groups","students":["a","b"],"groups":{"sizes":[1,1]},"rules":[{"type":"group","student":0,"group":99}]}"#,
    ] {
        let j = meta("solve", p.as_bytes());
        assert!(j.get("error").is_some() || j.get("status").is_some(), "{p}");
    }
    assert_eq!(n, 3_000);
}
