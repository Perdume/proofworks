//! Differential harness for the integer <-> float conversions.
//!
//! For each of the 36 functions of compiler_builtins 0.1.160 `src/float/conv.rs`
//! it runs three real implementations
//!
//! * `pinned`: the crates.io 0.1.160 tarball (Cargo.lock pins its SHA-256),
//!   compiled here with `mangled-names`;
//! * `sysroot`: the unmangled symbol of the running toolchain's own
//!   compiler_builtins (what `as` calls when there is no instruction; for
//!   rustc 1.97 that is library/compiler-builtins, same algorithm as 0.1.160);
//! * `native`: Rust's `as` cast, which on x86-64 is a hardware instruction
//!   sequence (cvtsi2sd, cvttsd2si, ...) for 64-bit and narrower integers with
//!   f32/f64, and a libcall plus LLVM's saturation code otherwise;
//!
//! and compares them with floatproof's transcription (`conv::run`) and
//! specification (`conv::reference`) on every boundary argument of the
//! case-split certificate and on N seeded random arguments.
//!
//!   floatproof-intconv-harness [N]      default N = 100000000 per function
#![feature(f128)]

use floatproof::conv::{self, FUNCS, Func, Mutant};
use floatproof::conv_cert::boundary_values;

use compiler_builtins::float::conv as cb;

/// The toolchain's own compiler_builtins symbols.
mod sys {
    unsafe extern "C" {
        pub fn __floatunsisf(i: u32) -> f32;
        pub fn __floatunsidf(i: u32) -> f64;
        pub fn __floatundisf(i: u64) -> f32;
        pub fn __floatundidf(i: u64) -> f64;
        pub fn __floatuntisf(i: u128) -> f32;
        pub fn __floatuntidf(i: u128) -> f64;
        pub fn __floatunsitf(i: u32) -> f128;
        pub fn __floatunditf(i: u64) -> f128;
        pub fn __floatuntitf(i: u128) -> f128;
        pub fn __floatsisf(i: i32) -> f32;
        pub fn __floatsidf(i: i32) -> f64;
        pub fn __floatdisf(i: i64) -> f32;
        pub fn __floatdidf(i: i64) -> f64;
        pub fn __floattisf(i: i128) -> f32;
        pub fn __floattidf(i: i128) -> f64;
        pub fn __floatsitf(i: i32) -> f128;
        pub fn __floatditf(i: i64) -> f128;
        pub fn __floattitf(i: i128) -> f128;
        pub fn __fixunssfsi(f: f32) -> u32;
        pub fn __fixunssfdi(f: f32) -> u64;
        pub fn __fixunssfti(f: f32) -> u128;
        pub fn __fixunsdfsi(f: f64) -> u32;
        pub fn __fixunsdfdi(f: f64) -> u64;
        pub fn __fixunsdfti(f: f64) -> u128;
        pub fn __fixunstfsi(f: f128) -> u32;
        pub fn __fixunstfdi(f: f128) -> u64;
        pub fn __fixunstfti(f: f128) -> u128;
        pub fn __fixsfsi(f: f32) -> i32;
        pub fn __fixsfdi(f: f32) -> i64;
        pub fn __fixsfti(f: f32) -> i128;
        pub fn __fixdfsi(f: f64) -> i32;
        pub fn __fixdfdi(f: f64) -> i64;
        pub fn __fixdfti(f: f64) -> i128;
        pub fn __fixtfsi(f: f128) -> i32;
        pub fn __fixtfdi(f: f128) -> i64;
        pub fn __fixtfti(f: f128) -> i128;
    }
}

type Call = fn(u128) -> u128;

struct Impl {
    symbol: &'static str,
    pinned: Call,
    sysroot: Call,
    native: Call,
    /// `as` is a hardware instruction sequence (x86-64, 64-bit and narrower).
    hardware: bool,
}

macro_rules! i2f {
    ($sym:ident, $ut:ty, $it:ty, $ft:ty) => {
        Impl {
            symbol: stringify!($sym),
            pinned: |x| cb::$sym(x as $ut as $it).to_bits() as u128,
            sysroot: |x| unsafe { sys::$sym(x as $ut as $it) }.to_bits() as u128,
            native: |x| (std::hint::black_box(x as $ut as $it) as $ft).to_bits() as u128,
            hardware: <$ut>::BITS <= 64 && <$ft>::MANTISSA_DIGITS <= 53,
        }
    };
}

macro_rules! f2i {
    ($sym:ident, $ft:ty, $fb:ty, $it:ty, $ut:ty) => {
        Impl {
            symbol: stringify!($sym),
            pinned: |x| cb::$sym(<$ft>::from_bits(x as $fb)) as $ut as u128,
            sysroot: |x| unsafe { sys::$sym(<$ft>::from_bits(x as $fb)) } as $ut as u128,
            native: |x| (std::hint::black_box(<$ft>::from_bits(x as $fb)) as $it) as $ut as u128,
            hardware: <$ut>::BITS <= 64 && <$ft>::MANTISSA_DIGITS <= 53,
        }
    };
}

fn impls() -> Vec<Impl> {
    vec![
        i2f!(__floatunsisf, u32, u32, f32),
        i2f!(__floatunsidf, u32, u32, f64),
        i2f!(__floatundisf, u64, u64, f32),
        i2f!(__floatundidf, u64, u64, f64),
        i2f!(__floatuntisf, u128, u128, f32),
        i2f!(__floatuntidf, u128, u128, f64),
        i2f!(__floatunsitf, u32, u32, f128),
        i2f!(__floatunditf, u64, u64, f128),
        i2f!(__floatuntitf, u128, u128, f128),
        i2f!(__floatsisf, u32, i32, f32),
        i2f!(__floatsidf, u32, i32, f64),
        i2f!(__floatdisf, u64, i64, f32),
        i2f!(__floatdidf, u64, i64, f64),
        i2f!(__floattisf, u128, i128, f32),
        i2f!(__floattidf, u128, i128, f64),
        i2f!(__floatsitf, u32, i32, f128),
        i2f!(__floatditf, u64, i64, f128),
        i2f!(__floattitf, u128, i128, f128),
        f2i!(__fixunssfsi, f32, u32, u32, u32),
        f2i!(__fixunssfdi, f32, u32, u64, u64),
        f2i!(__fixunssfti, f32, u32, u128, u128),
        f2i!(__fixunsdfsi, f64, u64, u32, u32),
        f2i!(__fixunsdfdi, f64, u64, u64, u64),
        f2i!(__fixunsdfti, f64, u64, u128, u128),
        f2i!(__fixunstfsi, f128, u128, u32, u32),
        f2i!(__fixunstfdi, f128, u128, u64, u64),
        f2i!(__fixunstfti, f128, u128, u128, u128),
        f2i!(__fixsfsi, f32, u32, i32, u32),
        f2i!(__fixsfdi, f32, u32, i64, u64),
        f2i!(__fixsfti, f32, u32, i128, u128),
        f2i!(__fixdfsi, f64, u64, i32, u32),
        f2i!(__fixdfdi, f64, u64, i64, u64),
        f2i!(__fixdfti, f64, u64, i128, u128),
        f2i!(__fixtfsi, f128, u128, i32, u32),
        f2i!(__fixtfdi, f128, u128, i64, u64),
        f2i!(__fixtfti, f128, u128, i128, u128),
    ]
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn wide(&mut self) -> u128 {
        (self.next() as u128) << 64 | self.next() as u128
    }
}

/// A random argument: a third uniform bits, a third with a random number of
/// leading zeros (every binade equally likely), a third with a rounding tail
/// at half an ulp (+-1) or a float exponent near the integer range.
fn argument(r: &mut Rng, func: &Func) -> u128 {
    let w = func.in_bits();
    let m = conv::mask(w);
    let u = r.wide() & m;
    match r.next() % 3 {
        0 => u,
        1 => u >> (r.next() % w as u64),
        _ => match func.dir {
            conv::Dir::IntToFloat => {
                let k = r.next() % w as u64;
                let x = (u >> (w as u64 - 1 - k)) | 1u128 << k; // leading one at k
                let p = func.float.sig as u64 + 1;
                if k >= p {
                    let d = k - (p - 1);
                    let half = 1u128 << (d - 1);
                    let tail = match r.next() % 3 {
                        0 => half,
                        1 => half + 1,
                        _ => half - 1,
                    };
                    (x >> d << d) | tail
                } else {
                    x
                }
            }
            conv::Dir::FloatToInt => {
                let f = func.float;
                let e = (f.bias() as u64 - 2 + r.next() % (func.int.bits as u64 + 5)) as u128;
                (u & (f.sig_mask() | f.sign_mask())) | (e << f.sig)
            }
        },
    }
}

fn main() {
    let n: u64 = std::env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(100_000_000);
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) as u64;
    let impls = impls();
    let t0 = std::time::Instant::now();
    let mut failures = 0u64;
    println!("{:14} {:>9} {:>11}  pinned sysroot native model  (mismatches against the specification)", "function", "boundary", "random");
    for (idx, func) in FUNCS.iter().enumerate() {
        let im = &impls[idx];
        assert_eq!(im.symbol, func.symbol);
        let check = |x: u128, bad: &mut [u64; 4], first: &mut Option<(u128, &'static str)>| {
            let want = conv::reference::eval(func, x);
            let got = [(im.pinned)(x), (im.sysroot)(x), (im.native)(x), conv::run(func, x, Mutant::None).0];
            for (i, g) in got.iter().enumerate() {
                if *g != want {
                    bad[i] += 1;
                    first.get_or_insert((x, ["pinned", "sysroot", "native", "model"][i]));
                }
            }
        };
        let mut bad = [0u64; 4];
        let mut first = None;
        let bvals = boundary_values(func);
        for &x in &bvals {
            check(x, &mut bad, &mut first);
        }
        let per = n / threads;
        let parts: Vec<([u64; 4], Option<(u128, &'static str)>)> = std::thread::scope(|sc| {
            let hs: Vec<_> = (0..threads)
                .map(|t| {
                    sc.spawn(move || {
                        let mut r = Rng(0x5EED_0000 ^ (idx as u64) << 32 ^ t);
                        let (mut b, mut f) = ([0u64; 4], None);
                        for _ in 0..per {
                            let x = argument(&mut r, func);
                            check(x, &mut b, &mut f);
                        }
                        (b, f)
                    })
                })
                .collect();
            hs.into_iter().map(|h| h.join().unwrap()).collect()
        });
        for (b, f) in parts {
            for i in 0..4 {
                bad[i] += b[i];
            }
            if first.is_none() {
                first = f;
            }
        }
        failures += bad.iter().sum::<u64>();
        println!(
            "{:14} {:>9} {:>11}  {:>6} {:>7} {:>6} {:>5}  {}{}",
            func.symbol,
            bvals.len(),
            per * threads,
            bad[0],
            bad[1],
            bad[2],
            bad[3],
            if im.hardware { "as = x86-64 instructions" } else { "as = libcall" },
            first.map(|(x, w)| format!("  first: {w} at {x:#x}")).unwrap_or_default()
        );
    }
    println!(
        "intconv harness: 36 functions, {} mismatches in total ({:.0}s)",
        failures,
        t0.elapsed().as_secs_f64()
    );
    if failures != 0 {
        std::process::exit(1);
    }
}
