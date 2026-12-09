//! Runs the real xjb C++ (every build in builds.txt) against floatproof's
//! certified xjb model and against independent oracles.
//!
//!   floatproof-xjb-harness cert PROOFS     every value the xjb certificates name, every build
//!   floatproof-xjb-harness random N        N seeded random f64 (and N/4 f32), every build
//!   floatproof-xjb-harness corpus DIR      corpus/f64_hard.tsv.gz and f32_hard.tsv, every build
//!   floatproof-xjb-harness f32 [BUILD...]  all 2^32 f32 bit patterns (default: every build but ftoa_debug)
//!   floatproof-xjb-harness pyrepr N DIR    ftoa/ssrJSON builds vs Python repr() on N random f64 + the corpus
//!   floatproof-xjb-harness ecma N DIR      ftoa_json builds vs ECMAScript (crates/jcs and Node String(x))
//!   floatproof-xjb-harness builds          list the builds and whether this CPU runs them
//!
//! "Expected" is always the certified decimal (the model, which the xjb
//! certificates prove equal to the shortest-nearest-even reference) rendered
//! by the layout rules of xjb's files (`floatproof::xjb::render`). Every call
//! of a build with ftoa.h (ftoa.cpp, ftoa_modify.cpp, ssrJSON's copy) also
//! checks that the C++ wrote nothing past the buffer size ftoa.h asks for
//! (34 bytes for f64, 21 for f32).

use std::io::{BufRead, Write as _};
use std::process::{Command, ExitCode, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use floatproof::format::{Class, F32, F64};
use floatproof::reference::{Decimal, shortest};
use floatproof::xjb::{Arch, Model, Style, Variant, decimal64, interpret, render, render_into};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Ftoa,
    Json,
    Ssr,
}

pub struct Build {
    pub name: &'static str,
    pub family: Family,
    pub needs: &'static str,
    pub flags: &'static str,
    pub f64: unsafe extern "C" fn(f64, *mut u8) -> *mut u8,
    pub f32: unsafe extern "C" fn(f32, *mut u8) -> *mut u8,
}

include!(concat!(env!("OUT_DIR"), "/builds.rs"));

const SENTINEL: u8 = 0xa5;
const BUF: usize = 64;

impl Build {
    fn runs_here(&self) -> bool {
        match self.needs {
            "avx512" => {
                std::arch::is_x86_feature_detected!("avx512f")
                    && std::arch::is_x86_feature_detected!("avx512bw")
                    && std::arch::is_x86_feature_detected!("avx512dq")
                    && std::arch::is_x86_feature_detected!("avx512vl")
                    && std::arch::is_x86_feature_detected!("avx512ifma")
                    && std::arch::is_x86_feature_detected!("avx512vbmi")
            }
            _ => true,
        }
    }
    /// Buffer bytes the C++ may touch: (f64, f32), as ftoa.h documents them.
    /// ftoa_json.cpp ships without ftoa.h; its buffer use is not checked here.
    fn limits(&self) -> Option<(usize, usize)> {
        match self.family {
            Family::Json => None,
            _ => Some((34, 21)),
        }
    }
    fn style(&self, wide: bool) -> Style {
        match (self.family, wide) {
            (Family::Json, _) => Style::Json,
            (_, true) => Style::Ftoa64,
            (_, false) => Style::Ftoa32,
        }
    }
    /// The string for zero, infinity and NaN.
    fn special(&self, neg: bool, kind: u8) -> String {
        let sign = if neg { "-" } else { "" };
        match (self.family, kind) {
            (_, 0) => format!("{sign}0.0"),
            (Family::Ssr, 1) => format!("{sign}Infinity"),
            (Family::Ssr, _) => String::from("NaN"),
            (_, 1) => format!("{sign}inf"),
            (_, _) => format!("{sign}nan"),
        }
    }
}

/// Largest number of buffer bytes any call touched, per build and width.
static TOUCHED: [[AtomicUsize; 2]; 32] = [const { [const { AtomicUsize::new(0) }; 2] }; 32];

/// One call: the written string, or an error if the C++ touched bytes past its
/// limit. `touched` keeps the largest number of buffer bytes used.
fn call_t(
    b: &Build,
    wide: bool,
    bits: u64,
    buf: &mut [u8; BUF],
    touched_max: &mut usize,
) -> Result<usize, String> {
    buf.fill(SENTINEL);
    let p = buf.as_mut_ptr();
    // SAFETY: the buffer is 64 bytes, above the 34 bytes ftoa.h asks for; the
    // sentinel check below reports any write past the documented size.
    let end = unsafe {
        if wide {
            (b.f64)(f64::from_bits(bits), p)
        } else {
            (b.f32)(f32::from_bits(bits as u32), p)
        }
    };
    let n = end as usize - p as usize;
    let touched = buf
        .iter()
        .rposition(|&c| c != SENTINEL)
        .map_or(0, |p| p + 1);
    *touched_max = (*touched_max).max(touched);
    let Some(lims) = b.limits() else { return Ok(n) };
    let lim = if wide { lims.0 } else { lims.1 };
    if n > lim || buf[lim..].iter().any(|&c| c != SENTINEL) {
        let last = buf.iter().rposition(|&c| c != SENTINEL).unwrap_or(0);
        return Err(format!(
            "wrote up to byte {} (limit {lim}), length {n}",
            last + 1
        ));
    }
    Ok(n)
}

fn call(b: &Build, wide: bool, bits: u64, buf: &mut [u8; BUF]) -> Result<usize, String> {
    let mut t = 0;
    call_t(b, wide, bits, buf, &mut t)
}

/// The expected string of a bit pattern, from the certified model.
fn expected(b: &Build, wide: bool, bits: u64, m64: &Model, m32: &Model) -> String {
    let (neg, abs, exp_all, frac_mask) = if wide {
        (
            bits >> 63 == 1,
            bits & !(1u64 << 63),
            0x7ff0_0000_0000_0000u64,
            (1u64 << 52) - 1,
        )
    } else {
        (
            bits >> 31 & 1 == 1,
            bits & 0x7fff_ffff,
            0x7f80_0000u64,
            (1u64 << 23) - 1,
        )
    };
    if abs == 0 {
        return b.special(neg, 0);
    }
    if abs & exp_all == exp_all {
        return b.special(neg, if abs & frac_mask == 0 { 1 } else { 2 });
    }
    let (d, defect) = if wide {
        decimal64(m64, abs)
    } else {
        interpret(m32.f32(abs as u32))
    };
    assert!(
        defect.is_none(),
        "certified model reports a defect at {bits:#x}"
    );
    render(b.style(wide), neg, Some(d))
}

fn models(b: &Build) -> (&'static Model, &'static Model) {
    use std::sync::OnceLock;
    static X: OnceLock<(Model, Model, Model, Model)> = OnceLock::new();
    let m = X.get_or_init(|| {
        (
            Model::new(Arch::X64, Variant::Ftoa),
            Model::new(Arch::X64, Variant::Json),
            Model::new(Arch::Aarch64, Variant::Ftoa),
            Model::new(Arch::Aarch64, Variant::Json),
        )
    });
    let arm = b.flags.contains("EMULATE_AARCH64");
    match (b.family, arm) {
        (Family::Json, false) => (&m.1, &m.1),
        (Family::Json, true) => (&m.3, &m.3),
        (_, false) => (&m.0, &m.0),
        (_, true) => (&m.2, &m.2),
    }
}

/// One thread's counts, flushed into a [`Tally`] now and then.
#[derive(Default)]
struct Local {
    checked: [u64; 32],
    touched: [[usize; 2]; 32],
}

/// Running tallies per build.
struct Tally {
    checked: Vec<AtomicU64>,
    bad: Vec<AtomicU64>,
    shown: Mutex<Vec<String>>,
}

impl Tally {
    fn new() -> Tally {
        Tally {
            checked: BUILDS.iter().map(|_| AtomicU64::new(0)).collect(),
            bad: BUILDS.iter().map(|_| AtomicU64::new(0)).collect(),
            shown: Mutex::new(Vec::new()),
        }
    }
    /// Add a thread's counts to the totals.
    fn flush(&self, l: &mut Local) {
        for i in 0..BUILDS.len() {
            self.checked[i].fetch_add(l.checked[i], Ordering::Relaxed);
            TOUCHED[i][0].fetch_max(l.touched[i][0], Ordering::Relaxed);
            TOUCHED[i][1].fetch_max(l.touched[i][1], Ordering::Relaxed);
        }
        *l = Local::default();
    }
    fn check_local(
        &self,
        l: &mut Local,
        i: usize,
        wide: bool,
        bits: u64,
        want: &str,
        buf: &mut [u8; BUF],
    ) {
        let b = &BUILDS[i];
        l.checked[i] += 1;
        let got = call_t(b, wide, bits, buf, &mut l.touched[i][wide as usize]);
        let ok = matches!(&got, Ok(n) if &buf[..*n] == want.as_bytes());
        if !ok {
            let k = self.bad[i].fetch_add(1, Ordering::Relaxed);
            if k < 5 {
                let g = match got {
                    Ok(n) => format!("{:?}", String::from_utf8_lossy(&buf[..n])),
                    Err(e) => e,
                };
                self.shown.lock().unwrap().push(format!(
                    "  MISMATCH {} {} {bits:#x}: got {g}, want {want:?}",
                    b.name,
                    if wide { "f64" } else { "f32" }
                ));
            }
        }
    }
    fn report(&self, what: &str) -> bool {
        for s in self.shown.lock().unwrap().iter() {
            println!("{s}");
        }
        let mut ok = true;
        for (i, b) in BUILDS.iter().enumerate() {
            let (c, k) = (
                self.checked[i].load(Ordering::Relaxed),
                self.bad[i].load(Ordering::Relaxed),
            );
            if c == 0 {
                continue;
            }
            let t = &TOUCHED[i];
            let used = match b.limits() {
                Some((l64, l32)) => {
                    let (u64_, u32_) = (t[1].load(Ordering::Relaxed), t[0].load(Ordering::Relaxed));
                    let mut parts = Vec::new();
                    if u64_ > 0 {
                        parts.push(format!("{u64_} of {l64} bytes for f64"));
                    }
                    if u32_ > 0 {
                        parts.push(format!("{u32_} of {l32} for f32"));
                    }
                    if parts.is_empty() {
                        String::new()
                    } else {
                        format!(" (buffer: at most {})", parts.join(", "))
                    }
                }
                None => String::new(),
            };
            println!(
                "  {what} {:13} {c:>12} checked, {k} mismatches{used}",
                b.name
            );
            ok &= k == 0;
        }
        ok
    }
}

fn active(names: &[String], include_debug: bool) -> Vec<usize> {
    (0..BUILDS.len())
        .filter(|&i| {
            let b = &BUILDS[i];
            if !b.runs_here() {
                println!("  skip {} (CPU lacks {})", b.name, b.needs);
                return false;
            }
            if names.is_empty() {
                include_debug || b.name != "ftoa_debug"
            } else {
                names.iter().any(|n| n == b.name)
            }
        })
        .collect()
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}

/// Seeded f64 inputs: random bit patterns, short decimals (integers and
/// fixed-notation boundaries), and the extreme binades.
fn random_f64(n: usize, seed: u64) -> Vec<u64> {
    let mut s = seed;
    let mut v = Vec::with_capacity(n);
    for i in 0..n {
        let r = xorshift(&mut s);
        let bits = match i % 4 {
            0 | 1 => r,
            2 => {
                let digits = 1 + (r % 17) as u32;
                let d = (xorshift(&mut s) % 10u64.pow(digits)).max(1);
                let e = (xorshift(&mut s) % 61) as i32 - 30;
                let x: f64 = format!("{d}e{e}").parse().unwrap();
                x.to_bits() | (r >> 63 << 63)
            }
            _ => {
                let raw = [0u64, 1, 2, 2045, 2046][(r % 5) as usize];
                (raw << 52) | (xorshift(&mut s) & ((1 << 52) - 1)) | (r >> 63 << 63)
            }
        };
        v.push(bits);
    }
    v
}

fn par_for(n: usize, f: impl Fn(usize) + Sync) {
    let threads = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4);
    let next = AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= n {
                        break;
                    }
                    f(i);
                }
            });
        }
    });
}

/// Check a list of (wide, bits, expected decimal or None) on every active build.
fn check_values(vals: &[(bool, u64, Option<Decimal>)], idx: &[usize], what: &str) -> bool {
    let t = Tally::new();
    let chunks = vals.len().div_ceil(4096);
    par_for(chunks, |c| {
        let mut buf = [0u8; BUF];
        let mut local = Local::default();
        for &(wide, bits, dec) in &vals[c * 4096..((c + 1) * 4096).min(vals.len())] {
            for &i in idx {
                let b = &BUILDS[i];
                let (m64, m32) = models(b);
                let want = match dec {
                    Some(d) => {
                        let neg = if wide {
                            bits >> 63 == 1
                        } else {
                            bits >> 31 & 1 == 1
                        };
                        render(b.style(wide), neg, Some(d))
                    }
                    None => expected(b, wide, bits, m64, m32),
                };
                t.check_local(&mut local, i, wide, bits, &want, &mut buf);
            }
        }
        t.flush(&mut local);
    });
    t.report(what)
}

fn parse_dec(s: &str) -> Decimal {
    let (d, e) = s.split_once('e').unwrap();
    Decimal {
        digits: d.parse().unwrap(),
        exp: e.parse().unwrap(),
    }
}

/// Every value an xjb certificate names, with the reference decimal it records
/// (S, I, V lines) or computes (members of K classes).
fn cert_values(dir: &str) -> Vec<(bool, u64, Option<Decimal>)> {
    let mut out = Vec::new();
    for (file, wide) in [
        ("xjb_f64.cert", true),
        ("xjb_f32_x64.cert", false),
        ("xjb_f32_aarch64.cert", false),
    ] {
        let text = std::fs::read_to_string(format!("{dir}/{file}")).expect("read certificate");
        let (sb, off) = if wide { (52u32, 1075i32) } else { (23, 150) };
        let mut ek: (i32, i32) = (0, 0);
        let to_bits = |tag: &str, sig: u64| -> u64 {
            if tag == "sub" {
                sig
            } else {
                (tag.parse::<u64>().unwrap() << sb) | (sig - (1u64 << sb))
            }
        };
        for line in text.lines() {
            let f: Vec<&str> = line.split_whitespace().collect();
            match f.first().copied() {
                Some("E") => {
                    let get = |k: &str| {
                        f.iter()
                            .find_map(|x| x.strip_prefix(k))
                            .unwrap()
                            .parse::<i32>()
                            .unwrap()
                    };
                    ek = (get("e="), get("k="));
                }
                Some("S") => {
                    let sig = u64::from_str_radix(f[2].trim_start_matches("0x"), 16).unwrap();
                    let bits = to_bits(f[1], sig);
                    let d = parse_dec(f[3]);
                    out.push((wide, bits, Some(d)));
                    out.push((wide, bits | if wide { 1 << 63 } else { 1 << 31 }, Some(d)));
                }
                Some("K") => {
                    let get = |k: &str| f.iter().find_map(|x| x.strip_prefix(k)).unwrap();
                    let first = u64::from_str_radix(get("first="), 16).unwrap();
                    let count: u64 = get("count=").parse().unwrap();
                    // D = denominator of 2^e / 10^(k+1) in lowest terms.
                    let (e, k) = ek;
                    let p2 = (k + 1 - e).max(0) as u32;
                    let p5 = (k + 1).max(0) as u32;
                    let d = if p2 >= 64 || p5 >= 28 {
                        u128::MAX
                    } else {
                        (1u128 << p2).saturating_mul(5u128.pow(p5))
                    };
                    let mut members = vec![first];
                    if count > 1 && d < u64::MAX as u128 {
                        members.push(first + d as u64);
                        members.push(first + (count - 1) * d as u64);
                    }
                    for sig in members {
                        let q = if f[1] == "sub" {
                            1 - off
                        } else {
                            f[1].parse::<i32>().unwrap() - off
                        };
                        out.push((wide, to_bits(f[1], sig), Some(shortest(sig, q, false))));
                    }
                }
                Some("I") => {
                    let raw: u64 = f[1].parse().unwrap();
                    out.push((wide, raw << sb, Some(parse_dec(f[2]))));
                }
                Some("V") => out.push((wide, 1, Some(parse_dec(f[2])))),
                _ => {}
            }
        }
    }
    out
}

fn corpus_values(dir: &str) -> Vec<(bool, u64, Option<Decimal>)> {
    let mut out = Vec::new();
    let gz = Command::new("gzip")
        .arg("-dc")
        .arg(format!("{dir}/f64_hard.tsv.gz"))
        .output()
        .expect("gzip");
    let f64_text = String::from_utf8(gz.stdout).unwrap();
    let f32_text = std::fs::read_to_string(format!("{dir}/f32_hard.tsv")).expect("f32 corpus");
    for (text, wide) in [(f64_text, true), (f32_text, false)] {
        for line in text.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let bits = u64::from_str_radix(f[0], 16).unwrap();
            out.push((wide, bits, Some(parse_dec(f[1]))));
        }
    }
    out
}

/// Runs `prog args` with one hex bit pattern per line on stdin; returns its lines.
fn oracle(prog: &str, args: &[&str], bits: &[u64]) -> Option<Vec<String>> {
    let mut child = Command::new(prog)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .ok()?;
    let mut stdin = child.stdin.take().unwrap();
    let input: String = bits.iter().map(|b| format!("{b:016x}\n")).collect();
    let writer = std::thread::spawn(move || {
        stdin.write_all(input.as_bytes()).unwrap();
    });
    let out = child.wait_with_output().ok()?;
    writer.join().unwrap();
    if !out.status.success() {
        return None;
    }
    Some(out.stdout.lines().map(|l| l.unwrap()).collect())
}

/// One or more doubles for every layout class: each decimal exponent of a
/// finite double (-324..=308) times each digit count (1..=17), both signs,
/// plus the zeros. Layout depends only on (sign, digit count, exponent).
fn class_values() -> Vec<u64> {
    let mut v = vec![0u64, 1 << 63];
    for e in -324..=308i32 {
        for n in 1..=17usize {
            for (first, mid, last) in [('1', '0', '7'), ('9', '9', '3'), ('4', '5', '1')] {
                let mut d = String::new();
                d.push(first);
                if n >= 2 {
                    d.push('.');
                    for _ in 0..n - 2 {
                        d.push(mid);
                    }
                    d.push(last);
                }
                let x: f64 = format!("{d}e{e}").parse().unwrap();
                if x.is_finite() && x != 0.0 {
                    v.push(x.to_bits());
                    v.push((-x).to_bits());
                }
            }
        }
    }
    v
}

fn finite_f64(n: usize, dir: &str) -> Vec<u64> {
    let mut v: Vec<u64> = random_f64(n, 0x5eed_0f_a11)
        .into_iter()
        .filter(|b| b & 0x7ff0_0000_0000_0000 != 0x7ff0_0000_0000_0000)
        .collect();
    v.extend(class_values());
    for (wide, bits, _) in corpus_values(dir) {
        if wide {
            v.push(bits);
        }
    }
    v
}

const PY_REPR: &str = "import sys,struct\nfor l in sys.stdin:\n    print(repr(struct.unpack('<d', struct.pack('<Q', int(l, 16)))[0]))\n";
const NODE_STRING: &str = "const rl=require('readline').createInterface({input:process.stdin});const b=Buffer.alloc(8);const out=[];\
rl.on('line',l=>{b.writeBigUInt64LE(BigInt('0x'+l));out.push(String(b.readDoubleLE(0)));});rl.on('close',()=>{process.stdout.write(out.join('\\n')+'\\n');});";

fn cmd_pyrepr(n: usize, dir: &str) -> bool {
    let vals = finite_f64(n, dir);
    let Some(want) = oracle("python3", &["-I", "-c", PY_REPR], &vals) else {
        println!("pyrepr: UNVERIFIED (python3 not available)");
        return true;
    };
    let t = Tally::new();
    let idx: Vec<usize> = active(&[], true)
        .into_iter()
        .filter(|&i| BUILDS[i].family != Family::Json)
        .collect();
    let mut buf = [0u8; BUF];
    let mut local = Local::default();
    for (bits, w) in vals.iter().zip(&want) {
        for &i in &idx {
            t.check_local(&mut local, i, true, *bits, w, &mut buf);
        }
    }
    t.flush(&mut local);
    println!(
        "pyrepr: {} finite f64 (random, layout classes, corpus) against Python {}",
        vals.len(),
        python_version()
    );
    t.report("pyrepr")
}

fn python_version() -> String {
    Command::new("python3")
        .arg("-V")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn cmd_ecma(n: usize, dir: &str) -> bool {
    let vals = finite_f64(n, dir);
    let jcs: Vec<String> = vals
        .iter()
        .map(|&b| jcs::format_number(f64::from_bits(b)))
        .collect();
    let node = oracle("node", &["-e", NODE_STRING], &vals);
    let mut ok = true;
    if let Some(node) = &node {
        let diff = jcs.iter().zip(node).filter(|(a, b)| a != b).count();
        println!(
            "ecma: crates/jcs vs Node {} String(x): {diff} differences in {}",
            node_version(),
            vals.len()
        );
        ok &= diff == 0;
    } else {
        println!("ecma: Node UNVERIFIED (node not available); using crates/jcs only");
    }
    let idx: Vec<usize> = active(&[], true)
        .into_iter()
        .filter(|&i| BUILDS[i].family == Family::Json)
        .collect();
    let mut buf = [0u8; BUF];
    for &i in &idx {
        let b = &BUILDS[i];
        let (mut same, mut dot_zero, mut zero, mut other) = (0u64, 0u64, 0u64, 0u64);
        let mut shown = 0;
        for (k, &bits) in vals.iter().enumerate() {
            let n = call(b, true, bits, &mut buf).expect("buffer");
            let got = std::str::from_utf8(&buf[..n]).unwrap().to_string();
            let want = &jcs[k];
            if &got == want {
                same += 1;
            } else if f64::from_bits(bits) == 0.0 && want == "0" {
                zero += 1;
            } else if got.strip_suffix(".0") == Some(want.as_str()) {
                dot_zero += 1;
            } else {
                other += 1;
                if shown < 5 {
                    shown += 1;
                    println!(
                        "  ECMA MISMATCH {} {bits:#x}: xjb {got:?}, ECMAScript {want:?}",
                        b.name
                    );
                }
            }
        }
        println!(
            "  ecma {:13} {} values: {same} identical, {dot_zero} integers with an extra \".0\", {zero} zeros (\"0.0\"/\"-0.0\" vs \"0\"), {other} other differences",
            b.name,
            vals.len()
        );
        ok &= other == 0;
    }
    ok
}

fn node_version() -> String {
    Command::new("node")
        .arg("-v")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn cmd_f32(names: &[String]) -> bool {
    let idx = active(names, false);
    let t = Tally::new();
    let start = Instant::now();
    let (mx, ma) = (
        Model::new(Arch::X64, Variant::Ftoa),
        Model::new(Arch::Aarch64, Variant::Ftoa),
    );
    let arch_diff = AtomicU64::new(0);
    const CHUNK: u64 = 1 << 20;
    let done = AtomicU64::new(0);
    par_for((1u64 << 32).div_ceil(CHUNK) as usize, |c| {
        let mut buf = [0u8; BUF];
        let mut local = Local::default();
        let (mut w_ftoa, mut w_json) = (String::new(), String::new());
        let lo = c as u64 * CHUNK;
        for bits in lo..lo + CHUNK {
            let abs = bits as u32 & 0x7fff_ffff;
            let neg = bits >> 31 & 1 == 1;
            let finite = abs != 0 && abs & 0x7f80_0000 != 0x7f80_0000;
            if finite {
                // Both architectures' models are certified; they must agree everywhere.
                let (d, defect) = interpret(mx.f32(abs));
                let (da, defect_a) = interpret(ma.f32(abs));
                assert!(
                    defect.is_none() && defect_a.is_none(),
                    "certified model reports a defect at {bits:#x}"
                );
                if d != da {
                    arch_diff.fetch_add(1, Ordering::Relaxed);
                }
                render_into(&mut w_ftoa, Style::Ftoa32, neg, Some(d));
                render_into(&mut w_json, Style::Json, neg, Some(d));
            }
            for &i in &idx {
                let b = &BUILDS[i];
                if finite {
                    let want = if b.family == Family::Json {
                        &w_json
                    } else {
                        &w_ftoa
                    };
                    t.check_local(&mut local, i, false, bits, want, &mut buf);
                } else {
                    let want = expected(b, false, bits, &mx, &mx);
                    t.check_local(&mut local, i, false, bits, &want, &mut buf);
                }
            }
        }
        t.flush(&mut local);
        let d = done.fetch_add(1, Ordering::Relaxed) + 1;
        if d % 512 == 0 {
            eprintln!(
                "  f32: {d}/4096 chunks, {:.0}s",
                start.elapsed().as_secs_f64()
            );
        }
    });
    let ad = arch_diff.load(Ordering::Relaxed);
    println!(
        "f32: all 2^32 bit patterns in {:.0}s; x64 and aarch64 models differ on {ad}",
        start.elapsed().as_secs_f64()
    );
    t.report("f32") && ad == 0
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let sub = args.first().map(String::as_str).unwrap_or("");
    let ok = match sub {
        "builds" => {
            for b in BUILDS {
                println!(
                    "{:13} {:?} {} runs_here={} flags: {}",
                    b.name,
                    b.family,
                    b.needs,
                    b.runs_here(),
                    b.flags
                );
            }
            true
        }
        "cert" => {
            let dir = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("../../../crates/floatproof/proofs");
            let vals = cert_values(dir);
            println!(
                "cert: {} values named by the xjb certificates (both signs), every build",
                vals.len()
            );
            check_values(&vals, &active(&[], true), "cert")
        }
        "random" => {
            let n: usize = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(1_000_000);
            let mut vals: Vec<(bool, u64, Option<Decimal>)> = random_f64(n, 0x0123_4567_89ab_cdef)
                .into_iter()
                .map(|b| (true, b, None))
                .collect();
            let mut s = 0xfeed_beefu64;
            vals.extend((0..n / 4).map(|_| (false, xorshift(&mut s) >> 32, None)));
            // The model is certified; re-check a sample against the big-integer reference anyway.
            let m = Model::new(Arch::X64, Variant::Ftoa);
            let mut sampled = 0;
            for &(wide, bits, _) in vals.iter().step_by(37) {
                let fmt = if wide { F64 } else { F32 };
                let abs = if wide {
                    bits & !(1 << 63)
                } else {
                    bits & 0x7fff_ffff
                };
                if let Class::Finite {
                    c, q, narrow_below, ..
                } = fmt.decode(abs)
                {
                    let got = if wide {
                        decimal64(&m, abs).0
                    } else {
                        interpret(m.f32(abs as u32)).0
                    };
                    assert_eq!(
                        got,
                        shortest(c, q, narrow_below),
                        "model vs reference at {bits:#x}"
                    );
                    sampled += 1;
                }
            }
            println!(
                "random: {n} f64 + {} f32 (model re-checked against the reference on {sampled})",
                n / 4
            );
            check_values(&vals, &active(&[], true), "random")
        }
        "corpus" => {
            let dir = args
                .get(1)
                .map(String::as_str)
                .unwrap_or("../../../crates/floatproof/corpus");
            let vals = corpus_values(dir);
            println!("corpus: {} boundary-hard values", vals.len());
            check_values(&vals, &active(&[], true), "corpus")
        }
        "f32" => cmd_f32(&args[1..]),
        "pyrepr" => {
            let n: usize = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(1_000_000);
            cmd_pyrepr(
                n,
                args.get(2)
                    .map(String::as_str)
                    .unwrap_or("../../../crates/floatproof/corpus"),
            )
        }
        "ecma" => {
            let n: usize = args
                .get(1)
                .and_then(|s| s.parse().ok())
                .unwrap_or(1_000_000);
            cmd_ecma(
                n,
                args.get(2)
                    .map(String::as_str)
                    .unwrap_or("../../../crates/floatproof/corpus"),
            )
        }
        _ => {
            eprintln!(
                "usage: floatproof-xjb-harness builds|cert [DIR]|random [N]|corpus [DIR]|f32 [BUILD...]|pyrepr [N] [DIR]|ecma [N] [DIR]"
            );
            false
        }
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
