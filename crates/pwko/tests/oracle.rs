//! pwko against its oracles, from committed recordings (research/pwko/compare.sh
//! makes them again and checks fresh ones):
//!
//! - zxcvbn 4.5.0 (Python) with pwko's English lists scored the passwords in
//!   tests/data/oracle/zxcvbn.tsv; pwko's zxcvbn profile must give the same
//!   score and guesses (|Δ log10| < 1e-9) and the same cheapest sequence
//!   (pattern, span, list, rank, reversal, l33t, keyboard, turns, shifts).
//!   Where two sequences cost the same, which one wins depends on rounding
//!   (Python adds `l!·Π + 10000^(l-1)` in 28-digit decimals, pwko in f64): a
//!   different sequence passes only when its cost, recomputed from pwko's own
//!   matches, equals pwko's guesses (relative 1e-12), and is counted as a tie;
//! - an independent Python 2-beolsik decoder (research/pwko/beolsik.py)
//!   recorded the keys of every syllable 가..힣 and what random keys decode
//!   to; pwko's [`pwko::beolsik`] must agree on all of them.
//!
//! Env hooks for compare.sh: PWKO_ZXCVBN_CHECK=FILE compares pwko with a fresh
//! zxcvbn recording; PWKO_BEOLSIK_READ=FILE with PWKO_BEOLSIK_OUT=FILE writes
//! pwko's decoding of each line.
mod common;

use std::collections::HashMap;

use pwko::{Match, Pattern, Pwko, beolsik};

fn item(m: &Match) -> String {
    let mut s = format!("{}:{}:{}", m.pattern.name(), m.i, m.j);
    match m.pattern {
        Pattern::Dictionary => {
            let sub: Vec<String> = m.l33t.iter().map(|(k, v)| format!("{k}{v}")).collect();
            s += &format!(":{}:{}:{}:{}", m.dict.map_or("", |d| d.name()), m.rank, u8::from(m.reversed), sub.join(","));
        }
        Pattern::Spatial => s += &format!(":{}:{}:{}", m.kind, m.turns, m.shifted_count),
        _ => {}
    }
    s
}

/// What `seq` (zxcvbn's sequence, as recorded) costs with pwko's matches:
/// `l!·Π guesses + 10000^(l-1)`, or `None` when an item is not among them.
fn seq_cost(pw: &Pwko, password: &str, seq: &str) -> Option<f64> {
    let mut guesses: HashMap<String, f64> = HashMap::new();
    for m in pw.matches(password) {
        guesses.entry(item(&m)).or_insert(m.guesses);
    }
    let items: Vec<&str> = seq.split(';').filter(|s| !s.is_empty()).collect();
    let mut product = 1.0f64;
    for it in &items {
        let g = if let Some(span) = it.strip_prefix("bruteforce:") {
            let (i, j) = span.split_once(':')?;
            let len = j.parse::<usize>().ok()? + 1 - i.parse::<usize>().ok()?;
            // zxcvbn: 10^len, at least one more than the least a submatch may cost
            10f64.powi(len as i32).max(if len == 1 { 11.0 } else { 51.0 })
        } else {
            *guesses.get(*it)?
        };
        product *= g;
    }
    let l = items.len();
    let fact: f64 = (1..=l).map(|k| k as f64).product();
    Some(fact * product + 10000f64.powi(l as i32 - 1))
}

struct Compared {
    n: usize,
    ties: Vec<String>,
    bad: Vec<String>,
}

fn compare(pw: &Pwko, tsv: &str) -> Compared {
    let mut c = Compared { n: 0, ties: Vec::new(), bad: Vec::new() };
    for l in tsv.lines().filter(|l| !l.is_empty()) {
        let f: Vec<&str> = l.split('\t').collect();
        assert_eq!(f.len(), 4, "{l}");
        let password = common::unhex(f[0]);
        let r = pw.check(&password);
        let seq: Vec<String> = r.sequence.iter().map(item).collect();
        let seq = seq.join(";");
        let want: f64 = f[1].parse().unwrap();
        let shown = format!(
            "{password:?}: pwko {:.12} {} {seq}\n   zxcvbn {} {} {}",
            r.guesses_log10, r.score, f[1], f[2], f[3]
        );
        c.n += 1;
        if (r.guesses_log10 - want).abs() > 1e-9 || r.score.to_string() != f[2] {
            c.bad.push(shown);
        } else if seq != f[3] {
            match seq_cost(pw, &password, f[3]) {
                Some(cost) if ((cost - r.guesses) / r.guesses).abs() <= 1e-12 => c.ties.push(shown),
                _ => c.bad.push(shown),
            }
        }
    }
    c
}

fn report(c: &Compared, what: &str) {
    for b in c.bad.iter().take(20) {
        println!("MISMATCH {b}");
    }
    for t in c.ties.iter().take(3) {
        println!("tie (same cost) {t}");
    }
    assert!(c.bad.is_empty(), "{} of {} passwords differ from zxcvbn", c.bad.len(), c.n);
    println!(
        "oracle: zxcvbn 4.5.0 {what} on {} passwords: same score and guesses (|Δ log10| < 1e-9) for all, \
         same sequence for {}, an equal-cost sequence for {}",
        c.n,
        c.n - c.ties.len(),
        c.ties.len()
    );
}

#[test]
fn zxcvbn_recorded() {
    let c = compare(&Pwko::zxcvbn(), &common::data("oracle/zxcvbn.tsv"));
    assert!(c.n >= 1000, "corpus too small: {}", c.n);
    report(&c, "recorded");
}

#[test]
fn env_zxcvbn_check() {
    let Ok(file) = std::env::var("PWKO_ZXCVBN_CHECK") else { return };
    let c = compare(&Pwko::zxcvbn(), &std::fs::read_to_string(file).unwrap());
    report(&c, "fresh");
}

#[test]
fn beolsik_every_syllable() {
    let text = common::data("oracle/beolsik-syllables.tsv");
    let mut n = 0;
    for l in text.lines() {
        let (syl, keys) = l.split_once('\t').unwrap();
        let c = syl.chars().next().unwrap();
        assert_eq!(beolsik::keys(c).as_deref(), Some(keys), "keys of {syl}");
        assert_eq!(beolsik::decode(keys), syl, "decode {keys}");
        assert_eq!(beolsik::encode(syl), keys, "encode {syl}");
        assert_eq!(beolsik::key_count(c), keys.len());
        n += 1;
    }
    assert_eq!(n, 11172);
    println!("oracle: 2-beolsik keys of all {n} syllables 가..힣 as the Python decoder gives them, and back");
}

#[test]
fn beolsik_random_keys() {
    let text = common::data("oracle/beolsik-random.tsv");
    let mut n = 0;
    for l in text.lines() {
        let (keys, want) = l.split_once('\t').unwrap();
        assert_eq!(beolsik::decode(keys), want, "decode {keys}");
        n += 1;
    }
    assert!(n >= 2000);
    println!("oracle: {n} random key strings decode as the Python decoder decodes them");
}

#[test]
fn env_beolsik() {
    let (Ok(read), Ok(out)) = (std::env::var("PWKO_BEOLSIK_READ"), std::env::var("PWKO_BEOLSIK_OUT")) else { return };
    let mut o = String::new();
    for keys in std::fs::read_to_string(read).unwrap().lines().filter(|l| !l.is_empty()) {
        o += &format!("{keys}\t{}\n", beolsik::decode(keys));
    }
    std::fs::write(out, o).unwrap();
}
