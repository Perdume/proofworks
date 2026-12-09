//! The engine against the fixtures and what pypdf and poppler read in them
//! (tests/data/expect.tsv and revisions.tsv, written by
//! research/pdfpages/make_fixtures.py), plus round trips through the writer,
//! the encryption hooks (a toy XOR hook, and real RC4 on pypdf's encrypted
//! file), the picture API and photos to PDF.
use pdfpages::*;
use std::path::PathBuf;

fn data() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data")
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(data().join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn open(name: &str) -> Doc {
    Doc::open(&read(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn fmt(v: f64) -> String {
    let s = format!("{:.3}", (v * 1000.0).round() / 1000.0);
    s.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn bx(b: &[f64; 4]) -> String {
    b.iter().map(|v| fmt(*v)).collect::<Vec<_>>().join(" ")
}

struct Row {
    file: String,
    page: usize,
    rotate: u16,
    media: String,
    crop: String,
}

fn expect() -> (Vec<Row>, Vec<(String, String)>) {
    let text = std::fs::read_to_string(data().join("expect.tsv")).unwrap();
    let mut rows = Vec::new();
    let mut refused = Vec::new();
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        if f[1] == "-" {
            refused.push((f[0].to_string(), f[2].to_string()));
        } else {
            rows.push(Row {
                file: f[0].into(),
                page: f[1].parse().unwrap(),
                rotate: f[2].parse().unwrap(),
                media: f[3].into(),
                crop: f[4].into(),
            });
        }
    }
    (rows, refused)
}

fn files(rows: &[Row]) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for r in rows {
        if v.last() != Some(&r.file) {
            v.push(r.file.clone());
        }
    }
    v
}

#[test]
fn pages_as_pypdf_reads_them() {
    let (rows, refused) = expect();
    for name in files(&rows) {
        let d = open(&name);
        let want: Vec<&Row> = rows.iter().filter(|r| r.file == name).collect();
        assert_eq!(d.page_count(), want.len(), "{name}");
        for r in want {
            let p = d.page_info(r.page - 1);
            assert_eq!(
                (p.rotate, bx(&p.media_box), bx(&p.crop_box)),
                (r.rotate, r.media.clone(), r.crop.clone()),
                "{name} page {}",
                r.page
            );
        }
        let recovered = name == "bad-offsets.pdf";
        assert_eq!(d.recovered(), recovered, "{name}");
    }
    for (name, why) in &refused {
        let e = Doc::open(&read(name)).unwrap_err();
        let want = match (name.as_str(), why.as_str()) {
            (_, "encrypted") => "encrypted",
            ("not-a-pdf.pdf", _) => "not-pdf",
            _ => "damaged",
        };
        assert_eq!(e.code(), want, "{name}");
    }
    println!(
        "fixtures: {} PDFs, {} pages: turn and boxes = pypdf; {} refused as pypdf/poppler refuse them",
        files(&rows).len(),
        rows.len(),
        refused.len()
    );
}

#[test]
fn revisions_as_pypdf_reads_them() {
    let text = std::fs::read_to_string(data().join("revisions.tsv")).unwrap();
    let mut n = 0;
    for l in text.lines() {
        let f: Vec<&str> = l.split('\t').collect();
        let (name, k, end, pages): (&str, usize, usize, usize) = (
            f[0],
            f[1].parse().unwrap(),
            f[2].parse().unwrap(),
            f[3].parse().unwrap(),
        );
        let b = read(name);
        let revs = revisions(&b);
        let r = revs[k - 1];
        assert_eq!(r.end, end, "{name} revision {k}");
        let d = Doc::open(&b[..r.end]).unwrap_or_else(|e| panic!("{name} revision {k}: {e}"));
        assert_eq!(d.page_count(), pages, "{name} revision {k}");
        n += 1;
    }
    // the kinds and the linearized file's single revision
    let kinds = |n: &str| {
        revisions(&read(n))
            .iter()
            .map(|r| r.xref_kind)
            .collect::<Vec<_>>()
    };
    assert_eq!(kinds("linearized.pdf"), [XrefKind::Table]);
    assert_eq!(kinds("incremental3-xs.pdf"), [XrefKind::Stream; 3]);
    assert_eq!(kinds("hybrid.pdf"), [XrefKind::Hybrid]);
    assert_eq!(
        kinds("pypdf-incremental.pdf"),
        [XrefKind::Table, XrefKind::Stream]
    );
    assert!(revisions(&read("bad-offsets.pdf")).len() <= 1);
    assert!(revisions(b"%PDF-1.4\nnothing").is_empty());
    println!(
        "revisions: {n} revisions of 7 files open with pypdf's page counts; linearized = 1 revision"
    );
}

fn infos(d: &Doc) -> Vec<PageInfo> {
    (0..d.page_count()).map(|i| d.page_info(i)).collect()
}

#[test]
fn merge_split_turn_round_trip() {
    let (rows, _) = expect();
    let names = files(&rows);
    let docs: Vec<Doc> = names.iter().map(|n| open(n)).collect();
    let mut picks = Vec::new();
    for (k, d) in docs.iter().enumerate() {
        for p in 0..d.page_count() {
            picks.push((k, p, 0));
        }
    }
    let merged = assemble(&docs, &picks).unwrap();
    let m = Doc::open(&merged).unwrap();
    assert!(!m.recovered());
    let all: Vec<PageInfo> = docs.iter().flat_map(infos).collect();
    assert_eq!(infos(&m), all);
    for (i, &(k, p, _)) in picks.iter().enumerate() {
        assert_eq!(
            m.page_contents(i).unwrap(),
            docs[k].page_contents(p).unwrap(),
            "page {i}"
        );
    }
    // split: every page alone
    let mut parts = 0;
    for (k, d) in docs.iter().enumerate() {
        for p in 0..d.page_count() {
            let one = Doc::open(&assemble(&docs, &[(k, p, 0)]).unwrap()).unwrap();
            assert_eq!(one.page_count(), 1);
            assert_eq!(one.page_info(0), d.page_info(p));
            parts += 1;
        }
    }
    // turns, reorder, duplicates
    let mixed = open("pypdf-mixed.pdf");
    let ds = [mixed];
    for t in [90, -90, 180, 270, 360, -450] {
        let picks: Vec<_> = (0..5).rev().map(|p| (0, p, t)).collect();
        let o = Doc::open(&assemble(&ds, &picks).unwrap()).unwrap();
        for (i, &(_, p, _)) in picks.iter().enumerate() {
            let want = (ds[0].page_info(p).rotate as i32 + t).rem_euclid(360) as u16;
            assert_eq!(o.page_info(i).rotate, want);
        }
    }
    let dup = Doc::open(&assemble(&ds, &[(0, 0, 0), (0, 0, 90), (0, 0, 0)]).unwrap()).unwrap();
    assert_eq!(dup.page_count(), 3);
    assert_eq!(dup.page_info(1).rotate, 90);
    // usage errors
    assert_eq!(assemble(&ds, &[]).unwrap_err().code(), "usage");
    assert_eq!(assemble(&ds, &[(0, 5, 0)]).unwrap_err().code(), "usage");
    assert_eq!(assemble(&ds, &[(1, 0, 0)]).unwrap_err().code(), "usage");
    assert_eq!(assemble(&ds, &[(0, 0, 45)]).unwrap_err().code(), "usage");
    println!(
        "assemble: {} pages merged and reread with the same boxes, turns and content; {parts} single-page splits; turns, reorder and duplicates",
        picks.len()
    );
}

#[test]
fn named_destinations_become_explicit() {
    let d = open("named-dests.pdf");
    let out = Doc::open(&assemble(&[d], &[(0, 2, 0), (0, 0, 0)]).unwrap()).unwrap();
    let page = |i: usize| out.page_ref(i).0;
    let mut seen = Vec::new();
    for i in 0..2 {
        let pd = out.page_dict(i);
        let Some(annots) = pd.get(b"Annots").map(|a| out.resolve(a)) else {
            continue;
        };
        for a in annots.as_array().unwrap() {
            let a = out.resolve(a);
            let a = a.as_dict().unwrap();
            let dest = a
                .get(b"Dest")
                .cloned()
                .or_else(|| out.resolve(a.get(b"A")?).as_dict()?.get(b"D").cloned());
            let to = dest
                .and_then(|d| out.resolve(&d).as_array()?.first()?.as_ref())
                .map(|r| (0..2).find(|&k| page(k) == r.0).unwrap());
            seen.push((i, to));
        }
    }
    assert_eq!(
        seen,
        [
            (0, Some(1)),
            (1, Some(0)),
            (1, Some(0)),
            (1, Some(0)),
            (1, None)
        ]
    );
}

#[test]
fn read_api() {
    let d = open("xref-stream.pdf");
    // inherited entries filled in
    let pd = d.page_dict(0);
    assert!(pd.contains_key(b"Resources") && pd.contains_key(b"MediaBox"));
    assert_eq!(d.resolve(pd.get(b"Rotate").unwrap()), Obj::Int(90));
    let res = d.resolve(pd.get(b"Resources").unwrap());
    let font = d.resolve(res.as_dict().unwrap().get(b"Font").unwrap());
    let f1 = d.resolve(font.as_dict().unwrap().get(b"F1").unwrap());
    assert_eq!(
        f1.as_dict().unwrap().get(b"BaseFont"),
        Some(&Obj::Name(b"Helvetica".to_vec()))
    );
    assert_eq!(
        d.page_contents(0).unwrap(),
        b"BT /F1 24 Tf 72 700 Td (XS page 1 inherits 90) Tj ET"
    );
    // a missing object and a reference loop resolve to null
    assert_eq!(d.resolve(&Obj::Ref(999, 0)), Obj::Null);
    // every filter of filters.pdf
    let f = open("filters.pdf");
    let want: [&[u8]; 5] = [
        b"BT /F1 20 Tf 72 700 Td (FILTERS ascii85 flate) Tj ET",
        b"BT /F1 20 Tf 72 650 Td (FILTERS lzw) Tj ET",
        b"BT /F1 20 Tf 72 600 Td (FILTERS hex) Tj ET",
        b"BT /F1 20 Tf 72 550 Td (FILTERS runlength aaaaaaaa) Tj ET",
        b"BT /F1 20 Tf 72 500 Td (FILTERS flate predictor) Tj ET",
    ];
    assert_eq!(f.stream_decoded(10).unwrap(), want[0]);
    assert_eq!(f.stream_decoded(11).unwrap(), want[1].repeat(3));
    assert_eq!(f.stream_decoded(12).unwrap(), want[2]);
    assert_eq!(f.stream_decoded(13).unwrap(), want[3]);
    assert!(f.stream_decoded(14).unwrap().starts_with(want[4]));
    assert_eq!(
        f.stream_decoded(15).unwrap(),
        b"BT /F1 20 Tf 72 700 Td (FILTERS early change zero) Tj ET ".repeat(40)
    );
    let c = f.page_contents(0).unwrap();
    assert!(want.iter().all(|w| c.windows(w.len()).any(|x| x == *w)));
    assert_eq!(
        f.stream_filters(10),
        [b"ASCII85Decode".to_vec(), b"FlateDecode".to_vec()]
    );
    assert_eq!(f.stream_decoded(3).unwrap_err().code(), "usage");
}

#[test]
fn images_and_replacements() {
    let d = open("reportlab.pdf");
    let ims = d.images();
    let jpeg = ims.iter().find(|i| i.width == 80).unwrap();
    let png = ims.iter().find(|i| i.width == 33).unwrap();
    assert_eq!(
        (jpeg.height, jpeg.bpc, jpeg.pages.clone()),
        (60, 8, vec![0, 1])
    );
    assert_eq!(jpeg.filters.last().unwrap(), b"DCTDecode");
    let mut placed: Vec<(usize, i64, i64)> = jpeg
        .placed
        .iter()
        .map(|p| (p.page, p.width.round() as i64, p.height.round() as i64))
        .collect();
    placed.sort();
    assert_eq!(placed, [(0, 100, 75), (0, 200, 150), (1, 80, 60)]);
    assert_eq!(png.color_space, Obj::Name(b"DeviceRGB".to_vec()));
    // the JPEG decodes to the JPEG file (DCT is left for the browser)
    let j = d.stream_decoded(jpeg.obj).unwrap();
    assert!(j.starts_with(&[0xFF, 0xD8]));
    // replace both with the photo fixtures and read back
    let new_j = read("gray.jpg");
    let new_p = read("palette.png");
    let (dj, bj) = image_stream(&new_j).unwrap();
    let (dp, bp) = image_stream(&new_p).unwrap();
    let out = d
        .assemble_with_replacements(&[(jpeg.obj, dj, bj), (png.obj, dp, bp.clone())])
        .unwrap();
    let o = Doc::open(&out).unwrap();
    assert_eq!(o.stream_raw(jpeg.obj).unwrap(), new_j.as_slice());
    assert_eq!(o.stream_raw(png.obj).unwrap(), bp.as_slice());
    let oi = o.image_info(jpeg.obj).unwrap();
    assert_eq!(
        (oi.width, oi.height, oi.color_space.clone()),
        (64, 48, Obj::Name(b"DeviceGray".to_vec()))
    );
    assert_eq!(oi.filters, [b"DCTDecode".to_vec()]);
    assert!(oi.decode_parms.iter().all(|p| *p == Obj::Null));
    for p in 0..d.page_count() {
        assert_eq!(o.page_contents(p).unwrap(), d.page_contents(p).unwrap());
        assert_eq!(o.page_info(p), d.page_info(p));
    }
    assert!(
        d.assemble_with_replacements(&[(1, Dict::new(), vec![])])
            .is_err()
    );
    // photos to PDF: the picture list is what was put in
    let pics = [
        "gray.jpg",
        "rgb.jpg",
        "cmyk.jpg",
        "rgb.png",
        "gray.png",
        "gray16.png",
        "palette.png",
    ];
    let bytes: Vec<Vec<u8>> = pics.iter().map(|n| read(n)).collect();
    let imgs: Vec<Image> = bytes
        .iter()
        .map(|b| Image {
            data: b,
            orientation: 1,
            dpi: None,
        })
        .collect();
    let pdf = images_to_pdf(&imgs, &ImageOpts::default()).unwrap();
    let p = Doc::open(&pdf).unwrap();
    let list = p.images();
    assert_eq!(list.len(), pics.len());
    for (k, (im, b)) in list.iter().zip(&bytes).enumerate() {
        let f = probe(b).unwrap();
        assert_eq!(
            (im.width, im.height, im.bpc, im.pages.clone()),
            (f.width, f.height, f.bpc, vec![k])
        );
        assert_eq!(im.placed.len(), 1);
        let info = p.page_info(k);
        let (pw, ph) = (info.media_box[2], info.media_box[3]);
        // contain: the picture touches two opposite sides of the page
        let pl = im.placed[0];
        assert!(
            (pl.width - pw).abs() < 0.01 || (pl.height - ph).abs() < 0.01,
            "{}",
            pics[k]
        );
        if pics[k].ends_with(".jpg") {
            assert_eq!(p.stream_raw(im.obj).unwrap(), b.as_slice());
        }
    }
    let cmyk = &list[2];
    assert!(matches!(
        p.get(cmyk.obj).and_then(Obj::as_dict).and_then(|d| d.get(b"Decode")),
        Some(Obj::Array(a)) if a.len() == 8
    ));
    for (n, why) in [
        ("rgba.png", "alpha"),
        ("trns.png", "alpha"),
        ("interlaced.png", "interlaced"),
        ("not-a-pdf.pdf", "format"),
    ] {
        assert_eq!(probe(&read(n)).unwrap_err().id(), why, "{n}");
    }
    println!(
        "images: reportlab's JPEG (3 placements, one inside a form) and PNG listed as drawn; both replaced and reread; {} photos listed as put in",
        pics.len()
    );
}

// ---------------------------------------------------------------- encryption hooks

fn xor(n: u32, g: u16, _k: Kind, b: &[u8]) -> Vec<u8> {
    b.iter()
        .enumerate()
        .map(|(i, &c)| c ^ (n as u8).wrapping_mul(31) ^ (g as u8) ^ (i as u8) ^ 0x5a)
        .collect()
}

#[test]
fn xor_hook_round_trip() {
    let plain = open("lo-portrait.pdf");
    let ed = EncryptDict {
        dict: [
            (b"Filter".to_vec(), Obj::Name(b"ToyXor".to_vec())),
            (b"V".to_vec(), Obj::Int(1)),
            (b"O".to_vec(), Obj::Str(b"owner (string) stays".to_vec())),
        ]
        .into_iter()
        .collect(),
        id: vec![b"0123456789abcdef".to_vec(), b"0123456789abcdef".to_vec()],
    };
    let docs = [plain];
    let picks: Vec<_> = (0..3).map(|p| (0, p, 0)).collect();
    let enc = assemble_with(&docs, &picks, Some((&ed, &xor))).unwrap();
    // strings and streams no longer readable as such
    assert!(!enc.windows(19).any(|w| w == b"https://example.com"));
    assert_eq!(Doc::open(&enc).unwrap_err(), Error::Encrypted);
    let found = encryption(&enc).unwrap().unwrap();
    assert_eq!(found, ed);
    let dec = Doc::open_with(&enc, &xor).unwrap();
    assert_eq!(dec.encrypt_dict(), Some(&ed));
    for p in 0..3 {
        assert_eq!(
            dec.page_contents(p).unwrap(),
            docs[0].page_contents(p).unwrap()
        );
        assert_eq!(dec.page_info(p), docs[0].page_info(p));
    }
    // the link's URI string came back
    let back = assemble(&[dec], &picks).unwrap();
    assert!(back.windows(19).any(|w| w == b"https://example.com"));
    assert_eq!(encryption(&back).unwrap(), None);
    // a file that is not encrypted opens the same with a hook (never called)
    let same = Doc::open_with(&read("lo-portrait.pdf"), &|_, _, _, _| panic!("called")).unwrap();
    assert_eq!(same.page_count(), 3);
}

/// MD5 (RFC 1321), for the standard security handler's key in the RC4 test.
fn md5(input: &[u8]) -> [u8; 16] {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5,
        9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10,
        15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    let k: Vec<u32> = (0..64)
        .map(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32)
        .collect();
    let mut h: [u32; 4] = [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476];
    let mut m = input.to_vec();
    let bits = (input.len() as u64).wrapping_mul(8);
    m.push(0x80);
    while m.len() % 64 != 56 {
        m.push(0);
    }
    m.extend_from_slice(&bits.to_le_bytes());
    for chunk in m.chunks(64) {
        let w: Vec<u32> = chunk
            .chunks(4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        let (mut a, mut b, mut c, mut d) = (h[0], h[1], h[2], h[3]);
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let t = d;
            d = c;
            c = b;
            b = b.wrapping_add(
                a.wrapping_add(f)
                    .wrapping_add(k[i])
                    .wrapping_add(w[g])
                    .rotate_left(S[i]),
            );
            a = t;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
    }
    let mut out = [0u8; 16];
    for (i, v) in h.iter().enumerate() {
        out[4 * i..4 * i + 4].copy_from_slice(&v.to_le_bytes());
    }
    out
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let mut s: Vec<u8> = (0..=255).collect();
    let mut j = 0u8;
    for i in 0..256 {
        j = j.wrapping_add(s[i]).wrapping_add(key[i % key.len()]);
        s.swap(i, j as usize);
    }
    let (mut i, mut j) = (0u8, 0u8);
    data.iter()
        .map(|&c| {
            i = i.wrapping_add(1);
            j = j.wrapping_add(s[i as usize]);
            s.swap(i as usize, j as usize);
            c ^ s[(s[i as usize].wrapping_add(s[j as usize])) as usize]
        })
        .collect()
}

#[test]
fn rc4_hook_reads_pypdf_encryption() {
    assert_eq!(md5(b"abc")[..4], [0x90, 0x01, 0x50, 0x98]);
    let b = read("encrypted.pdf");
    let e = encryption(&b).unwrap().expect("encrypted");
    let get = |k: &[u8]| e.dict.get(k).cloned().unwrap();
    assert_eq!(get(b"Filter"), Obj::Name(b"Standard".to_vec()));
    assert_eq!(get(b"R"), Obj::Int(3));
    // ISO 32000-1 §7.6.3.3 algorithm 2, revision 3, 128-bit key, user password "1234"
    const PAD: [u8; 32] = [
        0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01,
        0x08, 0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53,
        0x69, 0x7A,
    ];
    let mut m: Vec<u8> = b"1234".to_vec();
    m.extend_from_slice(&PAD[..28]);
    m.extend_from_slice(get(b"O").as_str().unwrap());
    m.extend_from_slice(&(get(b"P").as_int().unwrap() as i32).to_le_bytes());
    m.extend_from_slice(&e.id[0]);
    let mut key = md5(&m);
    for _ in 0..50 {
        key = md5(&key);
    }
    let hook = move |n: u32, g: u16, _k: Kind, data: &[u8]| {
        let mut k = key.to_vec();
        k.extend_from_slice(&n.to_le_bytes()[..3]);
        k.extend_from_slice(&g.to_le_bytes());
        rc4(&md5(&k), data)
    };
    let d = Doc::open_with(&b, &hook).unwrap();
    let plain = open("pypdf-mixed.pdf");
    assert_eq!(d.page_count(), plain.page_count());
    for p in 0..plain.page_count() {
        assert_eq!(
            d.page_contents(p).unwrap(),
            plain.page_contents(p).unwrap(),
            "page {p}"
        );
        assert_eq!(d.page_info(p), plain.page_info(p));
    }
    // saved without encryption: opens plainly, same content
    let out = assemble(&[d], &(0..5).map(|p| (0, p, 0)).collect::<Vec<_>>()).unwrap();
    let o = Doc::open(&out).unwrap();
    assert_eq!(o.page_contents(2).unwrap(), plain.page_contents(2).unwrap());
    println!(
        "encryption: pypdf's RC4-128 file decrypted through the hook = its plain source, page for page"
    );
}
