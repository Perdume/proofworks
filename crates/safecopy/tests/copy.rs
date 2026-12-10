//! The copy the page saves and the checks before download: photo facts of
//! the P32 fixtures (research/safecopy/mk_photos.py), box verdicts through
//! `run`, the PDF copy and its AES-256 lock, and the check that blocks a
//! download.
use safecopy::{pdfout, photo, run};
use std::path::PathBuf;

fn photo_file(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/photo").join(name)).unwrap()
}

/// A noisy page (P32's paper: 228 +- a few) with `boxes` filled flat.
fn page(w: usize, h: usize, flat: &[(usize, usize, usize, usize, u8)]) -> Vec<u8> {
    let mut px = vec![0u8; w * h];
    let mut s = 12345u32;
    for (i, p) in px.iter_mut().enumerate() {
        s = s.wrapping_mul(1103515245).wrapping_add(12345);
        let n = ((s >> 16) % 9) as i32 - 4;
        let (x, y) = (i % w, i / w);
        let ink = (x / 7 + y / 11) % 5 == 0;
        *p = (if ink { 40 } else { 228 } + n) as u8;
    }
    for &(x0, y0, bw, bh, v) in flat {
        for y in y0..y0 + bh {
            px[y * w + x0..y * w + x0 + bw].fill(v);
        }
    }
    px
}

fn meta(op: &str, input: &[u8], opts: &str) -> String {
    let o = run(op, input, opts.as_bytes());
    assert!(!o.meta.contains("\"error\""), "{op}: {}", o.meta);
    o.meta
}

#[test]
fn photo_facts_of_the_fixtures() {
    let f = photo::facts(&photo_file("card-photo.jpg")).unwrap();
    assert_eq!((f.format, f.width, f.height, f.orientation), ("jpeg", 1024, 720, 1));
    assert!(f.has_gps && f.has_exif && f.has_thumbnail);
    let r = f.thumbnail.clone().unwrap();
    let d = photo_file("card-photo.jpg");
    assert_eq!(&d[r.start..r.start + 2], b"\xff\xd8");
    assert_eq!(&d[r.end - 2..r.end], b"\xff\xd9");
    assert_eq!(f.camera.as_deref(), Some("Synthetic Card Camera"));
    // the operation answers the same facts and the thumbnail bytes
    let o = run("inspect", &d, b"{}");
    assert_eq!(o.meta, f.to_json());
    assert_eq!(o.data, d[r].to_vec());

    let f = photo::facts(&photo_file("card-photo-rot6.jpg")).unwrap();
    assert_eq!((f.width, f.height, f.orientation), (720, 1024, 6));

    let f = photo::facts(&photo_file("trap-png-trailer.png")).unwrap();
    assert!(f.trailer > 30_000, "{f:?}");
    let f = photo::facts(&photo_file("trap-old-thumb.jpg")).unwrap();
    assert!(f.has_thumbnail && f.thumbnail.is_some() && !f.has_gps);
    let f = photo::facts(&photo_file("ok-opaque.jpg")).unwrap();
    assert!(!f.has_exif && !f.has_thumbnail && f.trailer == 0 && f.metadata.is_empty());
    assert!(photo::facts(b"not a picture").is_err());
}

#[test]
fn judge_and_thumbleak_through_run() {
    let (w, h) = (320, 200);
    let px = page(w, h, &[(48, 64, 96, 32, 0)]);
    // marked box: opaque
    let m = meta("judge", &px, r#"{"w":320,"h":200,"boxes":[[48,64,96,32]]}"#);
    assert!(m.contains("\"kind\":\"opaque\",\"safe\":true,\"found\":false"), "{m}");
    // an unmasked area is not safe
    let m = meta("judge", &px, r#"{"w":320,"h":200,"boxes":[[180,64,96,32]]}"#);
    assert!(m.contains("\"safe\":false"), "{m}");
    // nothing marked: find_boxes finds the flat box
    let m = meta("judge", &px, r#"{"w":320,"h":200}"#);
    assert!(m.contains("\"found\":true") && m.contains("\"kind\":\"opaque\""), "{m}");
    // lossless: one exact grey value
    let m = meta("judge", &px, r#"{"w":320,"h":200,"boxes":[[48,64,96,32]],"lossless":true}"#);
    assert!(m.contains("\"safe\":true"), "{m}");
    // a thumbnail made before the cover shows what it hides; one made after does not
    let before = page(w, h, &[]);
    let shrink = |p: &[u8]| -> Vec<u8> {
        let mut t = vec![0u8; 80 * 50];
        for y in 0..50 {
            for x in 0..80 {
                let mut s = 0u32;
                for dy in 0..4 {
                    for dx in 0..4 {
                        s += p[(y * 4 + dy) * w + x * 4 + dx] as u32;
                    }
                }
                t[y * 80 + x] = (s / 16) as u8;
            }
        }
        t
    };
    let mut input = px.clone();
    input.extend(shrink(&before));
    let m = meta("thumbleak", &input, r#"{"w":320,"h":200,"tw":80,"th":50,"boxes":[[48,64,96,32]]}"#);
    assert_eq!(m, r#"{"leaks":[[48,64,96,32]]}"#);
    let mut input = px.clone();
    input.extend(shrink(&px));
    let m = meta("thumbleak", &input, r#"{"w":320,"h":200,"tw":80,"th":50,"boxes":[[48,64,96,32]]}"#);
    assert_eq!(m, r#"{"leaks":[]}"#);
    // errors are metadata, never a panic
    assert!(run("judge", &px, br#"{"w":321,"h":200}"#).meta.contains("\"error\":\"judge\""));
    assert!(run("nope", b"", b"{}").meta.contains("unknown operation"));
    assert!(run("judge", b"", b"{").meta.contains("\"error\":\"options\""));
}

#[test]
fn check_picture_blocks_what_a_copy_must_not_carry() {
    let clean = photo_file("ok-opaque.jpg");
    let (w, h) = (856, 540);
    let good = page(w, h, &[(480, 224, 208, 48, 0)]);
    let g = maskcheck::Gray::new(w, h, &good).unwrap();
    let boxes = [maskcheck::Rect::new(480, 224, 208, 48)];
    let v = photo::check_picture(&clean, photo::Out::Jpeg, &g, &boxes);
    assert!(v.iter().all(|c| c.ok), "{v:?}");
    assert_eq!(v.iter().map(|c| c.id).collect::<Vec<_>>(), ["format", "metadata", "gps", "thumbnail", "trailer", "box"]);
    // the wrong format asked
    let v = photo::check_picture(&clean, photo::Out::Png, &g, &boxes);
    assert!(!v[0].ok);
    // a phone photo: metadata, GPS and thumbnail fail (sizes differ too)
    let v = photo::check_picture(&photo_file("card-photo.jpg"), photo::Out::Jpeg, &g, &boxes);
    let failed: Vec<&str> = v.iter().filter(|c| !c.ok).map(|c| c.id).collect();
    assert_eq!(failed, ["metadata", "gps", "thumbnail", "pixels", "box"]);
    // bytes after the end
    let v = photo::check_picture(
        &photo_file("trap-png-trailer.png"),
        photo::Out::Png,
        &maskcheck::Gray::new(428, 150, &vec![0; 428 * 150]).unwrap(),
        &[],
    );
    assert_eq!(v.iter().filter(|c| !c.ok).map(|c| c.id).collect::<Vec<_>>(), ["trailer"]);
    // a box that is not opaque
    let v = photo::check_picture(&clean, photo::Out::Jpeg, &g, &[maskcheck::Rect::new(100, 100, 200, 60)]);
    assert!(!v.last().unwrap().ok);
    // through run: the file, then the pixels
    let mut input = clean.clone();
    input.extend_from_slice(&good);
    let opts = format!(r#"{{"file_len":{},"kind":"jpeg","w":856,"h":540,"boxes":[[480,224,208,48]]}}"#, clean.len());
    let m = meta("check", &input, &opts);
    assert!(m.starts_with("{\"ok\":true,"), "{m}");
    let m = meta("check", &input, &opts.replace("[480,224,208,48]", "[100,100,200,60]"));
    assert!(m.starts_with("{\"ok\":false,"), "{m}");
}

fn rng(seed: u8) -> Vec<u8> {
    (0..pdfout::SEED_BYTES).map(|i| (i as u8).wrapping_mul(37).wrapping_add(seed)).collect()
}

#[test]
fn pdf_copy_and_its_lock() {
    let jpeg = photo_file("ok-opaque.jpg");
    let pdf = pdfout::make(&jpeg, 85.6, 5.0).unwrap();
    let doc = pdfout::open(&pdf, None).unwrap();
    assert_eq!(doc.page_count(), 1);
    // the page is the card's size plus the margins: (85.6 + 10) mm
    let mb = doc.page_info(0).media_box;
    let w_mm = (mb[2] - mb[0]) / 72.0 * 25.4;
    let h_mm = (mb[3] - mb[1]) / 72.0 * 25.4;
    assert!((w_mm - 95.6).abs() < 0.05, "{w_mm}");
    assert!((h_mm - (85.6 * 540.0 / 856.0 + 10.0)).abs() < 0.05, "{h_mm}");
    // the JPEG goes in byte for byte
    assert_eq!(pdfout::embedded_jpeg(&pdf, None).unwrap(), jpeg);
    assert!(!String::from_utf8_lossy(&pdf).contains("/Info"));

    let locked = pdfout::lock(&pdf, "열려라 참깨", &rng(1)).unwrap();
    assert!(String::from_utf8_lossy(&locked).contains("/AESV3"));
    assert!(pdfout::open(&locked, None).is_err());
    assert_eq!(pdfout::open(&locked, Some("열려라 참깨x")).err().as_deref(), Some("wrong-password"));
    assert!(pdfout::open(&locked, Some("")).is_err());
    assert_eq!(pdfout::embedded_jpeg(&locked, Some("열려라 참깨")).unwrap(), jpeg);
    // fresh randomness, a different file; the same randomness, the same file
    assert_ne!(pdfout::lock(&pdf, "열려라 참깨", &rng(2)).unwrap(), locked);
    assert_eq!(pdfout::lock(&pdf, "열려라 참깨", &rng(1)).unwrap(), locked);
    assert!(pdfout::lock(&pdf, "", &rng(1)).is_err());
    assert!(pdfout::lock(&pdf, "pw", &rng(1)[..pdfout::SEED_BYTES - 1]).is_err());

    // the check before download
    let (w, h) = (856, 540);
    let good = page(w, h, &[(480, 224, 208, 48, 0)]);
    let g = maskcheck::Gray::new(w, h, &good).unwrap();
    let boxes = [maskcheck::Rect::new(480, 224, 208, 48)];
    let v = pdfout::check(&locked, Some("열려라 참깨"), &g, &boxes);
    assert!(v.iter().all(|c| c.ok), "{v:?}");
    let ids: Vec<&str> = v.iter().map(|c| c.id).collect();
    assert_eq!(
        ids,
        ["lock", "pdf-open", "pdf-pages", "pdf-text", "pdf-info", "pdf-image", "format", "metadata", "gps", "thumbnail", "trailer", "box"]
    );
    let v = pdfout::check(&pdf, None, &g, &boxes);
    assert!(v.iter().all(|c| c.ok), "{v:?}");
    // asked for a lock, got a plain file: blocked
    let v = pdfout::check(&pdf, Some("pw"), &g, &boxes);
    assert!(!v[0].ok);
    // a PDF with text on it is not a copy this page made
    let text = std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/pdf/trap-black-box.pdf")).unwrap();
    let v = pdfout::check(&text, None, &g, &boxes);
    assert!(v.iter().any(|c| c.id == "pdf-text" && !c.ok), "{v:?}");

    // through run
    let hex: String = rng(3).iter().map(|b| format!("{b:02x}")).collect();
    let o = run("pdf", &jpeg, format!(r#"{{"width_mm":85.6,"margin_mm":5,"password":"pw","rng":"{hex}"}}"#).as_bytes());
    assert_eq!(o.meta, format!(r#"{{"bytes":{},"locked":true}}"#, o.data.len()));
    let e = run("embedded", &o.data, br#"{"password":"pw"}"#);
    assert_eq!(e.data, jpeg);
    let mut input = o.data.clone();
    input.extend_from_slice(&good);
    let m = meta(
        "check",
        &input,
        &format!(r#"{{"file_len":{},"kind":"pdf","password":"pw","w":856,"h":540,"boxes":[[480,224,208,48]]}}"#, o.data.len()),
    );
    assert!(m.starts_with("{\"ok\":true,"), "{m}");
    // a password but not enough randomness: refused, not a weak lock
    assert!(run("pdf", &jpeg, br#"{"password":"pw","rng":"00"}"#).meta.contains("\"error\":\"pdf\""));
    // a passport page: 125 mm wide
    let o = run("pdf", &jpeg, br#"{"width_mm":125,"margin_mm":0}"#);
    let mb = pdfout::open(&o.data, None).unwrap().page_info(0).media_box;
    assert!(((mb[2] - mb[0]) / 72.0 * 25.4 - 125.0).abs() < 0.05);
}

#[test]
fn pdf_check_needs_and_tiles() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/pdf");
    // a scanned page: the JPEG comes back for the browser to decode
    let pdf = std::fs::read(dir.join("trap-box-over-scan.pdf")).unwrap();
    let o = run("pdfneeds", &pdf, b"{}");
    assert!(o.meta.starts_with("{\"needs\":["), "{}", o.meta);
    // pdfcheck with no tiles still reports, places and counts only
    let mut input = pdf.clone();
    let m = meta("pdfcheck", &input, &format!(r#"{{"pdf_len":{},"tiles":[]}}"#, pdf.len()));
    assert!(m.contains("\"kind\":\"image-under-cover\""), "{m}");
    // a tile past the input is an error
    input.extend_from_slice(&[0; 10]);
    let e = run("pdfcheck", &input, format!(r#"{{"pdf_len":{},"tiles":[{{"id":1,"w":100,"h":100}}]}}"#, pdf.len()).as_bytes());
    assert!(e.meta.contains("tile past the input"), "{}", e.meta);
    // a locked PDF is named, not misread
    let jpeg = photo_file("ok-opaque.jpg");
    let locked = pdfout::lock(&pdfout::make(&jpeg, 85.6, 5.0).unwrap(), "pw", &rng(4)).unwrap();
    let e = run("pdfcheck", &locked, format!(r#"{{"pdf_len":{}}}"#, locked.len()).as_bytes());
    assert!(e.meta.contains("encrypted"), "{}", e.meta);
    // not a PDF
    let e = run("pdfcheck", b"hello", br#"{"pdf_len":5}"#);
    assert!(e.meta.contains("not-pdf"), "{}", e.meta);
}
