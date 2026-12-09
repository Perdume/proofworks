//! The recorded fixtures: inspect agrees with Pillow, every strip mode leaves the
//! image bytes identical, set_dpi writes what Pillow reads back.
mod common;
use common::*;
use jpegmeta::{
    Error, ExifMode, Format, Id, Kind, Notice, StripOptions, inspect, pixel_bytes, set_dpi, strip, strip_report,
    thumbnail,
};

const PRIVATE: [Kind; 6] = [Kind::Exif, Kind::Xmp, Kind::Iptc, Kind::Comment, Kind::Trailer, Kind::Mpf];

#[test]
fn inspect_matches_pillow() {
    let facts = facts();
    assert_eq!(facts.len(), 20);
    for f in &facts {
        let i = inspect(&f.data).unwrap_or_else(|e| panic!("{}: {e}", f.name));
        assert_eq!(i.format.name(), f.format, "{}", f.name);
        if i.format.editable() {
            assert_eq!((i.width, i.height), (f.width, f.height), "{} size", f.name);
            // segments tile the file
            let mut at = 0;
            for s in &i.segments {
                assert_eq!(s.offset, at, "{} segment at {}", f.name, s.offset);
                at += s.len;
            }
            assert_eq!(at, f.data.len(), "{} segments cover the file", f.name);
        }
        assert_eq!(i.orientation, f.orientation, "{} orientation", f.name);
        match (i.dpi, f.dpi) {
            (None, None) => {}
            (Some(d), Some((x, y))) => {
                assert!((d.x - x).abs() < 1e-3 && (d.y - y).abs() < 1e-3, "{} dpi {d:?} vs Pillow {x} {y}", f.name)
            }
            (a, b) => panic!("{} dpi {a:?} vs Pillow {b:?}", f.name),
        }
        assert_eq!(i.has_gps, f.expect_gps, "{} gps", f.name);
        if f.exif_gps {
            assert!(i.has_gps, "{}: Pillow sees a GPS IFD", f.name);
        }
        match (i.gps, f.pos) {
            (None, None) => {}
            (Some(g), Some((lat, lon))) => {
                assert!((g.lat - lat).abs() < 1e-6 && (g.lon - lon).abs() < 1e-6, "{} position", f.name)
            }
            (a, b) => panic!("{} position {a:?} vs Pillow {b:?}", f.name),
        }
        assert_eq!(i.taken.map(|t| t.iso()), f.taken, "{} taken", f.name);
        assert_eq!(i.taken.map(|t| t.tag.name().to_string()), f.taken_tag, "{} taken tag", f.name);
        assert_eq!(i.taken.and_then(|t| t.subsec_ms), f.subsec_ms, "{} subsec", f.name);
        assert_eq!(i.make, f.make, "{} make", f.name);
        assert_eq!(i.model, f.model, "{} model", f.name);
        assert!(i.to_json().starts_with("{\"format\":"), "{}", f.name);
    }
    println!(
        "fixtures: inspect agrees with Pillow on {} files (format, size, orientation, DPI, GPS, position, capture time, camera; HEIC by construction)",
        facts.len()
    );
}

#[test]
fn prefix_reads_what_is_there() {
    // every prefix of every fixture: no error from a cut, segments tile the prefix, and once
    // the EXIF block is whole the capture time, camera, orientation and position are all there
    let mut n = 0;
    let mut whole = 0;
    for f in facts() {
        let full = inspect(&f.data).unwrap();
        if !full.format.editable() {
            continue;
        }
        let exif_end = full.segments.iter().filter(|s| s.kind == Kind::Exif).map(|s| s.offset + s.len).next();
        for cut in 0..=f.data.len() {
            let d = &f.data[..cut];
            let Ok(i) = jpegmeta::inspect_prefix(d) else {
                assert!(
                    jpegmeta::detect(d).is_none(),
                    "{} cut at {cut}: prefix read failed on a recognised file",
                    f.name
                );
                continue;
            };
            n += 1;
            assert_eq!(i.segments.iter().map(|s| s.len).sum::<usize>(), cut, "{} cut at {cut}: segments tile", f.name);
            if exif_end.is_some_and(|e| cut >= e) || cut == f.data.len() {
                assert_eq!(
                    (i.taken, &i.make, &i.model, i.orientation, i.gps),
                    (full.taken, &full.make, &full.model, full.orientation, full.gps),
                    "{} cut at {cut}",
                    f.name
                );
                whole += 1;
            }
        }
    }
    // HEIC and AVIF: the EXIF item is found as long as its bytes are there
    for name in ["iphone.heic", "samsung-idat.heic", "tiny.avif"] {
        let f = facts().into_iter().find(|f| f.name == name).unwrap();
        let full = inspect(&f.data).unwrap();
        for cut in 0..=f.data.len() {
            if let Ok(i) = jpegmeta::inspect_prefix(&f.data[..cut]) {
                assert!(i.taken.is_none() || i.taken == full.taken, "{name} cut at {cut}");
            }
        }
        assert_eq!(jpegmeta::inspect_prefix(&f.data).unwrap().taken, full.taken);
    }
    println!(
        "fixtures: {n} prefixes read without an error; {whole} that hold the whole EXIF give the same capture time, camera, orientation and position"
    );
}

fn modes() -> Vec<(&'static str, StripOptions)> {
    vec![
        ("default", StripOptions::default()),
        ("location", StripOptions::location_only()),
        ("orientation", StripOptions { exif: ExifMode::OrientationOnly, ..StripOptions::default() }),
        ("all", StripOptions { icc: true, ..StripOptions::default() }),
        ("keeptrailer", StripOptions { trailer: false, ..StripOptions::default() }),
        ("none", StripOptions::none()),
    ]
}

#[test]
fn strip_keeps_image_bytes() {
    let mut outputs = 0;
    for f in editable() {
        let before = inspect(&f.data).unwrap();
        let px = pixel_bytes(&f.data).unwrap();
        let ext = f.name.rsplit('.').next().unwrap();
        let stem = f.name.rsplit_once('.').unwrap().0;
        for (mode, o) in modes() {
            let r = strip_report(&f.data, &o).unwrap_or_else(|e| panic!("{} {mode}: {e}", f.name));
            let out = &r.data;
            let after = inspect(out).unwrap_or_else(|e| panic!("{} {mode}: output unreadable: {e}", f.name));
            let ctx = format!("{} {mode}", f.name);
            assert_eq!(pixel_bytes(out).unwrap(), px, "{ctx}: image bytes changed");
            match before.format {
                Format::Jpeg => {
                    let interleaved = before
                        .segments
                        .iter()
                        .skip_while(|s| s.id != Id::Marker(0xDA))
                        .any(|s| s.kind == Kind::Comment);
                    if !interleaved || !o.comments {
                        assert_eq!(sos_to_eoi(out), sos_to_eoi(&f.data), "{ctx}: SOS..EOI changed");
                    }
                }
                Format::Png => assert_eq!(idat(out), idat(&f.data), "{ctx}: IDAT changed"),
                _ => {}
            }
            assert_eq!(
                (after.width, after.height, after.format),
                (before.width, before.height, before.format),
                "{ctx}"
            );
            assert!(out.len() <= f.data.len(), "{ctx}: output grew");
            assert_eq!(strip(out, &o).unwrap(), *out, "{ctx}: second strip changed the output");
            if mode != "none" && mode != "keeptrailer" {
                assert!(!after.has_gps, "{ctx}: location left");
                assert!(!r.notices.contains(&Notice::GpsRemains), "{ctx}");
            }
            match mode {
                "default" | "all" => {
                    for k in PRIVATE {
                        assert!(!after.has(k), "{ctx}: {k:?} left");
                    }
                    assert_eq!(after.orientation, None, "{ctx}");
                    let icc = |i: &jpegmeta::Info, d: &[u8]| -> Vec<u8> {
                        i.segments
                            .iter()
                            .filter(|s| s.kind == Kind::Icc)
                            .flat_map(|s| d[s.offset..s.offset + s.len].to_vec())
                            .collect()
                    };
                    if mode == "default" {
                        assert_eq!(icc(&after, out), icc(&before, &f.data), "{ctx}: ICC must stay byte for byte");
                    } else {
                        assert!(!after.has(Kind::Icc), "{ctx}");
                    }
                    if matches!(before.orientation, Some(x) if x != 1) {
                        assert!(r.notices.contains(&Notice::OrientationDropped(before.orientation.unwrap())), "{ctx}");
                    }
                }
                "location" => {
                    assert_eq!(after.orientation, before.orientation, "{ctx}: orientation must stay");
                    assert_eq!(after.has_thumbnail, before.has_thumbnail, "{ctx}: thumbnail must stay");
                    assert_eq!(after.dpi.map(|d| d.x), before.dpi.map(|d| d.x), "{ctx}: resolution must stay");
                    assert_eq!(after.gps, None, "{ctx}");
                }
                "orientation" => {
                    let want = before.orientation.filter(|&x| x != 1);
                    assert_eq!(after.orientation, want, "{ctx}");
                    assert!(after.bytes_of(Kind::Exif) <= 6 + 26 + 12, "{ctx}: EXIF should be the 26-byte block");
                }
                "keeptrailer" => {
                    assert_eq!(after.bytes_of(Kind::Trailer), before.bytes_of(Kind::Trailer), "{ctx}");
                }
                "none" => assert_eq!(out, &f.data, "{ctx}: removing nothing must copy the file"),
                _ => {}
            }
            dump(&format!("{stem}.{mode}.{ext}"), out);
            outputs += 1;
        }
    }
    println!(
        "fixtures: {outputs} stripped outputs, image bytes identical (JPEG SOS..EOI, PNG IDAT, WebP bitstream), no location left"
    );
}

#[test]
fn location_only_zeroes_gps_in_place() {
    let f = facts().into_iter().find(|f| f.name == "phone-samsung.jpg").unwrap();
    let out = strip(&f.data, &StripOptions::location_only()).unwrap();
    let a = inspect(&f.data).unwrap();
    let b = inspect(&out).unwrap();
    // EXIF keeps its size (edited in place) and its camera, thumbnail and maker note
    assert_eq!(a.bytes_of(Kind::Exif), b.bytes_of(Kind::Exif));
    assert!(out.windows(7).any(|w| w == b"samsung"));
    assert!(out.windows(40).any(|w| w == (0u8..40).collect::<Vec<_>>().as_slice()), "maker note");
    assert!(b.has_thumbnail);
    // the latitude rationals 37/1 33/1 are gone from the file
    let mut lat = Vec::new();
    for x in [37u32, 1, 33, 1] {
        lat.extend_from_slice(&x.to_le_bytes());
    }
    assert!(f.data.windows(16).any(|w| w == lat.as_slice()));
    assert!(!out.windows(16).any(|w| w == lat.as_slice()), "GPS values must be overwritten, not just unlinked");
    println!("fixtures: GPS IFD unlinked and zeroed in place, camera, maker note and thumbnail kept");
}

#[test]
fn mpf_index_follows_a_kept_trailer() {
    let f = facts().into_iter().find(|f| f.name == "phone-iphone.jpg").unwrap();
    // put a comment after the MPF segment so that removing it moves the secondary image
    let i = inspect(&f.data).unwrap();
    let dqt = i.segments.iter().find(|s| s.id == Id::Marker(0xDB)).unwrap().offset;
    let mut d = f.data[..dqt].to_vec();
    d.extend_from_slice(&[0xFF, 0xFE, 0, 12]);
    d.extend_from_slice(b"0123456789");
    d.extend_from_slice(&f.data[dqt..]);
    let o = StripOptions { trailer: false, ..StripOptions::default() };
    let out = strip(&d, &o).unwrap();
    // follow the MPF index of the output to the secondary image
    let oi = inspect(&out).unwrap();
    let mpf = oi.segments.iter().find(|s| s.kind == Kind::Mpf).expect("MPF kept with the trailer");
    let tiff = mpf.offset + 4 + 4;
    // the MP Entry tag (0xB002) of the MP index points at 16-byte entries; entry 2's offset field is at +16+8
    let ifd = tiff + u32::from_be_bytes(out[tiff + 4..tiff + 8].try_into().unwrap()) as usize;
    let n = u16::from_be_bytes([out[ifd], out[ifd + 1]]) as usize;
    let mut entries_at = None;
    for k in 0..n {
        let e = ifd + 2 + 12 * k;
        if out[e..e + 2] == [0xB0, 0x02] {
            entries_at = Some(tiff + u32::from_be_bytes(out[e + 8..e + 12].try_into().unwrap()) as usize);
        }
    }
    let at = entries_at.unwrap() + 16 + 8;
    let off = u32::from_be_bytes(out[at..at + 4].try_into().unwrap()) as usize;
    let trailer = oi.segments.iter().find(|s| s.kind == Kind::Trailer).unwrap();
    assert_eq!(tiff + off, trailer.offset, "MPF offset points at the secondary image");
    assert_eq!(&out[tiff + off..tiff + off + 3], &[0xFF, 0xD8, 0xFF]);
    dump("phone-iphone.mpfmoved.jpg", &out);
    println!("fixtures: MPF index rewritten so the kept secondary image is still found");
}

#[test]
fn dpi_written_and_read_back() {
    let mut n = 0;
    for f in editable() {
        let r = set_dpi(&f.data, 300);
        let ext = f.name.rsplit('.').next().unwrap();
        let stem = f.name.rsplit_once('.').unwrap().0;
        if ext == "webp" {
            assert_eq!(r, Err(Error::Unsupported(Format::WebP)));
            continue;
        }
        let out = r.unwrap();
        let i = inspect(&out).unwrap();
        let d = i.dpi.unwrap();
        assert!((d.x - 300.0).abs() < 0.001 && (d.y - 300.0).abs() < 0.001, "{} {d:?}", f.name);
        assert_eq!(pixel_bytes(&out).unwrap(), pixel_bytes(&f.data).unwrap(), "{}", f.name);
        assert_eq!(set_dpi(&out, 300).unwrap(), out, "{}: idempotent", f.name);
        assert!(out.len() <= f.data.len() + 21, "{}", f.name);
        // EXIF resolution agrees: read it with the JFIF segment taken out
        if ext == "jpg" && inspect(&f.data).unwrap().dpi.is_some_and(|d| d.source == jpegmeta::DpiSource::Exif) {
            let mut no_jfif = Vec::new();
            for s in &i.segments {
                if s.kind != Kind::Density {
                    no_jfif.extend_from_slice(&out[s.offset..s.offset + s.len]);
                }
            }
            let e = inspect(&no_jfif).unwrap().dpi.unwrap();
            assert_eq!((e.x, e.y, e.source), (300.0, 300.0, jpegmeta::DpiSource::Exif), "{}", f.name);
        }
        dump(&format!("{stem}.dpi300.{ext}"), &out);
        n += 1;
    }
    assert_eq!(set_dpi(&facts()[0].data, 0), Err(Error::BadDpi));
    println!("fixtures: DPI 300 written to {n} JPEG/PNG files and read back, image bytes identical");
}

#[test]
fn heic_and_avif_are_recognised_not_edited() {
    for f in facts().into_iter().filter(|f| f.format == "heic" || f.format == "avif") {
        let i = inspect(&f.data).unwrap();
        assert!(!i.format.editable());
        assert_eq!(strip(&f.data, &StripOptions::default()), Err(Error::Unsupported(i.format)));
        assert_eq!(set_dpi(&f.data, 300), Err(Error::Unsupported(i.format)));
    }
    assert_eq!(inspect(b"GIF89a\x10\x00\x20\x00").unwrap().format, Format::Gif);
    assert_eq!(inspect(b"hello").unwrap_err(), Error::UnknownFormat);
}

fn png_chunk(ty: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut c = (data.len() as u32).to_be_bytes().to_vec();
    c.extend_from_slice(ty);
    c.extend_from_slice(data);
    let crc = jpegmeta::crc32::crc32(&c[4..]);
    c.extend_from_slice(&crc.to_be_bytes());
    c
}

#[test]
fn thumbnail_byte_range() {
    let facts = facts();
    let mut found = Vec::new();
    for f in &facts {
        let i = inspect(&f.data).unwrap();
        let Some(r) = thumbnail(&f.data) else {
            // only HEIC / AVIF (separate thumbnail items) may say "has one" without a range
            assert!(!i.has_thumbnail || !i.format.editable(), "{}: has_thumbnail but no range", f.name);
            continue;
        };
        assert!(i.has_thumbnail, "{}", f.name);
        let t = &f.data[r.clone()];
        assert_eq!((&t[..2], &t[t.len() - 2..]), (&[0xFF, 0xD8][..], &[0xFF, 0xD9][..]), "{}: a whole JPEG", f.name);
        let ti = inspect(t).unwrap();
        assert_eq!((ti.format, ti.width, ti.height), (Format::Jpeg, 16, 12), "{}", f.name);
        // the range is inside the first EXIF segment
        let s = i.segments.iter().find(|s| s.kind == Kind::Exif).unwrap();
        assert!(s.offset < r.start && r.end <= s.offset + s.len, "{}", f.name);
        // EXIF removed: no thumbnail; GPS removed in place: the same bytes at the same place
        assert_eq!(thumbnail(&strip(&f.data, &StripOptions::default()).unwrap()), None, "{}", f.name);
        let loc = strip(&f.data, &StripOptions::location_only()).unwrap();
        let r2 = thumbnail(&loc).unwrap();
        assert_eq!(&loc[r2], t, "{}: location-only keeps the thumbnail", f.name);
        found.push((f, r));
    }
    assert_eq!(found.len(), 1, "phone-samsung.jpg is the fixture with an IFD1 thumbnail");
    let (f, r0) = (found[0].0, found[0].1.clone());
    assert_eq!(f.name, "phone-samsung.jpg");
    let thumb = &f.data[r0.clone()];
    // the same TIFF block in a PNG eXIf chunk (bare and with the JPEG "Exif\0\0" prefix) and in a WebP EXIF chunk
    let i = inspect(&f.data).unwrap();
    let s = i.segments.iter().find(|s| s.kind == Kind::Exif).unwrap();
    let tiff = &f.data[s.offset + 4 + 6..s.offset + s.len];
    let png = facts.iter().find(|f| f.name == "palette-trns.png").unwrap();
    for prefix in [&b""[..], b"Exif\0\0"] {
        let mut body = prefix.to_vec();
        body.extend_from_slice(tiff);
        let mut d = png.data[..33].to_vec(); // signature + IHDR
        d.extend(png_chunk(b"eXIf", &body));
        d.extend_from_slice(&png.data[33..]);
        let r = thumbnail(&d).expect("PNG eXIf thumbnail");
        assert_eq!(&d[r], thumb);
    }
    let webp = facts.iter().find(|f| f.name == "simple.webp").unwrap();
    let mut d = webp.data.clone();
    d.extend_from_slice(b"EXIF");
    d.extend_from_slice(&(tiff.len() as u32).to_le_bytes());
    d.extend_from_slice(tiff);
    if tiff.len() % 2 == 1 {
        d.push(0);
    }
    let riff = (d.len() - 8) as u32;
    d[4..8].copy_from_slice(&riff.to_le_bytes());
    let r = thumbnail(&d).expect("WebP EXIF thumbnail");
    assert_eq!(&d[r], thumb);
    // a pointer that misses the SOI, and a length past the block
    let mut bad = f.data.clone();
    bad[r0.start] = 0;
    assert_eq!(thumbnail(&bad), None);
    let mut cut = f.data.clone();
    cut.truncate(r0.start + thumb.len() / 2);
    assert!(thumbnail(&cut).is_none(), "a cut file does not inspect");
    println!(
        "fixtures: EXIF thumbnail byte range found in JPEG APP1, PNG eXIf (2 ways) and WebP EXIF, gone after strip, kept by location-only"
    );
}
