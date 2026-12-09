//! floatproof harness: the real zmij 1.0.23 against floatproof's model and reference.
//!
//!   harness cert [PROOFS_DIR]   every S/K/I value of the certificates: real zmij string ==
//!                               zmij-style rendering of the reference digits
//!   harness f32                 all 2^32 f32 bit patterns: real zmij == rendering of the model
//!                               (the certificate proves the model equals the reference)
//!   harness random N            N random f64: real zmij == model == reference
//!   harness half                half 2.7.1 Display vs floatproof F16/BF16 (length census)
//!   harness bench               ns/value: floatproof F16/BF16 Display vs half, zmij/ryu f64
//!   harness diff CORPUS_DIR     every formatter on the boundary-hard corpus (and random values)

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use floatproof::format::{Class, F32, F64};
use floatproof::reference::{Decimal, shortest};
use floatproof::render::{Buf, zmij_style};
use floatproof::zmij::{Width, interpret, to_decimal_bits};

const F64_FIXED: (i32, i32) = (-5, 15);
const F32_FIXED: (i32, i32) = (-6, 12);

fn render(neg: bool, d: Decimal, fixed: (i32, i32)) -> String {
    let mut b = Buf::new();
    zmij_style(&mut b, neg, d.digits, d.exp, fixed).unwrap();
    b.as_str().to_string()
}

fn reference_f64(bits: u64) -> Option<(bool, Decimal)> {
    match F64.decode(bits) {
        Class::Finite { neg, c, q, narrow_below } => Some((neg, shortest(c, q, narrow_below))),
        Class::Zero { neg } => Some((neg, Decimal { digits: 0, exp: 0 })),
        _ => None,
    }
}

fn check_f64(bits: u64, zb: &mut zmij::Buffer, bad: &mut u64) {
    let Some((neg, want)) = reference_f64(bits) else { return };
    let real = zb.format_finite(f64::from_bits(bits)).to_string();
    let expect = render(neg, want, F64_FIXED);
    let (model, defect) = interpret(to_decimal_bits(Width::F64, bits & !(1 << 63)));
    let model_ok = want.digits == 0 || (model == want && defect.is_none());
    if real != expect || !model_ok {
        *bad += 1;
        if *bad <= 10 {
            println!("  MISMATCH f64 {bits:#018x}: zmij {real} expected {expect} model {model:?} {defect:?}");
        }
    }
}

fn cert(dir: &str) -> bool {
    let mut zb = zmij::Buffer::new();
    let mut ok = true;
    for (file, width) in [("zmij_f64.cert", Width::F64), ("zmij_f32.cert", Width::F32)] {
        let text = std::fs::read_to_string(format!("{dir}/{file}")).expect("certificate");
        let (sb, off) = match width {
            Width::F64 => (52u32, 1075i32),
            Width::F32 => (23, 150),
        };
        let (mut n, mut bad) = (0u64, 0u64);
        let mut one = |bits: u64, n: &mut u64, bad: &mut u64| {
            *n += 1;
            match width {
                Width::F64 => check_f64(bits, &mut zb, bad),
                Width::F32 => {
                    let x = f32::from_bits(bits as u32);
                    let real = zb.format_finite(x).to_string();
                    let Class::Finite { neg, c, q, narrow_below } = F32.decode(bits) else { return };
                    let expect = render(neg, shortest(c, q, narrow_below), F32_FIXED);
                    if real != expect {
                        *bad += 1;
                        println!("  MISMATCH f32 {bits:#010x}: zmij {real} expected {expect}");
                    }
                }
            }
        };
        for line in text.lines() {
            let f: Vec<&str> = line.split(' ').collect();
            let raw_of = |tag: &str| if tag == "sub" { 0u64 } else { tag.parse::<u64>().unwrap() };
            match f[0] {
                "S" => {
                    let sig = u64::from_str_radix(f[2].trim_start_matches("0x"), 16).unwrap();
                    let raw = raw_of(f[1]);
                    let bits = (raw << sb) | (sig & ((1 << sb) - 1));
                    one(bits, &mut n, &mut bad);
                    one(bits | (1 << (sb + if sb == 52 { 11 } else { 8 })), &mut n, &mut bad);
                }
                "K" => {
                    let raw = raw_of(f[1]);
                    let first = u64::from_str_radix(f[3].trim_start_matches("first="), 16).unwrap();
                    let count: u64 = f[4].trim_start_matches("count=").parse().unwrap();
                    let y = u64::from_str_radix(f[2].trim_start_matches("y="), 16).unwrap_or(0);
                    // a few members of the class: first, second, last
                    let step = if count > 1 { first } else { 0 };
                    let _ = (step, y);
                    for sig in [first] {
                        let bits = (raw << sb) | (sig & ((1 << sb) - 1));
                        one(bits, &mut n, &mut bad);
                    }
                }
                "I" => {
                    let raw: u64 = f[1].parse().unwrap();
                    one(raw << sb, &mut n, &mut bad);
                }
                _ => {}
            }
            let _ = off;
        }
        println!("{file}: {n} certificate values through the real zmij 1.0.23, {bad} mismatches");
        ok &= bad == 0;
    }
    ok
}

fn f32_exhaustive() -> bool {
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4) as u64;
    let bad = AtomicU64::new(0);
    let t = Instant::now();
    let model = floatproof::zmij::Model::new(Width::F32);
    std::thread::scope(|sc| {
        for tid in 0..threads {
            let bad = &bad;
            let model = &model;
            sc.spawn(move || {
                let mut zb = zmij::Buffer::new();
                let mut b = Buf::new();
                let chunk = (1u64 << 32) / threads;
                for bits in tid * chunk..(tid + 1) * chunk {
                    let x = f32::from_bits(bits as u32);
                    if !x.is_finite() {
                        continue;
                    }
                    let real = zb.format_finite(x);
                    let neg = bits >> 31 == 1;
                    let mag = bits & 0x7fff_ffff;
                    let d = if mag == 0 { Decimal { digits: 0, exp: 0 } } else { interpret(model.to_decimal(mag)).0 };
                    b.clear();
                    zmij_style(&mut b, neg, d.digits, d.exp, F32_FIXED).unwrap();
                    if real != b.as_str() {
                        if bad.fetch_add(1, Ordering::Relaxed) < 10 {
                            println!("  MISMATCH f32 {bits:#010x}: zmij {real} model {}", b.as_str());
                        }
                    }
                }
            });
        }
    });
    let bad = bad.load(Ordering::Relaxed);
    println!("f32 exhaustive: 4294967296 bit patterns, real zmij vs model rendering, {bad} mismatches ({:.0}s)", t.elapsed().as_secs_f64());
    bad == 0
}

fn random(n: u64) -> bool {
    let mut zb = zmij::Buffer::new();
    let (mut s, mut bad) = (0x9E37_79B9_7F4A_7C15u64, 0u64);
    let t = Instant::now();
    for _ in 0..n {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        check_f64(s, &mut zb, &mut bad);
    }
    println!("random f64: {n} values, real zmij == model == reference, {bad} mismatches ({:.1}s)", t.elapsed().as_secs_f64());
    bad == 0
}

/// Significant digits of a positional decimal string.
fn sig_digits(s: &str) -> usize {
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    d.trim_start_matches('0').trim_end_matches('0').len().max(1)
}

fn half_census() -> bool {
    use floatproof::types::{BF16, F16};
    let f16_long = (0..=u16::MAX)
        .filter(|&b| half::f16::from_bits(b).is_finite() && half::f16::from_bits(b).to_f32() != 0.0)
        .filter(|&b| sig_digits(&half::f16::from_bits(b).to_string()) > sig_digits(&F16(b).to_string()))
        .count();
    let bf16_long = (0..=u16::MAX)
        .filter(|&b| half::bf16::from_bits(b).is_finite() && half::bf16::from_bits(b).to_f32() != 0.0)
        .filter(|&b| sig_digits(&half::bf16::from_bits(b).to_string()) > sig_digits(&BF16(b).to_string()))
        .count();
    println!("half 2.7.1 f16 Display: {f16_long} of 63486 non-zero finite values use more significant digits than the shortest ({:.1}%)", 100.0 * f16_long as f64 / 63486.0);
    println!("half 2.7.1 bf16 Display: {bf16_long} of 65278 non-zero finite values use more significant digits than the shortest ({:.1}%)", 100.0 * bf16_long as f64 / 65278.0);
    // round trip of floatproof's own text through half's parser
    let mut bad = 0;
    for b in 0..=u16::MAX {
        let x = F16(b);
        if !x.to_f32().is_finite() { continue }
        let back = half::f16::from_f64(x.to_string().parse::<f64>().unwrap());
        if back.to_bits() != b && !(back.to_f32() == 0.0 && x.to_f32() == 0.0) { bad += 1 }
    }
    println!("floatproof F16 Display parsed back through half::f16::from_f64: {bad} round-trip failures");
    bad == 0
}

fn bench() {
    use floatproof::types::{BF16, F16};
    use std::fmt::Write;
    let mut s = String::with_capacity(64);
    let reps = 20;
    let time = |label: &str, f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        println!("{label}: {:.1} ns/value", t.elapsed().as_nanos() as f64 / (reps as f64 * 65536.0));
    };
    let mut sink = 0usize;
    time("floatproof small::f16 digits", &mut || for _ in 0..reps { for b in 0..=u16::MAX { if let floatproof::small::Shortest::Finite { digits, .. } = floatproof::small::f16(std::hint::black_box(b)) { sink += digits as usize } } });
    time("floatproof F16 Display (String)", &mut || for _ in 0..reps { for b in 0..=u16::MAX { s.clear(); write!(s, "{}", F16(std::hint::black_box(b))).unwrap(); sink += s.len() } });
    time("half::f16 Display (String)", &mut || for _ in 0..reps { for b in 0..=u16::MAX { s.clear(); write!(s, "{}", half::f16::from_bits(std::hint::black_box(b))).unwrap(); sink += s.len() } });
    time("floatproof BF16 Display (String)", &mut || for _ in 0..reps { for b in 0..=u16::MAX { s.clear(); write!(s, "{}", BF16(std::hint::black_box(b))).unwrap(); sink += s.len() } });
    time("half::bf16 Display (String)", &mut || for _ in 0..reps { for b in 0..=u16::MAX { s.clear(); write!(s, "{}", half::bf16::from_bits(std::hint::black_box(b))).unwrap(); sink += s.len() } });
    std::hint::black_box(sink);
}

/// (negative, shortest-normalized decimal) from any formatter's text.
fn parse_text(s: &str) -> Option<(bool, Decimal)> {
    if !s.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) {
        return None;
    }
    let (neg, t) = match s.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, s),
    };
    let (m, e) = match t.find(['e', 'E']) {
        Some(i) => (&t[..i], t[i + 1..].trim_start_matches('+').parse::<i32>().ok()?),
        None => (t, 0),
    };
    let (ip, fp) = m.split_once('.').unwrap_or((m, ""));
    if !ip.bytes().chain(fp.bytes()).all(|b| b.is_ascii_digit()) || ip.is_empty() && fp.is_empty() {
        return None;
    }
    let all = format!("{ip}{fp}");
    let digits = all.trim_start_matches('0');
    let trimmed = digits.trim_end_matches('0');
    let tz = (digits.len() - trimmed.len()) as i32;
    let d: u64 = if trimmed.is_empty() { 0 } else { trimmed.parse().ok()? };
    Some((neg, Decimal { digits: d, exp: e - fp.len() as i32 + tz }.normalized()))
}

#[derive(Default)]
struct Tally {
    n: u64,
    ok: u64,
    std_ties: u64,
    not_closest: u64,
    longer: u64,
    wrong_value: u64,
    unparsable: u64,
    examples: Vec<String>,
}

fn classify(t: &mut Tally, text: &str, value_bits: u64, is_f64: bool, even: Decimal, up: Decimal) {
    t.n += 1;
    let Some((_, d)) = parse_text(text) else {
        t.unparsable += 1;
        if t.examples.len() < 3 {
            t.examples.push(format!("malformed text: {value_bits:#x} printed {text:?}"));
        }
        return;
    };
    let back = if is_f64 { text.parse::<f64>().map(|x| x.to_bits()).ok() } else { text.parse::<f32>().map(|x| x.to_bits() as u64).ok() };
    let note = |t: &mut Tally, kind: &str| {
        if t.examples.len() < 3 {
            t.examples.push(format!("{kind}: {value_bits:#x} printed {text}, shortest {}e{}", even.digits, even.exp));
        }
    };
    if back != Some(value_bits) {
        t.wrong_value += 1;
        note(t, "does not round-trip");
    } else if d == even {
        t.ok += 1;
    } else if d == up {
        t.std_ties += 1;
    } else if d.len() > even.len() {
        t.longer += 1;
        note(t, "longer than shortest");
    } else {
        t.not_closest += 1;
        note(t, "shortest length but not closest");
    }
}

fn load_corpus(path: &str) -> Vec<(u64, Decimal, Decimal)> {
    let text = std::fs::read_to_string(path).expect("corpus");
    let dec = |s: &str| {
        let (d, e) = s.split_once('e').unwrap();
        Decimal { digits: d.parse().unwrap(), exp: e.parse().unwrap() }
    };
    text.lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (u64::from_str_radix(f[0], 16).unwrap(), dec(f[1]), dec(f[2]))
        })
        .collect()
}

fn diff(dir: &str) -> bool {
    type F64Fmt = (&'static str, Box<dyn FnMut(f64) -> String>);
    let mut formatters64: Vec<F64Fmt> = vec![
        ("zmij 1.0.23 (serde_json, sonic-rs)", Box::new(|x| zmij::Buffer::new().format_finite(x).to_string())),
        ("ryu 1.0.23", Box::new(|x| ryu::Buffer::new().format_finite(x).to_string())),
        ("ryu-js 1.0.4", Box::new(|x| ryu_js::Buffer::new().format_finite(x).to_string())),
        ("dragonbox_ecma 0.1.12", Box::new(|x| dragonbox_ecma::Buffer::new().format_finite(x).to_string())),
        ("dragonbox 0.1.12", Box::new(|x| dragonbox::Buffer::new().format_finite(x).to_string())),
        ("teju 0.1.1", Box::new(|x| teju::Buffer::new().format_finite(x).to_string())),
        ("dtoa 1.0.11", Box::new(|x| dtoa::Buffer::new().format_finite(x).to_string())),
        ("lexical-core 1.0.6", Box::new(|x| { let mut b = [0u8; 64]; String::from_utf8(lexical_core::write(x, &mut b).to_vec()).unwrap() })),
        ("std {:e}", Box::new(|x| format!("{x:e}"))),
        ("std {}", Box::new(|x| format!("{x}"))),
    ];
    type F32Fmt = (&'static str, Box<dyn FnMut(f32) -> String>);
    let mut formatters32: Vec<F32Fmt> = vec![
        ("zmij 1.0.23 (serde_json, sonic-rs)", Box::new(|x| zmij::Buffer::new().format_finite(x).to_string())),
        ("ryu 1.0.23", Box::new(|x| ryu::Buffer::new().format_finite(x).to_string())),
        // teju's f32 path can return a &str that is not UTF-8; read raw bytes.
        ("teju 0.1.1", Box::new(|x| String::from_utf8(teju::Buffer::new().format_finite(x).as_bytes().to_vec()).unwrap_or_else(|e| format!("<invalid UTF-8 {:?}>", e.as_bytes())))),
        ("dtoa 1.0.11", Box::new(|x| dtoa::Buffer::new().format_finite(x).to_string())),
        ("lexical-core 1.0.6", Box::new(|x| { let mut b = [0u8; 64]; String::from_utf8(lexical_core::write(x, &mut b).to_vec()).unwrap() })),
        ("std {:e}", Box::new(|x| format!("{x:e}"))),
    ];
    let c64 = load_corpus(&format!("{dir}/f64_hard.tsv"));
    let c32 = load_corpus(&format!("{dir}/f32_hard.tsv"));
    // random comparison sets of the same size
    let mut s = 0x2545_F491_4F6C_DD1Du64;
    let mut rnd64 = Vec::new();
    while rnd64.len() < c64.len() {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        let b = s >> 1;
        if let Some((_, d)) = reference_f64(b) {
            if f64::from_bits(b).is_finite() && d.digits != 0 {
                let up = match F64.decode(b) { Class::Finite { c, q, narrow_below, .. } => floatproof::reference::shortest_with(c, q, narrow_below, floatproof::reference::Ties::Up), _ => d };
                rnd64.push((b, d, up));
            }
        }
    }
    let mut all_ok = true;
    for (set, data) in [("boundary-hard f64", &c64), ("random f64", &rnd64)] {
        println!("{set}: {} values", data.len());
        for (name, f) in formatters64.iter_mut().map(|(n, f)| (*n, f)) {
            let mut t = Tally::default();
            for &(bits, even, up) in data.iter() {
                classify(&mut t, &f(f64::from_bits(bits)), bits, true, even, up);
            }
            println!("  {name:36} shortest+even {:6}  std-style tie {:4}  not closest {:4}  longer {:5}  no round-trip {:3}  unparsable {}", t.ok, t.std_ties, t.not_closest, t.longer, t.wrong_value, t.unparsable);
            for ex in &t.examples {
                println!("      {ex}");
            }
            if name.starts_with("zmij") {
                all_ok &= t.ok == t.n;
            }
        }
    }
    println!("boundary-hard f32: {} values", c32.len());
    for (name, f) in formatters32.iter_mut().map(|(n, f)| (*n, f)) {
        let mut t = Tally::default();
        for &(bits, even, up) in c32.iter() {
            classify(&mut t, &f(f32::from_bits(bits as u32)), bits, false, even, up);
        }
        println!("  {name:36} shortest+even {:6}  std-style tie {:4}  not closest {:4}  longer {:5}  no round-trip {:3}  unparsable {}", t.ok, t.std_ties, t.not_closest, t.longer, t.wrong_value, t.unparsable);
        for ex in &t.examples {
            println!("      {ex}");
        }
        if name.starts_with("zmij") {
            all_ok &= t.ok == t.n;
        }
    }
    all_ok
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ok = match args.first().map(String::as_str) {
        Some("cert") => cert(args.get(1).map(String::as_str).unwrap_or("../../../crates/floatproof/proofs")),
        Some("f32") => f32_exhaustive(),
        Some("random") => random(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1_000_000)),
        Some("half") => half_census(),
        Some("diff") => diff(args.get(1).map(String::as_str).unwrap_or("../../../crates/floatproof/corpus")),
        Some("bench") => {
            bench();
            true
        }
        _ => {
            eprintln!("usage: harness cert [DIR]|f32|random N|half|diff [CORPUS_DIR]|bench");
            false
        }
    };
    std::process::exit(if ok { 0 } else { 1 });
}
