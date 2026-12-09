//! PDF: the P33 paint logs judged as P33's check() judged them, the clip
//! rules, the revision fixtures, and robustness of the paint-log reader.
mod common;
use common::*;
use maskcheck::*;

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

fn judge(doc: &PaintDoc) -> Vec<Finding> {
    let mut all = Vec::new();
    for p in &doc.pages {
        let cb = |id, r| doc.images.region(id, r);
        all.extend(pdf_page(&p.log, &p.annots, &cb, p.area));
    }
    all
}

fn verdict(f: &[Finding]) -> String {
    let mut v: Vec<String> = f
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
    if v.is_empty() {
        "-".into()
    } else {
        v.join(";")
    }
}

/// Text of one revision: the literal strings of its page's content (the
/// hand-made fixtures draw with `(...) Tj` only).
fn page_text(bytes: &[u8]) -> String {
    let doc = pdfpages::Doc::open(bytes).expect("revision opens");
    let c = doc.page_contents(0).expect("contents");
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == b'(' {
            let mut depth = 1;
            i += 1;
            while i < c.len() && depth > 0 {
                match c[i] {
                    b'\\' => {
                        i += 1;
                        out.push(c[i] as char);
                    }
                    b'(' => {
                        depth += 1;
                        out.push('(');
                    }
                    b')' => {
                        depth -= 1;
                        if depth > 0 {
                            out.push(')');
                        }
                    }
                    b => out.push(b as char),
                }
                i += 1;
            }
            out.push(' ');
        } else {
            i += 1;
        }
    }
    out
}

fn revision_findings(name: &str) -> (usize, Vec<Finding>) {
    let b = read(name);
    let revs = pdfpages::revisions(&b);
    let last = page_text(&b[..revs.last().unwrap().end]);
    let mut out = Vec::new();
    for r in &revs[..revs.len() - 1] {
        out.extend(old_revision_finding(&page_text(&b[..r.end]), &last));
    }
    (revs.len(), out)
}

#[test]
fn p33_fixtures() {
    let rows = tsv("pdflogs.tsv");
    let mut right = 0;
    let (mut traps, mut fine) = (0, 0);
    for r in &rows {
        let got = if r[0] == "incremental" || r[0] == "linearized" {
            revision_findings(&format!("{}.pdf", r[0])).1
        } else {
            let s = String::from_utf8(read(&format!("{}.json", r[0]))).unwrap();
            judge(&paint_doc_from_json(&s).unwrap())
        };
        assert_eq!(verdict(&got), r[1], "{}: {got:?}", r[0]);
        right += 1;
        if r[1] == "-" { fine += 1 } else { traps += 1 }
    }
    // linearized: the first %%EOF is not a revision
    assert_eq!(revision_findings("linearized.pdf").0, 1);
    assert_eq!(revision_findings("incremental.pdf").0, 2);
    println!(
        "fixtures: {right}/{} judged as P33 check() did ({traps} traps found, {fine} correct files quiet; revisions: incremental 2, linearized 1)",
        rows.len()
    );
}

/// Each clip rule is what keeps the Hancom-shaped pages quiet.
#[test]
fn clip_rules_matter() {
    let text = String::from_utf8(read("ok-hancom-gradient-text.json")).unwrap();
    let band = String::from_utf8(read("ok-hancom-gradient-band.json")).unwrap();
    assert!(judge(&paint_doc_from_json(&text).unwrap()).is_empty());
    assert!(judge(&paint_doc_from_json(&band).unwrap()).is_empty());
    let no_text_clip = text.replace("\"text_clip\":true", "\"text_clip\":false");
    let n1 = judge(&paint_doc_from_json(&no_text_clip).unwrap())
        .iter()
        .filter(|f| f.kind == FindingKind::CoveredText)
        .count();
    // drop the band's clip boxes
    let no_clip = {
        let mut out = band.clone();
        while let Some(i) = out.find("\"clip\":[") {
            let end = out[i..].find(']').unwrap() + i + 1;
            out.replace_range(i..end, "\"clip\":null");
        }
        out
    };
    let n2 = judge(&paint_doc_from_json(&no_clip).unwrap())
        .iter()
        .filter(|f| f.kind == FindingKind::CoveredText)
        .count();
    assert!(n1 > 0 && n2 > 0, "{n1} {n2}");
    // Hancom's own 1.7 pt strips: dropped by the 2 pt rule even without clips
    let thin = no_clip.replace("\"text_clip\":true", "\"text_clip\":false");
    let mut doc = paint_doc_from_json(&thin).unwrap();
    for p in &mut doc.pages {
        for op in &mut p.log.ops {
            if let Op::Fill(f) = op {
                // what fills_from_path makes of a 1.7 pt strip
                let s = SubPath {
                    pts: vec![
                        (f.bbox.x0, f.bbox.y0),
                        (f.bbox.x0 + 1.7, f.bbox.y0),
                        (f.bbox.x0 + 1.7, f.bbox.y1),
                        (f.bbox.x0, f.bbox.y1),
                    ],
                    curved: false,
                };
                *f = fills_from_path(&[s], None, false, f.alpha, f.normal_blend, f.neutral)[0];
            }
        }
    }
    assert!(judge(&doc).is_empty());
    println!(
        "clips: without the glyph clip {n1} findings, without the band clip {n2}: both rules needed"
    );
}

/// The cover tiers and the image rules, on small hand-written logs.
#[test]
fn rules() {
    let g = |x0: f32, x1: f32| {
        Op::Glyph(Glyph {
            bbox: BBox::new(x0, 0.0, x1, 10.0),
            mode: GlyphMode::Visible,
        })
    };
    let f = |x0: f32, x1: f32, alpha: f32, neutral: bool| {
        Op::Fill(Fill {
            bbox: BBox::new(x0, -2.0, x1, 12.0),
            alpha,
            normal_blend: true,
            neutral,
            rect: true,
        })
    };
    let none = |_: ImageId, _: Rect| -> Option<GrayBuf> { None };
    let run =
        |ops: Vec<Op>, annots: &[Annot]| pdf_page(&PaintLog { ops }, annots, &none, 500_000.0);
    // painted before the glyph: a background, not a cover
    assert!(run(vec![f(0.0, 20.0, 1.0, true), g(0.0, 10.0)], &[]).is_empty());
    // two covers each hiding half: the union counts
    let two = run(
        vec![
            g(0.0, 10.0),
            f(0.0, 5.5, 1.0, true),
            f(4.5, 10.0, 1.0, true),
        ],
        &[],
    );
    assert_eq!(two.len(), 1);
    assert_eq!(two[0].kind, FindingKind::CoveredText);
    // the same cover twice does not add up to more than it hides
    assert!(
        run(
            vec![g(0.0, 10.0), f(0.0, 5.0, 1.0, true), f(0.0, 5.0, 1.0, true)],
            &[]
        )
        .is_empty()
    );
    // a coloured cover: check, not sure
    assert_eq!(
        run(vec![g(0.0, 10.0), f(0.0, 10.0, 1.0, false)], &[])[0].tier,
        Tier::Check
    );
    // semi-transparent
    assert_eq!(
        run(vec![g(0.0, 10.0), f(0.0, 10.0, 0.6, true)], &[])[0].kind,
        FindingKind::SemiCover
    );
    // highlighter annotation: nothing; filled square annotation: a cover
    let a = |subtype, interior| Annot {
        subtype,
        rect: BBox::new(0.0, 0.0, 10.0, 10.0),
        interior,
        ca: 1.0,
    };
    assert!(
        run(
            vec![g(0.0, 10.0)],
            &[a(AnnotKind::Highlight, Some([1.0, 1.0, 0.0]))]
        )
        .is_empty()
    );
    assert!(run(vec![g(0.0, 10.0)], &[a(AnnotKind::Square, None)]).is_empty());
    assert_eq!(
        run(vec![g(0.0, 10.0)], &[a(AnnotKind::Square, Some([0.0; 3]))])[0].kind,
        FindingKind::CoveredText
    );
    // a redaction mark with nothing under it is still reported
    let r = run(vec![], &[a(AnnotKind::Redact, Some([0.0; 3]))]);
    assert_eq!(
        (r.len(), r[0].kind, r[0].glyphs),
        (1, FindingKind::UnappliedRedact, 0)
    );
    // image under a cover, pixels unknown: check; a label on top keeps it check
    let img = Op::Image(ImageOp {
        bbox: BBox::new(0.0, 0.0, 100.0, 100.0),
        id: 1,
        w: 100,
        h: 100,
    });
    let cover = Op::Fill(Fill {
        bbox: BBox::new(10.0, 10.0, 30.0, 20.0),
        alpha: 1.0,
        normal_blend: true,
        neutral: true,
        rect: true,
    });
    let u = run(vec![img, cover], &[]);
    assert_eq!(
        (u[0].kind, u[0].tier),
        (FindingKind::ImageUnderCover, Tier::Check)
    );
    // with pixels: a varied region is sure, a flat one is nothing
    let varied = |_: ImageId, r: Rect| {
        Some(GrayBuf {
            w: r.w as usize,
            h: r.h as usize,
            px: (0..r.w * r.h).map(|i| (i * 37 % 251) as u8).collect(),
        })
    };
    let flat = |_: ImageId, r: Rect| {
        Some(GrayBuf {
            w: r.w as usize,
            h: r.h as usize,
            px: vec![0; (r.w * r.h) as usize],
        })
    };
    let v = pdf_page(
        &PaintLog {
            ops: vec![img, cover],
        },
        &[],
        &varied,
        500_000.0,
    );
    assert_eq!(
        (v[0].kind, v[0].tier),
        (FindingKind::ImageUnderCover, Tier::Sure)
    );
    assert!(
        pdf_page(
            &PaintLog {
                ops: vec![img, cover]
            },
            &[],
            &flat,
            500_000.0
        )
        .is_empty()
    );
    // a background picture (80 % of the page or more): check
    let bg = pdf_page(
        &PaintLog {
            ops: vec![img, cover],
        },
        &[],
        &varied,
        11_000.0,
    );
    assert_eq!(bg[0].tier, Tier::Check);
    let label = Op::Glyph(Glyph {
        bbox: BBox::new(12.0, 12.0, 16.0, 18.0),
        mode: GlyphMode::Visible,
    });
    assert_eq!(
        pdf_page(
            &PaintLog {
                ops: vec![img, cover, label]
            },
            &[],
            &varied,
            500_000.0
        )[0]
        .tier,
        Tier::Check
    );
    // the pixels the engine asks for are those under the cover (y down)
    let asked = std::cell::RefCell::new(Vec::new());
    let spy = |_: ImageId, r: Rect| {
        asked.borrow_mut().push(r);
        None
    };
    let _ = pdf_page(
        &PaintLog {
            ops: vec![img, cover],
        },
        &[],
        &spy,
        500_000.0,
    );
    assert_eq!(asked.borrow()[0], Rect::new(10, 80, 20, 10));
    // an invisible glyph over flat (masked) pixels; over a normal scan nothing
    let ocr = Op::Glyph(Glyph {
        bbox: BBox::new(40.0, 40.0, 50.0, 50.0),
        mode: GlyphMode::Invisible,
    });
    assert_eq!(
        pdf_page(
            &PaintLog {
                ops: vec![img, ocr]
            },
            &[],
            &flat,
            500_000.0
        )[0]
        .kind,
        FindingKind::InvisibleText
    );
    assert!(
        pdf_page(
            &PaintLog {
                ops: vec![img, ocr]
            },
            &[],
            &varied,
            500_000.0
        )
        .is_empty()
    );
    // an invisible glyph under an opaque cover (OCR text under a box on a scan)
    let ocr_cover = Op::Fill(Fill {
        bbox: BBox::new(38.0, 38.0, 52.0, 52.0),
        alpha: 1.0,
        normal_blend: true,
        neutral: true,
        rect: true,
    });
    let k: Vec<FindingKind> = pdf_page(
        &PaintLog {
            ops: vec![img, ocr, ocr_cover],
        },
        &[],
        &varied,
        500_000.0,
    )
    .iter()
    .map(|f| f.kind)
    .collect();
    assert_eq!(k, [FindingKind::CoveredText, FindingKind::ImageUnderCover]);
    println!(
        "rules: paint order, union of covers, tiers, annotations, image pixels, OCR layers as specified"
    );
}

#[test]
fn reader_refuses_without_panic() {
    let cases = [
        "",
        "null",
        "[]",
        "{}",
        "{\"pages\":{}}",
        "{\"pages\":[{}]}",
        "{\"pages\":[{\"area\":1,\"ops\":[{}]}]}",
        "{\"pages\":[{\"area\":1,\"ops\":[{\"op\":\"glyph\"}]}]}",
        "{\"pages\":[{\"area\":1,\"ops\":[{\"op\":\"path\",\"subpaths\":[{\"pts\":[[1]]}]}]}]}",
        "{\"pages\":[],\"images\":[{\"id\":0,\"tiles\":[{\"x\":0,\"y\":0,\"w\":2,\"h\":2,\"px\":\"AAA=\"}]}]}",
        "{\"pages\":[],\"images\":[{\"id\":0,\"tiles\":[{\"x\":0,\"y\":0,\"w\":4294967295,\"h\":4294967295,\"px\":\"\"}]}]}",
        "{\"pages\":[{\"area\":1e999,\"ops\":[]}]}",
    ];
    for c in cases {
        let _ = paint_doc_from_json(c);
    }
    // every truncation of a real paint log, and byte flips
    let s = String::from_utf8(read("trap-box-over-scan.json")).unwrap();
    let mut n = 0;
    for cut in (0..s.len()).step_by(7) {
        if s.is_char_boundary(cut) {
            if let Ok(d) = paint_doc_from_json(&s[..cut]) {
                let _ = judge(&d);
            }
            n += 1;
        }
    }
    let mut b = s.clone().into_bytes();
    let mut x = 12345u64;
    for _ in 0..3000 {
        x = x
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let i = (x >> 33) as usize % b.len();
        let old = b[i];
        let pool = b"0123456789-.e[]{},:\"truefalsenull ";
        b[i] = pool[(x >> 20) as usize % pool.len()];
        if let Ok(t) = std::str::from_utf8(&b) {
            if let Ok(d) = paint_doc_from_json(t) {
                let _ = judge(&d);
            }
        }
        b[i] = old;
        n += 1;
    }
    // NaN and infinite boxes from a caller that builds the log itself
    let nan = BBox {
        x0: f32::NAN,
        y0: 0.0,
        x1: f32::INFINITY,
        y1: 1.0,
    };
    let ops = vec![
        Op::Glyph(Glyph {
            bbox: nan,
            mode: GlyphMode::Visible,
        }),
        Op::Fill(Fill {
            bbox: nan,
            alpha: f32::NAN,
            normal_blend: true,
            neutral: true,
            rect: true,
        }),
        Op::Image(ImageOp {
            bbox: nan,
            id: 0,
            w: u32::MAX,
            h: 0,
        }),
    ];
    let _ = pdf_page(
        &PaintLog { ops },
        &[Annot {
            subtype: AnnotKind::Redact,
            rect: nan,
            interior: None,
            ca: 1.0,
        }],
        &|_, _| None,
        f32::NAN,
    );
    let _ = fills_from_path(
        &[
            SubPath {
                pts: vec![(f32::NAN, 1.0)],
                curved: false,
            },
            SubPath {
                pts: vec![],
                curved: false,
            },
        ],
        None,
        false,
        1.0,
        true,
        true,
    );
    println!(
        "reader: {} malformed logs (cases, truncations, 3,000 byte flips, NaN boxes) refused or judged without panic",
        cases.len() + n
    );
}
