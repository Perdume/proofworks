//! The fixture document (hwp5read's synthetic section, plus text that needs
//! Markdown escapes, underline and strikeout, and three pictures: a PNG, a JPEG
//! and data that is not a picture) converted to every format and read back:
//! by the writers' own package checks and readers, and by `doctext`, a reader
//! that shares no code with them.
mod common;
use common::*;
use docxwrite::json::{Value, parse};
use hwpconv::{Format, Opened, convert, model, open};

fn opened(compress: bool) -> Opened {
    open(&fixture(compress)).expect("the fixture opens")
}

fn read(bytes: &[u8]) -> doctext::Doc {
    let entries = unzip(bytes);
    let mut parts = doctext::Parts::new();
    for (name, _, data) in &entries {
        parts.insert(name, data);
    }
    let kind = doctext::detect(&parts).expect("a known format");
    doctext::extract(&parts, kind).expect("readable")
}

/// Text without whitespace and without the `[그림: …]` stand-ins (hwp5read's
/// plain text leaves pictures out).
fn letters(s: &str) -> String {
    s.lines()
        .filter(|l| !l.trim().starts_with("[그림:"))
        .flat_map(|l| l.chars())
        .filter(|c| !c.is_whitespace())
        .collect()
}

/// (rows, columns) of every table outside a table (doctext reads a nested
/// table as text of its cell).
fn hwp_tables(bs: &[hwp5read::Block], out: &mut Vec<(usize, usize)>) {
    for b in bs {
        match b {
            hwp5read::Block::Table(t) => {
                out.push((t.rows.len(), t.rows.first().map_or(0, Vec::len)))
            }
            hwp5read::Block::HeaderFooter(h) => hwp_tables(&h.blocks, out),
            _ => {}
        }
    }
}

fn doctext_tables(d: &doctext::Doc) -> Vec<(usize, usize)> {
    d.blocks
        .iter()
        .filter_map(|b| match b {
            doctext::Block::Table(t) => Some((t.rows.len(), t.rows.first().map_or(0, Vec::len))),
            _ => None,
        })
        .collect()
}

#[test]
fn docx_reads_back() {
    for compress in [false, true] {
        let o = opened(compress);
        let (bytes, _) = convert(&o, "시험", Format::Docx);
        let parts: Vec<docxwrite::Part> = unzip(&bytes)
            .into_iter()
            .map(|(name, _, data)| docxwrite::Part {
                name,
                data,
                compress: true,
            })
            .collect();
        let problems = docxwrite::check::check(&parts);
        assert!(problems.is_empty(), "docx check: {problems:?}");
        let (m, _) = model::build(&o.doc, &o.pictures, "시험");
        let got = docxwrite::readback::read(&parts).expect("docx readback");
        assert_eq!(
            got,
            docxwrite::outline(&m, &hwpconv::docx_options()),
            "docx outline"
        );
        // the pictures, byte for byte, in the order they appear
        let media: Vec<(&str, &[u8])> = parts
            .iter()
            .filter(|p| p.name.starts_with("word/media/"))
            .map(|p| (p.name.as_str(), p.data.as_slice()))
            .collect();
        assert_eq!(
            media,
            vec![
                ("word/media/image1.jpeg", JPEG),
                ("word/media/image2.png", PNG)
            ]
        );
        // doctext: the same text and tables
        let d = read(&bytes);
        assert_eq!(
            letters(&doctext::plain(&d)),
            letters(&hwp5read::plain(&o.doc)),
            "docx text"
        );
        let mut want = Vec::new();
        hwp_tables(&o.doc.blocks, &mut want);
        let mut got = doctext_tables(&d);
        got.sort();
        want.sort();
        assert_eq!(got, want, "docx tables (rows, columns)");
    }
    println!(
        "docx: package check, readback = outline, 2 pictures byte-identical, doctext text and tables equal"
    );
}

#[test]
fn hwpx_reads_back() {
    for compress in [false, true] {
        let o = opened(compress);
        let (bytes, _) = convert(&o, "시험", Format::Hwpx);
        let entries = unzip(&bytes);
        let (n0, m0, d0) = &entries[0];
        assert_eq!(
            (n0.as_str(), *m0, d0.as_slice()),
            ("mimetype", 0, &b"application/hwp+zip"[..])
        );
        let parts: Vec<hwpxwrite::Part> = entries
            .into_iter()
            .map(|(name, method, data)| hwpxwrite::Part {
                compress: method != 0,
                name,
                data,
            })
            .collect();
        let problems = hwpxwrite::check::check(&parts);
        assert!(problems.is_empty(), "hwpx check: {problems:?}");
        let (m, _) = model::build(&o.doc, &o.pictures, "시험");
        let h = model::to_hwpx(&m);
        let got = hwpxwrite::readback::read(&parts).expect("hwpx readback");
        assert_eq!(
            got,
            hwpxwrite::outline(&h, &hwpconv::hwpx_options()),
            "hwpx outline"
        );
        let pics: Vec<(&str, &[u8], bool)> = parts
            .iter()
            .filter(|p| p.name.starts_with("BinData/"))
            .map(|p| (p.name.as_str(), p.data.as_slice(), p.compress))
            .collect();
        assert_eq!(
            pics,
            vec![
                ("BinData/image1.jpg", JPEG, false),
                ("BinData/image2.png", PNG, false)
            ]
        );
        assert_eq!(
            hwpxwrite::readback::pictures(&parts)
                .expect("pictures")
                .len(),
            2
        );
        let d = read(&bytes);
        assert_eq!(
            letters(&doctext::plain(&d)),
            letters(&hwp5read::plain(&o.doc)),
            "hwpx text"
        );
        let mut want = Vec::new();
        hwp_tables(&o.doc.blocks, &mut want);
        let mut got = doctext_tables(&d);
        got.sort();
        want.sort();
        assert_eq!(got, want, "hwpx tables (rows, columns)");
    }
    println!(
        "hwpx: mimetype first and stored, package check, readback = outline, pictures stored, doctext text and tables equal"
    );
}

#[test]
fn same_output_from_compressed_and_plain_files() {
    let (a, b) = (opened(false), opened(true));
    for f in [
        Format::Hwpx,
        Format::Docx,
        Format::Markdown,
        Format::Text,
        Format::Pictures,
    ] {
        assert_eq!(
            convert(&a, "시험", f).0,
            convert(&b, "시험", f).0,
            "{}",
            f.name()
        );
        // and the same on a second run (no clock, no randomness)
        assert_eq!(
            convert(&a, "시험", f).0,
            convert(&a, "시험", f).0,
            "{}",
            f.name()
        );
    }
}

#[test]
fn text_is_hwp5read_plain() {
    let o = opened(true);
    let (t, _) = convert(&o, "시험", Format::Text);
    assert_eq!(String::from_utf8(t).unwrap(), hwp5read::plain(&o.doc));
}

#[test]
fn markdown() {
    let o = opened(true);
    let (md, _) = convert(&o, "시험", Format::Markdown);
    let md = String::from_utf8(md).unwrap();
    for want in [
        "첫 문단 **굵게***기울임* 보통\n\n1\\. 개요 하나\n\n가. 개요 둘\n",
        "표 캡션\n\n| 가로 합침 |  | C0 |\n| --- | --- | --- |\n| 세로<br>합침 | B1 | C1 |\n|  | B2 | C2 |\n\n표 뒤\n",
        "1\\) 미주 내용\\\n둘째 줄\n",
        "![로고](<그림/BIN0002.jpg>)\n",
        "| 바깥<br>안1 / 안2 |\n| --- |\n",
        "\\# 제목 아님 \\*별\\* \\_밑\\_ \\[괄호\\] \\<꺾쇠\\> \\| 막대 \\~물결\\~ \\& \\! \\`역\\`\n\n1\\. 번호 아님\n\n\\- 목록 아님\n",
        "보통 ~~밑줄과 취소선~~ 끝\n",
        "![빨간 점](<그림/BIN0001.png>)\n\n깨진 그림\n\n\\[그림: BIN0003.png\\]\n\n둘째 구역 끝\n",
    ] {
        assert!(md.contains(want), "markdown lacks {want:?}:\n{md}");
    }
    assert!(md.ends_with("둘째 구역 끝\n") && !md.contains("\n\n\n"));
    println!(
        "markdown: numbers escaped, bold/italic/strike, pipe table with merged cells, notes, pictures, escapes"
    );
}

#[test]
fn pictures_zip() {
    let o = opened(true);
    let (z, _) = convert(&o, "시험", Format::Pictures);
    let names: Vec<(String, Vec<u8>)> = unzip(&z).into_iter().map(|(n, _, d)| (n, d)).collect();
    assert_eq!(
        names,
        vec![
            ("그림/BIN0001.png".to_string(), PNG.to_vec()),
            ("그림/BIN0002.jpg".to_string(), JPEG.to_vec())
        ]
    );
}

fn num(v: &Value, path: &[&str]) -> f64 {
    let mut v = v;
    for k in path {
        v = v.get(k).unwrap_or_else(|| panic!("no {path:?}"));
    }
    match v {
        Value::Number(n) => *n,
        _ => panic!("{path:?} is not a number"),
    }
}

#[test]
fn report() {
    let o = opened(true);
    let r = hwpconv::report_of(&o, "시험");
    let t = r.tally;
    assert_eq!(
        (t.tables, t.cells, t.merged, t.pictures, t.pictures_as_text),
        (3, 10, 2, 2, 1)
    );
    assert_eq!((t.notes, t.headers_footers, t.tables_as_rows), (2, 2, 0));
    assert_eq!(
        r.summary(),
        "문단 43개, 표 3개(칸 10개, 합친 칸 2개), 그림 2개를 옮겼어요."
    );
    let rules: Vec<String> = r
        .findings()
        .into_iter()
        .map(|(rule, sev, _)| format!("{rule} {sev}"))
        .collect();
    assert_eq!(
        rules,
        vec![
            "hwpconv/text-box-as-paragraphs low",
            "hwpconv/picture-as-text medium",
            "hwpconv/old-hangul-kept medium",
            "hwpconv/equation-dropped medium",
            "hwpconv/hidden-comment-dropped low",
            "hwpconv/unknown-control low",
        ]
    );
    // every line in 해요체 (the page shows them as they are)
    for l in &r.lines {
        assert!(
            l.text.ends_with("요.") || l.text.ends_with("요)."),
            "{}",
            l.text
        );
    }
    let v = parse(format!("{{{}}}", r.json_fields()).as_bytes()).expect("report JSON");
    assert_eq!(num(&v, &["moved", "tables"]), 3.0);
    assert_eq!(num(&v, &["read", "pictures"]), 3.0);
    assert_eq!(num(&v, &["usable_pictures"]), 2.0);
    // the page's description: report, outputs, preview
    let s = hwpconv::describe("보도자료.hwp", &fixture(true));
    let v = parse(s.as_bytes()).expect("describe JSON");
    assert_eq!(v.get("ok"), Some(&Value::Bool(true)));
    assert_eq!(v.get("stem"), Some(&Value::String("보도자료".into())));
    let Some(Value::String(html)) = v.get("preview") else {
        panic!("no preview")
    };
    for want in [
        "rowspan=\"2\"",
        "colspan=\"2\"",
        "data:image/png;base64,",
        "data:image/jpeg;base64,",
        "<span class=\"tag\">머리말</span>",
    ] {
        assert!(html.contains(want), "preview lacks {want}");
    }
    assert!(
        !html.contains("<script") && !html.contains("<꺾쇠>"),
        "preview text escaped"
    );
    println!(
        "report: counts, 6 findings with rules, JSON; describe with preview (merged cells, pictures, escaped text)"
    );
}

/// The fixtures the page's tests (apps/hwpconv/tests) load from disk are the
/// documents written here; `HWPCONV_WRITE_FIXTURES=1` writes them again.
#[test]
fn fixtures_on_disk() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let files: [(&str, Vec<u8>); 5] = [
        ("보도자료.hwp", fixture(true)),
        ("압축 안 함.hwp", fixture(false)),
        ("배포용.hwp", fixture_with(1 << 2)),
        ("암호.hwp", fixture_with(1 << 1)),
        ("깨짐.hwp", fixture(true)[..3000].to_vec()),
    ];
    let write = std::env::var_os("HWPCONV_WRITE_FIXTURES").is_some();
    for (name, data) in files {
        let p = dir.join(name);
        if write {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&p, &data).unwrap();
        }
        let on_disk = std::fs::read(&p).unwrap_or_else(|e| {
            panic!("{}: {e} (HWPCONV_WRITE_FIXTURES=1 writes it)", p.display())
        });
        assert!(
            on_disk == data,
            "{name} differs from the fixture writer (HWPCONV_WRITE_FIXTURES=1 writes it)"
        );
    }
}
