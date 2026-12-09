//! Paint log: judged with maskcheck's rules, pdftext's log gives the same
//! verdict as P33's reference recorder on every trap and clean fixture,
//! and turning the log on changes nothing else.
mod common;
use common::*;
use maskcheck::{FindingKind, Op, PaintLog, Tier, paint_doc_from_json, pdf_page};
use pdftext::{GlyphMode, Options, PageText, PaintOp, lines};

fn kind(k: FindingKind) -> &'static str {
    match k {
        FindingKind::CoveredText => "covered-text",
        FindingKind::SemiCover => "semi-cover",
        FindingKind::ImageUnderCover => "image-under-cover",
        FindingKind::InvisibleText => "invisible-text",
        FindingKind::UnappliedRedact => "unapplied-redact",
        FindingKind::OldRevision => "old-revision",
        FindingKind::ThumbnailLeak => "thumbnail-leak",
    }
}

fn bb(b: &pdftext::BBox) -> maskcheck::BBox {
    maskcheck::BBox {
        x0: b.x0,
        y0: b.y0,
        x1: b.x1,
        y1: b.y1,
    }
}

/// pdftext's ops as a maskcheck paint log. Image numbers and sizes come from
/// the reference log's images in the same order (pdftext names images; the
/// pixels live with the caller).
fn to_log(p: &PageText, ref_imgs: &[(u32, u32, u32)]) -> PaintLog {
    let mut k = 0;
    let ops = p
        .paint
        .iter()
        .map(|op| match op {
            PaintOp::Glyph { bbox, mode, .. } => Op::Glyph(maskcheck::Glyph {
                bbox: bb(bbox),
                mode: if *mode == GlyphMode::Invisible {
                    maskcheck::GlyphMode::Invisible
                } else {
                    maskcheck::GlyphMode::Visible
                },
            }),
            PaintOp::Fill {
                bbox,
                alpha,
                normal_blend,
                neutral,
                rect,
            } => Op::Fill(maskcheck::Fill {
                bbox: bb(bbox),
                alpha: *alpha,
                normal_blend: *normal_blend,
                neutral: *neutral,
                rect: *rect,
            }),
            PaintOp::Image { bbox, .. } => {
                let (id, w, h) = ref_imgs.get(k).copied().unwrap_or((u32::MAX, 1, 1));
                k += 1;
                Op::Image(maskcheck::ImageOp {
                    bbox: bb(bbox),
                    id,
                    w,
                    h,
                })
            }
        })
        .collect();
    PaintLog { ops }
}

fn counts(ops: &[Op]) -> (usize, usize, usize) {
    let g = ops.iter().filter(|o| matches!(o, Op::Glyph(_))).count();
    let f = ops
        .iter()
        .filter(|o| matches!(o, Op::Fill(f) if f.rect))
        .count();
    let i = ops.iter().filter(|o| matches!(o, Op::Image(_))).count();
    (g, f, i)
}

#[test]
fn same_verdicts_as_p33() {
    let tsv = String::from_utf8(read("paint/pdflogs.tsv")).unwrap();
    let mut n = 0;
    for l in tsv.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let (name, want) = l.split_once('\t').unwrap();
        // Revisions are maskcheck's own job (pdfpages splits the file).
        if name == "incremental" || name == "linearized" {
            continue;
        }
        let reference = paint_doc_from_json(
            &String::from_utf8(read(&format!("paint/{name}.log.json"))).unwrap(),
        )
        .unwrap_or_else(|e| panic!("{name}: reference log: {e:?}"));
        let got = run(
            &pages(name),
            &Options {
                paint_log: true,
                ..Options::default()
            },
        );
        assert_eq!(got.len(), reference.pages.len(), "{name}: pages");
        let mut findings = Vec::new();
        for (p, r) in got.iter().zip(&reference.pages) {
            let imgs: Vec<(u32, u32, u32)> = r
                .log
                .ops
                .iter()
                .filter_map(|o| {
                    if let Op::Image(i) = o {
                        Some((i.id, i.w, i.h))
                    } else {
                        None
                    }
                })
                .collect();
            let log = to_log(p, &imgs);
            assert_eq!(
                counts(&log.ops),
                counts(&r.log.ops),
                "{name}: glyph, cover and image counts"
            );
            let area =
                (p.media_box[2] - p.media_box[0]).abs() * (p.media_box[3] - p.media_box[1]).abs();
            assert!((area - r.area).abs() < 1.0, "{name}: page area");
            let cb = |id, rc| reference.images.region(id, rc);
            findings.extend(pdf_page(&log, &r.annots, &cb, r.area));
        }
        let mut v: Vec<String> = findings
            .iter()
            .map(|f| {
                format!(
                    "{}:{}:{}",
                    kind(f.kind),
                    if f.tier == Tier::Sure {
                        "sure"
                    } else {
                        "check"
                    },
                    f.glyphs
                )
            })
            .collect();
        v.sort();
        let got = if v.is_empty() {
            "-".to_string()
        } else {
            v.join(";")
        };
        assert_eq!(got, want, "{name}: verdict");
        println!("paint: {name}: {got}");
        n += 1;
    }
    assert_eq!(n, 15);
    println!("paint: {n}/{n} fixtures judged as P33 judged them (maskcheck rules)");
}

/// The log is extra: glyphs, segments, lines and counts are the same with
/// it on, on every fixture.
#[test]
fn paint_log_changes_nothing_else() {
    let mut n = 0;
    for f in dumps() {
        let p = pages(&f);
        let off = run(&p, &Options::default());
        let mut on = run(
            &p,
            &Options {
                paint_log: true,
                ..Options::default()
            },
        );
        assert!(
            off.iter().all(|t| t.paint.is_empty()),
            "{f}: log off yet ops"
        );
        for t in &mut on {
            t.paint.clear();
        }
        assert_eq!(on, off, "{f}");
        let l_on: Vec<String> = on.iter().flat_map(lines).map(|l| l.text).collect();
        let l_off: Vec<String> = off.iter().flat_map(lines).map(|l| l.text).collect();
        assert_eq!(l_on, l_off, "{f}");
        n += 1;
    }
    println!("paint: {n} fixtures read the same with the log on and off");
}

/// Glyph indices point into the deduplicated glyph list.
#[test]
fn glyph_index_points_at_kept_glyph() {
    for f in dumps() {
        for t in run(
            &pages(&f),
            &Options {
                paint_log: true,
                ..Options::default()
            },
        ) {
            for op in &t.paint {
                if let PaintOp::Glyph {
                    glyph_index: Some(i),
                    ..
                } = op
                {
                    assert!(
                        (*i as usize) < t.glyphs.len(),
                        "{f}: index {i} of {}",
                        t.glyphs.len()
                    );
                }
            }
        }
    }
}

/// verify-full: the public Hancom PDFs (PDFTEXT_PUBLIC = a folder of their
/// dumps) read the same with the log on.
#[test]
fn public_paint_on_off() {
    let Ok(dir) = std::env::var("PDFTEXT_PUBLIC") else {
        println!("paint: PDFTEXT_PUBLIC not set: public PDFs skipped");
        return;
    };
    let mut names: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "dump"))
        .collect();
    names.sort();
    let (mut pages_n, mut ops) = (0, 0);
    for f in &names {
        let p = pdftext::dump::read(&std::fs::read(f).unwrap()).expect("dump");
        let off = run(&p, &Options::default());
        let mut on = run(
            &p,
            &Options {
                paint_log: true,
                ..Options::default()
            },
        );
        ops += on.iter().map(|t| t.paint.len()).sum::<usize>();
        for t in &mut on {
            t.paint.clear();
        }
        assert_eq!(on, off, "{}", f.display());
        assert_eq!(pdftext::plain(&on), pdftext::plain(&off));
        pages_n += p.len();
    }
    assert!(!names.is_empty(), "no dumps in {dir}");
    println!(
        "paint: {} public PDFs ({pages_n} pages, {ops} paint ops): text the same with the log on",
        names.len()
    );
}
