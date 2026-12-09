//! The operations behind the CLI and the page: JPEG pass-through byte for
//! byte, metadata gone, the PNG writer, errors, and no panic on damaged input.
use std::path::PathBuf;
use std::process::Command;

fn fx(name: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/img2pdf/tests/fixtures")
        .join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

const JPEGS: [&str; 8] = [
    "phone-samsung.jpg",
    "phone-iphone.jpg",
    "restart-xmpgps.jpg",
    "motion-photo.jpg",
    "cmyk-adobe-iptc.jpg",
    "progressive.jpg",
    "plain-grey.jpg",
    "orient-6.jpg",
];

fn build_one(d: &[u8], extra: &str) -> img2pdf::Output {
    let opts = format!("{{\"images\":[{{\"len\":{}{extra}}}]}}", d.len());
    img2pdf::run("build", d, opts.as_bytes())
}

/// The bytes between `stream\n` and `\nendstream` of the first image XObject.
fn image_stream(pdf: &[u8]) -> &[u8] {
    let at = pdf
        .windows(15)
        .position(|w| w == b"/Subtype /Image")
        .unwrap();
    let s = at + pdf[at..].windows(7).position(|w| w == b"stream\n").unwrap() + 7;
    let e = s + pdf[s..]
        .windows(10)
        .position(|w| w == b"\nendstream")
        .unwrap();
    &pdf[s..e]
}

#[test]
fn jpeg_goes_in_byte_for_byte_without_metadata() {
    for name in JPEGS {
        let d = fx(name);
        let out = build_one(&d, "");
        assert!(!out.meta.contains("error"), "{name}: {}", out.meta);
        let stream = image_stream(&out.data);
        let stripped = jpegmeta::strip(&d, &jpegmeta::StripOptions::default()).unwrap();
        assert_eq!(
            stream,
            &stripped[..],
            "{name}: the stream is the stripped file"
        );
        assert_eq!(
            jpegmeta::pixel_bytes(stream).unwrap(),
            jpegmeta::pixel_bytes(&d).unwrap(),
            "{name}: picture segments unchanged"
        );
        let info = jpegmeta::inspect(stream).unwrap();
        assert!(
            !info.has_gps && !info.has(jpegmeta::Kind::Exif) && !info.has(jpegmeta::Kind::Xmp),
            "{name}"
        );
        assert!(
            !info.has(jpegmeta::Kind::Trailer) && !info.has(jpegmeta::Kind::Comment),
            "{name}"
        );
        let had_gps = jpegmeta::inspect(&d).unwrap().has_gps;
        assert_eq!(
            out.meta.contains("\"gps_removed\":true"),
            had_gps,
            "{name}: {}",
            out.meta
        );
        assert!(
            !out.data.windows(6).any(|w| w == b"Exif\0\0"),
            "{name}: EXIF in the PDF"
        );
    }
}

#[test]
fn png_contributes_only_pixel_data() {
    let d = fx("meta.png");
    let out = build_one(&d, "");
    assert!(
        out.meta.contains("\"gps_removed\":true") && out.meta.contains("\"orientation\":8"),
        "{}",
        out.meta
    );
    for needle in [&b"eXIf"[..], b"iTXt", b"tEXt", b"zTXt", b"tIME", b"iCCP"] {
        assert!(
            !out.data.windows(4).any(|w| w == needle),
            "{:?} in the PDF",
            std::str::from_utf8(needle)
        );
    }
}

#[test]
fn turns_follow_exif() {
    // orient-6.jpg is stored 40x60 and shown 60x40: a landscape page; one more
    // quarter turn shows it 40x60 again (orientation 6 then 90° = 3 ... = 180° of stored)
    let has = |pdf: &[u8], s: &str| pdf.windows(s.len()).any(|w| w == s.as_bytes());
    let d = fx("orient-6.jpg");
    let a = build_one(&d, ",\"turns\":0");
    let b = build_one(&d, ",\"turns\":1");
    let c = build_one(&d, ",\"turns\":1,\"exif\":false");
    assert!(
        a.meta.contains("\"orientation\":6") && has(&a.data, "/MediaBox [0 0 841.89 595.276]"),
        "{}",
        a.meta
    );
    assert!(
        b.meta.contains("\"orientation\":3") && has(&b.data, "/MediaBox [0 0 595.276 841.89]"),
        "{}",
        b.meta
    );
    assert!(
        c.meta.contains("\"orientation\":6") && has(&c.data, "/MediaBox [0 0 841.89 595.276]"),
        "{}",
        c.meta
    );
}

/// Undo the PNG filters of 8-bit rows (`ch` bytes per pixel).
fn unfilter(data: &[u8], w: usize, h: usize, ch: usize) -> Vec<u8> {
    let stride = w * ch;
    let mut out = vec![0u8; stride * h];
    for y in 0..h {
        let f = data[y * (stride + 1)];
        let row = &data[y * (stride + 1) + 1..(y + 1) * (stride + 1)];
        for x in 0..stride {
            let a = if x >= ch { out[y * stride + x - ch] } else { 0 };
            let b = if y > 0 { out[(y - 1) * stride + x] } else { 0 };
            let c = if x >= ch && y > 0 {
                out[(y - 1) * stride + x - ch]
            } else {
                0
            };
            let p = match f {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((a as u16 + b as u16) / 2) as u8,
                4 => {
                    let p = a as i16 + b as i16 - c as i16;
                    let (pa, pb, pc) = (
                        (p - a as i16).abs(),
                        (p - b as i16).abs(),
                        (p - c as i16).abs(),
                    );
                    if pa <= pb && pa <= pc {
                        a
                    } else if pb <= pc {
                        b
                    } else {
                        c
                    }
                }
                _ => panic!("filter {f}"),
            };
            out[y * stride + x] = row[x].wrapping_add(p);
        }
    }
    out
}

fn decode_png(p: &[u8]) -> (usize, usize, u8, Vec<u8>) {
    assert!(p.starts_with(b"\x89PNG\r\n\x1a\n"));
    let mut i = 8;
    let (mut w, mut h, mut ct) = (0, 0, 0);
    let mut z = Vec::new();
    while i < p.len() {
        let n = u32::from_be_bytes(p[i..i + 4].try_into().unwrap()) as usize;
        let ty = &p[i + 4..i + 8];
        let body = &p[i + 8..i + 8 + n];
        let crc = u32::from_be_bytes(p[i + 8 + n..i + 12 + n].try_into().unwrap());
        assert_eq!(crc, zipkit::crc32::crc32(&p[i + 4..i + 8 + n]), "chunk CRC");
        match ty {
            b"IHDR" => {
                w = u32::from_be_bytes(body[0..4].try_into().unwrap()) as usize;
                h = u32::from_be_bytes(body[4..8].try_into().unwrap()) as usize;
                assert_eq!(body[8], 8);
                ct = body[9];
            }
            b"IDAT" => z.extend_from_slice(body),
            _ => {}
        }
        i += 12 + n;
    }
    let raw = zipkit::inflate::inflate(&z[2..z.len() - 4], 1 << 28).unwrap();
    let ch = if ct == 0 { 1 } else { 3 };
    (w, h, ct, unfilter(&raw, w, h, ch))
}

#[test]
fn png_writer_flattens_on_white() {
    let mut seed = 0x2545F491u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    for (w, h, gray) in [(1, 1, false), (7, 5, false), (33, 17, true), (64, 3, false)] {
        let mut rgba = Vec::new();
        for _ in 0..w * h {
            let v = rnd();
            let (r, g, b) = if gray {
                (v as u8, v as u8, v as u8)
            } else {
                (v as u8, (v >> 8) as u8, (v >> 16) as u8)
            };
            let a = if v % 3 == 0 { 255 } else { (v >> 24) as u8 };
            rgba.extend_from_slice(&[r, g, b, a]);
        }
        let out = img2pdf::run(
            "png",
            &rgba,
            format!("{{\"width\":{w},\"height\":{h}}}").as_bytes(),
        );
        assert!(
            out.meta.contains(if gray { "gray" } else { "rgb" }),
            "{}",
            out.meta
        );
        let (pw, ph, ct, px) = decode_png(&out.data);
        assert_eq!((pw, ph, ct), (w, h, if gray { 0 } else { 2 }));
        let ch = if gray { 1 } else { 3 };
        for (i, p) in rgba.chunks_exact(4).enumerate() {
            for c in 0..ch {
                let a = p[3] as u32;
                let want = ((p[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8;
                assert_eq!(px[i * ch + c], want, "{w}x{h} pixel {i} channel {c}");
            }
        }
        // and the engine takes it as it is
        let i = img2pdf::inspect(&out.data);
        assert!(i.direct, "{i:?}");
    }
    let bad = img2pdf::run("png", &[0; 12], b"{\"width\":2,\"height\":2}");
    assert!(bad.meta.contains("error") && bad.data.is_empty());
}

#[test]
fn errors_are_metadata() {
    let d = fx("orient-1.jpg");
    for (input, opts) in [
        (&d[..], "{\"images\":[{\"len\":5}]}".to_string()),
        (&d[..], "{\"images\":[]}".to_string()),
        (
            &d[..],
            format!("{{\"paper\":\"a3\",\"images\":[{{\"len\":{}}}]}}", d.len()),
        ),
        (
            &d[..],
            format!("{{\"margin_mm\":-1,\"images\":[{{\"len\":{}}}]}}", d.len()),
        ),
        (
            &d[..],
            format!("{{\"images\":[{{\"len\":{},\"turns\":1.5}}]}}", d.len()),
        ),
        (&d[..], "{".to_string()),
        (
            &b"not a picture"[..],
            "{\"images\":[{\"len\":13}]}".to_string(),
        ),
    ] {
        let o = img2pdf::run("build", input, opts.as_bytes());
        assert!(
            o.meta.starts_with("{\"error\":") && o.data.is_empty(),
            "{opts}: {}",
            o.meta
        );
    }
    assert!(img2pdf::run("nope", b"", b"{}").meta.contains("\"op\""));
    let two = [fx("orient-1.jpg"), fx("lossy.webp")].concat();
    let o = img2pdf::run(
        "build",
        &two,
        format!(
            "{{\"images\":[{{\"len\":{}}},{{\"len\":{}}}]}}",
            fx("orient-1.jpg").len(),
            fx("lossy.webp").len()
        )
        .as_bytes(),
    );
    assert!(
        o.meta.contains("\"format\"") && o.meta.contains("picture 2"),
        "{}",
        o.meta
    );
}

#[test]
fn damaged_input_never_panics() {
    let mut seed = 0x9E3779B9u32;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed
    };
    let names = [
        "phone-samsung.jpg",
        "phone-iphone.jpg",
        "progressive.jpg",
        "cmyk-adobe-iptc.jpg",
        "meta.png",
        "rgb.png",
        "gray16.png",
        "palette-trns.png",
        "lossy.webp",
        "header-only.heic",
    ];
    let mut tried = 0;
    for name in names {
        let d = fx(name);
        for cut in (0..d.len()).step_by(7) {
            let _ = img2pdf::inspect(&d[..cut]);
            let _ = build_one(&d[..cut], "");
            tried += 1;
        }
        for _ in 0..300 {
            let mut m = d.clone();
            for _ in 0..1 + rnd() % 4 {
                let at = rnd() as usize % m.len();
                m[at] = rnd() as u8;
            }
            let _ = img2pdf::inspect(&m);
            let _ = build_one(&m, ",\"turns\":3");
            tried += 1;
        }
    }
    assert!(tried > 3000);
}

#[test]
fn cli() {
    let exe = env!("CARGO_BIN_EXE_img2pdf");
    let dir = std::env::temp_dir().join(format!("img2pdf-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = |n: &str| {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/img2pdf/tests/fixtures")
            .join(n)
    };
    let out = dir.join("a.pdf");
    let r = Command::new(exe)
        .args([f("phone-samsung.jpg").as_os_str(), f("rgb.png").as_os_str()])
        .args([
            "--paper", "letter", "--margin", "10", "--turn", "2=1", "--json", "-o",
        ])
        .arg(&out)
        .output()
        .unwrap();
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let meta = String::from_utf8(r.stdout).unwrap();
    assert!(
        meta.contains("\"gps_removed\":true") && meta.contains("\"orientation\":6"),
        "{meta}"
    );
    assert!(
        meta.starts_with("{\"input\":[")
            && meta.contains("\"ok\":true,\"findings\":[{\"rule\":\"img2pdf/location-removed\""),
        "{meta}"
    );
    let pdf = std::fs::read(&out).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7") && pdf.ends_with(b"%%EOF\n"));
    // the golden case, through the CLI, is the same file
    let golden = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/img2pdf/tests/expected/cover.pdf");
    let r = Command::new(exe)
        .args([f("orient-6.jpg"), f("rgb.png")])
        .args([
            "--fit", "cover", "--orient", "portrait", "--margin", "10", "-o",
        ])
        .arg(dir.join("cover.pdf"))
        .output()
        .unwrap();
    assert!(r.status.success());
    assert_eq!(
        std::fs::read(dir.join("cover.pdf")).unwrap(),
        std::fs::read(golden).unwrap()
    );
    let r = Command::new(exe)
        .arg("inspect")
        .arg(f("shot-rgba.png"))
        .output()
        .unwrap();
    assert!(
        String::from_utf8(r.stdout)
            .unwrap()
            .contains("\"reason\":\"alpha\"")
    );
    let r = Command::new(exe)
        .arg(f("lossy.webp"))
        .arg("-o")
        .arg(dir.join("x.pdf"))
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(1), "a picture that cannot go in as it is");
    assert!(String::from_utf8_lossy(&r.stderr).contains("convert it to JPEG"));
    let r = Command::new(exe).arg(f("rgb.png")).output().unwrap();
    assert_eq!(r.status.code(), Some(2), "no -o");
    let r = Command::new(exe)
        .arg(f("rgb.png"))
        .args(["--no-such-option", "-o"])
        .arg(dir.join("z.pdf"))
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&r.stderr).contains("Try 'img2pdf --help'."));
    let r = Command::new(exe).arg("--version").output().unwrap();
    assert_eq!(
        String::from_utf8(r.stdout).unwrap(),
        format!("img2pdf {}\n", env!("CARGO_PKG_VERSION"))
    );
    let r = Command::new(exe)
        .arg(dir.join("missing.jpg"))
        .arg("-o")
        .arg(dir.join("m.pdf"))
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(2), "a file that cannot be read");
    let r = Command::new(exe)
        .arg(f("rgb.png"))
        .args(["--turn", "3=1", "-o"])
        .arg(dir.join("y.pdf"))
        .output()
        .unwrap();
    assert_eq!(r.status.code(), Some(2), "--turn past the last picture");
    let _ = std::fs::remove_dir_all(&dir);
}
