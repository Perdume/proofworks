// Probe C1-b: g_math 0.7.8 claims Q16.16 transcendentals are *correctly rounded*
// (nearest, ties -> +inf) over the whole domain. Sweep raw inputs [lo,hi) with stride,
// compare to an f64 reference; inputs within 1e-5 ulp of a tie are skipped (DUMP=1: emitted for mpmath).
use g_math::fixed_point::Q16_16;
use std::{env, thread, time::Instant};
type F = fn(Q16_16) -> Option<Q16_16>;
fn main() {
    let a: Vec<String> = env::args().collect();
    let (name, lo, hi, stride): (&'static str, i64, i64, i64) =
        (a[1].clone().leak(), a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap());
    let (f, r): (F, fn(f64) -> f64) = match name {
        "sin" => (|x| x.try_sin().ok(), f64::sin), "exp" => (|x| x.try_exp().ok(), f64::exp),
        "ln" => (|x| x.try_ln().ok(), f64::ln), "sqrt" => (|x| x.try_sqrt().ok(), f64::sqrt),
        "atan" => (|x| x.try_atan().ok(), f64::atan), _ => panic!("fn?"),
    };
    let dump = env::var("DUMP").is_ok(); // near-tie inputs -> stderr as "fn raw got" for the mpmath checker
    let t0 = Instant::now();
    let hs: Vec<_> = (0..4i64).map(|t| thread::spawn(move || {
        let (mut n, mut bad, mut amb) = (0u64, 0u64, 0u64);
        let mut i = lo + t * stride;
        while i < hi {
            let y = r(i as f64 / 65536.0) * 65536.0;
            if y.is_finite() && y.abs() < 2.1e9 {
                if ((y - y.floor()) - 0.5).abs() < 1e-5 { amb += 1; if dump { if let Some(v) = f(Q16_16::from_raw(i as i32)) { eprintln!("{name} {i} {}", v.raw()); } } } else if let Some(v) = f(Q16_16::from_raw(i as i32)) {
                    n += 1;
                    let want = (y + 0.5).floor() as i64;
                    if v.raw() as i64 != want { bad += 1; if bad <= 3 { println!("MISMATCH {name} raw={i} got={} want={want} ref={y:.6}", v.raw()); } }
                }
            }
            i += 4 * stride;
        }
        (n, bad, amb)
    })).collect();
    let (mut n, mut bad, mut amb) = (0, 0, 0);
    for h in hs { let (a, b, c) = h.join().unwrap(); n += a; bad += b; amb += c; }
    let s = t0.elapsed().as_secs_f64();
    println!("{name} checked={n} mismatches={bad} near-tie-skipped={amb} {s:.2}s {:.3} Mevals/s", n as f64 / s / 1e6);
}
