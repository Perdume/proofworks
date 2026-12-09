//! Speed against the probe that motivated the crate (research/nondev/probes2/p8: a keyed diff of
//! two 50,000-row × 8-column staff lists in Python dicts, 93 ms; research/tablediff/bench_p8.py
//! re-runs it). Same shape here: 1% rows removed, 2,000 cells changed, 600 rows added,
//! rows shuffled. The quick gate runs 50,000 rows; `make verify-full` adds 500,000
//! (TABLEDIFF_PERF_BIG=1) and checks the time grows close to linearly.
mod common;

use common::Rng;
use std::time::Instant;
use tablediff::{DiffOptions, KeyOptions, Normalize, Table, diff_keyed, diff_unkeyed, suggest_diff_keys};

const PYTHON_MS: f64 = 93.0;

fn staff(n: usize, seed: u64, shuffle: bool) -> (Table, Table, usize) {
    let mut rng = Rng(seed);
    let depts = ["인사", "재무", "영업", "개발"];
    let row = |rng: &mut Rng, i: usize| -> Vec<String> {
        vec![
            format!("E{i:06}"),
            format!("이름{i}"),
            rng.pick(&depts).to_string(),
            format!("010-{}-{}", 1000 + rng.below(9000), 1000 + rng.below(9000)),
            ((3000 + rng.below(6000)) * 10000).to_string(),
            rng.pick(&["정규", "계약"]).to_string(),
            format!("2020-0{}-1{}", 1 + rng.below(8), rng.below(9)),
            String::new(),
        ]
    };
    let old: Vec<Vec<String>> = (0..n).map(|i| row(&mut rng, i)).collect();
    let mut new: Vec<Vec<String>> = old.iter().filter(|_| !rng.chance(0.01)).cloned().collect();
    let changes = n / 25;
    let mut idx: Vec<usize> = (0..new.len()).collect();
    rng.shuffle(&mut idx);
    for &i in &idx[..changes] {
        let c = 1 + rng.below(7);
        new[i][c].push('*');
    }
    for i in n..n + n * 12 / 1000 {
        let r = row(&mut rng, i);
        let at = rng.below(new.len() + 1);
        new.insert(at, r);
    }
    if shuffle {
        rng.shuffle(&mut new);
    }
    // Re-allocate in row order, as a parser reading the new file would.
    let new: Vec<Vec<String>> = new.iter().map(|r| r.iter().map(|c| c.as_str().to_owned()).collect()).collect();
    let header: Vec<String> =
        ["사번", "이름", "부서", "연락처", "연봉", "구분", "입사일", "비고"].iter().map(|s| s.to_string()).collect();
    (Table::new(header.clone(), old), Table::new(header, new), changes)
}

fn best_ms(runs: usize, mut f: impl FnMut()) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..runs {
        let t = Instant::now();
        f();
        best = best.min(t.elapsed().as_secs_f64() * 1000.0);
    }
    best
}

fn keyed_ms(a: &Table, b: &Table, changes: usize) -> f64 {
    let d = diff_keyed(a, b, &[0], &DiffOptions::default()).unwrap();
    assert_eq!(d.changed.len(), changes);
    assert_eq!(d.summary().changed_rows, changes);
    best_ms(5, || {
        std::hint::black_box(diff_keyed(a, b, &[0], &DiffOptions::default()).unwrap());
    })
}

#[test]
fn staff_list_50k() {
    let (a, b, changes) = staff(50_000, 8, true);
    let ms = keyed_ms(&a, &b, changes);
    let d = diff_keyed(&a, &b, &[0], &DiffOptions::default()).unwrap();
    let s = d.summary();
    println!(
        "perf: keyed 50,000 x 8 (shuffled): added {}, removed {}, changed cells {} in {} rows: {ms:.1} ms (Python dicts {PYTHON_MS} ms: {:.1}x)",
        s.added_rows,
        s.removed_rows,
        s.changed_cells,
        s.changed_rows,
        PYTHON_MS / ms
    );
    assert!(ms < PYTHON_MS, "keyed diff took {ms:.1} ms, slower than the Python probe");
    let loose = DiffOptions { normalize: Normalize::ALL, ..DiffOptions::default() };
    let ms_loose = best_ms(3, || {
        std::hint::black_box(diff_keyed(&a, &b, &[0], &loose).unwrap());
    });
    println!("perf: keyed 50,000 x 8 with every normalization on: {ms_loose:.1} ms");
    let (ua, ub, _) = staff(50_000, 9, false);
    let ms_unkeyed = best_ms(3, || {
        std::hint::black_box(diff_unkeyed(&ua, &ub, &DiffOptions::default()));
    });
    let du = diff_unkeyed(&ua, &ub, &DiffOptions::default());
    let ms_shuffled = best_ms(3, || {
        std::hint::black_box(diff_unkeyed(&a, &b, &DiffOptions::default()));
    });
    println!(
        "perf: unkeyed 50,000 x 8 in order: {ms_unkeyed:.1} ms ({} changed rows, {} added, {} removed); all rows shuffled: {ms_shuffled:.1} ms",
        du.summary().changed_rows,
        du.added_rows.len(),
        du.removed_rows.len()
    );
    let ms_keys = best_ms(3, || {
        std::hint::black_box(suggest_diff_keys(&a, &b, &KeyOptions::default()));
    });
    let k = suggest_diff_keys(&a, &b, &KeyOptions::default());
    assert_eq!(k[0].names, ["사번"]);
    println!("perf: suggest_diff_keys 50,000 x 8: {ms_keys:.1} ms, first choice {:?}", k[0].names);
}

#[test]
fn staff_list_500k() {
    if std::env::var("TABLEDIFF_PERF_BIG").is_err() {
        return;
    }
    let (a, b, changes) = staff(50_000, 8, true);
    let small = keyed_ms(&a, &b, changes);
    drop((a, b));
    let (a, b, changes) = staff(500_000, 8, true);
    let big = keyed_ms(&a, &b, changes);
    let ratio = big / small;
    println!(
        "perf: keyed 500,000 x 8 (shuffled): {big:.1} ms; 10x the rows took {ratio:.1}x the time (50,000: {small:.1} ms)"
    );
    // Cache misses make 10x the rows cost more than 10x the time (the Python dicts of
    // research/tablediff/bench_p8.py: 17x); a quadratic step would cost 100x.
    assert!(ratio < 30.0, "500,000 rows took {ratio:.1}x the time of 50,000");
    let ms_unkeyed = best_ms(2, || {
        std::hint::black_box(diff_unkeyed(&a, &b, &DiffOptions::default()));
    });
    println!("perf: unkeyed 500,000 x 8, all rows shuffled: {ms_unkeyed:.1} ms");
}
