//! Golden answers of the native engine for apps/seatplan/tests/golden.json. The Node test
//! (apps/seatplan/tests/dist.test.js) runs the same inputs through the WebAssembly engine in
//! the committed pages and must get the same metadata and bytes: same arrangement for the
//! same seed, same clash, same files.
//!
//!   cargo test -p seatplan --test golden                       compare
//!   SEATPLAN_BLESS=1 cargo test -p seatplan --test golden      rewrite golden.json

use seatplan::json::{self, Json, push_str};

const FIX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/seatplan/tests/fixtures/");
const GOLDEN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/seatplan/tests/golden.json");

fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::new();
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for k in 0..4 {
            if k <= c.len() {
                s.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn class(n: usize, levels: bool) -> String {
    let names = ["김민준", "이서연", "박지호", "최유나", "정도윤", "강하은", "조시우", "윤지아", "장예준", "임수아", "한주원", "오채원", "서건우", "신다은", "권현우", "황서윤", "안우진", "송지유", "류준서", "홍하린", "전민재", "고은서", "문태윤", "양소율", "김민준", "배지환", "노하율", "심재윤", "곽나은", "엄도현"];
    let lv = ["상", "중", "하"];
    let mut s = String::from("[");
    for i in 0..n {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            r#"{{"name":"{}","number":"{}","gender":"{}","level":"{}"}}"#,
            names[i % names.len()],
            i + 1,
            if (i * 7) % 3 == 0 { "여" } else { "남" },
            if levels { lv[(i * 5) % 3] } else { "" }
        ));
    }
    s + "]"
}

/// (op, input) pairs.
fn cases() -> Vec<(&'static str, Vec<u8>)> {
    let mut v: Vec<(&'static str, Vec<u8>)> = Vec::new();
    for f in ["roster-openpyxl.xlsx", "roster-cp949.csv", "roster-paste.tsv", "roster-lines.txt"] {
        v.push(("roster", std::fs::read(format!("{FIX}{f}")).unwrap()));
    }
    v.push(("roster", "번호\t이름\t성별\n1\t김민준\t남\n2\t이서연\t여\n".as_bytes().to_vec()));
    let c30 = class(30, true);
    let c24 = class(24, false);
    let problems = vec![
        // seats: rules of every kind, mixed partners, unused seats at the back, three seeds
        format!(r#"{{"mode":"seats","students":{c30},"layout":{{"rows":6,"cols":6,"pair":2,"empty":[[5,0]]}},"rules":[{{"type":"apart","a":0,"b":1}},{{"type":"apart","a":2,"b":3}},{{"type":"together","a":4,"b":5}},{{"type":"front","student":6,"rows":2}},{{"type":"seat","student":7,"row":0,"col":3}}],"balance":{{"gender":true,"level":true}},"seed":1}}"#),
        format!(r#"{{"mode":"seats","students":{c30},"layout":{{"rows":6,"cols":6,"pair":2}},"rules":[{{"type":"apart","a":0,"b":1}}],"balance":{{"gender":true}},"seed":2}}"#),
        format!(r#"{{"mode":"seats","students":{c24},"layout":{{"rows":4,"cols":6,"pair":3}},"rules":[{{"type":"together","a":0,"b":1}},{{"type":"together","a":1,"b":2}}],"seed":3}}"#),
        format!(r#"{{"mode":"seats","students":{c24},"layout":{{"rows":5,"cols":5,"pair":1}},"rules":[{{"type":"together","a":0,"b":1}}],"seed":4,"balance":{{"gender":true}}}}"#),
        // groups: balance both, a fixed group, previous pairs hard and soft
        format!(r#"{{"mode":"groups","students":{c30},"groups":{{"count":6}},"rules":[{{"type":"apart","a":0,"b":1}},{{"type":"together","a":2,"b":3}},{{"type":"group","student":4,"group":5}}],"balance":{{"gender":true,"level":true}},"seed":5}}"#),
        format!(r#"{{"mode":"groups","students":{c30},"groups":{{"size":4}},"balance":{{"gender":true}},"previous":[{{"label":"1학기","mode":"groups","pairs":[["이서연","박지호"],["최유나","정도윤"],[{{"name":"김민준","number":"1"}},"이서연"]]}}],"avoid_previous":"soft","seed":6}}"#),
        format!(r#"{{"mode":"groups","students":{c30},"groups":{{"size":4}},"previous":[{{"label":"1학기","mode":"groups","pairs":[["이서연","박지호"],["최유나","정도윤"]]}}],"seed":7}}"#),
        // clashes: a SAT core with a proof, a counting clash, unused seats vs a back seat
        format!(r#"{{"mode":"seats","students":{c24},"layout":{{"rows":4,"cols":6,"pair":2}},"rules":[{{"type":"together","a":0,"b":1}},{{"type":"together","a":0,"b":2}},{{"type":"apart","a":5,"b":6}}],"seed":8}}"#),
        format!(r#"{{"mode":"seats","students":{c24},"layout":{{"rows":4,"cols":6,"pair":2}},"rules":[{{"type":"front","student":0,"rows":1}},{{"type":"front","student":1,"rows":1}},{{"type":"front","student":2,"rows":1}},{{"type":"front","student":3,"rows":1}},{{"type":"front","student":4,"rows":1}},{{"type":"front","student":5,"rows":1}},{{"type":"front","student":6,"rows":1}}],"seed":9}}"#),
        format!(r#"{{"mode":"seats","students":{c24},"layout":{{"rows":5,"cols":6,"pair":2}},"rules":[{{"type":"seat","student":0,"row":4,"col":0}}],"seed":10}}"#),
        format!(r#"{{"mode":"groups","students":{c24},"groups":{{"count":6}},"rules":[{{"type":"apart","a":0,"b":1}},{{"type":"together","a":0,"b":2}},{{"type":"together","a":1,"b":2}}],"seed":11}}"#),
        // errors in words
        r#"{"mode":"seats","students":[]}"#.to_string(),
        r#"{"mode":"seats","students":["a","b"],"layout":{"rows":1,"cols":1}}"#.to_string(),
    ];
    for p in &problems {
        v.push(("solve", p.as_bytes().to_vec()));
    }
    // files from the first two answers, and a hand-edited arrangement
    for p in &problems[..1] {
        let res = seatplan::run("solve", p.as_bytes(), b"");
        for desk in ["top", "bottom"] {
            v.push(("xlsx", format!(r#"{{"problem":{p},"result":{},"desk":"{desk}","title":"2학기 자리"}}"#, res.meta).into_bytes()));
        }
        let rec = format!(r#"{{"problem":{p},"result":{},"title":"2학기 자리","saved":"2026-09-01"}}"#, res.meta);
        v.push(("record", rec.clone().into_bytes()));
        let file = seatplan::run("record", rec.as_bytes(), b"").data;
        v.push(("load", file));
    }
    let g = seatplan::run("solve", problems[4].as_bytes(), b"");
    v.push(("xlsx", format!(r#"{{"problem":{},"result":{},"title":"모둠"}}"#, problems[4], g.meta).into_bytes()));
    v.push(("check", format!(r#"{{"problem":{},"result":{{"groups":[0,0,0,0,0,1,1,1,1,1,2,2,2,2,2,3,3,3,3,3,4,4,4,4,4,5,5,5,5,5]}}}}"#, problems[4]).into_bytes()));
    v
}

#[test]
fn golden() {
    let mut out = String::from("[\n");
    for (i, (op, input)) in cases().iter().enumerate() {
        let o = seatplan::run(op, input, b"");
        assert!(json::parse(&o.meta).is_ok());
        if i > 0 {
            out.push_str(",\n");
        }
        out.push_str("{\"op\":");
        push_str(&mut out, op);
        out.push_str(",\"input\":");
        push_str(&mut out, &b64(input));
        out.push_str(",\"meta\":");
        push_str(&mut out, &o.meta);
        out.push_str(",\"data\":");
        push_str(&mut out, &b64(&o.data));
        out.push('}');
    }
    out.push_str("\n]\n");
    if std::env::var_os("SEATPLAN_BLESS").is_some() {
        std::fs::write(GOLDEN, &out).unwrap();
        return;
    }
    let want = std::fs::read_to_string(GOLDEN).expect("golden.json: run with SEATPLAN_BLESS=1");
    if want != out {
        let w = json::parse(&want).unwrap();
        let g = json::parse(&out).unwrap();
        let (Json::Arr(w), Json::Arr(g)) = (w, g) else { panic!() };
        for (k, (a, b)) in w.iter().zip(&g).enumerate() {
            assert_eq!(a, b, "golden case {k} ({}) differs; if intended, rerun with SEATPLAN_BLESS=1", a.get("op").and_then(Json::as_str).unwrap_or(""));
        }
        panic!("golden.json has {} cases, the engine {}", w.len(), g.len());
    }
}
