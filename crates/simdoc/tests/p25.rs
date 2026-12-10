//! The P25 probe re-run on simdoc: 40 synthetic essays of about 2,200 characters that all start
//! with the same assignment text, and 30 planted copies (15 to 300 characters, as is, with the
//! spaces removed, or with the punctuation changed). Fixture: research/simdoc/p25_corpus.py.
mod common;

use simdoc::{Corpus, Options};
use std::collections::BTreeSet;

fn corpus(p: &common::P25, exclude: bool) -> Corpus {
    let mut c = Corpus::new(Options::default());
    if exclude {
        c.exclude(&p.prompt);
    }
    for (i, d) in p.docs.iter().enumerate() {
        c.add(&format!("{i:02}"), d);
    }
    c
}

#[test]
fn p25() {
    let p = common::p25();
    let t = Options::default().guarantee();
    assert_eq!(t, 19);
    let planted: BTreeSet<(usize, usize)> = p.plants.iter().map(|x| (x.0.min(x.1), x.0.max(x.1))).collect();
    let long: Vec<_> = p.plants.iter().filter(|x| x.4 >= t).collect();
    assert_eq!(long.len(), 23);

    // Without excluding the assignment, every pair matches on it.
    let raw = corpus(&p, false);
    let started = std::time::Instant::now();
    let all = raw.pairs(2);
    let raw_ms = started.elapsed().as_secs_f64() * 1e3;
    assert_eq!(all.len(), 780, "40 documents, 780 pairs, all sharing the assignment");

    // Excluding only the assignment's own fingerprints (P25's first try) leaks: count the
    // pairs whose fingerprint sets still meet.
    let prompt_fps: BTreeSet<u64> = {
        let mut c = Corpus::new(Options::default());
        c.add("prompt", &p.prompt);
        c.fingerprints(0).into_iter().map(|(h, _)| h).collect()
    };
    let fps: Vec<BTreeSet<u64>> = (0..40).map(|i| raw.fingerprints(i).into_iter().map(|(h, _)| h).collect()).collect();
    let mut leaky = 0;
    let mut leaky_unplanted = 0;
    for a in 0..40 {
        for b in a + 1..40 {
            if fps[a].intersection(&fps[b]).any(|h| !prompt_fps.contains(h)) {
                leaky += 1;
                leaky_unplanted += !planted.contains(&(a, b)) as usize;
            }
        }
    }
    assert!(leaky_unplanted > 20, "fingerprint-only exclusion should leak ({leaky_unplanted})");

    // Excluding every k-gram of the assignment.
    let c = corpus(&p, true);
    let started = std::time::Instant::now();
    let shown = c.pairs(2);
    let ms = started.elapsed().as_secs_f64() * 1e3;
    let every = c.pairs(1);
    let found: BTreeSet<(usize, usize)> = shown.iter().map(|q| (q.a, q.b)).collect();
    for x in &long {
        let key = (x.0.min(x.1), x.0.max(x.1));
        assert!(found.contains(&key), "planted copy {x:?} not found");
        // The passage, as written into document b, is inside a reported span of b.
        let q = shown.iter().find(|q| (q.a, q.b) == key).unwrap();
        let piece_at = p.docs[x.1].find(x.5.as_str()).unwrap();
        let (piece_norm, _) = simdoc::normalize(&x.5, &Options::default());
        let spans_b: Vec<_> = q.spans.iter().map(|s| if x.1 == q.a { s.a.clone() } else { s.b.clone() }).collect();
        let covered = spans_b.iter().any(|r| {
            let (n, _) = simdoc::normalize(&p.docs[x.1][r.clone()], &Options::default());
            r.start <= piece_at + x.5.len() && piece_at <= r.end && n.contains(&piece_norm)
        });
        assert!(covered, "planted copy {x:?}: no span holds it: {spans_b:?}");
    }
    let short_found = p.plants.iter().filter(|x| x.4 < t && found.contains(&(x.0.min(x.1), x.0.max(x.1)))).count();
    let short_any =
        p.plants.iter().filter(|x| x.4 < t && every.iter().any(|q| (q.a, q.b) == (x.0.min(x.1), x.0.max(x.1)))).count();
    let unplanted: Vec<_> = shown.iter().filter(|q| !planted.contains(&(q.a, q.b))).collect();
    // The only pair nobody planted is a chain: 32 → 2 (300 characters), then 2 → 17
    // (300 characters, part of 32's piece with it): 17 and 32 share 89 letters, all also in 2.
    assert_eq!(unplanted.len(), 1, "{unplanted:?}");
    assert_eq!((unplanted[0].a, unplanted[0].b, unplanted[0].via), (17, 32, Some(2)));
    assert!(shown.iter().filter(|q| q.via.is_some()).count() == 1, "only the chain pair is via another");
    let one_fp_long = shown.iter().filter(|q| q.shared_fingerprints == 1).count();
    println!(
        "p25: 40 documents, {} characters; assignment kept: {} pairs ({raw_ms:.1} ms); its fingerprints excluded: {leaky} pairs, {leaky_unplanted} not planted; every k-gram excluded: {} pairs in {ms:.1} ms",
        p.docs.iter().map(|d| d.chars().count()).sum::<usize>(),
        all.len(),
        shown.len()
    );
    println!(
        "p25: planted copies of {t}+ letters found 23/23 ({one_fp_long} with a single fingerprint, kept by their {t}+ letter passage); shorter 7: {short_found} shown, {short_any} with min_shared 1; not planted: 1 (17–32 via 2, chained copy)"
    );
}
