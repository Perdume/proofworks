// Probe C2-c (evaluator): decmathlib-rs 0.4.0 (pure-Rust port of Intel BID decimal128).
// stdin: "op rnd a b [c]" per line; stdout: "result flags" (Intel flag bits: 1 inv, 4 div0, 8 ovf, 16 unf, 32 inexact).
use decmathlib_rs::d128::{d128, RoundingMode as R};
use std::io::{BufRead, Write};
fn main() {
    let (stdin, mut out) = (std::io::stdin(), std::io::BufWriter::new(std::io::stdout()));
    for line in stdin.lock().lines() {
        let line = line.unwrap(); let t: Vec<&str> = line.split(' ').collect();
        let rm = Some(match t[1] { "half_even" => R::NearestEven, "floor" => R::Downward, "ceiling" => R::Upward,
                                   "down" => R::TowardZero, _ => R::NearestAway });
        let mut fl = 0u32; let v: Vec<d128> = t[2..].iter().map(|s| d128::from(*s)).collect();
        let r = std::panic::catch_unwind(|| { let mut f = 0u32; let r = match t[0] {
            "add" => d128::addition(&v[0], &v[1], rm, &mut f), "subtract" => d128::subtraction(&v[0], &v[1], rm, &mut f),
            "multiply" => d128::multiplication(&v[0], &v[1], rm, &mut f), "divide" => d128::division(&v[0], &v[1], rm, &mut f),
            "fma" => d128::fused_multiply_add(&v[0], &v[1], &v[2], rm, &mut f),
            _ => d128::quantize(&v[0], &v[1], rm, &mut f) }; (r, f) });
        match r { Ok((r, f)) => { fl = f; writeln!(out, "{} {}", r, fl).unwrap(); } Err(_) => writeln!(out, "PANIC {fl}").unwrap() }
    }
}
