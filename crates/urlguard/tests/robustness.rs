//! No panics on hostile input, and bounded time on large input.
mod common;
use common::{random_url, Rng};
use std::time::Instant;
use urlguard::{analyze, check, Url, HTTP_SCHEMES};

const NOISE: &[char] = &[
    '\0', '\t', '\n', '\r', ' ', '%', '@', ':', '/', '\\', '[', ']', '#', '?', '.', 'x', 'n', '-', '0', '9', 'f', '\u{7f}',
    '\u{80}', '\u{ad}', '\u{300}', '\u{5d0}', '\u{627}', '\u{200c}', '\u{200d}', '\u{3002}', '\u{ff0e}', '\u{2460}', '\u{fdfa}',
    '\u{1e900}', '\u{10ffff}', '\u{fffd}', '\u{3a3}', '\u{130}', '\u{df}', '\u{94d}',
];

#[test]
fn hostile_inputs_never_panic() {
    let n: u64 = std::env::var("URLGUARD_ROBUST").ok().and_then(|v| v.parse().ok()).unwrap_or(1_000_000);
    let mut r = Rng(42);
    let (mut ok, mut consistent) = (0u64, 0u64);
    for _ in 0..n {
        let mut s: Vec<char> = random_url(&mut r).chars().collect();
        for _ in 0..r.below(6) {
            let i = r.below(s.len() + 1);
            match r.below(3) {
                0 => s.insert(i, *r.pick(NOISE)),
                1 if i < s.len() => {
                    s.remove(i);
                }
                _ => s.insert(i, char::from_u32(r.next() as u32 % 0x11_0000).unwrap_or('\u{fffd}')),
            }
        }
        let s: String = s.into_iter().collect();
        if let Ok(u) = Url::parse(&s) {
            ok += 1;
            // serialization is idempotent: href parses to itself
            let again = Url::parse(&u.href()).unwrap_or_else(|e| panic!("href of {s:?} = {:?} does not reparse: {e}", u.href()));
            assert_eq!(again.href(), u.href(), "{s:?}");
        }
        if analyze(&s).verdict() == urlguard::Verdict::Consistent {
            consistent += 1;
        }
        let _ = check(&s, HTTP_SCHEMES);
    }
    println!("robustness: {n} hostile inputs, no panic; {ok} parse (href re-parses to itself), {consistent} consistent across parsers");
}

fn timed(name: &str, input: &str) -> f64 {
    let t = Instant::now();
    let _ = Url::parse(input);
    let _ = analyze(input);
    let _ = check(input, HTTP_SCHEMES);
    let s = t.elapsed().as_secs_f64();
    println!("  {name}: {} KiB in {:.1} ms", input.len() / 1024, s * 1e3);
    s
}

#[test]
fn large_inputs_bounded_time() {
    let k = 64 * 1024; // code points
    let mut worst: f64 = 0.0;
    worst = worst.max(timed("ascii host", &format!("http://{}/", "a".repeat(k))));
    let distinct: String = (0..k as u32).filter_map(|i| char::from_u32(0x4E00 + i % 20000)).collect();
    worst = worst.max(timed("non-ascii host, 20000 distinct code points (punycode encode)", &format!("http://{distinct}/")));
    let marks: String = (0..k).map(|i| if i % 2 == 0 { '\u{301}' } else { '\u{316}' }).collect();
    worst = worst.max(timed("combining-mark run (NFC reorder)", &format!("http://a{marks}/")));
    let puny = urlguard::idna::to_ascii(&distinct[..distinct.char_indices().nth(8000).unwrap().0]).unwrap();
    worst = worst.max(timed("long xn-- label in a non-ascii domain (punycode decode)", &format!("http://{puny}.\u{e9}/")));
    worst = worst.max(timed("dot segments", &format!("http://a/{}", "../".repeat(k / 3))));
    worst = worst.max(timed("percent-encoded host", &format!("http://{}/", "%41".repeat(k / 3))));
    worst = worst.max(timed("ipv6", &format!("http://[{}]/", "1:".repeat(k / 2))));
    println!("large inputs: worst {:.1} ms", worst * 1e3);
    assert!(worst < 0.5, "an input took {worst:.2} s");
}
