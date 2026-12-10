//! Large input: the time grows with the input, not with its square.
use std::time::Instant;

use idnaguard::{compare, uts46};

fn time<F: FnMut()>(mut f: F) -> f64 {
    let t = Instant::now();
    f();
    t.elapsed().as_secs_f64()
}

/// Every conversion of `s`: `compare` runs the browser's (WHATWG URL), UTS #46
/// transitional, IDNA2008 mapped and strict and IDNA2003 ToASCII (mapping,
/// NFC, Punycode both ways, the label rules) and explains the differences code
/// point by code point; then ToUnicode.
fn everything(s: &str) {
    drop(compare::compare(s));
    drop(uts46::to_unicode(s, &uts46::Config::STRICT));
}

/// `n` Punycode digits `a`-`k`: small digits, so the label decodes to the end,
/// one code point per digit, inserted all over the label.
fn small_digits(n: usize) -> String {
    let mut x = 0x9E37_79B9_7F4A_7C15u64;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (b'a' + (x % 11) as u8) as char
        })
        .collect()
}

#[test]
fn linear_time_on_one_long_label() {
    // What used to take the square of the size, each in one label:
    // - `xn--` and Punycode that decodes to many code points: the decoder
    //   inserted each code point into the output in place (1.2 s for 200,000
    //   characters, every conversion of an `xn--` label);
    // - many distinct code points: the encoder passed over the label once per
    //   distinct code point (13 s for 50,000 CJK ideographs);
    // - a long run of combining marks in alternating classes: NFC ordered each
    //   run with an insertion sort (5 s for 50,000 marks);
    // - KATAKANA MIDDLE DOT and ARABIC-INDIC DIGITs: IDNA2008 looked at the
    //   whole label again for each of them (1 s for 50,000).
    //
    // Each is timed on a label and on one twice its length (2^17 and 2^18 code
    // points, 512 KiB and 1 MiB as `char`s), both far larger than the caches,
    // so that the two runs differ in size alone. Twice the input is twice the
    // time when it is linear and four times for the square; three times is the
    // limit.
    type Shape = (&'static str, fn(usize) -> String);
    let shapes: &[Shape] = &[
        (
            "xn-- then basic code points and insertions at the front",
            |n| format!("xn--{}-{}", "b".repeat(n / 2), "a".repeat(n / 2)),
        ),
        ("xn-- then small Punycode digits", |n| {
            format!("xn--{}", small_digits(n))
        }),
        ("distinct code points (CJK, then the planes above)", |n| {
            (0..n as u32)
                .map(|k| {
                    char::from_u32(if k < 0x5200 {
                        0x4E00 + k
                    } else {
                        0x20000 + k - 0x5200
                    })
                    .unwrap()
                })
                .collect()
        }),
        ("combining marks of two classes", |n| {
            format!("a{}", "\u{301}\u{316}".repeat(n / 2))
        }),
        ("KATAKANA MIDDLE DOT, then ARABIC-INDIC DIGIT ZERO", |n| {
            format!(
                "{}\u{30A2}{}",
                "\u{30FB}".repeat(n / 2),
                "\u{660}".repeat(n / 2)
            )
        }),
    ];
    let bits = 18;
    let mut report = Vec::new();
    for &(shape, make) in shapes {
        let (small, large) = (make(1 << (bits - 1)), make(1 << bits));
        let measure = || {
            let a = (0..3)
                .map(|_| time(|| everything(&small)))
                .fold(f64::MAX, f64::min);
            let b = (0..3)
                .map(|_| time(|| everything(&large)))
                .fold(f64::MAX, f64::min);
            (a, b)
        };
        // A machine that is busy with other work can slow one of the two down:
        // measured again, up to twice, before it counts. The square fails every time.
        let (mut a, mut b) = measure();
        for _ in 0..2 {
            if b / a.max(1e-4) < 3.0 {
                break;
            }
            (a, b) = measure();
        }
        assert!(
            b / a.max(1e-4) < 3.0,
            "{shape}: twice the input took {:.1}x the time ({a:.4} s, {b:.4} s)",
            b / a
        );
        report.push(format!("{shape} {b:.2} s ({:.1}x)", b / a));
    }
    println!(
        "linear time: one label of {} code points, every conversion: {}",
        1 << bits,
        report.join(", ")
    );
}
