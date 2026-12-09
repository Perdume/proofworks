//! Checks teju 0.1.1 f32 output over all positive finite f32: valid UTF-8, no
//! stray bytes, parses back to the same value.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
fn main() {
    let (bad_utf8, nul, bad_parse, wrong) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let ex = std::sync::Mutex::new(Vec::new());
    let range = std::sync::Mutex::new((u64::MAX, 0u64));
    let threads = std::thread::available_parallelism().unwrap().get() as u64;
    std::thread::scope(|s| {
        for t in 0..threads {
            let (bad_utf8, nul, bad_parse, wrong, ex, range) = (&bad_utf8, &nul, &bad_parse, &wrong, &ex, &range);
            s.spawn(move || {
                let mut b = teju::Buffer::new();
                let mut i = t;
                while i < 0x7f80_0000u64 {
                    let x = f32::from_bits(i as u32);
                    let out = b.format_finite(x).as_bytes().to_vec();
                    let mut flag = false;
                    match std::str::from_utf8(&out) {
                        Err(_) => { bad_utf8.fetch_add(1, Relaxed); flag = true; }
                        Ok(s) => {
                            if s.contains('\0') { nul.fetch_add(1, Relaxed); flag = true; }
                            match s.trim_end_matches('\0').parse::<f32>() {
                                Err(_) => { bad_parse.fetch_add(1, Relaxed); flag = true; }
                                Ok(y) => if y.to_bits() != x.to_bits() { wrong.fetch_add(1, Relaxed); flag = true; }
                            }
                        }
                    }
                    if flag { { let mut r = range.lock().unwrap(); r.0 = r.0.min(i); r.1 = r.1.max(i); } let mut g = ex.lock().unwrap(); if g.len() < 6 { g.push(format!("{i:#010x} {x:e} -> {:?}", out)); } }
                    i += threads;
                }
            });
        }
    });
    println!("teju f32 positive finite: invalid utf8 {}, contains NUL {}, unparsable {}, wrong value {}", bad_utf8.load(Relaxed), nul.load(Relaxed), bad_parse.load(Relaxed), wrong.load(Relaxed));
    let r = *range.lock().unwrap();
    println!("  affected bit patterns span {:#010x} ({:e}) ..= {:#010x} ({:e})", r.0, f32::from_bits(r.0 as u32), r.1, f32::from_bits(r.1 as u32));
    for e in ex.lock().unwrap().iter() { println!("  {e}"); }
}
