//! Shared helpers for simdoc's integration tests.
#![allow(dead_code)]

/// The P25 corpus (research/simdoc/p25_corpus.py).
pub struct P25 {
    pub prompt: String,
    pub docs: Vec<String>,
    /// (from a, into b, original length, how, normalized length, piece)
    pub plants: Vec<(usize, usize, usize, String, usize, String)>,
}

pub fn p25() -> P25 {
    let text = include_str!("../data/p25.tsv");
    let mut p = P25 { prompt: String::new(), docs: Vec::new(), plants: Vec::new() };
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "prompt" => p.prompt = f[1].to_string(),
            "doc" => {
                assert_eq!(f[1].parse::<usize>().unwrap(), p.docs.len());
                p.docs.push(f[2].to_string());
            }
            "plant" => p.plants.push((
                f[1].parse().unwrap(),
                f[2].parse().unwrap(),
                f[3].parse().unwrap(),
                f[4].to_string(),
                f[5].parse().unwrap(),
                f[6].to_string(),
            )),
            _ => panic!("bad line {line}"),
        }
    }
    assert_eq!((p.docs.len(), p.plants.len()), (40, 30));
    p
}

/// xorshift64*: a small deterministic generator for the property tests.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }

    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

use simdoc::{Corpus, Pair};

/// Everything a result must satisfy, whatever the input.
pub fn check(c: &Corpus, pairs: &[Pair], min_shared: usize) {
    let o = *c.options();
    let t = o.guarantee();
    let norm: Vec<Vec<char>> = (0..c.len()).map(|i| c.normalized(i).chars().collect()).collect();
    let mut seen = std::collections::BTreeSet::new();
    for (n, p) in pairs.iter().enumerate() {
        assert!(p.a < p.b && p.b < c.len(), "{p:?}");
        assert!(seen.insert((p.a, p.b)), "pair twice");
        if n > 0 {
            let q = &pairs[n - 1];
            assert!(
                (q.shared_chars, std::cmp::Reverse((q.a, q.b))) > (p.shared_chars, std::cmp::Reverse((p.a, p.b))),
                "order"
            );
        }
        assert!(!p.spans.is_empty());
        assert!(p.shared_fingerprints >= min_shared.max(1) || p.spans.iter().any(|s| s.len() >= t));
        let (mut ua, mut ub) = (vec![false; norm[p.a].len()], vec![false; norm[p.b].len()]);
        for (m, s) in p.spans.iter().enumerate() {
            assert!(s.len() >= o.k && s.a_norm.len() == s.b_norm.len());
            assert!(s.a_norm.end <= norm[p.a].len() && s.b_norm.end <= norm[p.b].len());
            assert_eq!(norm[p.a][s.a_norm.clone()], norm[p.b][s.b_norm.clone()], "span text differs");
            if m > 0 {
                let r = &p.spans[m - 1];
                assert!(
                    (r.a_norm.start, r.b_norm.start as i64 - r.a_norm.start as i64)
                        <= (s.a_norm.start, s.b_norm.start as i64 - s.a_norm.start as i64)
                );
            }
            for (doc, range, norm_range) in [(p.a, &s.a, &s.a_norm), (p.b, &s.b, &s.b_norm)] {
                let text = c.text(doc);
                assert!(range.start < range.end && range.end <= text.len());
                assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
                let src = c.normalized_sources(doc);
                assert_eq!(range.start, src[norm_range.clone()].iter().map(|r| r.start).min().unwrap());
                assert_eq!(range.end, src[norm_range.clone()].iter().map(|r| r.end).max().unwrap());
                // The original text of the span normalizes to the span.
                let (alone, _) = simdoc::normalize(&text[range.clone()], &o);
                assert_eq!(alone.chars().collect::<Vec<_>>(), norm[doc][norm_range.clone()], "span {range:?} of {doc}");
            }
            ua[s.a_norm.clone()].iter_mut().for_each(|x| *x = true);
            ub[s.b_norm.clone()].iter_mut().for_each(|x| *x = true);
        }
        let (sa, sb) = (ua.iter().filter(|&&x| x).count(), ub.iter().filter(|&&x| x).count());
        assert_eq!((p.shared_a, p.shared_b, p.shared_chars), (sa, sb, sa.min(sb)));
        assert!(p.shared_a <= p.len_a && p.shared_b <= p.len_b, "{p:?}");
        assert!(p.len_a <= norm[p.a].len() && p.len_b <= norm[p.b].len());
        assert!((0.0..=1.0).contains(&p.score_a()) && (0.0..=1.0).contains(&p.score_b()));
        if let Some(z) = p.via {
            assert!(z != p.a && z != p.b);
            let find = |x: usize, y: usize| pairs.iter().find(|q| (q.a, q.b) == (x.min(y), x.max(y)));
            let (xz, yz) = (find(p.a, z).expect("via: a–z reported"), find(p.b, z).expect("via: b–z reported"));
            assert!(xz.shared_chars > p.shared_chars && yz.shared_chars > p.shared_chars);
            assert!(p.also_in >= 1);
        }
    }
}

/// Every maximal run two normalized texts share, as (start in a, start in b, length), by
/// dynamic programming: the reference the fingerprints are checked against.
pub fn common_runs(a: &[char], b: &[char], min: usize) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    let mut prev = vec![0usize; b.len() + 1];
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        for j in 1..=b.len() {
            cur[j] = if a[i - 1] == b[j - 1] { prev[j - 1] + 1 } else { 0 };
        }
        for j in 1..=b.len() {
            // A run ends at (i, j) when the next pair differs or a text ends.
            let ends = i == a.len() || j == b.len() || a[i] != b[j];
            if cur[j] >= min && ends {
                out.push((i - cur[j], j - cur[j], cur[j]));
            }
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    out
}

/// A strict JSON syntax check (RFC 8259), enough to catch a broken writer.
pub fn json_ok(s: &str) -> bool {
    fn ws(b: &[u8], i: &mut usize) {
        while *i < b.len() && matches!(b[*i], b' ' | b'\t' | b'\n' | b'\r') {
            *i += 1;
        }
    }
    fn value(b: &[u8], i: &mut usize) -> bool {
        ws(b, i);
        if *i >= b.len() {
            return false;
        }
        match b[*i] {
            b'{' => {
                *i += 1;
                ws(b, i);
                if *i < b.len() && b[*i] == b'}' {
                    *i += 1;
                    return true;
                }
                loop {
                    ws(b, i);
                    if !string(b, i) {
                        return false;
                    }
                    ws(b, i);
                    if *i >= b.len() || b[*i] != b':' {
                        return false;
                    }
                    *i += 1;
                    if !value(b, i) {
                        return false;
                    }
                    ws(b, i);
                    match b.get(*i) {
                        Some(b',') => *i += 1,
                        Some(b'}') => {
                            *i += 1;
                            return true;
                        }
                        _ => return false,
                    }
                }
            }
            b'[' => {
                *i += 1;
                ws(b, i);
                if *i < b.len() && b[*i] == b']' {
                    *i += 1;
                    return true;
                }
                loop {
                    if !value(b, i) {
                        return false;
                    }
                    ws(b, i);
                    match b.get(*i) {
                        Some(b',') => *i += 1,
                        Some(b']') => {
                            *i += 1;
                            return true;
                        }
                        _ => return false,
                    }
                }
            }
            b'"' => string(b, i),
            b't' | b'f' | b'n' => {
                for lit in [&b"true"[..], b"false", b"null"] {
                    if b[*i..].starts_with(lit) {
                        *i += lit.len();
                        return true;
                    }
                }
                false
            }
            _ => {
                let st = *i;
                if *i < b.len() && b[*i] == b'-' {
                    *i += 1;
                }
                let d0 = *i;
                while *i < b.len() && b[*i].is_ascii_digit() {
                    *i += 1;
                }
                if *i == d0 || (b[d0] == b'0' && *i - d0 > 1) {
                    return false;
                }
                if *i < b.len() && b[*i] == b'.' {
                    *i += 1;
                    let f0 = *i;
                    while *i < b.len() && b[*i].is_ascii_digit() {
                        *i += 1;
                    }
                    if *i == f0 {
                        return false;
                    }
                }
                *i > st
            }
        }
    }
    fn string(b: &[u8], i: &mut usize) -> bool {
        if *i >= b.len() || b[*i] != b'"' {
            return false;
        }
        *i += 1;
        while *i < b.len() {
            match b[*i] {
                b'"' => {
                    *i += 1;
                    return true;
                }
                b'\\' => {
                    *i += 1;
                    match b.get(*i) {
                        Some(b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't') => *i += 1,
                        Some(b'u') => {
                            if b.len() < *i + 5 || !b[*i + 1..*i + 5].iter().all(u8::is_ascii_hexdigit) {
                                return false;
                            }
                            *i += 5;
                        }
                        _ => return false,
                    }
                }
                c if c < 0x20 => return false,
                _ => *i += 1,
            }
        }
        false
    }
    let b = s.as_bytes();
    let mut i = 0;
    value(b, &mut i) && {
        ws(b, &mut i);
        i == b.len()
    }
}
