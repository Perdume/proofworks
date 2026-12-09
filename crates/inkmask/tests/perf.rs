//! Speed and memory on a 12-megapixel photo (4000 x 3000), recorded.
//!
//! The picture is a synthetic seal scene (1000 x 750, shadow, texture, JPEG)
//! scaled up 4x with smoothing, so strokes are 4x as wide as in the gate.
mod common;
use common::*;
use inkmask::{Options, extract};
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

struct Counting;
static NOW: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let p = unsafe { System.alloc(l) };
        if !p.is_null() {
            let now = NOW.fetch_add(l.size(), Ordering::SeqCst) + l.size();
            PEAK.fetch_max(now, Ordering::SeqCst);
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        unsafe { System.dealloc(p, l) };
        NOW.fetch_sub(l.size(), Ordering::SeqCst);
    }
}

#[global_allocator]
static A: Counting = Counting;

/// Bilinear 4x upscale of an RGBA picture.
fn up4(src: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (ow, oh) = (w * 4, h * 4);
    let mut out = vec![0u8; ow * oh * 4];
    for y in 0..oh {
        let fy = ((y as f64 + 0.5) / 4.0 - 0.5).clamp(0.0, (h - 1) as f64);
        let (y0, ty) = (fy.floor() as usize, fy - fy.floor());
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..ow {
            let fx = ((x as f64 + 0.5) / 4.0 - 0.5).clamp(0.0, (w - 1) as f64);
            let (x0, tx) = (fx.floor() as usize, fx - fx.floor());
            let x1 = (x0 + 1).min(w - 1);
            for k in 0..4 {
                let g = |xx: usize, yy: usize| src[(yy * w + xx) * 4 + k] as f64;
                let v = (g(x0, y0) * (1.0 - tx) + g(x1, y0) * tx) * (1.0 - ty)
                    + (g(x0, y1) * (1.0 - tx) + g(x1, y1) * tx) * ty;
                out[(y * ow + x) * 4 + k] = (v + 0.5).floor() as u8;
            }
        }
    }
    out
}

#[test]
fn twelve_megapixels() {
    let mut rng = Rng(12);
    let s = scene_sized(Kind::OverText, &mut rng, 1000, 750);
    let big = up4(&s.rgba, s.w, s.h);
    let (w, h) = (4000u32, 3000u32);
    let base = NOW.load(Ordering::SeqCst);
    PEAK.store(base, Ordering::SeqCst);
    let limit: f64 = std::env::var("INKMASK_PERF_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(10.0);
    let t = Instant::now();
    let o = extract(w, h, &big, &Options::default()).unwrap();
    let mut best = t.elapsed().as_secs_f64();
    // the output itself is part of the peak: it is what the caller gets
    let peak = PEAK.load(Ordering::SeqCst) - base;
    for _ in 0..2 {
        let t = Instant::now();
        let again = extract(w, h, &big, &Options::default()).unwrap();
        best = best.min(t.elapsed().as_secs_f64());
        assert!(again == o, "two runs differ");
    }
    let input = big.len();
    println!(
        "perf: 4000x3000 (12 MP) extract {:.0} ms ({:.1} MP/s), peak heap {:.1} MiB = {:.2}x the input; ink {:?}, {} ink pixels",
        best * 1000.0,
        12.0 / best,
        peak as f64 / 1048576.0,
        peak as f64 / input as f64,
        o.ink,
        o.ink_pixels
    );
    assert!(o.ink_pixels > 100_000);
    assert!(best < limit, "12 MP took {best:.2} s (limit {limit} s)");
    assert!(peak as f64 <= 1.8 * input as f64, "peak heap {peak} > 1.8x input");
}
