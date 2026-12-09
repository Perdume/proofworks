//! Inputs the Go oracle cannot label within the run limits (10 s, 3 GB):
//! apimachinery's inf.Dec path materializes 10^k for exponents near 2^31.
//! The expected values below are derived by hand from the Go source
//! (quantity.go ParseQuantity, amount.go AsCanonicalBytes, inf.v0 Round),
//! step by step, and each derivation has an oracle-checked twin with a small
//! exponent that walks the same code path.
use k8squantity::{Format, Quantity, Repr};
use std::cmp::Ordering;
use std::time::Instant;

fn q(s: &str) -> Quantity {
    Quantity::parse(s).unwrap_or_else(|e| panic!("{s}: {e}"))
}

/// "1e-2147483647": fast path refused (scale < -9); inf.Dec 1 at scale
/// 0 + 2147483647; Round to scale 9 divides by 10^2147483638 and rounds the
/// non-zero remainder up: 1 at scale 9 = 1e-9. Twin: "1e-1000000" (oracle: 1e-9).
#[test]
fn tiny_exponent_rounds_up_to_nano() {
    for s in ["1e-2147483647", "1e-1000000000", "123.456e-2147483640"] {
        let x = q(s);
        assert_eq!(x.to_string(), "1e-9", "{s}");
        assert_eq!(x.format(), Format::DecimalExponent);
        assert_eq!(x.repr(), Repr::InfDec);
        assert_eq!(x.try_dec_string().unwrap(), "0.000000001");
        assert_eq!((x.value(), x.milli_value()), (1, 1), "{s}");
    }
    assert_eq!(q("1e-1000000").to_string(), "1e-9"); // the oracle-labeled twin
}

/// "1e2147483648": int32(2147483648) = -2147483648, so the "huge" exponent
/// is the smallest one; scale 0 - (-2^31) wraps back to -2^31, the Round
/// shift 9 - (-2^31) wraps to -2147483639: divide, round up, 1e-9.
#[test]
fn exponent_two_to_the_31_is_one_nano() {
    for s in ["1e2147483648", "15e2147483648", "1E6442450944"] {
        let x = q(s);
        assert_eq!(x.to_string(), "1e-9", "{s}");
        assert_eq!(x.cmp_value(&q("1n")), Ordering::Equal, "{s}");
    }
}

/// "1000000000000000000e2147483638": 19 digits, so inf.Dec; scale 0 -
/// 2147483638; Round shift 9 + 2147483638 = 2147483647 multiplies by
/// 10^2147483647. The value is 10^2147483656 at scale 9. AsCanonicalBytes:
/// exponent -9, removes 2147483665 factors of ten counted in an int32
/// (wraps to -2147483631), exponent -2147483640 is a multiple of 3, so
/// String() is "1e-2147483640". Value(): the quotient is a multiple of
/// 2^64, so big.Int.Int64() is 0.
#[test]
fn huge_value_prints_tiny_exponent() {
    let x = q("1000000000000000000e2147483638");
    assert_eq!(x.repr(), Repr::InfDec);
    assert_eq!(x.to_string(), "1e-2147483640");
    let (neg, digits, exp) = x.decimal_parts();
    assert_eq!((neg, digits.as_str(), exp), (false, "1", 2147483656));
    assert_eq!((x.value(), x.milli_value()), (0, 0));
    assert_eq!(x.as_approximate_f64(), f64::INFINITY);
    assert_eq!(x.cmp_value(&q("1E")), Ordering::Greater);
}

/// A zero inf.Dec keeps its scale; Value() divides 0 by 10^2147483640.
#[test]
fn zero_with_extreme_scale() {
    let x = q("0e-2147483640");
    assert_eq!(x.repr(), Repr::InfDec);
    assert_eq!(x.to_string(), "0");
    assert_eq!((x.value(), x.milli_value()), (0, 0));
    assert!(x.is_zero());
    let z = q("0e2147483647"); // int64Amount{0, MaxInt32}: Go loops 2^31 times in Value()
    assert_eq!((z.repr(), z.value(), z.milli_value()), (Repr::Int64, 0, 0));
}

/// Cmp of int64Amounts 2^31 apart: Go upscales through inf.Dec 10^2147483645.
#[test]
fn compare_across_two_billion_digits() {
    let big = q("1e2147483645");
    let one = q("1");
    assert_eq!(big.apimachinery_cmp(&one), Ok(Ordering::Greater));
    assert_eq!(one.apimachinery_cmp(&big), Ok(Ordering::Less));
    assert_eq!(big.cmp_value(&one), Ordering::Greater);
    // and the wrap-around cases the oracle does label (pairs.tsv): panic
    assert!(q("1e2147483647").apimachinery_cmp(&q("1n")).is_err());
    assert_eq!(q("1e2147483647").cmp_value(&q("1n")), Ordering::Greater);
}

/// All of the above in well under a millisecond each.
#[test]
fn extreme_inputs_are_cheap() {
    let inputs = [
        "1e-2147483647",
        "1000000000000000000e2147483638",
        "1e2147483648",
        "0e-2147483640",
        "99999999999999999999999999e-2147483000",
        "1000000000000000000000e1000000",
    ];
    let t = Instant::now();
    for _ in 0..100 {
        for s in inputs {
            let x = q(s);
            let _ = (x.to_string(), x.value(), x.milli_value(), x.as_approximate_f64());
        }
    }
    let per = t.elapsed() / (100 * inputs.len() as u32);
    println!("beyond the oracle: {} extreme inputs, {:?} per parse+String+Value", inputs.len(), per);
    assert!(per.as_millis() < 5, "{per:?}");
}
