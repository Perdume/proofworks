//! No panic on hostile input, structural invariants on everything accepted,
//! canonical re-encoding round trip, and linear time.
mod common;

use common::cases;
use multiguard::{Form, Policy, boundary, diagnose, verify_with};
use std::time::Instant;

fn contains(h: &[u8], n: &[u8]) -> bool {
    !n.is_empty() && h.windows(n.len()).any(|w| w == n)
}

/// The canonical layout of an accepted form: `form-data; name="N"[; filename="F"]`,
/// Content-Type only when the part has one.
fn encode(form: &Form, body: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    for p in &form.parts {
        o.extend_from_slice(b"--");
        o.extend_from_slice(form.boundary.as_bytes());
        o.extend_from_slice(b"\r\nContent-Disposition: form-data; name=\"");
        o.extend_from_slice(p.name.as_bytes());
        o.push(b'"');
        if let Some(f) = &p.filename {
            o.extend_from_slice(b"; filename=\"");
            o.extend_from_slice(f.as_bytes());
            o.push(b'"');
        }
        if let Some(t) = &p.content_type {
            o.extend_from_slice(b"\r\nContent-Type: ");
            o.extend_from_slice(t.as_bytes());
        }
        o.extend_from_slice(b"\r\n\r\n");
        o.extend_from_slice(form.data(body, p));
        o.extend_from_slice(b"\r\n");
    }
    o.extend_from_slice(b"--");
    o.extend_from_slice(form.boundary.as_bytes());
    o.extend_from_slice(b"--\r\n");
    o
}

fn invariants(ct: &[u8], body: &[u8]) -> bool {
    let d = diagnose(ct, body);
    let Ok(form) = &d.form else { return false };
    let dash = [b"--", boundary(ct).unwrap().as_bytes()].concat();
    let mut last = 0;
    for p in &form.parts {
        assert!(last <= p.header.start && p.header.start <= p.header.end && p.header.end <= p.data.start && p.data.end <= body.len());
        assert!(!contains(&body[p.header.clone()], &dash) && !contains(&body[p.data.clone()], &dash));
        last = p.data.end;
    }
    let all = verify_with(ct, body, &Policy::AMBIGUITY_ONLY).is_ok();
    if all {
        // Re-encoding in the canonical layout keeps every part and stays accepted.
        let re = encode(form, body);
        let f2 = verify_with(ct, &re, &Policy::AMBIGUITY_ONLY).unwrap_or_else(|r| panic!("re-encoded body rejected: {r}"));
        assert_eq!(f2.parts.len(), form.parts.len());
        for (a, b) in form.parts.iter().zip(&f2.parts) {
            assert_eq!((&a.name, &a.filename, &a.content_type), (&b.name, &b.filename, &b.content_type));
            assert_eq!(form.data(body, a), f2.data(&re, b));
        }
    }
    all
}

#[test]
fn mutated_inputs_never_panic() {
    let mut seeds: Vec<(Vec<u8>, Vec<u8>)> = cases::x_set().iter().step_by(7).map(|s| s.render()).collect();
    seeds.extend((0..300).map(|i| cases::c_case(i).render()).filter(|(_, b)| b.len() < 3000));
    seeds.extend(common::real().into_iter().map(|(_, c, b)| (c, b)));
    let mut r = cases::Rng(42);
    let (mut n, mut accepted) = (0u64, 0u64);
    let t0 = Instant::now();
    while n < 1_000_000 {
        let (ct, mut body) = seeds[r.below(seeds.len())].clone();
        let b = boundary(&ct).map(|s| s.as_bytes().to_vec()).unwrap_or_default();
        for _ in 0..1 + r.below(4) {
            let len = body.len().max(1);
            let at = r.below(len);
            match r.below(10) {
                0 if !body.is_empty() => body[at] ^= 1 << r.below(8),
                1 => body.insert(at.min(body.len()), r.next() as u8),
                2 if !body.is_empty() => {
                    let e = (at + 1 + r.below(16)).min(body.len());
                    body.drain(at..e);
                }
                3 => body.truncate(at),
                4 => {
                    let ins: Vec<u8> = [&b"\r\n--"[..], &b].concat();
                    let at = at.min(body.len());
                    body.splice(at..at, ins);
                }
                5 => {
                    let at = at.min(body.len());
                    body.splice(at..at, [&b"--"[..], &b, b"--"].concat());
                }
                6 if !body.is_empty() => body[at] = [b'\r', b'\n', b'"', b'\\', b';', b'=', b':', b' ', b'-', 0][r.below(10)],
                7 if body.len() > 2 => {
                    let e = (at + 1 + r.below(64)).min(body.len());
                    let chunk = body[at..e].to_vec();
                    let to = r.below(body.len());
                    body.splice(to..to, chunk);
                }
                8 => {
                    let at = at.min(body.len());
                    body.splice(at..at, b"\r\nContent-Disposition: form-data; name=\"z\"".iter().copied());
                }
                _ => body.push(r.next() as u8),
            }
        }
        accepted += invariants(&ct, &body) as u64;
        n += 1;
    }
    eprintln!("robustness: {n} mutated inputs, no panic, {accepted} accepted (all checked for invariants and re-encoding), {:.1}s", t0.elapsed().as_secs_f64());
}

#[test]
fn accepted_corpus_round_trips() {
    let mut n = 0;
    for i in 0..2000 {
        let (ct, body) = cases::c_case(i).render();
        assert!(invariants(&ct, &body), "c{i} not accepted");
        n += 1;
    }
    eprintln!("robustness: {n} well-formed bodies re-encoded and re-verified");
}

fn body_with(parts: usize, data: &[u8], b: &str) -> Vec<u8> {
    let mut o = Vec::new();
    for i in 0..parts {
        o.extend_from_slice(format!("--{b}\r\nContent-Disposition: form-data; name=\"f{i}\"\r\n\r\n").as_bytes());
        o.extend_from_slice(data);
        o.extend_from_slice(b"\r\n");
    }
    o.extend_from_slice(format!("--{b}--\r\n").as_bytes());
    o
}

fn time(ct: &[u8], body: &[u8]) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..5 {
        let t = Instant::now();
        let d = diagnose(ct, body);
        std::hint::black_box(&d);
        best = best.min(t.elapsed().as_secs_f64());
    }
    best
}

#[test]
fn linear_time() {
    // Many small parts.
    let ct = b"multipart/form-data; boundary=X";
    let (a, b) = (body_with(5_000, b"value", "X"), body_with(20_000, b"value", "X"));
    let (ta, tb) = (time(ct, &a), time(ct, &b));
    // One big part full of near misses of a boundary of 70 identical bytes
    // (the worst case for the first-byte search).
    let bd = "a".repeat(70);
    let ct2 = format!("multipart/form-data; boundary={bd}");
    let near: Vec<u8> = format!("\r\n--{}", "a".repeat(69)).into_bytes();
    let (c, d) = (body_with(1, &near.repeat(15_000), &bd), body_with(1, &near.repeat(60_000), &bd));
    let (tc, td) = (time(ct2.as_bytes(), &c), time(ct2.as_bytes(), &d));
    eprintln!(
        "linear time: 4x the parts takes {:.1}x the time; 4x the near-miss data takes {:.1}x ({:.0} MB/s on near misses)",
        tb / ta,
        td / tc,
        d.len() as f64 / td / 1e6
    );
    assert!(tb / ta < 7.0 && td / tc < 7.0);
}
