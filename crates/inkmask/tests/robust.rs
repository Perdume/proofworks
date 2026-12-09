//! No panic and every invariant of the output, on any input and any options.
//!
//! `INKMASK_FUZZ` random cases (default 4,000), `INKMASK_SEED` picks them.
mod common;
use common::*;
use inkmask::{Error, Options, extract};

/// Everything that must hold for any output.
fn check(w: u32, h: u32, rgba: &[u8], opts: &Options) {
    let o = extract(w, h, rgba, opts).unwrap_or_else(|e| panic!("{w}x{h}: {e}"));
    let n = (w * h) as usize;
    assert_eq!((o.width, o.height, o.rgba.len()), (w, h, n * 4));
    let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
    let mut ink = 0u64;
    for (i, p) in o.rgba.chunks_exact(4).enumerate() {
        if p[3] == 0 {
            assert_eq!(p, [0, 0, 0, 0], "clear pixel {i} not zero");
            continue;
        }
        let (x, y) = (i as u32 % w, i as u32 / w);
        (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x), y1.max(y));
        ink += (p[3] >= 128) as u64;
        if let Some(c) = opts.recolor {
            assert_eq!(&p[..3], &c, "recolor");
        }
    }
    assert_eq!(o.ink_pixels, ink);
    let bbox = (x0 != u32::MAX).then(|| (x0, y0, x1 - x0 + 1, y1 - y0 + 1));
    assert_eq!(o.bbox, bbox);
    assert!((120..=144).contains(&o.auto_threshold), "auto {}", o.auto_threshold);
    assert_eq!(o.threshold, opts.threshold.unwrap_or(o.auto_threshold));
}

#[test]
fn errors() {
    let o = Options::default();
    assert_eq!(extract(0, 0, &[], &o), Err(Error::BadSize));
    assert_eq!(extract(3, 0, &[], &o), Err(Error::BadSize));
    assert_eq!(extract(1, 1, &[0; 3], &o), Err(Error::BadSize));
    assert_eq!(extract(1, 1, &[0; 5], &o), Err(Error::BadSize));
    assert_eq!(extract(u32::MAX, u32::MAX, &[], &o), Err(Error::TooLarge));
    assert_eq!(extract(8193, 8193, &[], &o), Err(Error::TooLarge));
    assert_eq!(extract(8192, 8192, &[], &o), Err(Error::BadSize)); // 64 MP is allowed, the buffer is short
}

#[test]
fn shapes_and_extremes() {
    let mut rng = Rng(5);
    let sizes = [(1, 1), (1, 2), (2, 1), (2, 2), (3, 3), (1, 1000), (1000, 1), (7, 13), (5000, 2), (2, 3000), (17, 1)];
    let mut cases = 0;
    for &(w, h) in &sizes {
        let n = (w * h) as usize;
        let fills: Vec<Vec<u8>> = vec![
            vec![0; n * 4],
            vec![255; n * 4],
            (0..n).flat_map(|_| [255, 255, 255, 0]).collect(),
            (0..n).flat_map(|_| [200, 30, 40, 255]).collect(),
            (0..n * 4).map(|_| rng.next() as u8).collect(),
            (0..n).flat_map(|i| if i % 3 == 0 { [20, 20, 20, 255] } else { [250, 250, 250, 255] }).collect(),
        ];
        for f in &fills {
            for _ in 0..4 {
                check(w, h, f, &random_opts(&mut rng));
                cases += 1;
            }
            check(w, h, f, &Options::default());
            cases += 1;
        }
    }
    println!("robustness: {cases} extreme shapes and fills, no panic, invariants hold");
}

#[test]
fn random_pictures() {
    let count: u64 = std::env::var("INKMASK_FUZZ").ok().and_then(|v| v.parse().ok()).unwrap_or(4000);
    let seed: u64 = std::env::var("INKMASK_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    let mut rng = Rng(seed);
    for k in 0..count {
        let (w, h) = (rng.int(1, 48), rng.int(1, 48));
        let n = (w * h) as usize;
        let mut px: Vec<u8> = match rng.int(0, 2) {
            // noise
            0 => (0..n * 4).map(|_| rng.next() as u8).collect(),
            // paper with random rectangles of random colour
            1 => {
                let mut v: Vec<u8> = (0..n).flat_map(|_| [240, 236, 226, 255]).collect();
                for _ in 0..rng.int(0, 6) {
                    let c =
                        [rng.int(0, 255) as u8, rng.int(0, 255) as u8, rng.int(0, 255) as u8, rng.int(0, 255) as u8];
                    let (x0, y0) = (rng.int(0, w - 1), rng.int(0, h - 1));
                    let (x1, y1) = (rng.int(x0, w - 1), rng.int(y0, h - 1));
                    for y in y0..=y1 {
                        for x in x0..=x1 {
                            let i = ((y * w + x) * 4) as usize;
                            v[i..i + 4].copy_from_slice(&c);
                        }
                    }
                }
                v
            }
            // few distinct values
            _ => {
                let pal: Vec<u8> = (0..rng.int(1, 4)).map(|_| rng.next() as u8).collect();
                (0..n * 4).map(|_| pal[rng.int(0, pal.len() as u32 - 1) as usize]).collect()
            }
        };
        if rng.chance(0.2) {
            for p in px.chunks_exact_mut(4) {
                p[3] = 255;
            }
        }
        let opts = random_opts(&mut rng);
        check(w, h, &px, &opts);
        if k % 16 == 0 {
            assert_eq!(extract(w, h, &px, &opts), extract(w, h, &px, &opts), "not deterministic");
        }
    }
    println!("robustness: {count} random pictures with random options (seed {seed}), no panic, invariants hold");
}

#[test]
fn mutated_scenes() {
    let mut rng = Rng(77);
    let mut cases = 0;
    for (k, &kind) in KINDS.iter().enumerate() {
        let s = scene(kind, 900 + k as u64);
        for _ in 0..12 {
            let mut px = s.rgba.clone();
            match rng.int(0, 3) {
                0 => {
                    for _ in 0..rng.int(1, 5000) {
                        let i = rng.int(0, px.len() as u32 - 1) as usize;
                        px[i] = rng.next() as u8;
                    }
                }
                1 => {
                    // a transparent hole
                    let (x0, y0) = (rng.int(0, s.w as u32 / 2) as usize, rng.int(0, s.h as u32 / 2) as usize);
                    for y in y0..y0 + s.h / 3 {
                        for x in x0..x0 + s.w / 3 {
                            px[(y * s.w + x) * 4 + 3] = rng.int(0, 255) as u8;
                        }
                    }
                }
                2 => {
                    // darken everything (underexposed photo)
                    for p in px.chunks_exact_mut(4) {
                        for c in &mut p[..3] {
                            *c /= 4;
                        }
                    }
                }
                _ => {
                    // channels swapped
                    for p in px.chunks_exact_mut(4) {
                        p.swap(0, 2);
                    }
                }
            }
            check(s.w as u32, s.h as u32, &px, &random_opts(&mut rng));
            check(s.w as u32, s.h as u32, &px, &Options::default());
            cases += 2;
        }
    }
    println!("robustness: {cases} mutated scenes, no panic, invariants hold");
}
