//! The quality gate: synthetic seals and signatures with known ink masks.
//!
//! `INKMASK_SCENES` scenes per kind (default 50; verify-full uses more),
//! default options except where a test says otherwise. Per kind the mean and
//! the lowest IoU of `alpha >= 128` against the true mask must clear the bars
//! below, and ink far from any true ink (specks, other inks) must stay rare.
mod common;
use common::*;
use inkmask::{Ink, Options, extract};
use std::sync::Mutex;

fn scenes_per_kind() -> u64 {
    std::env::var("INKMASK_SCENES").ok().and_then(|v| v.parse().ok()).unwrap_or(50)
}

fn seed_base() -> u64 {
    std::env::var("INKMASK_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(0)
}

/// (kind, scene index, iou, stray pixels, truth pixels, ink, threshold)
type Row = (Kind, u64, f64, u64, u64, [u8; 3], u8);

fn run_all(opts_for: impl Fn(Kind) -> Options + Sync) -> Vec<Row> {
    let per = scenes_per_kind();
    let base = seed_base();
    let jobs: Vec<(Kind, u64)> = KINDS.iter().flat_map(|&k| (0..per).map(move |i| (k, i))).collect();
    let next = Mutex::new(0usize);
    let rows = Mutex::new(Vec::new());
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(8);
    std::thread::scope(|sc| {
        for _ in 0..threads {
            sc.spawn(|| {
                loop {
                    let j = {
                        let mut g = next.lock().unwrap();
                        let j = *g;
                        *g += 1;
                        j
                    };
                    let Some(&(kind, i)) = jobs.get(j) else { break };
                    let seed = base.wrapping_mul(1_000_003).wrapping_add(i * 16 + kind as u64);
                    let s = scene(kind, seed);
                    let o = extract(s.w as u32, s.h as u32, &s.rgba, &opts_for(kind)).unwrap();
                    let t = s.truth.iter().zip(&s.care).filter(|(t, c)| **t && **c).count() as u64;
                    let row = (kind, i, iou(&o.rgba, &s), stray(&o.rgba, &s, 3), t, o.ink, o.threshold);
                    rows.lock().unwrap().push(row);
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by_key(|r| (r.0 as u8, r.1));
    rows
}

/// (mean IoU bar, lowest IoU bar, stray pixels per true ink pixel bar)
fn bars(kind: Kind) -> (f64, f64, f64) {
    match kind {
        Kind::Round | Kind::Square => (0.98, 0.95, 0.001),
        Kind::OverText => (0.98, 0.92, 0.001),
        Kind::SignBlue | Kind::SignBlack => (0.96, 0.88, 0.001),
        Kind::Blank => (0.0, 0.0, 0.0),
    }
}

fn summarize(label: &str, rows: &[Row]) -> Vec<String> {
    let mut fails = Vec::new();
    for &kind in &KINDS {
        let r: Vec<&Row> = rows.iter().filter(|r| r.0 == kind).collect();
        if r.is_empty() {
            continue;
        }
        let ious: Vec<f64> = r.iter().map(|r| r.2).collect();
        let mean = ious.iter().sum::<f64>() / ious.len() as f64;
        let (worst_i, min) = r.iter().map(|r| (r.1, r.2)).fold((0, 2.0), |a, b| if b.1 < a.1 { b } else { a });
        let mut sorted = ious.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let p10 = sorted[sorted.len() / 10];
        let stray: u64 = r.iter().map(|r| r.3).sum();
        let truth: u64 = r.iter().map(|r| r.4).sum();
        let (bm, bl, bs) = bars(kind);
        if kind == Kind::Blank {
            let px: u64 = stray;
            println!("gate[{label}]: {:<14} n={:<4} ink pixels on blank paper: {px}", kind.name(), r.len());
            if px > 0 {
                fails.push(format!("{}: {px} ink pixels on blank paper", kind.name()));
            }
            continue;
        }
        let sr = stray as f64 / truth.max(1) as f64;
        println!(
            "gate[{label}]: {:<14} n={:<4} IoU mean {:.4} p10 {:.4} min {:.4} (scene {} seed {}) stray {:.5}",
            kind.name(),
            r.len(),
            mean,
            p10,
            min,
            worst_i,
            seed_base(),
            sr
        );
        if mean < bm || min < bl || sr > bs {
            fails.push(format!(
                "{}: mean {mean:.4} (bar {bm}), min {min:.4} at scene {worst_i} (bar {bl}), stray {sr:.5} (bar {bs})",
                kind.name()
            ));
        }
    }
    fails
}

#[test]
fn iou_default_options() {
    // INKMASK_THRESHOLD=<n>: a fixed cut instead of Otsu's (to compare)
    let threshold = std::env::var("INKMASK_THRESHOLD").ok().and_then(|v| v.parse().ok());
    let rows = run_all(|_| Options { threshold, ..Options::default() });
    if std::env::var_os("INKMASK_ROWS").is_some() {
        for r in &rows {
            println!("row {} {} {:.4} {} {} {:?} {}", r.0.name(), r.1, r.2, r.3, r.4, r.5, r.6);
        }
    }
    let fails = summarize("auto", &rows);
    assert!(fails.is_empty(), "{fails:#?}");
}

#[test]
fn iou_with_ink_hint() {
    let rows = run_all(|k| Options {
        ink: match k {
            Kind::SignBlue => Ink::Blue,
            Kind::SignBlack => Ink::Black,
            _ => Ink::Red,
        },
        ..Options::default()
    });
    if std::env::var_os("INKMASK_ROWS").is_some() {
        for r in &rows {
            println!("row {} {} {:.4} {} {} {:?} {}", r.0.name(), r.1, r.2, r.3, r.4, r.5, r.6);
        }
    }
    let fails = summarize("hint", &rows);
    assert!(fails.is_empty(), "{fails:#?}");
}

/// `INKMASK_DUMP="<kind> <index> <dir>" cargo test --release --test gate dump -- --ignored`:
/// write the scene, its truth and the output as PAM files to look at.
#[test]
#[ignore]
fn dump() {
    let spec = std::env::var("INKMASK_DUMP").expect("INKMASK_DUMP=<kind> <index> <dir>");
    let mut it = spec.split_whitespace();
    let kind = it.next().unwrap();
    let kind = *KINDS.iter().find(|k| k.name() == kind).expect("kind");
    let i: u64 = it.next().unwrap().parse().unwrap();
    let dir = std::path::PathBuf::from(it.next().unwrap());
    std::fs::create_dir_all(&dir).unwrap();
    let seed = seed_base().wrapping_mul(1_000_003).wrapping_add(i * 16 + kind as u64);
    let s = scene(kind, seed);
    let ink = match std::env::var("INKMASK_INK").as_deref() {
        Ok("red") => Ink::Red,
        Ok("blue") => Ink::Blue,
        Ok("black") => Ink::Black,
        _ => Ink::Auto,
    };
    let o = extract(s.w as u32, s.h as u32, &s.rgba, &Options { ink, ..Options::default() }).unwrap();
    let pam = |name: &str, data: &[u8]| {
        let mut f = format!("P7\nWIDTH {}\nHEIGHT {}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n", s.w, s.h)
            .into_bytes();
        f.extend_from_slice(data);
        std::fs::write(dir.join(name), f).unwrap();
    };
    pam("in.pam", &s.rgba);
    pam("out.pam", &o.rgba);
    let mut t = Vec::new();
    for i in 0..s.w * s.h {
        let p = o.rgba[i * 4 + 3] >= 128;
        let c = match (s.truth[i], p, s.care[i]) {
            (_, _, false) => [128, 128, 128],
            (true, true, _) => [0, 0, 0],
            (false, false, _) => [255, 255, 255],
            (true, false, _) => [255, 0, 0], // missed
            (false, true, _) => [0, 0, 255], // extra
        };
        t.extend_from_slice(&[c[0], c[1], c[2], 255]);
    }
    pam("diff.pam", &t);
    println!(
        "dump: {} {}x{} ink {:?} (true {:?}) paper {:?} threshold {} iou {:.4} jpeg {:?}",
        kind.name(),
        s.w,
        s.h,
        o.ink,
        s.ink,
        o.paper,
        o.threshold,
        iou(&o.rgba, &s),
        s.jpeg_quality
    );
}

/// The stand-in engine the stamp app shipped with before inkmask (copied to
/// research/inkmask/stand_in.rs), scored on the same scenes. Run by
/// `make verify-full`; it only reports.
#[path = "../../../research/inkmask/stand_in.rs"]
#[allow(dead_code, clippy::all)]
mod stand_in;

#[test]
#[ignore]
fn stand_in_comparison() {
    let per = scenes_per_kind();
    for &kind in &KINDS {
        if kind == Kind::Blank {
            continue;
        }
        let (mut a, mut b, mut amin, mut bmin) = (0.0, 0.0, 2.0f64, 2.0f64);
        for i in 0..per {
            let s = scene(kind, seed_base().wrapping_mul(1_000_003).wrapping_add(i * 16 + kind as u64));
            let o = extract(s.w as u32, s.h as u32, &s.rgba, &Options::default()).unwrap();
            let f = stand_in::extract(s.w as u32, s.h as u32, &s.rgba, &stand_in::Options::default()).unwrap();
            let (x, y) = (iou(&o.rgba, &s), iou(&f.rgba, &s));
            a += x;
            b += y;
            amin = amin.min(x);
            bmin = bmin.min(y);
        }
        let n = per as f64;
        println!(
            "compare: {:<14} n={per:<4} inkmask IoU mean {:.4} min {:.4} | stand-in mean {:.4} min {:.4}",
            kind.name(),
            a / n,
            amin,
            b / n,
            bmin
        );
    }
}

/// With `INKMASK_PILLOW_DIR` set, write the scenes before noise and JPEG
/// (`<name>.ppm`), their truth and the pixels that count (`.truth.pgm`,
/// `.care.pgm`) and `list.tsv`, for research/inkmask/pillow_check.py.
#[test]
fn pillow_cases() {
    let Some(dir) = std::env::var_os("INKMASK_PILLOW_DIR") else { return };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut list = String::new();
    for &kind in &KINDS {
        for i in 0..scenes_per_kind() {
            let s = scene(kind, seed_base().wrapping_mul(1_000_003).wrapping_add(i * 16 + kind as u64));
            let name = format!("{}-{i}", kind.name());
            let mut ppm = format!("P6\n{} {}\n255\n", s.w, s.h).into_bytes();
            ppm.extend(s.clean.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
            std::fs::write(dir.join(format!("{name}.ppm")), ppm).unwrap();
            for (suffix, m) in [("truth", &s.truth), ("care", &s.care)] {
                let mut pgm = format!("P5\n{} {}\n255\n", s.w, s.h).into_bytes();
                pgm.extend(m.iter().map(|&b| if b { 255u8 } else { 0 }));
                std::fs::write(dir.join(format!("{name}.{suffix}.pgm")), pgm).unwrap();
            }
            list.push_str(&format!("{name}\t{}\t{:.3}\n", kind.name(), s.noise_sigma));
        }
    }
    std::fs::write(dir.join("list.tsv"), list).unwrap();
}

/// `INKMASK_SAMPLE="<seed> <out.ppm>"`: a 640 x 480 seal over printed text for
/// the README (research/inkmask/sample).
#[test]
#[ignore]
fn sample() {
    let spec = std::env::var("INKMASK_SAMPLE").expect("INKMASK_SAMPLE=<seed> <out.ppm>");
    let mut it = spec.split_whitespace();
    let seed: u64 = it.next().unwrap().parse().unwrap();
    let path = it.next().unwrap();
    let s = scene_sized(Kind::OverText, &mut Rng(seed), 640, 480);
    let mut ppm = b"P6\n640 480\n255\n".to_vec();
    ppm.extend(s.rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]));
    std::fs::write(path, ppm).unwrap();
}
