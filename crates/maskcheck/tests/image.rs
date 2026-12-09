//! Photos: the P32 fixtures (box verdicts, finding boxes) and the thumbnail pair.
mod common;
use common::*;
use maskcheck::*;

fn kind_name(k: &BoxKind) -> &'static str {
    match k {
        BoxKind::Opaque { .. } => "opaque",
        BoxKind::SemiTransparent => "semi",
        BoxKind::Mosaic { .. } => "mosaic",
        BoxKind::Blurred => "blur",
        BoxKind::NotMasked => "none",
    }
}

#[test]
fn box_verdicts() {
    let rows = tsv("images.tsv");
    let mut kinds_right = 0;
    for r in &rows {
        let (w, h, px) = pgm(&r[0]);
        let img = Gray::new(w, h, &px).unwrap();
        let n = |i: usize| r[i].parse::<u32>().unwrap();
        let rect = Rect::new(n(1), n(2), n(3), n(4));
        let rep = box_report(&img, rect, NoiseFloor::JPEG);
        // the hard rule: only opaque is opaque
        assert_eq!(
            rep.kind.is_opaque(),
            r[5] == "opaque",
            "{}: {:?}",
            r[0],
            rep
        );
        assert_eq!(kind_name(&rep.kind), r[5], "{}: {:?}", r[0], rep);
        if let BoxKind::Mosaic { block } = rep.kind {
            assert_eq!(block as u32, n(6), "{}", r[0]);
        }
        if r[5] == "opaque" {
            assert!(rep.inner_std <= 1.0, "{}: {}", r[0], rep.inner_std);
        }
        kinds_right += 1;
    }
    let opaque_max = rows
        .iter()
        .filter(|r| r[5] == "opaque")
        .map(|r| {
            let (w, h, px) = pgm(&r[0]);
            box_report(
                &Gray::new(w, h, &px).unwrap(),
                Rect::new(12, 12, 204, 38),
                NoiseFloor::JPEG,
            )
            .inner_std
        })
        .fold(0f32, f32::max);
    let semi98 = {
        let (w, h, px) = pgm("semi-98.pgm");
        box_report(
            &Gray::new(w, h, &px).unwrap(),
            Rect::new(12, 12, 204, 38),
            NoiseFloor::JPEG,
        )
        .inner_std
    };
    println!(
        "boxes: {kinds_right}/{} fixtures (opaque JPEG 50-95, semi 80-98 %, mosaic 8/12/16, blur 3/6, none) judged right; opaque inside std <= {opaque_max:.2}, semi 98 % {semi98:.2}, floor 1.3",
        rows.len()
    );
}

#[test]
fn find_boxes_on_fixtures() {
    let mut found = 0;
    let rows = tsv("images.tsv");
    for r in &rows {
        let (w, h, px) = pgm(&r[0]);
        let img = Gray::new(w, h, &px).unwrap();
        let got = find_boxes(&img);
        let want = Rect::new(12, 12, 204, 38);
        match r[5].as_str() {
            "none" => assert!(
                got.iter().all(|(_, k)| k.is_opaque()),
                "{}: {:?}",
                r[0],
                got
            ),
            // blur has no sharp sides: at most pieces of it, called blurred
            "blur" => assert!(
                got.iter()
                    .all(|(b, k)| *k == BoxKind::Blurred && share(*b, want) > 0.9),
                "{}: {:?}",
                r[0],
                got
            ),
            kind => {
                assert_eq!(got.len(), 1, "{}: {:?}", r[0], got);
                let (b, k) = got[0];
                assert_eq!(kind_name(&k), kind, "{}: {:?}", r[0], got);
                let iou = iou(b, want);
                let need = if kind == "mosaic" { 0.6 } else { 0.9 };
                assert!(iou >= need, "{}: {:?} iou {iou}", r[0], b);
                found += 1;
            }
        }
    }
    println!(
        "find: {found}/12 covers found unmarked (opaque, semi, mosaic); blur: only pieces inside it; unmasked: nothing"
    );
}

fn share(a: Rect, b: Rect) -> f64 {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    if x1 <= x0 || y1 <= y0 {
        0.0
    } else {
        ((x1 - x0) * (y1 - y0)) as f64 / (a.w * a.h) as f64
    }
}

fn iou(a: Rect, b: Rect) -> f64 {
    let x0 = a.x.max(b.x);
    let y0 = a.y.max(b.y);
    let x1 = (a.x + a.w).min(b.x + b.w);
    let y1 = (a.y + a.h).min(b.y + b.h);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let i = ((x1 - x0) * (y1 - y0)) as f64;
    i / ((a.w * a.h + b.w * b.h) as f64 - i)
}

#[test]
fn thumbnails() {
    let (mw, mh, m) = pgm("thumb-main.pgm");
    let main = Gray::new(mw, mh, &m).unwrap();
    let b = &tsv("thumb.tsv")[0];
    let n = |i: usize| b[i].parse::<u32>().unwrap();
    let boxes = [Rect::new(n(0), n(1), n(2), n(3))];
    let (tw, th, old) = pgm("thumb-old.pgm");
    let (_, _, new) = pgm("thumb-new.pgm");
    assert_eq!(
        thumb_leak(&main, &Gray::new(tw, th, &old).unwrap(), &boxes),
        boxes,
        "made before masking"
    );
    assert!(
        thumb_leak(&main, &Gray::new(tw, th, &new).unwrap(), &boxes).is_empty(),
        "made after masking"
    );
    // a letterboxed thumbnail (4:3 with bars) of the same pictures
    let lb = |src: &[u8]| -> Vec<u8> {
        let (w, h) = (160usize, 120usize);
        let top = (120 - th) / 2;
        let mut v = vec![0u8; w * h];
        for y in 0..th {
            v[(top + y) * w..(top + y) * w + tw].copy_from_slice(&src[y * tw..(y + 1) * tw]);
        }
        v
    };
    let (lo, ln) = (lb(&old), lb(&new));
    assert_eq!(
        thumb_leak(&main, &Gray::new(160, 120, &lo).unwrap(), &boxes),
        boxes,
        "letterboxed, before"
    );
    assert!(
        thumb_leak(&main, &Gray::new(160, 120, &ln).unwrap(), &boxes).is_empty(),
        "letterboxed, after"
    );
    println!("thumbnails: made before masking found, made after quiet (also letterboxed 160x120)");
}

#[test]
fn lossless_floor_and_flat_boxes() {
    // a screenshot-like box: one grey value -> opaque even for LOSSLESS; one
    // pixel different -> opaque under the JPEG floor, not under LOSSLESS
    let (w, h) = (60usize, 40usize);
    let mut px = vec![230u8; w * h];
    for y in 10..30 {
        for x in 10..50 {
            px[y * w + x] = 0;
        }
    }
    let img = Gray::new(w, h, &px).unwrap();
    let r = Rect::new(10, 10, 40, 20);
    assert_eq!(
        box_verdict(&img, r, NoiseFloor::LOSSLESS),
        BoxKind::Opaque { luma: 0 }
    );
    px[20 * w + 30] = 3; // a faint mark left inside
    let img = Gray::new(w, h, &px).unwrap();
    assert!(box_verdict(&img, r, NoiseFloor::JPEG).is_opaque());
    assert!(!box_verdict(&img, r, NoiseFloor::LOSSLESS).is_opaque());
    let found = find_boxes(&Gray::new(w, h, &vec![230u8; w * h]).unwrap());
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn odd_inputs_do_not_panic() {
    let px = [7u8; 30];
    let img = Gray {
        w: 10,
        h: 5,
        px: &px,
    }; // fewer bytes than w*h
    assert_eq!(
        box_verdict(&img, Rect::new(0, 0, 10, 5), NoiseFloor::JPEG),
        BoxKind::NotMasked
    );
    assert!(find_boxes(&img).is_empty());
    let ok = Gray::new(6, 5, &px).unwrap();
    for r in [
        Rect::new(0, 0, 0, 0),
        Rect::new(5, 4, 100, 100),
        Rect::new(u32::MAX, u32::MAX, u32::MAX, u32::MAX),
        Rect::new(0, 0, 1, 1),
    ] {
        let _ = box_report(&ok, r, NoiseFloor::JPEG);
    }
    let _ = thumb_leak(&ok, &ok, &[Rect::new(0, 0, 3, 3), Rect::new(9, 9, 9, 9)]);
    let empty = Gray::new(0, 0, &[]).unwrap();
    assert!(thumb_leak(&empty, &ok, &[Rect::new(0, 0, 1, 1)]).is_empty());
    assert!(find_boxes(&empty).is_empty());
    // pseudo-random images of many sizes, random boxes
    let mut s = 0x9e37_79b9_7f4a_7c15u64;
    let mut rnd = || {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        s
    };
    for _ in 0..200 {
        let (w, h) = (1 + (rnd() % 90) as usize, 1 + (rnd() % 70) as usize);
        let px: Vec<u8> = (0..w * h)
            .map(|_| {
                if rnd() % 3 == 0 {
                    (rnd() % 256) as u8
                } else {
                    200
                }
            })
            .collect();
        let img = Gray::new(w, h, &px).unwrap();
        let r = Rect::new(
            (rnd() % 100) as u32,
            (rnd() % 80) as u32,
            (rnd() % 100) as u32,
            (rnd() % 80) as u32,
        );
        let _ = box_report(&img, r, NoiseFloor::JPEG);
        let _ = find_boxes(&img);
        let _ = thumb_leak(&img, &img, &[r]);
    }
    println!(
        "robustness: short buffers, empty images, out-of-range boxes, 200 random images: no panic"
    );
}
