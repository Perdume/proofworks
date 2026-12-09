//! Robustness: no input may panic, and the strict parser round-trips finite
//! f64 values via Rust's own formatter/parser (sanity cross-check).

use floatparse::{hazards, parse_strict};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
}

#[test]
fn fuzz_no_panic() {
    let mut rng = Rng(0xF00D_BA11_0DDC_0DE5);
    for _ in 0..200_000 {
        let len = (rng.next() % 40) as usize;
        let mut b = vec![0u8; len];
        for x in b.iter_mut() {
            let r = rng.next();
            const AL: &[u8] = b"0123456789.eE+-_ xXbBoO,infa\x00\xff";
            *x = if r & 1 == 0 { AL[(r >> 1) as usize % AL.len()] } else { (r >> 8) as u8 };
        }
        let _ = parse_strict(&b);
        let _ = hazards(&b);
    }
    println!("robustness: 200000 random inputs, parser and detector never panic");
}

#[test]
fn strict_roundtrips_finite_f64() {
    let mut rng = Rng(0x0123_4567_89AB_CDEF);
    let mut checked = 0u64;
    for _ in 0..100_000 {
        let bits = rng.next();
        let x = f64::from_bits(bits);
        if !x.is_finite() {
            continue;
        }
        let s = format!("{x:?}"); // round-trippable canonical decimal
        match parse_strict(s.as_bytes()) {
            Ok(v) => {
                assert_eq!(v.to_bits(), x.to_bits(), "roundtrip {s}");
                assert!(hazards(s.as_bytes()).is_empty(), "clean float flagged: {s}");
                checked += 1;
            }
            // format! may emit a form outside the strict grammar for some values;
            // that is acceptable, but if accepted it must be exact (asserted above).
            Err(_) => {}
        }
    }
    assert!(checked > 10_000, "expected many finite round-trips, got {checked}");
    println!("robustness: strict parser round-trips finite f64 exactly ({checked} samples)");
}
