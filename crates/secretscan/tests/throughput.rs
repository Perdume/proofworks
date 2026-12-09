//! Scan throughput on a realistic log: ordinary lines with a secret every
//! few lines.
mod common;
use common::*;
use secretscan::{Mode, Options, mask, scan};
use std::time::Instant;

pub fn corpus(mb: usize) -> String {
    let mut r = Rng::new(11);
    let mut s = String::new();
    while s.len() < mb * 1_000_000 {
        let name = r.pick(&FORMATS[..FORMATS.len() - 2]);
        let sec = format_secret(&mut r, name).text;
        let (ctx, _, _) = context_secret(&mut r);
        s.push_str(&format!(
            "2026-12-09T14:30:{:02}Z INFO worker-3 processed 42 jobs in 913 ms (request_id=5f0c2a7e-91d4-4b6a-a1f3-0d9c7e2b8a44)\n\
             2026-12-09T14:30:{:02}Z ERROR upstream call failed: 401 Unauthorized for https://api.example.com/v2/items?page=3\n\
             배포 로그: 버전 v1.4.2 (commit 9f2c1ab) 서버 3대에 배포 완료, 캐시 무효화 진행 중입니다.\n\
             debug: using credential {sec}\n{ctx}\n",
            r.range(0, 59),
            r.range(0, 59)
        ));
    }
    s
}

#[test]
fn throughput() {
    let text = corpus(8);
    let o = Options::default();
    let _ = scan(&text[..100_000], &o);
    let t = Instant::now();
    let f = scan(&text, &o);
    let dt = t.elapsed().as_secs_f64();
    let t2 = Instant::now();
    let m = mask(&text, &f, Mode::Token);
    let dt2 = t2.elapsed().as_secs_f64();
    let mbs = text.len() as f64 / 1e6 / dt;
    println!(
        "throughput: scan {:.1} MB/s, token mask {:.1} MB/s, native ({} findings in {:.1} MB)",
        mbs,
        text.len() as f64 / 1e6 / dt2,
        f.len(),
        text.len() as f64 / 1e6
    );
    assert!(m.map.entries.len() > 1000);
    assert!(mbs > 5.0, "scan too slow: {mbs:.1} MB/s");
}
