//! The JSON interface the WASM product calls: every rule type parses, plan JSON reads back
//! and runs, undo JSON runs back, mutated requests never panic, and the command line tool
//! answers.

mod common;

use common::Rng;
use fname::api;
use fname::json::{self, Value};
use fname::{Os, simulate};

fn rule_values(r: &mut Rng) -> Vec<Value> {
    let all = [
        r#"{"type":"replace","find":"IMG_*","with":"사진","wildcard":true}"#,
        r#"{"type":"replace","find":"JPG","with":"jpg","part":"ext","ignore_case":true,"first_only":true}"#,
        r#"{"type":"replace","find":"_","with":" ","part":"name"}"#,
        r#"{"type":"insert","text":"2026_","at":"prefix"}"#,
        r#"{"type":"suffix","text":"_최종"}"#,
        r#"{"type":"number","start":1,"step":1,"width":3,"at":"suffix","sep":"-","sort":"taken","descending":true}"#,
        r#"{"type":"number","sort":"input"}"#,
        r#"{"type":"date","from":"either","format":"YYMMDD","at":"prefix","sep":"_"}"#,
        r#"{"type":"ext_case","case":"upper"}"#,
        r#"{"type":"spaces","to":"_"}"#,
        r#"{"type":"underscores","to":" "}"#,
        r#"{"type":"strip_copy"}"#,
        r#"{"type":"trim","collapse":true}"#,
        r#"{"type":"template","pattern":"{학번}_{이름}_{과제}"}"#,
        r#"{"type":"template","pattern":"{반}반 {이름} {{원본}} {원래이름}"}"#,
        r#"{"type":"map","pairs":[["a.txt","b.txt"],["b.txt","a.txt"]]}"#,
    ];
    let n = 1 + r.below(4);
    (0..n).map(|_| json::parse(r.pick(&all)).unwrap()).collect()
}

fn request(r: &mut Rng) -> (String, Vec<String>, Vec<String>) {
    let n = 1 + r.below(25);
    let mut files = common::batch(r, n);
    if r.chance(30) {
        files.push(fname::FileIn::new("a.txt"));
        files.push(fname::FileIn::new("b.txt"));
        let mut seen = std::collections::BTreeSet::new();
        files.retain(|f| seen.insert(f.name.clone()));
    }
    let names: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
    let file_values: Vec<Value> = files
        .iter()
        .map(|f| {
            if r.chance(50) {
                json::s(&f.name)
            } else {
                let d =
                    |x: Option<fname::DateTime>| x.map_or(Value::Null, |d| json::s(&d.format("YYYY:MM:DD hh:mm:ss")));
                json::obj([("name", json::s(&f.name)), ("taken", d(f.meta.taken)), ("modified", d(f.meta.modified))])
            }
        })
        .collect();
    let existing: Vec<String> = if r.chance(30) { vec![common::name(r)] } else { Vec::new() };
    let target = *r.pick(&["windows", "macos", "linux", "onedrive", "all", "WIN"]);
    let roster = if r.chance(50) {
        json::s("학번,이름,반,별칭\n10201,김민수,2,Minsu\n10202,이서연,3,\n")
    } else {
        Value::Arr(vec![json::obj([
            ("id", json::int(10203)),
            ("name", json::s("박지호")),
            ("aliases", Value::Arr(vec![json::s("Jiho")])),
            ("fields", json::obj([("반", json::s("2"))])),
        ])])
    };
    let req = json::obj([
        ("target", json::s(target)),
        ("files", Value::Arr(file_values)),
        ("rules", Value::Arr(rule_values(r))),
        ("roster", roster),
        ("vars", json::obj([("과제", json::s("독후감"))])),
        ("existing", Value::Arr(existing.iter().map(|e| json::s(e)).collect())),
        ("nfc", Value::Bool(r.chance(80))),
        ("replacement", json::s(r.pick(&["_", "-"]))),
        ("via_temp", Value::Bool(r.chance(90))),
        ("dir", if r.chance(20) { json::s("C:\\Users\\me") } else { Value::Null }),
    ]);
    (json::to_string(&req), names, existing)
}

#[test]
fn round_trip() {
    let mut r = Rng(0xA91_F00D);
    let mut plans = 0;
    for _ in 0..1500 {
        let (req, names, existing) = request(&mut r);
        let out = api::plan_json(&req).unwrap_or_else(|e| panic!("{e}: {req}"));
        let v = json::parse(&out).unwrap();
        let p = api::plan_from_value(&v).unwrap();
        let after = simulate(&names, &existing, &p.steps, p.order_key).unwrap();
        let want: Vec<String> = p.files.iter().map(|f| f.to.clone()).collect();
        assert_eq!(after, want);
        for f in &p.files {
            assert!(fname::is_valid(&f.to, p.target), "{:?}", f.to);
        }
        let undo = api::plan_from_value(&json::parse(&api::undo_json(&out).unwrap()).unwrap()).unwrap();
        assert_eq!(simulate(&after, &existing, &undo.steps, p.order_key).unwrap(), names);
        plans += 1;
    }
    println!("api: {plans} JSON requests planned, read back, run and undone");
}

#[test]
fn other_ops() {
    let c = api::check_json(r#"{"name":"CON.txt","target":"windows"}"#).unwrap();
    assert!(c.contains(r#""valid":false"#) && c.contains("reserved_name"), "{c}");
    let m =
        api::match_json(r#"{"names":["이민수_과제.hwp","이민수보고서.hwp"],"roster":"학번,이름\n1,이민\n2,이민수"}"#)
            .unwrap();
    let v = json::parse(&m).unwrap();
    let Some(Value::Arr(ms)) = v.get("matches") else { panic!("{m}") };
    assert_eq!(ms[0].get("kind"), Some(&json::s("one")));
    assert_eq!(ms[0].get("person"), Some(&Value::Int(1)));
    assert_eq!(ms[1].get("kind"), Some(&json::s("check")));
    let Some(Value::Arr(hits)) = ms[0].get("hits") else { panic!() };
    assert_eq!(hits[0].get("start16"), Some(&Value::Int(0)));
    assert_eq!(hits[0].get("end16"), Some(&Value::Int(3)));
    assert_eq!(v.get("missing"), Some(&Value::Arr(vec![Value::Int(0)])));
    let t = json::parse(&api::table_json()).unwrap();
    let Some(Value::Arr(rows)) = t.get("rules") else { panic!() };
    let Some(Value::Arr(sources)) = t.get("sources") else { panic!() };
    let ids: Vec<&Value> = sources.iter().filter_map(|s| s.get("id")).collect();
    for row in rows {
        assert!(ids.contains(&row.get("source").unwrap()), "row cites an unknown source: {row:?}");
    }
    for bad in [
        "",
        "{",
        "[]",
        r#"{"target":"dos"}"#,
        r#"{"files":[1]}"#,
        r#"{"rules":[{"type":"nope"}]}"#,
        r#"{"rules":[{"type":"number","width":"2"}]}"#,
        r#"{"replacement":"ab"}"#,
    ] {
        assert!(api::plan_json(bad).is_err(), "{bad} should be refused");
    }
    println!("api: check, match, table and {} refused requests", 8);
}

#[test]
fn fuzz() {
    let mut r = Rng(0xF022);
    let seeds: Vec<String> = (0..20).map(|_| request(&mut r).0).collect();
    let mut ok = 0;
    let n = 30_000;
    for i in 0..n {
        let mut chars: Vec<char> = seeds[i % seeds.len()].chars().collect();
        for _ in 0..1 + r.below(6) {
            let at = r.below(chars.len() + 1);
            match r.below(5) {
                0 if at < chars.len() => {
                    chars.remove(at);
                }
                1 => chars
                    .insert(at, *r.pick(&['{', '}', '[', ']', '"', ',', ':', '\\', '0', '-', 'x', '가', '\u{301}'])),
                2 if at < chars.len() => chars[at] = *r.pick(&['"', '1', 'n', 't', ' ', '*', '?', '/', '\u{0}']),
                3 => chars.truncate(at),
                _ => {
                    let j = r.below(chars.len() + 1);
                    let (a, b) = (at.min(j), at.max(j));
                    let piece: Vec<char> = chars[a..b].to_vec();
                    chars.splice(a..a, piece);
                }
            }
        }
        let text: String = chars.into_iter().collect();
        if let Ok(out) = api::plan_json(&text) {
            ok += 1;
            let v = json::parse(&out).expect("plan output is JSON");
            let p = api::plan_from_value(&v).unwrap();
            // A repeated name is left out of the plan (and reported), so it keeps its name.
            let dups: Vec<&Value> = match v.get("issues") {
                Some(Value::Arr(is)) => is
                    .iter()
                    .filter(|i| i.get("code") == Some(&json::s("input_duplicate")))
                    .filter_map(|i| i.get("file"))
                    .collect(),
                _ => Vec::new(),
            };
            for (k, f) in p.files.iter().enumerate() {
                if !dups.contains(&&Value::Int(k as i64)) {
                    assert!(fname::is_valid(&f.to, p.target), "{:?} on {:?} from {text}", f.to, p.target);
                }
            }
            let _ = api::undo_json(&out).unwrap();
        }
        let _ = api::check_json(&text);
        let _ = api::match_json(&text);
        let _ = api::undo_json(&text);
    }
    println!("fuzz: {n} mutated requests without a panic ({ok} still valid and planned)");
}

#[test]
fn cli() {
    let bin = env!("CARGO_BIN_EXE_fname");
    let out = std::process::Command::new(bin)
        .args(["check", "--target", "windows", "CON.txt", "보고서.hwp"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));
    let text = String::from_utf8(out.stdout).unwrap();
    assert!(text.contains("reserved_name") && text.contains("문제 없음"), "{text}");
    let out = std::process::Command::new(bin)
        .args(["plan", "--target", "windows", "--rule", r#"{"type":"strip_copy"}"#, "--json", "a (1).txt", "a.txt"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let v = json::parse(&String::from_utf8(out.stdout).unwrap()).unwrap();
    let p = api::plan_from_value(&v).unwrap();
    assert_eq!(p.files[0].to, "a_2.txt");
    assert_eq!(p.target, Os::Windows);
    let out = std::process::Command::new(bin).arg("table").output().unwrap();
    assert!(String::from_utf8(out.stdout).unwrap().contains("learn.microsoft.com"));
    println!("cli: check, plan and table");
}
