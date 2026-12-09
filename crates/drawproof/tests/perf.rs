//! Speed: a 100,000-entry draw and its verification (DRAWPROOF_PERF_BIG=1: 1,000,000).
use drawproof::*;
use std::time::Instant;

fn big(m: usize) {
    let mut text = String::with_capacity(m * 16);
    for i in 0..m {
        text.push_str(&format!("응모자 {:07}\n", i + 1));
    }
    let t0 = Instant::now();
    let roster = Roster::parse(&text).unwrap();
    let t_parse = t0.elapsed();
    let secret = "0123456789abcdef0123456789abcdef";
    let plan = Plan {
        title: "온라인 이벤트 응모자 순번".into(),
        notes: vec![],
        kind: Kind::Order,
        beacon_format: BeaconFormat::Numbers,
        beacon: "로또 번호 (예시)".into(),
    };
    let a = Announcement::new(&plan, &roster, None, commitment(secret).unwrap()).unwrap();
    let t1 = Instant::now();
    let d = Draw::new(&a, &roster, None, secret, Some("1 2 3 4 5 6")).unwrap();
    let rec = d.record();
    let t_draw = t1.elapsed();
    let t2 = Instant::now();
    let v = verify(&rec);
    let t_verify = t2.elapsed();
    assert!(v.ok);
    println!(
        "perf: {m} entries: clean {:.0} ms, draw + record {:.0} ms, verify {:.0} ms ({:.1} MB record)",
        t_parse.as_secs_f64() * 1e3,
        t_draw.as_secs_f64() * 1e3,
        t_verify.as_secs_f64() * 1e3,
        rec.len() as f64 / 1e6
    );
    assert!(t_draw.as_secs_f64() < 0.03 * (m as f64 / 10_000.0), "draw too slow");
}

#[test]
fn draw_100k() {
    big(100_000);
}

#[test]
fn draw_1m() {
    if std::env::var("DRAWPROOF_PERF_BIG").is_ok() {
        big(1_000_000);
    }
}
