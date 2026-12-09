//! Robustness: no input may panic (parser or detector), adversarial nesting is
//! rejected by the depth cap rather than overflowing the stack, and every
//! document the strict parser accepts preserves its number tokens losslessly.

use jsonguard::{hazards, parse, ErrorKind, NumberKind, Value};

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
    fn byte(&mut self) -> u8 {
        const ALPHABET: &[u8] = b"{}[]\":,0123456789.eE+-tfnuaNIi \\/\x00\xff";
        let r = self.next();
        if r & 1 == 0 {
            ALPHABET[(r >> 1) as usize % ALPHABET.len()]
        } else {
            (r >> 8) as u8
        }
    }
}

#[test]
fn fuzz_no_panic() {
    let mut rng = Rng(0xDEADBEEFCAFEF00D);
    for _ in 0..200_000 {
        let len = (rng.next() % 64) as usize;
        let mut doc = Vec::with_capacity(len);
        doc.resize(len, 0u8);
        for b in doc.iter_mut() {
            *b = rng.byte();
        }
        // neither entry point may panic on arbitrary bytes
        let _ = parse(&doc);
        let _ = hazards(&doc);
    }
    println!("robustness: 200000 random inputs, parser and detector never panic");
}

#[test]
fn deep_nesting_is_rejected_not_overflowed() {
    // 10000 levels of nesting must return a DepthLimit error, not crash.
    let mut doc = Vec::new();
    doc.extend(core::iter::repeat(b'[').take(10_000));
    doc.extend(core::iter::repeat(b']').take(10_000));
    match parse(&doc) {
        Err(e) => assert_eq!(e.kind, ErrorKind::DepthLimit),
        Ok(_) => panic!("expected DepthLimit error"),
    }
    // hazards() scanner is iterative over the same input and must not panic
    let _ = hazards(&doc);
    println!("robustness: 10000-deep nesting rejected with DepthLimit (no stack overflow)");
}

#[test]
fn accepted_numbers_are_lossless() {
    // for a batch of valid numbers, the exact token survives and the class is sane
    let samples: &[(&[u8], &str, NumberKind)] = &[
        (b"[0]", "0", NumberKind::SafeInteger),
        (b"[9007199254740992]", "9007199254740992", NumberKind::SafeInteger),
        (b"[9007199254740993]", "9007199254740993", NumberKind::UnsafeInteger),
        (b"[-123456789012345678901234567890]", "-123456789012345678901234567890", NumberKind::UnsafeInteger),
        (b"[1.5e308]", "1.5e308", NumberKind::Float),
        (b"[1e309]", "1e309", NumberKind::Overflow),
        (b"[-0]", "-0", NumberKind::NegativeZero),
    ];
    for (doc, raw, kind) in samples {
        match parse(doc) {
            Ok(Value::Array(a)) => match &a[0] {
                Value::Number(n) => {
                    assert_eq!(&n.raw, raw, "token for {raw}");
                    assert_eq!(n.kind, *kind, "kind for {raw}");
                }
                other => panic!("not a number: {other:?}"),
            },
            other => panic!("parse failed for {raw}: {other:?}"),
        }
    }
    println!("robustness: number tokens preserved exactly with correct class");
}
