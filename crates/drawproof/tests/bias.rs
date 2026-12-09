//! No bias: the rejection rule exactly (every residue has the same number of accepted 64-bit
//! values), chi-square on the real SHA-256 stream for every n in 2..=1000, uniform orders
//! for small rosters, and a control showing the same test catches `byte % n`.
use drawproof::{Kind, Outcome, Stream, reduce, run, sha256, shuffle_prefix};

/// erfc, Numerical Recipes `erfcc` (fractional error below 1.2e-7).
fn erfc(x: f64) -> f64 {
    let z = x.abs();
    let t = 1.0 / (1.0 + 0.5 * z);
    let r = t
        * (-z * z - 1.26551223
            + t * (1.00002368
                + t * (0.37409196
                    + t * (0.09678418
                        + t * (-0.18628806
                            + t * (0.27886807
                                + t * (-1.13520398 + t * (1.48851587 + t * (-0.82215223 + t * 0.17087277)))))))))
            .exp();
    if x >= 0.0 { r } else { 2.0 - r }
}

/// Upper tail of chi-square with `df` degrees of freedom (exact for df = 1, Wilson-Hilferty
/// otherwise).
fn chi2_p(stat: f64, df: f64) -> f64 {
    if df == 1.0 {
        return erfc((stat / 2.0).sqrt());
    }
    let a = 2.0 / (9.0 * df);
    let z = ((stat / df).powf(1.0 / 3.0) - (1.0 - a)) / a.sqrt();
    0.5 * erfc(z / std::f64::consts::SQRT_2)
}

fn chi2(counts: &[u64], expected: f64) -> f64 {
    counts.iter().map(|&o| (o as f64 - expected).powi(2) / expected).sum()
}

#[test]
fn rejection_rule_is_exact() {
    // For every n the accepted values are exactly 0..limit with limit a multiple of n, so each
    // residue has limit / n preimages. Check the boundary of the real function.
    let mut ns: Vec<u64> = (1..=100_000).collect();
    let mut x = 0x0123_4567_89AB_CDEFu64;
    for _ in 0..100_000 {
        x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ns.push(x >> (x % 63));
    }
    ns.extend([u64::MAX, u64::MAX - 1, 1 << 63, (1 << 63) + 1, (1 << 32) + 1, 3 << 62]);
    for &n in ns.iter().filter(|&&n| n >= 1) {
        let limit = (1u128 << 64) - (1u128 << 64) % n as u128;
        assert_eq!(limit % n as u128, 0);
        assert_eq!(reduce((limit - 1) as u64, n), Some(((limit - 1) % n as u128) as u64), "n={n}");
        if limit < 1u128 << 64 {
            assert_eq!(reduce(limit as u64, n), None, "n={n}");
            assert_eq!(reduce(u64::MAX, n), None, "n={n}");
        } else {
            assert_eq!(reduce(u64::MAX, n), Some(u64::MAX % n), "n={n}");
        }
        assert_eq!(reduce(0, n), Some(0));
    }
    // The same rule at 16 bits, exhaustively: every residue gets the same count.
    for n in 1u32..=1000 {
        let limit = 65536 - 65536 % n;
        let mut c = vec![0u32; n as usize];
        for x in 0..65536u32 {
            if x < limit {
                c[(x % n) as usize] += 1;
            }
        }
        assert!(c.iter().all(|&k| k == limit / n), "16-bit n={n}");
    }
    println!("bias: rejection boundary exact for {} values of n; 16-bit analogue exhaustive for n <= 1000", ns.len());
}

#[test]
fn chi_square_every_n_up_to_1000() {
    const PER_CELL: u64 = 30;
    let mut ps = Vec::new();
    let mut worst = (1.0f64, 0u64);
    let mut s = Stream::new(sha256(b"drawproof bias test"));
    for n in 2u64..=1000 {
        let mut c = vec![0u64; n as usize];
        for _ in 0..PER_CELL * n {
            c[s.uniform(n) as usize] += 1;
        }
        let p = chi2_p(chi2(&c, PER_CELL as f64), (n - 1) as f64);
        if p < worst.0 {
            worst = (p, n);
        }
        ps.push(p);
    }
    // No single n is off (999 tests: chance of any p < 1e-6 by luck is 0.1%) ...
    assert!(worst.0 > 1e-6, "n={} has p={}", worst.1, worst.0);
    // ... and the p-values are themselves uniform (Kolmogorov-Smirnov, 1% level).
    ps.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let k = ps.len() as f64;
    let d = ps
        .iter()
        .enumerate()
        .map(|(i, &p)| (p - i as f64 / k).abs().max(((i + 1) as f64 / k - p).abs()))
        .fold(0.0, f64::max);
    assert!(d < 1.63 / k.sqrt(), "KS D={d}");
    println!(
        "bias: chi-square for n = 2..1000 ({} draws): smallest p = {:.1e} (n = {}), KS D = {:.4} < {:.4}",
        s.used(),
        worst.0,
        worst.1,
        d,
        1.63 / k.sqrt()
    );
}

#[test]
fn control_byte_mod_n_is_caught() {
    // The common shortcut (first byte % 100) from research/nondev/probes3/p12_draw.py.
    let n = 100u64;
    let mut c = vec![0u64; n as usize];
    for i in 0..30 * n {
        c[(sha256(&i.to_be_bytes())[0] as u64 % n) as usize] += 1;
    }
    let p = chi2_p(chi2(&c, 30.0), 99.0);
    let low: u64 = c[..56].iter().sum::<u64>() / 56;
    let high: u64 = c[56..].iter().sum::<u64>() / 44;
    assert!(p < 1e-6, "the test must catch byte % 100 (p = {p})");
    println!("bias: control byte % 100 caught: p = {p:.1e}; numbers 0-55 drawn {low} times each, 56-99 {high}");
}

fn factorial_index(p: &[u32]) -> usize {
    // Lehmer code of a permutation.
    let mut idx = 0;
    for i in 0..p.len() {
        let smaller = p[i + 1..].iter().filter(|&&x| x < p[i]).count();
        idx = idx * (p.len() - i) + smaller;
    }
    idx
}

#[test]
fn orders_are_uniform() {
    let mut s = Stream::new(sha256(b"drawproof shuffle test"));
    let mut report = Vec::new();
    for m in 2usize..=6 {
        let cells: usize = (1..=m).product();
        let per = 200u64;
        let mut c = vec![0u64; cells];
        for _ in 0..per * cells as u64 {
            c[factorial_index(&shuffle_prefix(m, m, &mut s))] += 1;
        }
        let p = chi2_p(chi2(&c, per as f64), (cells - 1) as f64);
        assert!(p > 1e-4, "m={m}: p={p}");
        report.push(format!("{m}!: p={p:.3}"));
    }
    // Picking 3 of 10: every entry equally likely in every place.
    let mut c = vec![0u64; 30];
    let per = 2000u64;
    for _ in 0..per * 10 {
        for (place, &i) in shuffle_prefix(10, 3, &mut s).iter().enumerate() {
            c[place * 10 + i as usize] += 1;
        }
    }
    let p = chi2_p(chi2(&c, per as f64), 27.0);
    assert!(p > 1e-4, "pick 3 of 10: p={p}");
    report.push(format!("pick 3 of 10 by place: p={p:.3}"));
    println!("bias: every order equally likely ({})", report.join(", "));
}

#[test]
fn pick_is_a_prefix_of_order_and_kinds_share_it() {
    for t in 0..300u32 {
        let seed = sha256(&t.to_be_bytes());
        let m = 1 + (t as usize * 7919) % 60;
        let Outcome::Ranked(order) = run(&Kind::Order, m, 0, seed) else { panic!() };
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(sorted, (0..m as u32).collect::<Vec<_>>());
        let k = 1 + t % m as u32;
        let Outcome::Ranked(pick) = run(&Kind::Pick(k), m, 0, seed) else { panic!() };
        assert_eq!(pick[..], order[..k as usize]);
        if m >= 2 {
            let g = 2 + t % (m as u32 - 1);
            let Outcome::Grouped(groups) = run(&Kind::Groups(g), m, 0, seed) else { panic!() };
            let flat: Vec<u32> = groups.iter().flat_map(|g| g.members.clone()).collect();
            assert_eq!(flat, order);
            let sizes: Vec<usize> = groups.iter().map(|g| g.members.len()).collect();
            assert!(sizes.windows(2).all(|w| w[0] >= w[1]) && sizes[0] - sizes[sizes.len() - 1] <= 1);
        }
    }
}
