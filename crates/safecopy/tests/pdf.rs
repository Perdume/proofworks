//! The P33 trap and correct PDFs (research/safecopy/mk_pdfs.py): every trap
//! gives P33's kind, every correct file gives nothing, and no report carries
//! the hidden digits.
use safecopy::pdfcheck;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data/pdf")
}

fn verdicts() -> Vec<(String, bool, Vec<String>)> {
    std::fs::read_to_string(dir().join("verdicts.tsv"))
        .unwrap()
        .lines()
        .filter(|l| !l.starts_with('#') && !l.is_empty())
        .map(|l| {
            let c: Vec<&str> = l.split('\t').collect();
            let kinds = if c[2] == "-" { Vec::new() } else { c[2].split(';').map(String::from).collect() };
            (c[0].to_string(), c[1] == "trap", kinds)
        })
        .collect()
}

#[test]
fn p33_traps_alarm_and_correct_files_pass() {
    let v = verdicts();
    assert_eq!(v.len(), 14);
    let (mut traps, mut oks) = (0, 0);
    for (name, trap, kinds) in &v {
        let pdf = std::fs::read(dir().join(format!("{name}.pdf"))).unwrap();
        let r = pdfcheck::inspect(&pdf, &[]).unwrap_or_else(|e| panic!("{name}: {e}"));
        let mut got: Vec<String> =
            r.pages.iter().flat_map(|p| p.left.iter()).chain(r.old.iter()).map(|l| pdfcheck::kind_id(l.f.kind).to_string()).collect();
        got.sort();
        got.dedup();
        let json = r.to_json();
        println!(
            "{name}: {got:?} {}",
            r.pages
                .iter()
                .flat_map(|p| p.left.iter())
                .chain(r.old.iter())
                .map(|l| format!("{}/{:?}/{:?}", l.f.glyphs, l.f.tier, l.what))
                .collect::<Vec<_>>()
                .join(" ")
        );
        assert_eq!(&got, kinds, "{name}: {json}");
        assert!(!json.contains("1234567") && !json.contains("GILDONG"), "{name}: the report carries text");
        if *trap { traps += 1 } else { oks += 1 }
    }
    println!("pdf: {traps} P33 traps found as P33 finds them, {oks} correct files quiet, no text in any report");
}

/// A PDF from numbered object bodies, with a correct cross-reference table.
fn pdf_of(objs: &[&[u8]]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut at = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        at.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let x = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for a in at {
        out.extend_from_slice(format!("{a:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{x}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

fn stream(dict: &str, data: &[u8]) -> Vec<u8> {
    let mut s = format!("<< {dict} /Length {} >>\nstream\n", data.len()).into_bytes();
    s.extend_from_slice(data);
    s.extend_from_slice(b"\nendstream");
    s
}

#[test]
fn images_are_found_through_forms() {
    // page -> form /Fm1 (own resources) -> image /Im7 (object 6), half under a
    // black box; an inline image elsewhere; the page's own image /Im2 (object 7)
    let content = stream(
        "",
        b"q 100 0 0 100 50 50 cm /Fm1 Do Q q 10 0 0 10 0 0 cm BI /W 1 /H 1 /CS /G /BPC 8 ID \x80 EI Q q 20 0 0 20 300 300 cm /Im2 Do Q 0 g 50 50 40 100 re f",
    );
    let form = stream("/Type /XObject /Subtype /Form /BBox [0 0 1 1] /Resources << /XObject << /Im7 6 0 R >> >>", b"/Im7 Do");
    let img = stream("/Type /XObject /Subtype /Image /Width 2 /Height 2 /ColorSpace /DeviceGray /BitsPerComponent 8", &[0, 255, 40, 200]);
    let img2 = stream("/Type /XObject /Subtype /Image /Width 1 /Height 1 /ColorSpace /DeviceGray /BitsPerComponent 8", &[9]);
    let pdf = pdf_of(&[
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 400] /Resources << /XObject << /Fm1 5 0 R /Im2 7 0 R >> >> /Contents 4 0 R >>",
        &content,
        &form,
        &img,
        &img2,
    ]);
    let doc = pdfpages::Doc::open(&pdf).unwrap();
    let pages = safecopy::paint::record(&doc);
    let ids: Vec<u32> = pages[0].log.ops.iter().filter_map(|o| if let maskcheck::Op::Image(i) = o { Some(i.id) } else { None }).collect();
    assert_eq!(ids.len(), 3, "{:?}", pages[0].log.ops);
    assert_eq!((ids[0], ids[2]), (6, 7));
    assert!(ids[1] > safecopy::paint::NO_OBJECT, "the inline image has no object: {}", ids[1]);
    assert_eq!(pages[0].images, [6, 7]);
    // the covered half of object 6 is decoded here and is not flat: a sure finding
    let r = pdfcheck::inspect(&pdf, &[]).unwrap();
    let left: Vec<_> = r.pages[0].left.iter().map(|l| (pdfcheck::kind_id(l.f.kind), l.f.tier)).collect();
    assert_eq!(left, [("image-under-cover", maskcheck::Tier::Sure)], "{}", r.to_json());
    assert_eq!(r.undecoded, 0);
}
