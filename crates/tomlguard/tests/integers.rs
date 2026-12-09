//! Integer boundary sweep: every base, sign and underscore placement around
//! the 2^53 and 2^63 edges, against an independent i128 oracle.
//!
//! TOML 1.0/1.1: integers are the signed 64-bit range; a value that cannot be
//! represented losslessly must be an error. toml-test has no out-of-range
//! case at all, which is how parsers that wrap (@iarna/toml) or reject the
//! maximum (smol-toml) pass it.

use tomlguard::{ErrorKind, Value, Version, parse};

/// The oracle: what the spec says `lit` means. `None` = must be rejected.
/// Written from the ABNF independently of the parser: it handles one literal
/// shape per call (the generator knows which shape it built).
fn expect(neg: bool, magnitude: u128) -> Option<i64> {
    let v: i128 = if neg { -(magnitude as i128) } else { magnitude as i128 };
    if v < i64::MIN as i128 || v > i64::MAX as i128 { None } else { Some(v as i64) }
}

fn digits(mut m: u128, radix: u128, upper: bool) -> String {
    if m == 0 {
        return "0".into();
    }
    let mut out = Vec::new();
    while m > 0 {
        let d = (m % radix) as u8;
        out.push(match d {
            0..=9 => b'0' + d,
            _ if upper => b'A' + d - 10,
            _ => b'a' + d - 10,
        });
        m /= radix;
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// Underscore every `k` digits from the right.
fn group(d: &str, k: usize) -> String {
    let n = d.len();
    let mut out = String::new();
    for (i, c) in d.chars().enumerate() {
        if i > 0 && (n - i) % k == 0 {
            out.push('_');
        }
        out.push(c);
    }
    out
}

fn check(lit: &str, want: Option<i64>, n: &mut usize, bad: &mut Vec<String>) {
    *n += 1;
    let got = parse(&format!("x = {lit}\n"), Version::V1_0);
    let ok = match (&got, want) {
        (Ok(t), Some(v)) => t.get("x") == Some(&Value::Integer(v)),
        (Err(_), None) => true,
        _ => false,
    };
    if !ok {
        bad.push(format!("{lit}: got {:?}, want {want:?}", got.map(|t| t.get("x").cloned())));
    }
    // The 1.1 parse agrees (integers did not change).
    let got11 = parse(&format!("x = {lit}\n"), Version::V1_1);
    if got11.is_ok() != want.is_some() {
        bad.push(format!("{lit}: 1.1 disagrees"));
    }
}

fn magnitudes() -> Vec<u128> {
    let mut m: Vec<u128> = vec![0, 1, 2, 7, 8, 9, 10, 15, 16, 255, 256];
    for edge in [1u128 << 53, 1u128 << 63, 1u128 << 64, 10u128.pow(18), 10u128.pow(19), 10u128.pow(20)] {
        for d in 0..=3u128 {
            m.push(edge + d);
            m.push(edge - d - 1);
        }
    }
    m.push(u64::MAX as u128);
    m.push(u128::MAX >> 1);
    m.sort();
    m.dedup();
    m
}

#[test]
fn integer_boundaries() {
    let mut n = 0;
    let mut bad = Vec::new();
    for m in magnitudes() {
        let d = digits(m, 10, false);
        // Decimal, unsigned / + / -.
        for (sign, neg) in [("", false), ("+", false), ("-", true)] {
            let want = expect(neg, m);
            check(&format!("{sign}{d}"), want, &mut n, &mut bad);
            for k in 1..=4 {
                // Grouped: valid as long as no leading zero rule is broken.
                check(&format!("{sign}{}", group(&d, k)), want, &mut n, &mut bad);
            }
            // One underscore at every inner position.
            for i in 1..d.len() {
                check(&format!("{sign}{}_{}", &d[..i], &d[i..]), want, &mut n, &mut bad);
            }
            // Invalid underscores and leading zeros, always rejected.
            check(&format!("{sign}{d}_"), None, &mut n, &mut bad);
            check(&format!("{sign}_{d}"), None, &mut n, &mut bad);
            if d.len() > 1 {
                check(&format!("{sign}{}__{}", &d[..1], &d[1..]), None, &mut n, &mut bad);
            }
            check(&format!("{sign}0{d}"), None, &mut n, &mut bad);
        }
        // 0x / 0o / 0b: no sign, leading zeros allowed, both hex cases.
        for (prefix, radix) in [("0x", 16u128), ("0o", 8), ("0b", 2)] {
            let want = expect(false, m);
            for upper in [false, true] {
                if radix != 16 && upper {
                    continue;
                }
                let d = digits(m, radix, upper);
                check(&format!("{prefix}{d}"), want, &mut n, &mut bad);
                check(&format!("{prefix}000{d}"), want, &mut n, &mut bad);
                check(&format!("{prefix}{}", group(&d, 4)), want, &mut n, &mut bad);
                check(&format!("{prefix}_{d}"), None, &mut n, &mut bad);
                check(&format!("{prefix}{d}_"), None, &mut n, &mut bad);
                check(&format!("+{prefix}{d}"), None, &mut n, &mut bad);
                check(&format!("-{prefix}{d}"), None, &mut n, &mut bad);
                check(&format!("{}{d}", prefix.to_uppercase()), None, &mut n, &mut bad);
            }
        }
    }
    println!("integers: {n} cases, {} mismatches", bad.len());
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(n > 2000);
}

#[test]
fn out_of_range_is_its_own_error() {
    for lit in ["9223372036854775808", "-9223372036854775809", "0x8000000000000000", "0o1000000000000000000000", "0b1"] {
        let r = parse(&format!("x = {lit}"), Version::V1_0);
        if lit == "0b1" {
            assert!(r.is_ok());
            continue;
        }
        assert_eq!(r.unwrap_err().kind, ErrorKind::IntegerOutOfRange, "{lit}");
    }
    let t = parse("a = 9223372036854775807\nb = -9223372036854775808\nc = 0x7fffffffffffffff\nd = 0o777777777777777777777\ne = 0b111111111111111111111111111111111111111111111111111111111111111\n", Version::V1_0).unwrap();
    for k in ["a", "c", "d", "e"] {
        assert_eq!(t.get(k), Some(&Value::Integer(i64::MAX)), "{k}");
    }
    assert_eq!(t.get("b"), Some(&Value::Integer(i64::MIN)));
}
