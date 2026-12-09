//! `cyclic_exhaust n inf constant threads [max_print]`
//!
//! Exhaustive search for binary strength-4 covering arrays developed from one
//! base row b of length n under the cyclic shifts of its n columns, closed
//! under complement (rows rot^i(b) and their complements: 2n rows), with an
//! optional fixed column (0 on the shifts of b, 1 on their complements:
//! k = n + 1) and optional all-0 / all-1 rows (2n + 2 rows). This is the form
//! of the "Cyclic (Colbourn-Keri)" entries of the covering array tables
//! (e.g. CA(50;4,25,2)). Every b in 0..2^(n-1) is checked (b and its
//! complement give the same array), so "0 solutions" settles the form.
//!
//! By the cyclic symmetry only 4-sets containing column 0 are checked, and
//! by the complement symmetry only half of the patterns.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let n: u32 = a[1].parse().unwrap();
    let inf = a[2] == "1";
    let cons = a[3] == "1";
    let threads: usize = a[4].parse().unwrap();
    let max_print: usize = a.get(5).map(|x| x.parse().unwrap()).unwrap_or(3);
    assert!((5..=40).contains(&n));
    let full: u64 = (1u64 << n) - 1;
    // Sets: (a, b, c) for rotating {0,a,b,c}; (a, b, 0) with flag for {inf,0,a,b}.
    let mut sets: Vec<(u32, u32, u32, bool)> = Vec::new();
    for x in 1..n {
        for y in x + 1..n {
            if inf {
                sets.push((x, y, 0, true));
            }
            for z in y + 1..n {
                sets.push((x, y, z, false));
            }
        }
    }
    let rot = |b: u64, c: u32| -> u64 { if c == 0 { b } else { ((b >> c) | (b << (n - c))) & full } };
    let need: u32 = if cons { 7 } else { 8 };
    // Covered combinations of three masks over the n rows (all 8, or all but 000).
    let covers = |p: u64, q: u64, r: u64| -> bool {
        let mut got = 0u32;
        for s in 0..8u32 {
            if cons && s == 0 {
                continue;
            }
            let m = (if s & 1 != 0 { p } else { !p }) & (if s & 2 != 0 { q } else { !q }) & (if s & 4 != 0 { r } else { !r }) & full;
            if m == 0 {
                return false;
            }
            got += 1;
        }
        got == need
    };
    let total: u64 = 1u64 << (n - 1);
    let chunk: u64 = 1 << 16;
    let next = AtomicU64::new(0);
    let found = AtomicUsize::new(0);
    let sols: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    let t0 = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut order: Vec<usize> = (0..sets.len()).collect();
                loop {
                    let lo = next.fetch_add(chunk, Ordering::Relaxed);
                    if lo >= total {
                        break;
                    }
                    for b in lo..(lo + chunk).min(total) {
                        let mut ok = true;
                        for oi in 0..order.len() {
                            let (x, y, z, isinf) = sets[order[oi]];
                            let good = if isinf { covers(b, rot(b, x), rot(b, y)) } else { covers(rot(b, x) ^ b, rot(b, y) ^ b, rot(b, z) ^ b) };
                            if !good {
                                // Move the failing set towards the front.
                                order.swap(oi, oi / 2);
                                ok = false;
                                break;
                            }
                        }
                        if ok {
                            found.fetch_add(1, Ordering::Relaxed);
                            sols.lock().unwrap().push(b);
                        }
                    }
                }
            });
        }
    });
    let mut sols = sols.into_inner().unwrap();
    sols.sort();
    let k = n + inf as u32;
    let rows = 2 * n + if cons { 2 } else { 0 };
    println!(
        "n={n} inf={inf} constant_rows={cons}: CA({rows};4,{k},2) of this form: {} base rows (of 2^{}) in {:.1}s",
        found.load(Ordering::Relaxed),
        n - 1,
        t0.elapsed().as_secs_f64()
    );
    for &b in sols.iter().take(max_print) {
        let bits: String = (0..n).map(|i| if b >> i & 1 == 1 { '1' } else { '0' }).collect();
        println!("  b = {bits}");
    }
    if let (Some(&b), Ok(dir)) = (sols.first(), std::env::var("OUTDIR")) {
        let mut text = format!(
            "# cyclic_exhaust: base row b developed under Z_{n} column shifts + complement{}{}\nca {rows} 4 {k} 2\n",
            if inf { " + fixed column" } else { "" },
            if cons { " + constant rows" } else { "" }
        );
        for comp in [0u64, 1] {
            for i in 0..n {
                let r = rot(b, i);
                let mut line: String = (0..n).map(|c| if ((r >> c) & 1) ^ comp == 1 { '1' } else { '0' }).collect();
                if inf {
                    line.push(if comp == 1 { '1' } else { '0' });
                }
                text.push_str(&line);
                text.push('\n');
            }
        }
        if cons {
            text.push_str(&"0".repeat(k as usize));
            text.push('\n');
            text.push_str(&"1".repeat(k as usize));
            text.push('\n');
        }
        std::fs::write(format!("{dir}/CA_{rows}_4_{k}_2_cyclic.ca"), text).unwrap();
    }
}
