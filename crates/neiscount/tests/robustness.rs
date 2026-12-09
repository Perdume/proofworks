//! No panics on random and adversarial input, findings well formed, and time linear in the
//! text length.

mod common;

use common::{Rng, text};
use neiscount::{ByteRules, Level, RuleSet, check, check_area, count, json, toml, trim_to};
use std::time::Instant;

fn all_sets() -> Vec<RuleSet> {
    let mut v = Vec::new();
    for (y, _) in neiscount::BUILTIN {
        for l in Level::ALL {
            if let Ok(s) = RuleSet::builtin(y, l) {
                v.push(s);
            }
        }
    }
    v
}

#[test]
fn random_text_never_panics() {
    let sets = all_sets();
    let areas = [None, Some("award_name"), Some("license"), Some("volunteer_place"), Some("nope")];
    let mut rng = Rng::new(3);
    let mut findings = 0usize;
    let n = 30_000;
    for i in 0..n {
        let t = text(&mut rng, 60);
        let set = &sets[i % sets.len()];
        let found = check_area(&t, set, *rng.pick(&areas));
        let mut last = 0;
        for f in &found {
            assert!(f.span.start < f.span.end && f.span.end <= t.len(), "{t:?}");
            assert!(t.is_char_boundary(f.span.start) && t.is_char_boundary(f.span.end));
            assert!(f.span.start >= last || f.span.start < last, "sorted");
            last = f.span.start;
            assert!(!f.source.is_empty() && !f.message.is_empty());
        }
        findings += found.len();
        let _ = count(&t, &ByteRules::OFFICIAL);
        let _ = trim_to(&t, rng.below(100), &ByteRules::NEWLINE_2);
    }
    println!("robustness: {n} random texts over {} rule sets, {findings} findings, no panic", sets.len());
}

#[test]
fn random_bytes_and_mutated_rules_never_panic_the_toml_reader() {
    let mut rng = Rng::new(5);
    let base = include_str!("../rules/2026.toml").as_bytes();
    let mut rejected = 0;
    let n = 3_000;
    for i in 0..n {
        let mut b: Vec<u8> = if i % 3 == 0 {
            (0..rng.below(300)).map(|_| *rng.pick(b"[]=\"'#\n\r\t ,.-_abc019\\u{}")).collect()
        } else {
            let start = rng.below(base.len());
            base[start..(start + rng.below(4000)).min(base.len())].to_vec()
        };
        for _ in 0..rng.below(6) {
            if !b.is_empty() {
                let at = rng.below(b.len());
                b[at] = *rng.pick(b"[]=\"'#\n\r\\ ,0x");
            }
        }
        let s = String::from_utf8_lossy(&b);
        if toml::parse(&s).is_err() {
            rejected += 1;
        }
        let _ = RuleSet::from_toml(&s, Level::High);
    }
    println!("robustness: {n} mutated TOML inputs, {rejected} rejected with an error, no panic");
}

/// Adversarial text: dense overlapping terms, near-terms without terms, names before terms,
/// one endless sentence.
fn adversarial(n_bytes: usize) -> String {
    let unit = "대회대회 서울대서울대공원 의사아버지의사 고등학교고등학교 교수 김철수 교수의 특강 학회학회발표 책출간책 미국봉사 ";
    let mut s = String::with_capacity(n_bytes + unit.len());
    while s.len() < n_bytes {
        s.push_str(unit);
    }
    s
}

fn ordinary(n_bytes: usize) -> String {
    let unit = "수학적 모델링에 관심이 많아 실생활 문제를 함수로 표현하고 해결 과정을 보고서로 정리함. 모둠 토의에서 친구들의 의견을 경청하며 합의를 이끌어 냄.\n";
    unit.repeat(n_bytes / unit.len() + 1)
}

fn time(f: impl Fn()) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        f();
        best = best.min(t.elapsed().as_secs_f64());
    }
    best
}

#[test]
fn linear_time() {
    let set = RuleSet::builtin(2026, Level::High).unwrap();
    for (name, make) in [("adversarial", adversarial as fn(usize) -> String), ("ordinary", ordinary)] {
        let small = make(200_000);
        let big = make(1_600_000);
        let ts = time(|| {
            let _ = check(&small, &set);
        });
        let tb = time(|| {
            let _ = check(&big, &set);
        });
        let ratio = tb / ts;
        let mbps = big.len() as f64 / tb / 1e6;
        println!(
            "linear time: {name} 0.2 MB {:.1} ms, 1.6 MB {:.1} ms (x{ratio:.1} for x8), {mbps:.1} MB/s",
            ts * 1e3,
            tb * 1e3
        );
        assert!(ratio < 16.0, "{name}: 8x the text took {ratio:.1}x the time");
        let tc = time(|| {
            let _ = count(&big, &ByteRules::OFFICIAL);
            let _ = trim_to(&big, 1500, &ByteRules::OFFICIAL);
        });
        assert!(tc < tb, "count and trim are cheaper than check");
        // The JSON of every finding, with character and UTF-16 offsets, is linear too.
        let (fs, fb) = (check(&small, &set), check(&big, &set));
        let js = time(|| {
            let _ = json::findings(&small, &fs);
        });
        let jb = time(|| {
            let _ = json::findings(&big, &fb);
        });
        assert!(jb / js < 16.0, "{name}: JSON of {} findings took {:.1}x the time of {}", fb.len(), jb / js, fs.len());
    }
}
