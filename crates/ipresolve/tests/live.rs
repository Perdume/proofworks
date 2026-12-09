//! Live differential: the model against the real glibc and musl, through the
//! oracle binaries `make verify` builds from research/ipresolve/oracle.rs.
//!
//! * bounded exhaustive: every string of length <= 6 over a 13-symbol IPv4
//!   alphabet and every string of length <= 7 over a 7-symbol IPv6 alphabet
//!   (one more each with IPRESOLVE_FULL=1);
//! * structured random: legacy IPv4 forms with boundary values, IPv6 with
//!   `::`, embedded IPv4 and scope ids, and random edits of both.
//!
//! Every input is checked on all ten columns (inet_aton, __inet_aton_exact,
//! inet_pton x2, getaddrinfo x4 hint sets, digits_dots x2).
//! Without the oracle environment variables the tests print "skipped".

mod common;

use common::*;
use ipresolve::Libc;

const A4: &[u8] = b"0179ax.: \tgX8";
const A6: &[u8] = b":0f1.%g";
const CHUNK: usize = 400_000;

fn full() -> bool {
    std::env::var("IPRESOLVE_FULL").is_ok_and(|v| v == "1")
}

/// Odometer over all strings of length 1..=max_len, in chunks.
fn for_each_exhaustive_chunk(alphabet: &[u8], max_len: usize, mut f: impl FnMut(&[Vec<u8>])) -> usize {
    let mut total = 0;
    let mut chunk = Vec::with_capacity(CHUNK);
    for len in 1..=max_len {
        let mut idx = vec![0usize; len];
        loop {
            chunk.push(idx.iter().map(|&i| alphabet[i]).collect::<Vec<u8>>());
            if chunk.len() == CHUNK {
                f(&chunk);
                total += chunk.len();
                chunk.clear();
            }
            let mut k = len;
            loop {
                if k == 0 {
                    break;
                }
                k -= 1;
                idx[k] += 1;
                if idx[k] < alphabet.len() {
                    break;
                }
                idx[k] = 0;
                if k == 0 {
                    k = usize::MAX;
                    break;
                }
            }
            if k == usize::MAX {
                break;
            }
        }
    }
    if !chunk.is_empty() {
        f(&chunk);
        total += chunk.len();
    }
    total
}

fn run_exhaustive(l: Libc, name: &str, alphabet: &[u8], max_len: usize) {
    let Some(path) = oracle_path(l) else {
        println!("live {} {name}: skipped (no oracle)", libc_name(l));
        return;
    };
    let ifs = oracle_interfaces(&path, SCOPE_NAMES);
    let mut bad = Vec::new();
    let n = for_each_exhaustive_chunk(alphabet, max_len, |chunk| {
        if bad.len() < 50 {
            bad.extend(differential(l, &path, chunk, &ifs));
        }
    });
    assert!(bad.is_empty(), "{}", explain(l, &bad));
    println!("live {} {name}: all {n} strings of length <= {max_len} over {:?}, 10 columns each, 0 mismatches", libc_name(l), show(alphabet));
}

fn run_structured(l: Libc, seed: u64) {
    let Some(path) = oracle_path(l) else {
        println!("live {} structured: skipped (no oracle)", libc_name(l));
        return;
    };
    let ifs = oracle_interfaces(&path, SCOPE_NAMES);
    let total = if full() { 4_000_000 } else { 400_000 };
    let mut done = 0;
    let mut seed = seed;
    while done < total {
        let inputs = structured(seed, CHUNK.min(total - done));
        let bad = differential(l, &path, &inputs, &ifs);
        assert!(bad.is_empty(), "{}", explain(l, &bad));
        done += inputs.len();
        seed = seed.wrapping_add(1);
    }
    println!("live {} structured: {done} random IPv4/IPv6/mutated strings, 10 columns each, 0 mismatches", libc_name(l));
}

#[test]
fn live_glibc_exhaustive_v4() {
    run_exhaustive(Libc::Glibc, "exhaustive-v4", A4, if full() { 7 } else { 6 });
}

#[test]
fn live_musl_exhaustive_v4() {
    run_exhaustive(Libc::Musl, "exhaustive-v4", A4, if full() { 7 } else { 6 });
}

#[test]
fn live_glibc_exhaustive_v6() {
    run_exhaustive(Libc::Glibc, "exhaustive-v6", A6, if full() { 8 } else { 7 });
}

#[test]
fn live_musl_exhaustive_v6() {
    run_exhaustive(Libc::Musl, "exhaustive-v6", A6, if full() { 8 } else { 7 });
}

#[test]
fn live_musl32_exhaustive_v4() {
    run_exhaustive(Libc::Musl32, "exhaustive-v4", A4, if full() { 7 } else { 6 });
}

#[test]
fn live_musl32_exhaustive_v6() {
    run_exhaustive(Libc::Musl32, "exhaustive-v6", A6, if full() { 8 } else { 7 });
}

#[test]
fn live_musl32_structured() {
    run_structured(Libc::Musl32, 0x1905_2026);
}

#[test]
fn live_glibc_structured() {
    run_structured(Libc::Glibc, 0x1905_2026);
}

#[test]
fn live_musl_structured() {
    run_structured(Libc::Musl, 0x1905_2026);
}

/// The interface table the model sees must match the oracle host's.
#[test]
fn live_interfaces_agree() {
    for l in [Libc::Glibc, Libc::Musl, Libc::Musl32] {
        let Some(path) = oracle_path(l) else { continue };
        let t = oracle_interfaces(&path, SCOPE_NAMES);
        assert_eq!(t.0.get(b"lo".as_slice()), Some(&1), "{}: lo should be interface 1", libc_name(l));
    }
}
