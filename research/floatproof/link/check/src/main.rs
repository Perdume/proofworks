//! zmij-link: the real zmij 1.0.23 code (compiled from the pinned crate by
//! ../mkprobe.py) against floatproof's model, specification and certificates.
//!
//!   zmij-link digits          zmij's to_digits on every input it can get (PROOF.md 7, lemma D)
//!   zmij-link render PROOFS   derive zmij_render.cert from zmij's own writer; must match
//!   zmij-link subnormal       write()'s subnormal branch on every class it can receive
//!                             (PROOF.md 7, lemma N); templates must equal the rules'
//!   zmij-link points PROOFS   to_decimal constants for every binade, and every decision
//!                             point of zmij_f64/f32.cert (S, K, I lines and one significand
//!                             per gap and parity) through zmij's to_decimal and write
//!   zmij-link all PROOFS      the four above

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use floatproof::bigint::Big;
use floatproof::cert::{gap_points, plan, ratio_nd};
use floatproof::format::{Class as FClass, F32, F64};
use floatproof::reference::{Decimal, shortest};
use floatproof::render::{Buf, zmij_style};
use floatproof::render_cert::{F32_LAYOUT, F64_LAYOUT, HEADER, Layout, derive, derive_classes, spec_writer, sub_classes, sub_domain};
use floatproof::zmij::{Raw, Regular, Width, irregular};
use zmij_probe::probe::{self, Dec};

fn threads() -> u64 {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) as u64
}

fn ascii8(mut v: u64) -> [u8; 8] {
    let mut out = [b'0'; 8];
    for i in (0..8).rev() {
        out[i] = b'0' + (v % 10) as u8;
        v /= 10;
    }
    out
}

/// Positions up to the last nonzero digit of the 8-digit field (0 for 0).
fn nd8(v: u64) -> usize {
    if v == 0 { 0 } else { 8 - tz10(v) }
}

fn tz10(mut v: u64) -> usize {
    let mut n = 0;
    while v % 10 == 0 {
        v /= 10;
        n += 1;
    }
    n
}

/// Lemma D: zmij's to_digits writes the zero-padded digits of its argument and
/// counts them up to the last nonzero one, for every argument the writer can
/// pass. f32 passes values below 10^8: all of them are run. f64 passes values
/// in [10^14, 10^16) and splits them into two 8-digit halves that the code
/// handles in separate SIMD lanes (or separate calls): every value of the low
/// half (0..10^8) and of the high half (10^6..10^8) is run.
fn digits() -> bool {
    let t = Instant::now();
    let bad = AtomicU64::new(0);
    let report = |what: String| {
        if bad.fetch_add(1, Ordering::Relaxed) < 10 {
            println!("  MISMATCH {what}");
        }
    };
    const E8: u64 = 100_000_000;
    // The f64 writer passes sig in [10^14, 10^16): high half in [10^6, 10^8).
    const E6: u64 = 1_000_000;
    let th = threads();
    std::thread::scope(|sc| {
        for tid in 0..th {
            let report = &report;
            sc.spawn(move || {
                for v in (tid * E8 / th)..((tid + 1) * E8 / th) {
                    let a = ascii8(v);
                    let n = nd8(v);
                    let (b, k) = probe::digits_f32(v);
                    if b != a || k != n {
                        report(format!("f32 to_digits({v}) = {:?} {k}", String::from_utf8_lossy(&b)));
                    }
                    // Low half v (every value), high half some value of its domain.
                    let h = E6 + v * 7919 % (E8 - E6);
                    let (b, k) = probe::digits_f64(h * E8 + v);
                    if b[..8] != ascii8(h) || b[8..] != a || k != if v == 0 { nd8(h) } else { 8 + n } {
                        report(format!("f64 to_digits({}) = {:?} {k}", h * E8 + v, String::from_utf8_lossy(&b)));
                    }
                    if v < E6 {
                        continue;
                    }
                    // High half v (every value the writer can pass), low half 0 and nonzero.
                    let (b, k) = probe::digits_f64(v * E8);
                    if b[..8] != a || b[8..] != *b"00000000" || k != n {
                        report(format!("f64 to_digits({}) = {:?} {k}", v * E8, String::from_utf8_lossy(&b)));
                    }
                    let l = 1 + v * 104_729 % (E8 - 1);
                    let (b, k) = probe::digits_f64(v * E8 + l);
                    if b[..8] != a || b[8..] != ascii8(l) || k != 8 + nd8(l) {
                        report(format!("f64 to_digits({}) = {:?} {k}", v * E8 + l, String::from_utf8_lossy(&b)));
                    }
                }
            });
        }
    });
    // Independent halves too (seeded).
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    for _ in 0..1_000_000 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let (hi, lo) = (E6 + (s >> 32) % (E8 - E6), (s & 0xffff_ffff) % E8);
        let (b, k) = probe::digits_f64(hi * E8 + lo);
        let want = if lo != 0 { 8 + nd8(lo) } else { nd8(hi) };
        if b[..8] != ascii8(hi) || b[8..] != ascii8(lo) || k != want {
            report(format!("f64 to_digits({}) = {:?} {k}", hi * E8 + lo, String::from_utf8_lossy(&b)));
        }
    }
    let bad = bad.load(Ordering::Relaxed);
    println!(
        "to_digits [{}]: f32 every input below 10^8; f64 every low half (0..10^8) and every high half (10^6..10^8, low half 0 and nonzero) + 10^6 random pairs; {bad} mismatches ({:.1}s)",
        probe::config(),
        t.elapsed().as_secs_f64()
    );
    bad == 0
}

fn dec_of(r: &Raw) -> Dec {
    Dec { sig: r.sig as i64, exp: r.exp, last_digit: r.last_digit, has_last_digit: r.has_last_digit }
}

fn raw_of(d: Dec) -> Raw {
    Raw { sig: d.sig as u64, exp: d.exp, last_digit: d.last_digit, has_last_digit: d.has_last_digit }
}

/// zmij's writer on a to_decimal result, for a normal value of the given sign.
/// Also returns how far into the buffer it wrote (zmij's Buffer has 24 bytes).
fn real_writer(l: &Layout, neg: bool, raw: &Raw) -> (Vec<u8>, usize) {
    let mut out = [0xffu8; 64];
    let n = match l.width {
        Width::F64 => probe::render_f64(0x3ff0_0000_0000_0000 | (neg as u64) << 63, dec_of(raw), &mut out),
        Width::F32 => probe::render_f32(0x3f80_0000 | (neg as u32) << 31, dec_of(raw), &mut out),
    };
    let extent = out.iter().rposition(|&b| b != 0xff).map_or(0, |i| i + 1);
    (out[..n].to_vec(), extent)
}

fn render(dir: &str) -> bool {
    let t = Instant::now();
    let mut text = String::from(HEADER);
    let mut ok = true;
    let mut runs = 0;
    let extent = std::cell::Cell::new(0usize);
    for l in [F64_LAYOUT, F32_LAYOUT] {
        let w = |neg: bool, raw: &Raw| {
            let (o, e) = real_writer(&l, neg, raw);
            extent.set(extent.get().max(e));
            o
        };
        let d = derive(&l, &w);
        for f in d.failures.iter().take(10) {
            println!("  FAIL {f}");
        }
        ok &= d.failures.is_empty();
        runs += d.runs;
        text.push_str(&d.text);
    }
    let stored = std::fs::read_to_string(format!("{dir}/zmij_render.cert")).unwrap_or_default();
    let same = stored == text;
    if !same {
        for (a, b) in text.lines().zip(stored.lines()).filter(|(a, b)| a != b).take(10) {
            println!("  DIFF zmij: {a}\n       cert: {b}");
        }
    }
    let ext = extent.get();
    println!(
        "render [{}]: zmij's writer on {runs} inputs over {} classes; derived certificate {} zmij_render.cert; \
         furthest byte written {ext} of 24 ({:.1}s)",
        probe::config(),
        text.lines().filter(|l| !l.starts_with(['#', 'T'])).count(),
        if same { "matches" } else { "DIFFERS from" },
        t.elapsed().as_secs_f64()
    );
    ok && same && ext <= 24
}

/// Lemma N, run: write()'s subnormal branch (its normalisation loop, div10 and
/// the rest of the writer) on every class of to_decimal result it can receive.
/// The templates derived from zmij's code must equal those of floatproof's
/// writer, which applies the format rules to the value itself.
fn subnormal() -> bool {
    let t = Instant::now();
    let mut ok = true;
    let mut notes = Vec::new();
    let extent = std::cell::Cell::new(0usize);
    for l in [F64_LAYOUT, F32_LAYOUT] {
        let cls = sub_classes(&l);
        let real = |neg: bool, raw: &Raw| {
            let mut out = [0xffu8; 64];
            let n = match l.width {
                Width::F64 => probe::render_f64(1 | (neg as u64) << 63, dec_of(raw), &mut out),
                Width::F32 => probe::render_f32(1 | (neg as u32) << 31, dec_of(raw), &mut out),
            };
            extent.set(extent.get().max(out.iter().rposition(|&b| b != 0xff).map_or(0, |i| i + 1)));
            out[..n].to_vec()
        };
        let got = derive_classes(&l, &cls, &real);
        let want = derive_classes(&l, &cls, &spec_writer(&l));
        for f in got.failures.iter().chain(&want.failures).take(10) {
            println!("  FAIL {f}");
        }
        let diff: Vec<_> = got.text.lines().zip(want.text.lines()).filter(|(a, b)| a != b).collect();
        for (a, b) in diff.iter().take(10) {
            println!("  DIFF zmij: {a}\n      rules: {b}");
        }
        ok &= got.failures.is_empty() && want.failures.is_empty() && diff.is_empty();
        let d = sub_domain(&l);
        notes.push(format!("{} {} classes (c 0..={}, E {}..={}, {} runs)", l.name, cls.len(), d.cmax, d.k, d.k + d.cmax as i32, got.runs));
    }
    let ext = extent.get();
    println!(
        "subnormal [{}]: write()'s subnormal branch on {}; templates {} the format rules; furthest byte written {ext} of 24 ({:.1}s)",
        probe::config(),
        notes.join(", "),
        if ok { "equal" } else { "DIFFER from" },
        t.elapsed().as_secs_f64()
    );
    ok && ext <= 24
}

fn layout(w: Width) -> Layout {
    if w == Width::F64 { F64_LAYOUT } else { F32_LAYOUT }
}

/// zmij's to_decimal for a positive bit pattern, called as write() calls it.
fn real_to_decimal(w: Width, bits: u64) -> Dec {
    let sb = w.sig_bits();
    let sig = bits & ((1u64 << sb) - 1);
    let raw = (bits >> sb) as i64;
    match (w, raw) {
        (Width::F64, 0) => probe::to_decimal_f64(sig, 1, true),
        (Width::F64, _) => probe::to_decimal_f64(sig | 1 << 52, raw, sig != 0),
        (Width::F32, 0) => probe::to_decimal_f32(sig as u32, 1, true),
        (Width::F32, _) => probe::to_decimal_f32((sig | 1 << 23) as u32, raw, sig != 0),
    }
}

/// End to end for one finite bit pattern (either sign): zmij's unmodified
/// write == the reference rendering of the shortest decimal == the probe
/// writer fed zmij's own to_decimal. Returns a mismatch description.
fn end_to_end(w: Width, bits: u64) -> Option<String> {
    let (fmt, total) = if w == Width::F64 { (F64, 64) } else { (F32, 32) };
    let neg = bits >> (total - 1) == 1;
    let mag = bits & !(1u64 << (total - 1));
    let want = match fmt.decode(bits) {
        FClass::Finite { c, q, narrow_below, .. } => shortest(c, q, narrow_below),
        FClass::Zero { .. } => Decimal { digits: 0, exp: 0 },
        _ => return None,
    };
    let mut b = Buf::new();
    zmij_style(&mut b, neg, want.digits, want.exp, layout(w).fixed).unwrap();
    let mut out = [0xffu8; 64];
    let n = if w == Width::F64 { probe::format_f64(f64::from_bits(bits), &mut out) } else { probe::format_f32(f32::from_bits(bits as u32), &mut out) };
    let extent = out.iter().rposition(|&b| b != 0xff).map_or(0, |i| i + 1);
    let real = String::from_utf8_lossy(&out[..n]).into_owned();
    if real != b.as_str() || extent > 24 {
        return Some(format!("{w:?} {bits:#x}: zmij {real:?} (wrote {extent} bytes) reference {:?}", b.as_str()));
    }
    if mag != 0 {
        let mut out2 = [0u8; 64];
        let d = real_to_decimal(w, mag);
        let n2 = if w == Width::F64 { probe::render_f64(bits, d, &mut out2) } else { probe::render_f32(bits as u32, d, &mut out2) };
        if out2[..n2] != out[..n] {
            return Some(format!("{w:?} {bits:#x}: probe_write {:?} write {real:?}", String::from_utf8_lossy(&out2[..n2])));
        }
    }
    None
}

struct Tally {
    points: AtomicU64,
    bad: AtomicU64,
}

impl Tally {
    fn fail(&self, s: String) {
        if self.bad.fetch_add(1, Ordering::Relaxed) < 10 {
            println!("  MISMATCH {s}");
        }
    }
    /// Real to_decimal vs the model for one significand of a regular section,
    /// then the value end to end in both signs.
    fn regular(&self, w: Width, reg: &Regular, tag_sub: bool, sig: u64) {
        self.points.fetch_add(1, Ordering::Relaxed);
        let sb = w.sig_bits();
        let bits = if tag_sub { sig } else { (reg.raw_exp as u64) << sb | (sig & ((1 << sb) - 1)) };
        let real = raw_of(real_to_decimal(w, bits));
        let model = reg.to_decimal(sig);
        if real != model {
            self.fail(format!("{w:?} raw {} sig {sig:#x}: zmij {real:?} model {model:?}", reg.raw_exp));
        }
        let total = if w == Width::F64 { 64 } else { 32 };
        for b in [bits, bits | 1 << (total - 1)] {
            if let Some(e) = end_to_end(w, b) {
                self.fail(e);
            }
        }
    }
}

fn points(dir: &str, with_gaps: bool) -> bool {
    let mut ok = true;
    for (w, file) in [(Width::F64, "zmij_f64.cert"), (Width::F32, "zmij_f32.cert")] {
        let t = Instant::now();
        let sb = w.sig_bits();
        let off = w.exp_offset();
        // Constants of every binade.
        let mut cbad = 0;
        for raw in 1..=w.max_raw_exp() {
            let reg = Regular::new(w, raw);
            let bin_exp = raw - off;
            let k = probe::dec_exp(bin_exp, true);
            let index = (bin_exp + 1075) as usize;
            let shift = match probe::exp_shift_table(index) {
                Some(s) => s,
                None => probe::exp_shift(bin_exp, k + 1).wrapping_add(probe::EXTRA_SHIFT as u8),
            } as u32
                + if w == Width::F32 { 34 - probe::EXTRA_SHIFT as u32 } else { 0 };
            let (hi, lo) = probe::pow10(-k - 1);
            let p = (hi as u128) << 64 | lo as u128;
            if k != reg.dec_exp || shift != reg.shift || p != reg.pow10 {
                cbad += 1;
                println!("  CONST {w:?} raw {raw}: zmij k={k} shift={shift} pow10={p:#x}; model k={} shift={} pow10={:#x}", reg.dec_exp, reg.shift, reg.pow10);
            }
        }
        let text = std::fs::read_to_string(format!("{dir}/{file}")).expect("certificate");
        let tally = Tally { points: AtomicU64::new(0), bad: AtomicU64::new(0) };
        let (mut s_n, mut k_n, mut i_n) = (0u64, 0u64, 0u64);
        for line in text.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            match f[0] {
                "S" | "K" => {
                    let sub = f[1] == "sub";
                    let raw: i32 = if sub { 1 } else { f[1].parse().unwrap() };
                    let reg = Regular::new(w, raw);
                    if f[0] == "S" {
                        s_n += 1;
                        tally.regular(w, &reg, sub, u64::from_str_radix(f[2].trim_start_matches("0x"), 16).unwrap());
                    } else {
                        k_n += 1;
                        let first = u64::from_str_radix(f[3].trim_start_matches("first="), 16).unwrap();
                        let count: u64 = f[4].trim_start_matches("count=").parse().unwrap();
                        let d = ratio_nd(&reg).1.to_u64().unwrap();
                        let last = first + (count - 1) * d;
                        let mut members = vec![first, last];
                        if count > 1 {
                            members.extend([first + d, last - d]);
                        }
                        members.sort();
                        members.dedup();
                        for sig in members {
                            tally.regular(w, &reg, sub, sig);
                        }
                    }
                }
                "I" => {
                    i_n += 1;
                    let raw: i32 = f[1].parse().unwrap();
                    tally.points.fetch_add(1, Ordering::Relaxed);
                    let real = raw_of(real_to_decimal(w, (raw as u64) << sb));
                    let model = irregular(w, raw);
                    if real != model {
                        tally.fail(format!("{w:?} irregular raw {raw}: zmij {real:?} model {model:?}"));
                    }
                    let total = if w == Width::F64 { 64 } else { 32 };
                    for b in [(raw as u64) << sb, (raw as u64) << sb | 1 << (total - 1)] {
                        if let Some(e) = end_to_end(w, b) {
                            tally.fail(e);
                        }
                    }
                }
                _ => {}
            }
        }
        for b in [0u64, if w == Width::F64 { 1 << 63 } else { 1 << 31 }] {
            if let Some(e) = end_to_end(w, b) {
                tally.fail(e);
            }
        }
        // One significand per (gap, parity).
        let (gp, ge) = (AtomicU64::new(0), AtomicU64::new(0));
        if with_gaps {
            let pl = plan(w);
            let next = AtomicU64::new(0);
            std::thread::scope(|sc| {
                for _ in 0..threads() {
                    sc.spawn(|| {
                        loop {
                            let i = next.fetch_add(1, Ordering::Relaxed) as usize;
                            if i >= pl.len() {
                                break;
                            }
                            let (raw, lo, hi, tag) = &pl[i];
                            let reg = Regular::new(w, *raw);
                            let (pts, empty) = gap_points(w, *raw, *lo, *hi);
                            ge.fetch_add(empty, Ordering::Relaxed);
                            gp.fetch_add(pts.len() as u64, Ordering::Relaxed);
                            for (sig, _even) in pts {
                                tally.regular(w, &reg, tag == "sub", sig);
                            }
                        }
                    });
                }
            });
        }
        let gaps_cert: u64 = text
            .lines()
            .filter(|l| l.starts_with("E "))
            .map(|l| l.split(' ').find(|x| x.starts_with("gaps=")).unwrap().trim_start_matches("gaps=").parse::<u64>().unwrap())
            .sum();
        let (gp, ge) = (gp.load(Ordering::Relaxed), ge.load(Ordering::Relaxed));
        let missing = if with_gaps { (2 * gaps_cert) as i64 - (gp + ge) as i64 } else { 0 };
        let bad = tally.bad.load(Ordering::Relaxed);
        println!(
            "points [{}] {file}: constants of {} binades {}; {} significands through to_decimal (S {s_n}, K {k_n} classes, I {i_n}{}) \
             and write end to end in both signs: {bad} mismatches{} ({:.1}s)",
            probe::config(),
            w.max_raw_exp(),
            if cbad == 0 { "equal" } else { "DIFFER" },
            tally.points.load(Ordering::Relaxed),
            if with_gaps {
                format!(", gaps {gp} of {} (gap, parity) pairs, {ge} hold no significand, {missing} missing", 2 * gaps_cert)
            } else {
                String::new()
            },
            if with_gaps { "" } else { " (gaps skipped)" },
            t.elapsed().as_secs_f64()
        );
        ok &= cbad == 0 && bad == 0 && missing == 0;
    }
    ok
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = args.get(1).cloned().unwrap_or_else(|| String::from("proofs"));
    let ok = match args.first().map(String::as_str) {
        Some("digits") => digits(),
        Some("render") => render(&dir),
        Some("points") => points(&dir, !args.iter().any(|a| a == "--no-gaps")),
        Some("subnormal") => subnormal(),
        Some("all") => {
            let a = digits();
            let b = render(&dir);
            let s = subnormal();
            let c = points(&dir, !args.iter().any(|a| a == "--no-gaps"));
            a && b && s && c
        }
        _ => {
            eprintln!("usage: zmij-link digits | render PROOFS | subnormal | points PROOFS [--no-gaps] | all PROOFS [--no-gaps]");
            false
        }
    };
    let _ = Big::zero();
    if ok { std::process::ExitCode::SUCCESS } else { std::process::ExitCode::FAILURE }
}
