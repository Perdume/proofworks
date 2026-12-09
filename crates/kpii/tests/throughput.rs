//! Scan throughput on a realistic mixed document (counseling notes with
//! personal data every few lines). The WASM floor is checked in kmask.
mod common;
use common::*;
use kpii::{mask, scan, Options, Style};
use std::time::Instant;

pub fn corpus(mb: usize) -> String {
    let mut r = Rng::new(11);
    let mut s = String::new();
    while s.len() < mb * 1_000_000 {
        let n = name(&mut r);
        let p = mobile(&mut r);
        let a = address(&mut r).0;
        let rr = rrn(&mut r, false, "-");
        s.push_str(&format!(
            "상담일 2026-12-09 14:30, 고객 {n}님이 배송 지연 문의를 하셨습니다. 연락처 {p}, 주문번호 2026120912345678.\n\
             배송지는 {a}이며 주민번호 {rr}는 확인 후 파기 예정입니다. 다음 주 월요일에 다시 연락드리기로 했습니다.\n\
             The customer asked for a refund of 45,000원 to the original card. 처리 담당: 상담팀 3파트.\n"
        ));
    }
    s
}

#[test]
fn throughput() {
    let text = corpus(8);
    let o = Options::default();
    let _ = scan(&text[..100_000], &o); // warm up
    let t = Instant::now();
    let f = scan(&text, &o);
    let dt = t.elapsed().as_secs_f64();
    let t2 = Instant::now();
    let m = mask(&text, &f, Style::Token);
    let dt2 = t2.elapsed().as_secs_f64();
    let mbs = text.len() as f64 / 1e6 / dt;
    println!("throughput: scan {:.1} MB/s, token mask {:.1} MB/s, native ({} findings in {:.1} MB)", mbs, text.len() as f64 / 1e6 / dt2, f.len(), text.len() as f64 / 1e6);
    assert!(m.table.entries.len() > 1000);
    // generous floor for a debug-ish CI machine; the release figure is in the README
    assert!(mbs > 5.0, "scan too slow: {mbs:.1} MB/s");
}
