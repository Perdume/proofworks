//! What each option promises, checked on synthetic scenes.
mod common;
use common::*;
use inkmask::{Ink, Options, extract};

fn mask(o: &inkmask::Output) -> Vec<bool> {
    o.rgba.chunks_exact(4).map(|p| p[3] >= 128).collect()
}

fn scenes() -> Vec<Scene> {
    KINDS.iter().flat_map(|&k| (0..4).map(move |i| scene(k, 5000 + i * 16 + k as u64))).collect()
}

#[test]
fn softness_shapes_edges_only() {
    for s in scenes() {
        let base = extract(s.w as u32, s.h as u32, &s.rgba, &Options { softness: 0, ..Options::default() }).unwrap();
        // a hard cut has only clear and full pixels
        assert!(base.rgba.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255));
        for soft in [1u8, 35, 100, 200] {
            let o =
                extract(s.w as u32, s.h as u32, &s.rgba, &Options { softness: soft, ..Options::default() }).unwrap();
            assert_eq!(mask(&o), mask(&base), "{} softness {soft}", s.kind.name());
            assert_eq!(o.ink_pixels, base.ink_pixels);
        }
    }
    println!("props: the ink mask does not move with softness 0..=100 (24 scenes)");
}

#[test]
fn recolor_keeps_alpha() {
    for s in scenes().into_iter().take(8) {
        let a = extract(s.w as u32, s.h as u32, &s.rgba, &Options::default()).unwrap();
        let b = extract(s.w as u32, s.h as u32, &s.rgba, &Options { recolor: Some([0, 0, 0]), ..Options::default() })
            .unwrap();
        for (p, q) in a.rgba.chunks_exact(4).zip(b.rgba.chunks_exact(4)) {
            assert_eq!(p[3], q[3]);
            if q[3] > 0 {
                assert_eq!(&q[..3], &[0, 0, 0]);
            }
        }
    }
}

#[test]
fn higher_cut_and_larger_specks_only_remove() {
    for s in scenes() {
        let run = |o: Options| mask(&extract(s.w as u32, s.h as u32, &s.rgba, &o).unwrap());
        let mut prev = run(Options { threshold: Some(60), ..Options::default() });
        for t in [100u8, 128, 160, 220] {
            let m = run(Options { threshold: Some(t), ..Options::default() });
            assert!(m.iter().zip(&prev).all(|(a, b)| !a || *b), "{} cut {t} added ink", s.kind.name());
            prev = m;
        }
        let mut prev = run(Options { min_speck: Some(1), ..Options::default() });
        for sp in [4u32, 50, 500, 5000] {
            let m = run(Options { min_speck: Some(sp), ..Options::default() });
            assert!(m.iter().zip(&prev).all(|(a, b)| !a || *b), "{} speck {sp} added ink", s.kind.name());
            prev = m;
        }
    }
}

/// Paper `bg`, a red ring and a few black specks of 1, 2 and 9 pixels.
fn ring_page(bg: [u8; 3], scale: f64, alpha_bg: u8) -> (u32, u32, Vec<u8>, Vec<bool>) {
    let (w, h) = (160u32, 140u32);
    let mut v = Vec::new();
    let mut truth = Vec::new();
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f64 + 0.5 - 80.0, y as f64 + 0.5 - 70.0);
            let r = (dx * dx + dy * dy).sqrt();
            let cov = (0.5 - ((r - 45.0).abs() - 6.0)).clamp(0.0, 1.0);
            let ink = [198.0, 34.0, 46.0];
            let mut c = [0u8; 3];
            for k in 0..3 {
                let paper = bg[k] as f64 * scale;
                c[k] = (paper * (1.0 - cov * (1.0 - ink[k] / 255.0)) + 0.5) as u8;
            }
            let speck = (x == 10 && y == 10)
                || (x == 20 && (20..22).contains(&y))
                || ((30..33).contains(&x) && (30..33).contains(&y));
            if speck {
                c = [20, 20, 20];
            }
            let a = if cov > 0.0 || speck { 255 } else { alpha_bg };
            v.extend_from_slice(&[c[0], c[1], c[2], a]);
            truth.push(cov >= 0.5);
        }
    }
    (w, h, v, truth)
}

fn agree(o: &inkmask::Output, truth: &[bool]) -> f64 {
    let m = mask(o);
    let inter = m.iter().zip(truth).filter(|(a, b)| **a && **b).count();
    let uni = m.iter().zip(truth).filter(|(a, b)| **a || **b).count();
    inter as f64 / uni as f64
}

#[test]
fn paper_colour_and_exposure_do_not_matter() {
    let (w, h, white, truth) = ring_page([250, 250, 250], 1.0, 255);
    let base = extract(w, h, &white, &Options::default()).unwrap();
    assert!(agree(&base, &truth) > 0.99, "{}", agree(&base, &truth));
    for (bg, scale) in [([246, 238, 220], 1.0), ([235, 235, 235], 0.6), ([250, 250, 250], 0.45), ([230, 240, 252], 0.8)]
    {
        let (_, _, px, _) = ring_page(bg, scale, 255);
        let o = extract(w, h, &px, &Options::default()).unwrap();
        assert!(agree(&o, &truth) > 0.99, "{bg:?} x {scale}: {}", agree(&o, &truth));
        // flat lighting: without flatten it is as good
        let o = extract(w, h, &px, &Options { flatten: false, ..Options::default() }).unwrap();
        assert!(agree(&o, &truth) > 0.99, "{bg:?} x {scale} no flatten: {}", agree(&o, &truth));
    }
}

#[test]
fn transparent_background_is_paper() {
    let (w, h, px, truth) = ring_page([250, 250, 250], 1.0, 0);
    let o = extract(w, h, &px, &Options::default()).unwrap();
    assert!(agree(&o, &truth) > 0.99);
    let clear: Vec<u8> = vec![0; (w * h * 4) as usize];
    let o = extract(w, h, &clear, &Options::default()).unwrap();
    assert_eq!((o.ink_pixels, o.bbox), (0, None));
}

#[test]
fn specks_and_black_ink() {
    let (w, h, px, _) = ring_page([250, 250, 250], 1.0, 255);
    let at = |o: &inkmask::Output, x: u32, y: u32| o.rgba[((y * w + x) * 4 + 3) as usize];
    // black specks are not the red ink
    let o = extract(w, h, &px, &Options::default()).unwrap();
    assert_eq!([at(&o, 10, 10), at(&o, 20, 20), at(&o, 31, 31)], [0, 0, 0]);
    // asked for black: the 9-pixel speck stays with min_speck 9, goes with 10
    let o = extract(w, h, &px, &Options { ink: Ink::Black, min_speck: Some(9), ..Options::default() }).unwrap();
    assert_eq!([at(&o, 10, 10), at(&o, 20, 20), at(&o, 31, 31)], [0, 0, 255]);
    let o = extract(w, h, &px, &Options { ink: Ink::Black, min_speck: Some(10), ..Options::default() }).unwrap();
    assert_eq!(at(&o, 31, 31), 0);
    let o = extract(w, h, &px, &Options { ink: Ink::Black, min_speck: Some(0), ..Options::default() }).unwrap();
    assert_eq!([at(&o, 10, 10), at(&o, 20, 20), at(&o, 31, 31)], [255, 255, 255]);
}

#[test]
fn a_pick_on_an_edge_pixel_finds_the_stroke() {
    let (w, h, px, truth) = ring_page([246, 238, 220], 1.0, 255);
    // a light edge pixel of the ring
    let edge = (0..(w * h) as usize)
        .map(|i| &px[i * 4..i * 4 + 3])
        .find(|p| p[1] > 120 && p[1] < 160 && p[0] > p[1] + 40)
        .unwrap();
    let pick = [edge[0], edge[1], edge[2]];
    let o = extract(w, h, &px, &Options { ink: Ink::Rgb(pick), ..Options::default() }).unwrap();
    assert!(o.ink[1] < 60 && o.ink[0] > 170, "pick {pick:?} gave {:?}", o.ink);
    assert!(agree(&o, &truth) > 0.99);
}

#[test]
fn colours_come_out_as_on_white_paper() {
    // a seal on dark grey paper in shade: the kept pixels are the ink, not the shade
    let (w, h, px, truth) = ring_page([240, 236, 228], 0.5, 255);
    let o = extract(w, h, &px, &Options::default()).unwrap();
    let (mut s, mut k) = ([0u64; 3], 0u64);
    for (i, p) in o.rgba.chunks_exact(4).enumerate() {
        if truth[i] && p[3] == 255 {
            for c in 0..3 {
                s[c] += p[c] as u64;
            }
            k += 1;
        }
    }
    let mean = [s[0] / k, s[1] / k, s[2] / k];
    assert!((mean[0] as i32 - 198).abs() < 25 && (mean[1] as i32 - 34).abs() < 25, "{mean:?}");
}
