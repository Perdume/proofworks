//! The product gate:
//!
//! - **same plan**: fname's own folder cases (crates/fname/tests/cases.rs) and seeded random
//!   requests, sent through the app's operation (`run("plan")`), give byte for byte
//!   `fname::api::plan_json` of the same request, the names fname's tests expect, steps that
//!   run on fname's model folder, and an undo that gives every name back. The requests and
//!   their plans are kept in apps/renamer/tests/golden.json, which the Node test holds the
//!   WebAssembly engine of the committed page to (`RENAMER_BLESS=1` rewrites it);
//! - **zip**: the records around the copies read back by `zipkit::read`: every name the
//!   plan's, every byte the original's, CRC-32 checked;
//! - **undo list**: the CSV of a plan read back (also re-saved in CP949) and checked against
//!   a folder: ready, a file gone, a name in the way;
//! - **tables**: the roster and the old → new table from the .xlsx and CP949 fixtures, and
//!   the roster plan built from them;
//! - **taken**: the capture time of a JPEG from its first bytes;
//! - **command line**: `apply` then `undo --apply` in a real folder, and `zip`.

use std::path::{Path, PathBuf};

use fname::json::{self, Value, int, obj, s};
use fname::{Os, simulate};
use renamer::run;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(root().join("apps/renamer/tests/fixtures").join(name)).unwrap()
}

fn meta(o: &renamer::Output) -> Value {
    json::parse(&o.meta).unwrap_or_else(|e| panic!("{e}: {}", o.meta))
}

fn strs(v: &Value) -> Vec<String> {
    match v {
        Value::Arr(a) => a.iter().map(|x| if let Value::Str(t) = x { t.clone() } else { panic!("{x:?}") }).collect(),
        _ => panic!("not a list: {v:?}"),
    }
}

fn field<'a>(v: &'a Value, path: &[&str]) -> &'a Value {
    let mut v = v;
    for k in path {
        v = v.get(k).unwrap_or_else(|| panic!("no {k}"));
    }
    v
}

fn roster_json() -> &'static str {
    r#"[{"id":"10201","name":"이민"},{"id":"10202","name":"이민수"},{"id":"10203","name":"김서연"},
        {"id":"10204","name":"김서연"},{"id":"10205","name":"박지호"},
        {"id":"10206","name":"최예린","aliases":["Yerin"]},{"id":"10207","name":"정하은"}]"#
}

fn q(t: &str) -> String {
    json::to_string(&s(t))
}

/// (name, request, the new names fname's tests expect).
fn cases() -> Vec<(&'static str, String, Option<Vec<&'static str>>)> {
    let nfd_hwpx = fname::nfd("10206 최예린.hwpx");
    let nfd_hwp = fname::nfd("보고서.HWP");
    vec![
        (
            "teacher_folder",
            format!(
                r#"{{"target":"windows","files":["이민수_독후감 최종(1).hwp","독후감_10203_김서연.hwp","김서연 독후감.hwp",
                "박지호 - 복사본.hwp","이민수_독후감.hwp","KakaoTalk_20260302_1234.jpg",{}],
                "rules":[{{"type":"template","pattern":"{{학번}}_{{이름}}_{{과제}}"}}],"roster":{},"vars":{{"과제":"독후감"}}}}"#,
                q(&nfd_hwpx),
                roster_json()
            ),
            Some(vec![
                "10202_이민수_독후감.hwp",
                "10203_김서연_독후감.hwp",
                "김서연 독후감.hwp",
                "10205_박지호_독후감.hwp",
                "10202_이민수_독후감_2.hwp",
                "KakaoTalk_20260302_1234.jpg",
                "10206_최예린_독후감.hwpx",
            ]),
        ),
        (
            "photos_by_date",
            r#"{"target":"all","files":[{"name":"IMG_0003.JPG","taken":"2026-03-02 09:00:00"},
                {"name":"IMG_0001.JPG","taken":"2026:03:01 10:00:00"},{"name":"IMG_0002.JPG","taken":"2026-03-02 08:00:00"},"메모.txt"],
                "rules":[{"type":"replace","find":"IMG_*","with":"사진","wildcard":true},
                {"type":"date","from":"taken","format":"YYYY-MM-DD","at":"prefix","sep":"_"},
                {"type":"number","start":1,"width":2,"at":"suffix","sep":"_","sort":"taken"},
                {"type":"ext_case","case":"lower"}]}"#
                .into(),
            Some(vec!["2026-03-02_사진_03.jpg", "2026-03-01_사진_01.jpg", "2026-03-02_사진_02.jpg", "메모_04.txt"]),
        ),
        (
            "cycles_and_chains",
            r#"{"target":"windows","files":["1.txt","2.txt","3.txt","a.txt","b.txt"],
                "rules":[{"type":"map","pairs":[["1.txt","2.txt"],["2.txt","3.txt"],["3.txt","1.txt"],["a.txt","b.txt"],["b.txt","c.txt"]]}]}"#
                .into(),
            Some(vec!["2.txt", "3.txt", "1.txt", "b.txt", "c.txt"]),
        ),
        (
            "mac_names_and_case",
            format!(r#"{{"target":"windows","files":[{},"사진.JPG"],"rules":[{{"type":"ext_case","case":"lower"}}]}}"#, q(&nfd_hwp)),
            Some(vec!["보고서.hwp", "사진.jpg"]),
        ),
        (
            "fixes_and_conflicts",
            r#"{"target":"windows","files":["CON.txt","보고서:최종.hwp","a.","목록.txt"],"existing":["CON_.txt","a"]}"#.into(),
            Some(vec!["CON__2.txt", "보고서_최종.hwp", "a_2", "목록.txt"]),
        ),
        (
            "copy_marks_numbered",
            r#"{"target":"windows","files":["보고서 최종(1).hwp","보고서 최종 - 복사본.hwp","보고서 최종.hwp","보고서 최종 복사본 2.hwp"],
                "rules":[{"type":"strip_copy"}]}"#
                .into(),
            Some(vec!["보고서 최종_4.hwp", "보고서 최종_2.hwp", "보고서 최종.hwp", "보고서 최종_3.hwp"]),
        ),
        (
            "bad_rules_are_reported",
            r#"{"target":"windows","files":["a.txt"],"rules":[{"type":"template","pattern":"{학번}_{모름}"},
                {"type":"replace","find":"","with":"x"},{"type":"insert","text":"ok_","at":"prefix"}]}"#
                .into(),
            Some(vec!["ok_a.txt"]),
        ),
        (
            "csv_undo_list",
            r#"{"target":"windows","files":["b.txt","a.txt","보고서, 최종.hwp"],
                "rules":[{"type":"map","pairs":[["a.txt","b.txt"],["b.txt","a.txt"],["보고서, 최종.hwp","=SUM(1).hwp"]]}]}"#
                .into(),
            None,
        ),
        (
            "roster_column_named_like_a_builtin",
            r#"{"target":"windows","files":["박지호 독후감.hwp","이민수_독후감.hwp","최예린.hwp","메모.txt"],
                "rules":[{"type":"template","pattern":"{번호}번_{이름}_{과제}"}],"vars":{"과제":"독후감"},
                "roster":[{"name":"이민수","fields":{"번호":"2"}},{"name":"김서연","fields":{"번호":"3"}},
                {"name":"박지호","fields":{"번호":"5"}},{"name":"최예린","fields":{"번호":"6"}}]}"#
                .into(),
            Some(vec!["5번_박지호_독후감.hwp", "2번_이민수_독후감.hwp", "6번_최예린_독후감.hwp", "메모.txt"]),
        ),
        // The app's own cases: the page's presets.
        (
            "homework_tidy",
            r#"{"target":"all","files":["보고서 최종(1).hwp","보고서 최종 (2).hwp","  과제   제출 .docx","사진.JPEG","desktop.ini"],
                "rules":[{"type":"strip_copy"},{"type":"trim","collapse":true},{"type":"spaces","to":"_"},{"type":"ext_case","case":"lower"}]}"#
                .into(),
            None,
        ),
        (
            "onedrive_upload",
            r#"{"target":"onedrive","files":["~$보고서.docx","_vti_test.txt","forms","a#b.txt","정리.lock","CON.txt"],"rules":[]}"#.into(),
            None,
        ),
        (
            "photos_modified_number",
            r#"{"target":"windows","files":[{"name":"KakaoTalk_20260302_1234.jpg","modified":"2026-03-02 12:34:00"},
                {"name":"KakaoTalk_20260301_0900.jpg","modified":"2026-03-01 09:00:00"},{"name":"메모.txt"}],
                "rules":[{"type":"insert","text":"현장학습","at":"replace"},
                {"type":"date","from":"either","format":"YYYYMMDD","at":"prefix","sep":"_"},
                {"type":"number","start":1,"width":3,"at":"suffix","sep":"-","sort":"modified"}]}"#
                .into(),
            None,
        ),
    ]
}

/// A small seeded generator (xorshift64*).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a>(&mut self, xs: &[&'a str]) -> &'a str {
        xs[self.below(xs.len())]
    }
}

fn random_request(r: &mut Rng) -> String {
    const STEMS: &[&str] = &[
        "보고서",
        "보고서 최종",
        "보고서 최종(1)",
        "보고서 - 복사본",
        "IMG_0001",
        "IMG_0002",
        "KakaoTalk_20260302_1234",
        "이민수_독후감",
        "10203 김서연",
        "김서연",
        "최예린 과제",
        "CON",
        "a:b",
        "공백  두칸 ",
        " 앞공백",
        "끝점.",
        "Yerin report",
        "스캔0001",
        "사진",
        "img",
        "IMG",
        "정하은_모둠",
        "10205",
        "~$임시",
        "x?y",
        "탭\t이름",
    ];
    const EXTS: &[&str] = &[".hwp", ".HWP", ".jpg", ".JPG", ".pdf", ".docx", "", ".hwpx", ".tar.gz"];
    const TARGETS: &[&str] = &["windows", "macos", "linux", "onedrive", "all"];
    let n = 1 + r.below(9);
    let mut files = Vec::new();
    let mut keys = std::collections::BTreeSet::new();
    let existing = if r.below(4) == 0 { vec!["보고서.hwp", "사진"] } else { Vec::new() };
    for e in &existing {
        keys.insert(fname::key(e, Os::All));
    }
    for i in 0..n {
        let mut name = format!("{}{}", r.pick(STEMS), r.pick(EXTS));
        if r.below(6) == 0 {
            name = fname::nfd(&name);
        }
        // names that one folder can hold together (on every system)
        if !keys.insert(fname::key(&name, Os::All)) {
            continue;
        }
        if r.below(3) == 0 {
            let d = format!("2026-0{}-{:02} {:02}:{:02}:00", 1 + r.below(9), 1 + r.below(28), r.below(24), r.below(60));
            files.push(obj([("name", s(&name)), (if i % 2 == 0 { "taken" } else { "modified" }, s(&d))]));
        } else {
            files.push(s(&name));
        }
    }
    let rules_pool = [
        r#"{"type":"strip_copy"}"#,
        r#"{"type":"trim"}"#,
        r#"{"type":"spaces","to":"_"}"#,
        r#"{"type":"underscores","to":" "}"#,
        r#"{"type":"ext_case","case":"lower"}"#,
        r#"{"type":"ext_case","case":"upper"}"#,
        r#"{"type":"replace","find":"IMG_*","with":"사진","wildcard":true}"#,
        r#"{"type":"replace","find":"보고서","with":"리포트"}"#,
        r#"{"type":"insert","text":"2학기_","at":"prefix"}"#,
        r#"{"type":"number","start":1,"width":2,"at":"suffix","sep":"_","sort":"name"}"#,
        r#"{"type":"date","from":"either","format":"YYYY-MM-DD","at":"prefix","sep":"_"}"#,
        r#"{"type":"template","pattern":"{학번}_{이름}_{과제}"}"#,
        r#"{"type":"map","pairs":[["보고서.hwp","사진.jpg"],["사진.jpg","보고서.hwp"],["IMG_0001.jpg","풍경"]]}"#,
    ];
    let k = r.below(4);
    let rules: Vec<&str> = (0..k).map(|_| rules_pool[r.below(rules_pool.len())]).collect();
    let roster = if rules.iter().any(|x| x.contains("template")) || r.below(4) == 0 { roster_json() } else { "null" };
    let existing = json::to_string(&Value::Arr(existing.iter().map(|e| s(e)).collect()));
    format!(
        r#"{{"target":"{}","files":{},"rules":[{}],"roster":{},"vars":{{"과제":"독후감"}},"existing":{}}}"#,
        r.pick(TARGETS),
        json::to_string(&Value::Arr(files)),
        rules.join(","),
        roster,
        existing
    )
}

fn names_of(req: &Value) -> Vec<String> {
    match req.get("files") {
        Some(Value::Arr(a)) => a
            .iter()
            .map(|f| match f {
                Value::Str(t) => t.clone(),
                o => match o.get("name") {
                    Some(Value::Str(t)) => t.clone(),
                    _ => panic!(),
                },
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// Plan through the app's operation; check it against fname and run it on the model folder.
fn check(name: &str, req: &str) -> Value {
    let out = run("plan", req.as_bytes(), b"{}");
    let m = meta(&out);
    assert!(m.get("error").is_none(), "{name}: {}", out.meta);
    let plan = field(&m, &["plan"]);
    let native = fname::api::plan_json(req).unwrap();
    assert_eq!(json::to_string(plan), native, "{name}: the app's plan is not fname's");
    // the undo list is the plan's CSV
    let p = fname::api::plan_from_value(plan).unwrap();
    assert_eq!(String::from_utf8(out.data.clone()).unwrap(), p.to_csv(), "{name}");
    let rv = json::parse(req).unwrap();
    let orig = names_of(&rv);
    let existing = match rv.get("existing") {
        Some(v @ Value::Arr(_)) => strs(v),
        _ => Vec::new(),
    };
    let after = simulate(&orig, &existing, &p.steps, p.order_key).unwrap_or_else(|e| panic!("{name}: {e:?}"));
    let to: Vec<String> = p.files.iter().map(|r| r.to.clone()).collect();
    assert_eq!(after, to, "{name}: steps do not give the planned names");
    let back = simulate(&after, &existing, &p.undo().steps, p.order_key).unwrap();
    assert_eq!(back, orig, "{name}: undo");
    // the undo operation on the CSV gives the same undo, and the folder after allows it
    let mut names = after.clone();
    names.extend(existing.iter().cloned());
    let opts = json::to_string(&obj([
        ("target", s(p.target.name())),
        ("names", Value::Arr(names.iter().map(|n| s(n)).collect())),
    ]));
    let u = meta(&run("undo", &out.data, opts.as_bytes()));
    if p.steps.is_empty() {
        assert!(u.get("error").is_some());
    } else {
        assert_eq!(field(&u, &["check", "ready"]), &Value::Bool(true), "{name}: {}", json::to_string(&u));
        let up = fname::api::plan_from_value(field(&u, &["plan"])).unwrap();
        let r = simulate(&after, &existing, &up.steps, p.order_key)
            .unwrap_or_else(|e| panic!("{name}: {e:?} {req} {}", json::to_string(&u)));
        assert_eq!(r, orig, "{name}: undo from the CSV");
    }
    // the view counts what the plan says
    let changed = p.files.iter().filter(|r| r.changed()).count() as i64;
    assert_eq!(field(&m, &["view", "counts", "changed"]), &Value::Int(changed));
    obj([
        ("name", s(name)),
        ("request", rv),
        ("plan", plan.clone()),
        ("view", field(&m, &["view"]).clone()),
        ("csv", s(&p.to_csv())),
        ("after", Value::Arr(after.iter().map(|n| s(n)).collect())),
    ])
}

#[test]
fn same_plan_as_fname_and_golden() {
    let mut golden = Vec::new();
    for (name, req, want) in cases() {
        let g = check(name, &req);
        if let Some(want) = want {
            let to: Vec<String> = match field(&g, &["plan", "files"]) {
                Value::Arr(a) => {
                    a.iter().map(|f| if let Some(Value::Str(t)) = f.get("to") { t.clone() } else { panic!() }).collect()
                }
                _ => panic!(),
            };
            assert_eq!(to, want, "{name}");
        }
        golden.push(g);
    }
    let mut r = Rng(0x5EED_2026_1209);
    let n = 400;
    for i in 0..n {
        let req = random_request(&mut r);
        let g = check(&format!("random {i}"), &req);
        if i < 60 {
            golden.push(g);
        }
    }
    // the teacher folder's preview: who handed nothing in, who handed in twice, marks
    let t = &golden[0];
    let missing: Vec<String> = match field(t, &["view", "missing"]) {
        Value::Arr(a) => {
            a.iter().map(|p| if let Some(Value::Str(n)) = p.get("name") { n.clone() } else { panic!() }).collect()
        }
        _ => panic!(),
    };
    assert_eq!(missing, ["이민", "김서연", "정하은"]);
    let marks = |f: usize| {
        strs(field(
            &match field(t, &["view", "files"]) {
                Value::Arr(a) => a[f].clone(),
                _ => panic!(),
            },
            &["marks"],
        ))
    };
    assert_eq!(marks(2), ["check"]);
    assert_eq!(marks(4), ["clash", "twice"]);
    assert_eq!(marks(5), ["none"]);
    assert!(marks(6).is_empty() || marks(6) == ["mac"], "{:?}", marks(6));
    let text = json::to_string(&obj([("cases", Value::Arr(golden))])) + "\n";
    let path = root().join("apps/renamer/tests/golden.json");
    if std::env::var_os("RENAMER_BLESS").is_some() {
        std::fs::write(&path, &text).unwrap();
    } else {
        let have = std::fs::read_to_string(&path).expect("apps/renamer/tests/golden.json (RENAMER_BLESS=1 writes it)");
        assert!(
            have == text,
            "apps/renamer/tests/golden.json is stale: run RENAMER_BLESS=1 cargo test -p renamer --test gate"
        );
    }
    println!(
        "gate: {} fname cases and {n} random requests: the app's plan is fname's, steps and undo run",
        cases().len()
    );
}

#[test]
fn zip_reads_back() {
    let req = &cases()[0].1;
    let m = meta(&run("plan", req.as_bytes(), b"{}"));
    let p = fname::api::plan_from_value(field(&m, &["plan"])).unwrap();
    let data: Vec<Vec<u8>> =
        (0..p.files.len()).map(|i| format!("파일 {i} 내용\n").repeat(i * 37 + 1).into_bytes()).collect();
    let members: Vec<Value> = p
        .files
        .iter()
        .zip(&data)
        .map(|(r, d)| {
            obj([
                ("name", s(&r.to)),
                ("size", int(d.len())),
                ("crc32", int(zipkit::crc32::crc32(d))),
                ("local", s("2026-03-02 14:30:16")),
                ("unix", int(1_772_429_416i64)),
            ])
        })
        .collect();
    let opts = json::to_string(&obj([("members", Value::Arr(members))]));
    let z = run("zip", b"", opts.as_bytes());
    let zm = meta(&z);
    let lens: Vec<usize> = match field(&zm, &["headers"]) {
        Value::Arr(a) => a.iter().map(|x| if let Value::Int(n) = x { *n as usize } else { panic!() }).collect(),
        _ => panic!(),
    };
    let mut archive = Vec::new();
    let mut at = 0;
    for (l, d) in lens.iter().zip(&data) {
        archive.extend_from_slice(&z.data[at..at + l]);
        at += l;
        archive.extend_from_slice(d);
    }
    archive.extend_from_slice(&z.data[at..]);
    assert_eq!(field(&zm, &["total"]), &Value::Int(archive.len() as i64));
    let a = zipkit::read::Archive::open(&archive[..]).unwrap();
    assert_eq!(a.entries.len(), p.files.len());
    for ((e, r), d) in a.entries.iter().zip(&p.files).zip(&data) {
        assert_eq!(std::str::from_utf8(&e.name).unwrap(), r.to);
        assert!(e.utf8_flag());
        assert_eq!(&a.extract(&archive[..], e, 1 << 20).unwrap(), d);
        assert_eq!(e.mtime_unix(), Some(1_772_429_416));
    }
    // the same names twice is refused
    let dup = r#"{"members":[{"name":"a","size":0,"crc32":0},{"name":"a","size":0,"crc32":0}]}"#;
    assert!(meta(&run("zip", b"", dup.as_bytes())).get("error").is_some());
    println!("zip: {} copies read back by zipkit", a.entries.len());
}

#[test]
fn undo_list_checks_the_folder() {
    let req = &cases()[2].1; // a cycle and a chain
    let out = run("plan", req.as_bytes(), b"{}");
    let after = ["2.txt", "3.txt", "1.txt", "b.txt", "c.txt"];
    let opts = |names: &[&str]| json::to_string(&obj([("names", Value::Arr(names.iter().map(|n| s(n)).collect()))]));
    let u = meta(&run("undo", &out.data, opts(&after).as_bytes()));
    assert_eq!(field(&u, &["check", "ready"]), &Value::Bool(true));
    // a file gone
    let u = meta(&run("undo", &out.data, opts(&["2.txt", "3.txt", "1.txt", "b.txt"]).as_bytes()));
    assert_eq!(field(&u, &["check", "ready"]), &Value::Bool(false));
    assert_eq!(strs(field(&u, &["check", "absent"])), ["c.txt"]);
    // a new file where an old name goes back
    let u = meta(&run("undo", &out.data, opts(&["2.txt", "3.txt", "1.txt", "b.txt", "c.txt", "A.TXT"]).as_bytes()));
    assert_eq!(field(&u, &["check", "ready"]), &Value::Bool(false));
    assert!(matches!(field(&u, &["check", "blocked"]), Value::Str(_)));
    // Excel re-saved the list as CP949 without the BOM: still read
    let text = String::from_utf8(out.data.clone()).unwrap();
    let cp949 = hanenc_encode(text.trim_start_matches('\u{feff}'));
    let u = meta(&run("undo", &cp949, opts(&after).as_bytes()));
    assert_eq!(field(&u, &["check", "ready"]), &Value::Bool(true), "{}", json::to_string(&u));
    // a plan JSON works as well as the CSV
    let m = meta(&out);
    let pj = json::to_string(field(&m, &["plan"]));
    let u = meta(&run("undo", pj.as_bytes(), opts(&after).as_bytes()));
    assert_eq!(field(&u, &["check", "ready"]), &Value::Bool(true));
    // not a list
    assert!(meta(&run("undo", b"hello", b"{}")).get("error").is_some());
}

/// Hangul syllables and ASCII to CP949 (enough for the lists above).
fn hanenc_encode(t: &str) -> Vec<u8> {
    let mut out = Vec::new();
    for c in t.chars() {
        if c.is_ascii() {
            out.push(c as u8);
            continue;
        }
        let mut found = false;
        for hi in 0x81u16..=0xFE {
            for lo in 0x41u16..=0xFE {
                let b = [hi as u8, lo as u8];
                let d = hanenc::decode_as(&b, hanenc::Encoding::Cp949).text;
                if d.chars().count() == 1 && d.starts_with(c) {
                    out.extend_from_slice(&b);
                    found = true;
                    break;
                }
            }
            if found {
                break;
            }
        }
        assert!(found, "{c} not in CP949");
    }
    out
}

#[test]
fn tables_from_files() {
    let m = meta(&run("table", &fixture("명단.xlsx"), br#"{"as":"roster"}"#));
    assert_eq!(field(&m, &["header_row"]), &Value::Int(1));
    let people = field(&m, &["people"]).clone();
    let Value::Arr(ps) = &people else { panic!() };
    assert_eq!(ps.len(), 7);
    assert_eq!(strs(field(&ps[5], &["aliases"])), ["Yerin"]);
    // the roster from the .xlsx plans the teacher folder as the hand-written one does
    let files = r#"["이민수_독후감 최종(1).hwp","독후감_10203_김서연.hwp","김서연 독후감.hwp","박지호 - 복사본.hwp","yerin-report.docx"]"#;
    let req = format!(
        r#"{{"target":"windows","files":{files},"rules":[{{"type":"template","pattern":"{{번호}}번_{{이름}}_{{과제}}"}}],"roster":{},"vars":{{"과제":"독후감"}}}}"#,
        json::to_string(&people)
    );
    let p = meta(&run("plan", req.as_bytes(), b"{}"));
    let to: Vec<String> = match field(&p, &["plan", "files"]) {
        Value::Arr(a) => {
            a.iter().map(|f| if let Some(Value::Str(t)) = f.get("to") { t.clone() } else { panic!() }).collect()
        }
        _ => panic!(),
    };
    assert_eq!(
        to,
        [
            "2번_이민수_독후감.hwp",
            "3번_김서연_독후감.hwp",
            "김서연 독후감.hwp",
            "5번_박지호_독후감.hwp",
            "6번_최예린_독후감.docx"
        ]
    );
    // the old -> new table, in .xlsx and in CP949 CSV, widened by the folder's names
    let names = r#"{"as":"map","names":["스캔0001.pdf","스캔0002.pdf","스캔0003.pdf","IMG_0001.JPG"]}"#;
    for f in ["대응표.xlsx", "대응표-cp949.csv"] {
        let m = meta(&run("table", &fixture(f), names.as_bytes()));
        assert_eq!(field(&m, &["header"]), &Value::Bool(true), "{f}");
        let Value::Arr(pairs) = field(&m, &["pairs"]) else { panic!() };
        let pairs: Vec<Vec<String>> = pairs.iter().map(strs).collect();
        assert_eq!(
            pairs,
            [
                ["스캔0001.pdf", "가정통신문_3월"],
                ["스캔0002.pdf", "가정통신문_4월.pdf"],
                ["IMG_0001.JPG", "현장학습_01.jpg"],
                ["없는파일.hwp", "무엇.hwp"]
            ],
            "{f}"
        );
        let Value::Arr(w) = field(&m, &["widened"]) else { panic!() };
        assert_eq!(w.len(), 1, "{f}");
        let Value::Arr(sk) = field(&m, &["skipped"]) else { panic!() };
        assert_eq!(sk.len(), 1, "{f}");
        let req = format!(
            r#"{{"target":"windows","files":["스캔0001.pdf","스캔0002.pdf","스캔0003.pdf","IMG_0001.JPG"],"rules":[{{"type":"map","pairs":{}}}]}}"#,
            json::to_string(field(&m, &["pairs"]))
        );
        let p = meta(&run("plan", req.as_bytes(), b"{}"));
        let to: Vec<String> = match field(&p, &["plan", "files"]) {
            Value::Arr(a) => {
                a.iter().map(|f| if let Some(Value::Str(t)) = f.get("to") { t.clone() } else { panic!() }).collect()
            }
            _ => panic!(),
        };
        assert_eq!(to, ["가정통신문_3월.pdf", "가정통신문_4월.pdf", "스캔0003.pdf", "현장학습_01.jpg"], "{f}");
        let notes = json::to_string(field(&p, &["view", "notes"]));
        assert!(notes.contains("map_unused") && notes.contains("없는파일.hwp"), "{notes}");
    }
    // pasted cells
    let m = meta(&run("table", "학번\t이름\n1\t가\n".as_bytes(), br#"{"as":"roster"}"#));
    assert_eq!(field(&m, &["format"]), &s("tsv"));
    // errors are metadata
    assert!(meta(&run("table", b"PK\x03\x04garbage", b"{}")).get("error").is_some());
    assert!(meta(&run("table", "그냥 글".as_bytes(), br#"{"as":"map"}"#)).get("error").is_some());
}

/// A JPEG whose EXIF says DateTimeOriginal 2026:03:02 14:30:15.
pub fn jpeg_taken() -> Vec<u8> {
    let mut t: Vec<u8> = Vec::new();
    t.extend_from_slice(b"II*\0");
    t.extend_from_slice(&8u32.to_le_bytes());
    let entry = |t: &mut Vec<u8>, tag: u16, typ: u16, count: u32, val: u32| {
        t.extend_from_slice(&tag.to_le_bytes());
        t.extend_from_slice(&typ.to_le_bytes());
        t.extend_from_slice(&count.to_le_bytes());
        t.extend_from_slice(&val.to_le_bytes());
    };
    // IFD0 at 8: one entry (ExifIFD -> 26), next 0; Exif IFD at 26: one entry (DTO -> 44)
    t.extend_from_slice(&1u16.to_le_bytes());
    entry(&mut t, 0x8769, 4, 1, 26);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(&1u16.to_le_bytes());
    entry(&mut t, 0x9003, 2, 20, 44);
    t.extend_from_slice(&0u32.to_le_bytes());
    t.extend_from_slice(b"2026:03:02 14:30:15\0");
    let mut v = vec![0xFF, 0xD8, 0xFF, 0xE1];
    v.extend_from_slice(&((2 + 6 + t.len()) as u16).to_be_bytes());
    v.extend_from_slice(b"Exif\0\0");
    v.extend_from_slice(&t);
    // a cut-off rest: the page only sends the first bytes
    v.extend_from_slice(&[0xFF, 0xDB, 0x00, 0x43, 0x00, 1, 1, 1]);
    v
}

#[test]
fn taken_from_the_first_bytes() {
    let m = meta(&run("taken", &jpeg_taken(), b"{}"));
    assert_eq!(field(&m, &["taken"]), &s("2026:03:02 14:30:15"), "{}", json::to_string(&m));
    assert_eq!(field(&m, &["format"]), &s("jpeg"));
    let m = meta(&run("taken", b"not a photo", b"{}"));
    assert_eq!(field(&m, &["taken"]), &Value::Null);
}

#[test]
fn crc_in_chunks_and_errors_as_metadata() {
    let data: Vec<u8> = (0..100_000u32).map(|i| (i * 7 % 251) as u8).collect();
    for (k, c) in data.chunks(30_000).enumerate() {
        let last = (k + 1) * 30_000 >= data.len();
        let m = meta(&run("crc", c, format!(r#"{{"id":7,"final":{last}}}"#).as_bytes()));
        if last {
            assert_eq!(field(&m, &["crc32"]), &int(zipkit::crc32::crc32(&data)));
            assert_eq!(field(&m, &["size"]), &int(data.len()));
        }
    }
    for (op, input, opts) in
        [("plan", &b"{"[..], &b"{}"[..]), ("plan", b"{}", b"{"), ("nope", b"", b"{}"), ("plan", b"\xff", b"{}")]
    {
        let m = meta(&run(op, input, opts));
        assert!(m.get("error").is_some(), "{op}");
    }
    // an empty request is an empty plan, not an error
    let m = meta(&run("plan", b"{}", b""));
    assert_eq!(field(&m, &["view", "counts", "changed"]), &Value::Int(0));
}

fn bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_renamer"))
}

#[test]
fn command_line_apply_undo_zip() {
    let tmp = std::env::temp_dir().join(format!("renamer-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    let dir = tmp.join("과제");
    std::fs::create_dir_all(dir.join("하위폴더")).unwrap();
    let names =
        ["이민수_독후감 최종(1).hwp", "독후감_10203_김서연.hwp", "박지호 - 복사본.hwp", "IMG_0001.JPG", "메모.txt"];
    for (i, n) in names.iter().enumerate() {
        let body = if n.ends_with(".JPG") { jpeg_taken() } else { format!("{i}").into_bytes() };
        std::fs::write(dir.join(n), body).unwrap();
    }
    let req = tmp.join("req.json");
    std::fs::write(
        &req,
        format!(
            r#"{{"target":"windows","rules":[{{"type":"template","pattern":"{{학번}}_{{이름}}_{{과제}}"}},{{"type":"date","from":"taken","format":"YYYY-MM-DD","at":"prefix","sep":"_"}}],"roster":{},"vars":{{"과제":"독후감"}}}}"#,
            roster_json()
        ),
    )
    .unwrap();
    let out = std::process::Command::new(bin()).args(["plan"]).arg(&req).arg(&dir).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let m = json::parse(std::str::from_utf8(&out.stdout).unwrap()).unwrap();
    let files = json::to_string(field(&m, &["plan", "files"]));
    assert!(files.contains("2026-03-02_IMG_0001.JPG"), "{files}"); // EXIF date from the photo
    assert!(files.contains("10202_이민수_독후감.hwp"), "{files}");
    // zip: copies, the folder untouched
    let zip = tmp.join("copies.zip");
    let st = std::process::Command::new(bin()).args(["zip"]).arg(&req).arg(&dir).arg("-o").arg(&zip).status().unwrap();
    assert!(st.success());
    let zb = std::fs::read(&zip).unwrap();
    let a = zipkit::read::Archive::open(&zb[..]).unwrap();
    let mut zn: Vec<String> = a.entries.iter().map(|e| String::from_utf8(e.name.clone()).unwrap()).collect();
    zn.sort();
    assert_eq!(
        zn,
        [
            "10202_이민수_독후감.hwp",
            "10203_김서연_독후감.hwp",
            "10205_박지호_독후감.hwp",
            "2026-03-02_IMG_0001.JPG",
            "메모.txt"
        ]
    );
    // apply, then undo from the list
    let undo = tmp.join("되돌리기.csv");
    let st =
        std::process::Command::new(bin()).args(["apply"]).arg(&req).arg(&dir).arg("-o").arg(&undo).status().unwrap();
    assert!(st.success());
    let mut now: Vec<String> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    now.sort();
    let mut want = zn.clone();
    want.push("하위폴더".into());
    want.sort();
    assert_eq!(now, want);
    let st = std::process::Command::new(bin()).args(["undo"]).arg(&undo).arg(&dir).arg("--apply").output().unwrap();
    assert!(st.status.success(), "{}", String::from_utf8_lossy(&st.stderr));
    let mut back: Vec<String> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    back.sort();
    let mut orig: Vec<String> = names.iter().map(|s| s.to_string()).collect();
    orig.push("하위폴더".into());
    orig.sort();
    assert_eq!(back, orig);
    // undo again: the names are not there any more
    let st = std::process::Command::new(bin()).args(["undo"]).arg(&undo).arg(&dir).output().unwrap();
    assert_eq!(st.status.code(), Some(1));
    std::fs::remove_dir_all(&tmp).unwrap();
    println!("cli: plan, zip, apply and undo --apply in a real folder");
}
