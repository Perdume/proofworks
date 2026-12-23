//! Robustness: no input may panic (parser or detector), adversarial nesting is
//! rejected by the parser's depth cap rather than overflowing the stack, the
//! detector reads any depth without using stack for it, and every document
//! the strict parser accepts preserves its number tokens losslessly.

use jsonguard::{hazards, nesting, parse, ErrorKind, Hazard, NumberKind, Value, MAX_DEPTH};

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
    assert_eq!(hazards(&doc), [Hazard::DeepNesting]);
    assert_eq!(nesting(&doc), 10_000);

    // The cap counts the arrays and objects open at once: `MAX_DEPTH` of them
    // are read whatever the innermost holds, and the bracket that would open
    // one more is where the error is.
    let nested = |open: &str, levels: usize, inside: &str, close: &str| {
        [open.repeat(levels), inside.to_string(), close.repeat(levels)].concat().into_bytes()
    };
    for (open, close) in [("[", "]"), ("{\"a\":", "}"), (" [ ", " ] ")] {
        for inside in ["", "1", "\"x\"", "null"] {
            if inside.is_empty() && open.starts_with('{') {
                continue; // an object needs a value
            }
            let at_the_cap = nested(open, MAX_DEPTH, inside, close);
            assert!(parse(&at_the_cap).is_ok(), "{MAX_DEPTH} levels of {open:?} around {inside:?}");
            assert_eq!(nesting(&at_the_cap), MAX_DEPTH);
            let one_more = nested(open, MAX_DEPTH + 1, inside, close);
            let error = parse(&one_more).expect_err("one level more than the cap");
            let bracket = open.len() * MAX_DEPTH + open.find(['[', '{']).unwrap();
            assert_eq!((error.kind, error.pos), (ErrorKind::DepthLimit, bracket), "{open:?} around {inside:?}");
            assert_eq!(nesting(&one_more), MAX_DEPTH + 1);
        }
    }
    // open one after another, not at once: any number of them
    let side_by_side = ["[".to_string(), "[[]],".repeat(100_000), "{}]".to_string()].concat();
    assert!(matches!(parse(side_by_side.as_bytes()), Ok(Value::Array(items)) if items.len() == 100_001));
    assert_eq!(nesting(side_by_side.as_bytes()), 3);
    println!("robustness: {MAX_DEPTH} levels parsed, DepthLimit at the next bracket; 10000-deep nesting rejected (no stack overflow)");
}

/// The detector keeps the open arrays and objects in a list, not on the call
/// stack: what differs between parsers is found a million levels down, on a
/// thread with 256 KiB of stack.
#[test]
fn hazards_are_found_at_any_depth() {
    const DEEP: usize = 1_000_000;
    let nested = |open: &str, inside: &str, close: &str| {
        [open.repeat(DEEP), inside.to_string(), close.repeat(DEEP)].concat().into_bytes()
    };
    // (the document, what is found in it besides its depth, how deep it is read)
    let cases: Vec<(Vec<u8>, Vec<Hazard>, usize)> = vec![
        (nested("[", "1e999", "]"), vec![Hazard::Overflow], DEEP),
        (nested("{\"a\":", "-0", "}"), vec![Hazard::NegativeZero], DEEP),
        (nested("[{\"k\":", "NaN", "}]"), vec![Hazard::NanInfinityLiteral], 2 * DEEP),
        (nested(" [ ", "\"\\ud800\"", " ] "), vec![Hazard::LoneSurrogate], DEEP),
        (nested("[1,", "9007199254740993", "]"), vec![Hazard::UnsafeInteger], DEEP),
        // nothing to find, closed or left open
        (nested("[", "", "]"), vec![], DEEP),
        (nested("[", "", ""), vec![], DEEP),
        (nested("{\"a\":", "", ""), vec![], DEEP),
        // `{` with no key is left at once: one array and one object are open, never more
        (nested("[{", "", ""), vec![], 2),
        // the scan stops where the document goes wrong, with what it had found
        (nested("[", "1e999 x, -0", "]"), vec![Hazard::Overflow], DEEP),
        (nested("[", "x, -0", "]"), vec![], DEEP),
    ];
    let count = cases.len();
    let worker = std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            for (doc, mut want, depth) in cases {
                assert_eq!(nesting(&doc), depth, "{:?}...", String::from_utf8_lossy(&doc[..24]));
                if depth > jsonguard::NESTING_ALL_READ {
                    want.push(Hazard::DeepNesting);
                }
                assert_eq!(hazards(&doc), want, "{:?}...", String::from_utf8_lossy(&doc[..24]));
            }
        })
        .unwrap();
    worker.join().expect("an answer, not a stack overflow");
    println!("robustness: {count} documents nested {DEEP} deep: hazards found on a 256 KiB stack");
}

/// What the detector does with a document that is not JSON: a container that
/// goes wrong is left, and the one around it goes on only if a comma or its
/// own closing bracket comes next.
#[test]
fn hazards_of_a_malformed_document() {
    use jsonguard::Hazard::*;
    let cases: &[(&str, &[Hazard])] = &[
        // the value is missing, the object still closes: the array goes on
        (r#"[{"a":}, -0]"#, &[NegativeZero]),
        // a trailing comma is read past
        (r#"[{"a":1,}, 1e999]"#, &[Overflow]),
        (r#"[[1,], 1e999]"#, &[Overflow]),
        // no colon: the object is left, and so is the array, at the same character
        (r#"[{"a" 1}, -0]"#, &[]),
        (r#"[{x}, -0]"#, &[]),
        (r#"[tru, 1e999]"#, &[]),
        // what was found before the break is kept
        (r#"[-0, {"a" 1}, 1e999]"#, &[NegativeZero]),
        (r#"{"a":[1e999,{"b":NaN x}], "c":-0}"#, &[Overflow, NanInfinityLiteral]),
        // text after the value is not looked at
        (r#"[1] 1e999"#, &[]),
        (r#"1e999 [-0]"#, &[Overflow]),
    ];
    for (doc, want) in cases {
        assert_eq!(hazards(doc.as_bytes()), *want, "{doc}");
    }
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
        (b"[-0.0]", "-0.0", NumberKind::Float),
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

/// JSON text is UTF-8 (RFC 8259, section 8.1), and the strict parser takes
/// exactly the strings whose bytes are UTF-8 by RFC 3629, as Rust's own
/// `str::from_utf8` does: every byte from 0x80 up to start a character,
/// followed by every byte that may follow it and a choice of the bytes that
/// decide the third and fourth.
#[test]
fn strings_are_utf8_exactly_as_std_reads_it() {
    let next: Vec<u8> = core::iter::once(b'A').chain(0x80..=0xFF).collect();
    let decisive = [b'A', 0x80, 0x8F, 0x90, 0x9F, 0xA0, 0xBF, 0xC0, 0xFF];
    let mut checked = 0usize;
    for lead in 0x80..=0xFFu8 {
        for &second in &next {
            for &third in &decisive {
                for &fourth in &decisive {
                    let inner = [lead, second, third, fourth];
                    let doc = [&b"\""[..], &inner, b"\""].concat();
                    let want = core::str::from_utf8(&inner).is_ok();
                    match parse(&doc) {
                        Ok(_) => assert!(want, "accepted {inner:02x?}, which is not UTF-8"),
                        Err(error) => {
                            assert!(!want, "refused {inner:02x?}, which is UTF-8: {error:?}");
                            assert_eq!(error.kind, ErrorKind::InvalidUtf8, "{inner:02x?}");
                        }
                    }
                    checked += 1;
                }
            }
        }
    }
    println!("strict parser: {checked} strings of four bytes from 0x80 up, accepted exactly when they are UTF-8");
}
