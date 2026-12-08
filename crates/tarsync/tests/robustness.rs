//! Robustness: no panics on mutated input, time linear in input size, and
//! the streaming reader agrees with the slice verifier.
mod common;

use common::archgen::Rng;
use std::io::Read;
use tarsync::{verify_with, Policy, Reader};

fn mutate(r: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut a = base.to_vec();
    match r.below(6) {
        0 | 1 => {
            for _ in 0..1 + r.below(8) {
                if a.is_empty() {
                    break;
                }
                let i = r.below(a.len() as u64) as usize;
                let any = r.below(256) as u8;
                a[i] = r.pick(&[0u8, b' ', b'0', b'7', b'9', b'/', b'\n', b'=', 0x80, 0xff, any]);
            }
        }
        2 => {
            let n = r.below(a.len() as u64 + 1) as usize;
            a.truncate(n);
        }
        3 => {
            if a.len() >= 1024 {
                let b = r.below((a.len() / 512) as u64) as usize * 512;
                let blk = a[b..b + 512].to_vec();
                let at = r.below((a.len() / 512) as u64) as usize * 512;
                a.splice(at..at, blk);
            }
        }
        4 => {
            let at = r.below((a.len() / 512 + 1) as u64) as usize * 512;
            a.splice(at.min(a.len())..at.min(a.len()), std::iter::repeat_n(0u8, 512 * (1 + r.below(2) as usize)));
        }
        _ => {
            // rewrite a header's checksum after mutating it, so the mutation gets past H01
            if a.len() >= 512 {
                let h = r.below((a.len() / 512) as u64) as usize * 512;
                let o = h + r.below(512) as usize;
                a[o] = r.below(256) as u8;
                let blk = &mut a[h..h + 512];
                blk[148..156].copy_from_slice(b"        ");
                let u: u64 = blk.iter().map(|&c| u64::from(c)).sum();
                blk[148..156].copy_from_slice(format!("{u:06o}\0 ").as_bytes());
            }
        }
    }
    a
}

fn stream(a: &[u8], policy: Policy) -> std::io::Result<Vec<(tarsync::Member, Vec<u8>)>> {
    let mut rd = Reader::with_policy(a, policy);
    let mut out = Vec::new();
    while let Some(m) = rd.next_member()? {
        let mut d = Vec::new();
        rd.read_to_end(&mut d)?;
        out.push((m, d));
    }
    Ok(out)
}

#[test]
fn mutated_inputs_never_panic() {
    let n: u64 = std::env::var("TARSYNC_FUZZ_N").ok().and_then(|v| v.parse().ok()).unwrap_or(1_000_000);
    let bases: Vec<Vec<u8>> = (0..500).map(common::archgen::random).chain((0..500).map(|i| common::archgen::exhaustive(i * 21))).collect();
    let mut r = Rng::new(42);
    let mut accepted = 0u64;
    for k in 0..n {
        let a = mutate(&mut r, &bases[(k % bases.len() as u64) as usize]);
        let res = verify_with(&a, if k % 2 == 0 { Policy::STRICT } else { Policy::AMBIGUITY_ONLY });
        if res.is_ok() {
            accepted += 1;
        }
        if k % 16 == 0 {
            // the streaming reader must reach the same verdict
            let s = stream(&a, Policy::STRICT);
            assert_eq!(s.is_ok(), verify_with(&a, Policy::STRICT).is_ok(), "stream/slice verdicts differ on mutation {k}");
        }
    }
    eprintln!("robustness: {n} mutated archives, {accepted} still accepted, no panic");
}

#[test]
fn streaming_reader_matches_slice_verifier() {
    for i in 0..3000 {
        let a = common::archgen::random(i);
        let s = verify_with(&a, Policy::STRICT);
        let t = stream(&a, Policy::STRICT);
        match (s, t) {
            (Ok(c), Ok(t)) => {
                assert_eq!(c.members.len(), t.len());
                for (m, (tm, td)) in c.members.iter().zip(&t) {
                    assert_eq!(m, tm);
                    assert_eq!(c.data(&a, m), td.as_slice());
                }
            }
            (Err(e), Err(te)) => {
                let te = te.into_inner().unwrap().downcast::<tarsync::Ambiguity>().unwrap();
                assert_eq!(e, *te, "random {i}");
            }
            (s, t) => panic!("random {i}: slice {:?} stream {:?}", s.map(|_| ()), t.map(|_| ())),
        }
    }
}

fn big(members: usize) -> Vec<u8> {
    let mut v = Vec::new();
    for i in 0..members {
        let name = format!("d{}/f{i}", i % 97);
        tarsync::testdata::entry(&mut v, name.as_bytes(), b'0', &[b'x'; 700]);
    }
    tarsync::testdata::end(&mut v);
    v
}

#[test]
fn time_is_linear_in_input() {
    let small = big(10_000);
    let large = big(40_000);
    let t = |a: &[u8]| {
        let s = std::time::Instant::now();
        for _ in 0..3 {
            verify_with(a, Policy::STRICT).unwrap();
        }
        s.elapsed().as_secs_f64()
    };
    t(&small);
    let (ts, tl) = (t(&small), t(&large));
    eprintln!("linear time: 10k members {:.1} ms, 40k members {:.1} ms (ratio {:.2}, ideal 4)", ts * 333.3, tl * 333.3, tl / ts);
    assert!(tl / ts < 8.0, "super-linear: {ts} s vs {tl} s");
    // adversarial: one pax header of ~64 KiB made of 6000 tiny records
    let s = std::time::Instant::now();
    let mut v = Vec::new();
    let mut pax = Vec::new();
    for k in 0..6000 {
        let body = format!(" k{k}=v\n");
        let mut n = body.len() + 1;
        while n != n.to_string().len() + body.len() {
            n = n.to_string().len() + body.len();
        }
        pax.extend_from_slice(format!("{n}{body}").as_bytes());
    }
    tarsync::testdata::entry(&mut v, b"PaxHeader/x", b'x', &pax);
    tarsync::testdata::entry(&mut v, b"f", b'0', b"data");
    tarsync::testdata::end(&mut v);
    assert!(verify_with(&v, Policy::STRICT).is_ok());
    assert!(s.elapsed().as_millis() < 500);
}
