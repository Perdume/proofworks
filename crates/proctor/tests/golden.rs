//! `apps/proctor/tests/golden.json`: inputs and the native engine's answers, byte for byte.
//! The Node test (`apps/proctor/tests/dist.test.js`) runs the same inputs through the
//! WebAssembly engine in the committed pages and must get the same bytes.
//!
//!   PROCTOR_GOLDEN=write cargo test -p proctor --test golden    # rewrite the file
//!   cargo test -p proctor --test golden                         # compare

use proctor::json::{self, Json, push_str};

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(data: &[u8]) -> String {
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(B64[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn root() -> String {
    format!("{}/../..", env!("CARGO_MANIFEST_DIR"))
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn cases() -> Vec<(&'static str, Vec<u8>, String)> {
    let easy = String::from_utf8(fixture("easy.json")).unwrap();
    let tight = String::from_utf8(fixture("tight.json")).unwrap();
    let solved = json::parse(&proctor::run("solve", easy.as_bytes(), b"").meta).unwrap();
    let mut duties = String::new();
    json::write(&mut duties, solved.get("duties").unwrap());
    let with = |extra: &str| format!("{{\"problem\":{easy},\"duties\":{duties},\"title\":\"여유중학교 2학기 기말고사\",\"stamp\":\"20261201T000000Z\"{extra}}}");
    // a hand edit that breaks the homeroom rule: the first duty given to a teacher of that room
    let p = proctor::problem::from_json(&json::parse(&easy).unwrap()).unwrap();
    let mut ds = proctor::duties_from(solved.get("duties").unwrap(), &p).unwrap();
    if let Some(i) = ds.iter().position(|d| matches!(d.place, proctor::problem::Place::Room(r) if p.teachers.iter().any(|t| t.homeroom == Some(r)))) {
        let r = match ds[i].place {
            proctor::problem::Place::Room(r) => r,
            _ => unreachable!(),
        };
        ds[i].teacher = p.teachers.iter().position(|t| t.homeroom == Some(r)).unwrap();
    }
    let mut edited = String::from("[");
    for (k, d) in ds.iter().enumerate() {
        if k > 0 {
            edited.push(',');
        }
        proctor::problem::duty_json(&mut edited, &p, d);
    }
    edited.push(']');
    // a clash only SAT can find (no counting reason): three teachers, two rooms, three
    // periods, never two in a row (the middle period takes two, who then miss both others)
    let tiny = r#"{"exams":[{"day":"2026-12-14","period":1,"grade":1,"subject":"국어"},{"day":"2026-12-14","period":2,"grade":1,"subject":"수학"},{"day":"2026-12-14","period":3,"grade":1,"subject":"영어"}],"rooms":[{"name":"1-1","grade":1},{"name":"1-2","grade":1}],"teachers":[{"name":"김하늘","subjects":["과학"]},{"name":"이바다","subjects":["사회"]},{"name":"박산","subjects":["음악"]}],"rules":{"own_subject":"slot","max_consecutive":1}}"#;
    // parent proctors (학부모 감독): 부감독 only, away from their child's class's room, the
    // duties they take; the fixture with a 부감독 post in each first-grade room and up to
    // three duties a day, in a row too
    let mut fam = json::parse(&easy).unwrap();
    if let Json::Obj(o) = &mut fam {
        for (k, v) in o.iter_mut() {
            if let (Json::Obj(rules), "rules") = (&mut *v, k.as_str()) {
                rules.retain(|x| x.0 != "max_per_day" && x.0 != "max_consecutive");
                rules.push(("max_per_day".into(), Json::Num(3.0)));
                rules.push(("max_consecutive".into(), Json::Num(3.0)));
            }
            if k == "rooms" {
                if let Json::Arr(rooms) = v {
                    for r in rooms {
                        let first = r.get("name").and_then(Json::as_str).is_some_and(|n| n.starts_with("1-"));
                        if let (Json::Obj(f), true) = (r, first) {
                            f.retain(|x| x.0 != "assistant");
                            f.push(("assistant".into(), Json::Num(1.0)));
                        }
                    }
                }
            }
        }
        o.push(("parents".into(), json::parse(r#"[{"name":"김민지","child":"1-1","available":"12/14"},{"name":"이수진","child":"20203","available":["12/15 1,2교시"],"duties":1},{"name":"박지훈","duties":2}]"#).unwrap()));
    }
    let mut parents = String::new();
    json::write(&mut parents, &fam);
    // 바뀐 곳만 고치기: the teacher of the first duty exempt after the rota went out, the
    // saved work file as the timetable to keep
    let mut away = json::parse(&easy).unwrap();
    if let Some(Json::Obj(t)) = away.get("teachers").and_then(Json::as_arr).map(|ts| ts[ds[0].teacher].clone()) {
        let mut t = t;
        t.retain(|x| x.0 != "reduce");
        t.push(("reduce".into(), Json::Num(100.0)));
        if let Json::Obj(o) = &mut away {
            for (k, v) in o.iter_mut() {
                if let (Json::Arr(ts), "teachers") = (&mut *v, k.as_str()) {
                    ts[ds[0].teacher] = Json::Obj(t.clone());
                }
            }
            o.push(("from".into(), Json::Obj(vec![("proctor".into(), Json::Num(1.0)), ("problem".into(), json::parse(&easy).unwrap()), ("duties".into(), solved.get("duties").unwrap().clone())])));
        }
    }
    let mut repair = String::new();
    json::write(&mut repair, &away);
    // 지난 감독: the first timetable's counts as the duties before the same exams again (the
    // first teacher left blank: the others' average), its timetable and workbook
    let mut again = json::parse(&easy).unwrap();
    if let Json::Obj(o) = &mut again {
        for (k, v) in o.iter_mut() {
            if let (Json::Arr(ts), "teachers") = (&mut *v, k.as_str()) {
                for (t, x) in ts.iter_mut().enumerate().skip(1) {
                    if let Json::Obj(f) = x {
                        f.push(("prior".into(), Json::Str(format!("{}번", ds.iter().filter(|d| d.teacher == t).count()))));
                    }
                }
            }
        }
    }
    let mut year = String::new();
    json::write(&mut year, &again);
    let second = json::parse(&proctor::run("solve", year.as_bytes(), b"").meta).unwrap();
    let mut year_duties = String::new();
    json::write(&mut year_duties, second.get("duties").unwrap());
    vec![
        ("prepare", easy.clone().into_bytes(), String::new()),
        ("solve", easy.clone().into_bytes(), String::new()),
        ("solve", tight.into_bytes(), String::new()),
        ("solve", fixture("impossible.json"), String::new()),
        ("solve", tiny.as_bytes().to_vec(), String::new()),
        ("check", with("").into_bytes(), String::new()),
        ("check", format!("{{\"problem\":{easy},\"duties\":{edited}}}").into_bytes(), String::new()),
        ("xlsx", with("").into_bytes(), String::new()),
        ("ics", with(",\"teacher\":1").into_bytes(), String::new()),
        ("ics", with("").into_bytes(), String::new()),
        ("template", Vec::new(), String::new()),
        ("read", fixture("easy.xlsx"), String::new()),
        ("read", "이름\t과목\t담임\t감면\t제외\n김하늘\t국어\t1-1\t\t12/15\n".as_bytes().to_vec(), String::from("{\"kind\":\"teachers\"}")),
        ("prepare", parents.clone().into_bytes(), String::new()),
        ("solve", parents.into_bytes(), String::new()),
        ("read", "이름\t자녀 반\t올 수 있는 날짜·교시\t횟수\n김민지\t1-1\t12/14\t\n".as_bytes().to_vec(), String::new()),
        ("solve", repair.clone().into_bytes(), String::new()),
        ("xlsx", format!("{{\"problem\":{repair},\"duties\":{duties},\"title\":\"결원 대체\"}}").into_bytes(), String::new()),
        ("prepare", year.clone().into_bytes(), String::new()),
        ("solve", year.clone().into_bytes(), String::new()),
        ("xlsx", format!("{{\"problem\":{year},\"duties\":{year_duties},\"title\":\"한 해 누적\"}}").into_bytes(), String::new()),
        ("read", "이름\t과목\t지난 감독\n김하늘\t국어\t2+1\n이바다\t수학\t\n".as_bytes().to_vec(), String::new()),
        // 맞바꾸기 찾기: who could take a duty, on the first timetable and on the year's
        ("offers", with(",\"duty\":5").into_bytes(), String::new()),
        ("offers", format!("{{\"problem\":{year},\"duties\":{year_duties},\"duty\":0}}").into_bytes(), String::new()),
    ]
}

#[test]
fn golden() {
    let path = format!("{}/apps/proctor/tests/golden.json", root());
    let mut out = String::from("[\n");
    for (i, (op, input, opts)) in cases().iter().enumerate() {
        let o = proctor::run(op, input, opts.as_bytes());
        if i > 0 {
            out.push_str(",\n");
        }
        out.push_str("{\"op\":");
        push_str(&mut out, op);
        out.push_str(",\"opts\":");
        push_str(&mut out, opts);
        out.push_str(",\"input\":");
        push_str(&mut out, &b64(input));
        out.push_str(",\"meta\":");
        push_str(&mut out, &o.meta);
        out.push_str(",\"data\":");
        push_str(&mut out, &b64(&o.data));
        out.push('}');
    }
    out.push_str("\n]\n");
    // the cases cover every status
    for want in ["\\\"status\\\":\\\"assigned\\\"", "\\\"status\\\":\\\"conflict\\\"", "\\\"verified\\\":true", "\\\"ok\\\":false", "\\\"changes\\\":[{"] {
        assert!(out.contains(want), "golden cases lack {want}");
    }
    if std::env::var("PROCTOR_GOLDEN").as_deref() == Ok("write") {
        std::fs::write(&path, &out).unwrap();
        println!("golden: wrote {path}");
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    assert!(have == out, "apps/proctor/tests/golden.json is stale: run PROCTOR_GOLDEN=write cargo test -p proctor --test golden");
    let n = json::parse(&have).ok().and_then(|j| j.as_arr().map(<[Json]>::len)).unwrap_or(0);
    println!("golden: {n} native answers match apps/proctor/tests/golden.json");
}
