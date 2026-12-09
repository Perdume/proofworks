//! Counts, over all positive finite f32, the values lexical-core 1.0.6 prints
//! with more significant digits than zmij 1.0.23 (proved shortest), per binary exponent.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
fn sig(t: &[u8]) -> usize {
    let m: Vec<u8> = t.iter().copied().take_while(|&c| c != b'e' && c != b'E').filter(|&c| c != b'.' && c != b'-').collect();
    let s = std::str::from_utf8(&m).unwrap();
    s.trim_start_matches('0').trim_end_matches('0').len()
}
fn main() {
    let longer = AtomicU64::new(0);
    let wrong = AtomicU64::new(0);
    let threads = std::thread::available_parallelism().unwrap().get() as u64;
    let lo_e = std::sync::Mutex::new((i32::MAX, i32::MIN, Vec::new()));
    let hist: Vec<AtomicU64> = (0..256).map(|_| AtomicU64::new(0)).collect();
    std::thread::scope(|s| {
        for t in 0..threads {
            let (longer, wrong, lo_e, hist) = (&longer, &wrong, &lo_e, &hist);
            s.spawn(move || {
                let mut b = [0u8; 64];
                let mut zb = zmij::Buffer::new();
                let mut i = t;
                while i < 0x7f80_0000u64 {
                    let x = f32::from_bits(i as u32);
                    let l = lexical_core::write(x, &mut b);
                    let back: f32 = std::str::from_utf8(l).unwrap().parse().unwrap();
                    if back.to_bits() != x.to_bits() { wrong.fetch_add(1, Relaxed); }
                    let z = zb.format_finite(x);
                    if sig(l) > sig(z.as_bytes()) {
                        longer.fetch_add(1, Relaxed);
                        let e = ((i >> 23) & 0xff) as i32 - 150;
                        hist[(e + 150) as usize].fetch_add(1, Relaxed);
                        let mut g = lo_e.lock().unwrap();
                        g.0 = g.0.min(e); g.1 = g.1.max(e);
                        if g.2.len() < 5 { g.2.push(format!("{i:#010x} lexical {} zmij {}", std::str::from_utf8(l).unwrap(), z)); }
                    }
                    i += threads;
                }
            });
        }
    });
    let g = lo_e.lock().unwrap();
    println!("f32 positive finite: lexical longer than shortest = {}, no round-trip = {}, binary exponent range {}..={}", longer.load(Relaxed), wrong.load(Relaxed), g.0, g.1);
    for l in &g.2 { println!("  {l}"); }
    for (k, h) in hist.iter().enumerate() { let h = h.load(Relaxed); if h > 0 { print!("e={}:{} ", k as i32 - 150, h); } }
    println!();
}
