//! Where the time of one `scan` goes, natively:
//! `cargo run --release -p kmask --example bench`.
use std::time::Instant;

fn main() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../apps/kmask/tests/fixtures/memo.txt");
    let memo = std::fs::read_to_string(root).unwrap();
    let prose = "이번 분기 매출은 지난해보다 12.5% 늘었고, 재고 회전율은 3.2회로 목표를 넘었습니다. 회의는 2026-12-15 오후 2시에 본관 3층에서 합니다.\n";
    let mut doc = String::new();
    let mut i = 0;
    while doc.len() < 8 << 20 {
        if i % 4 == 0 {
            doc.push_str(&memo.replace("010-2345-6789", &format!("010-{}-{}", 2000 + i % 7000, 1000 + i % 9000)));
        } else {
            doc.push_str(prose);
        }
        i += 1;
    }
    let mb = doc.len() as f64 / 1048576.0;
    let rate = |t: Instant| format!("{:.0} MB/s", mb / t.elapsed().as_secs_f64());
    let t = Instant::now();
    let d = hanenc::detect(doc.as_bytes());
    println!("hanenc::detect      {} ({})", rate(t), d.encoding.name());
    let t = Instant::now();
    let _ = std::str::from_utf8(doc.as_bytes()).unwrap();
    println!("str::from_utf8      {}", rate(t));
    let o = kpii::Options { min_confidence: kpii::Confidence::Low, ..Default::default() };
    let t = Instant::now();
    let f = kpii::scan(&doc, &o);
    println!("kpii::scan          {} ({} findings)", rate(t), f.len());
    let t = Instant::now();
    let s = kmask::run("scan", doc.as_bytes(), br#"{"min":"low","year":2026}"#);
    println!("kmask scan (all)    {} (meta {} bytes)", rate(t), s.meta.len());
}
