//! Shared helpers: the test class (eight essays and the assignment sheet, every format), the
//! P25 corpus of simdoc, Word, Hangul and ZIP files written by the workspace's own writers,
//! and a canonical form of a result.
#![allow(dead_code)]

use std::path::PathBuf;

use copycheck::{Check, Input, Options, check};

#[path = "../../../hwp5read/tests/common/mod.rs"]
pub mod hwpw;
pub mod pdfw;

pub const STUDENTS: [&str; 8] = ["s01", "s02", "s03", "s04", "s05", "s06", "s07", "s08"];

/// Every format the test class is in: the file extension and how it is made.
pub const FORMATS: [&str; 8] = ["txt", "cp949.txt", "docx", "odt", "pdf", "hwpx", "hwp", "html"];

pub fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

pub fn read(name: &str) -> Vec<u8> {
    std::fs::read(data(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

pub fn text(name: &str) -> String {
    String::from_utf8(read(name)).unwrap()
}

/// The student (`s04`) or `handout` a file name is about, wherever it sits in an archive.
pub fn who(name: &str) -> String {
    if name.contains("handout") {
        return String::from("handout");
    }
    let b = name.as_bytes();
    for i in 0..b.len().saturating_sub(2) {
        if b[i] == b's' && b[i + 1].is_ascii_digit() && b[i + 2].is_ascii_digit() {
            return name[i..i + 3].to_string();
        }
    }
    name.to_string()
}

/// One line per pair: the two students, shared characters, passages, fingerprints and the
/// student the pair copied through (or `-`).
pub fn canon(c: &Check) -> Vec<String> {
    c.pairs
        .iter()
        .map(|p| {
            format!(
                "{}\t{}\t{}\t{}\t{}\t{}",
                who(&c.docs[p.a].name),
                who(&c.docs[p.b].name),
                p.shared_chars,
                p.spans.len(),
                p.shared_fingerprints,
                p.via.map_or(String::from("-"), |v| who(&c.docs[v].name))
            )
        })
        .collect()
}

/// The expected pairs of the class (tests/data/class/expected.tsv), comments left out.
pub fn expected() -> Vec<String> {
    text("class/expected.tsv")
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(String::from)
        .collect()
}

/// A Hangul 5.0 file with one paragraph per non-empty line (hwp5read's format writer).
pub fn hwp_from_text(src: &str) -> Vec<u8> {
    use hwpw::*;
    let mut w = W::default();
    let lines: Vec<&str> = src.lines().filter(|l| !l.trim().is_empty()).collect();
    for (i, line) in lines.iter().enumerate() {
        let last = i + 1 == lines.len();
        if i == 0 {
            para(&mut w, 0, &[T::C(2, b"secd"), T::S(line)], P { last, ..P::default() });
            secd(&mut w, 1, 1);
        } else {
            para(&mut w, 0, &[T::S(line)], P { last, ..P::default() });
        }
    }
    if lines.is_empty() {
        para(&mut w, 0, &[T::C(2, b"secd")], P { last: true, ..P::default() });
        secd(&mut w, 1, 1);
    }
    cfb(&streams(&Info::default(), &[w.b], 0, true), 9)
}

fn paragraphs_docx(src: &str) -> docxwrite::Doc {
    let blocks = src
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            docxwrite::Block::Paragraph(vec![docxwrite::Inline::Text {
                text: l.to_string(),
                style: docxwrite::Style::default(),
            }])
        })
        .collect();
    docxwrite::Doc { title: String::new(), blocks }
}

/// A Word file written by docxwrite (one paragraph per non-empty line).
pub fn docx_from_text(src: &str) -> Vec<u8> {
    docxwrite::write_docx(&paragraphs_docx(src), &docxwrite::Options::default())
}

/// A Hangul .hwpx file written by hwpxwrite (one paragraph per non-empty line).
pub fn hwpx_from_text(src: &str) -> Vec<u8> {
    let blocks = src
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            hwpxwrite::Block::Paragraph(vec![hwpxwrite::Inline::Text {
                text: l.to_string(),
                style: hwpxwrite::Style::default(),
            }])
        })
        .collect();
    hwpxwrite::write_hwpx(&hwpxwrite::Doc { title: String::new(), blocks }, &hwpxwrite::Options::default())
}

/// Hangul's XML file (`.hml`), with the form's page header, the student's page number, a table
/// and a footnote.
pub fn hml_from_text(src: &str) -> Vec<u8> {
    let p = |t: &str| format!("<P ParaShape=\"0\" Style=\"0\"><TEXT CharShape=\"0\"><CHAR>{t}</CHAR></TEXT></P>");
    let list = |t: &str| format!("<PARALIST LineWrap=\"Break\" VertAlign=\"Top\">{}</PARALIST>", p(t));
    let cell = |t: &str| format!("<CELL ColSpan=\"1\" RowSpan=\"1\"><CELLMARGIN Left=\"141\"/>{}</CELL>", list(t));
    let first = format!(
        "<P ParaShape=\"0\"><TEXT CharShape=\"0\"><SECDEF><PAGEDEF Height=\"84188\" Width=\"59528\"/></SECDEF><COLDEF Count=\"1\"/><HEADER ApplyPageType=\"Both\">{}</HEADER><FOOTER ApplyPageType=\"Both\">{}</FOOTER></TEXT><TEXT CharShape=\"0\"><TABLE ColCount=\"2\" RowCount=\"1\"><SHAPEOBJECT InstId=\"1\"><SIZE Height=\"1\"/></SHAPEOBJECT><ROW>{}{}</ROW></TABLE><CHAR/></TEXT></P>",
        list("2026학년도 1학기 국어과 수행평가 답안지 (서울한빛고등학교)"),
        list("이 답안지는 채점이 끝난 뒤 돌려드립니다. 잘 보관하세요."),
        cell("학번과 이름을 바르게 적으세요"),
        cell("선생님이 확인하는 칸입니다")
    );
    let body: String = src.lines().map(&p).collect();
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\" ?><HWPML Style=\"embed\" SubVersion=\"10.0.0.0\" Version=\"2.91\"><HEAD SecCnt=\"1\"><DOCSUMMARY><TITLE>수행평가 답안지 양식 파일입니다</TITLE><AUTHOR>국어과 교과협의회 공동 제작</AUTHOR></DOCSUMMARY><MAPPINGTABLE><FACENAMELIST><FONTFACE Count=\"1\" Lang=\"Hangul\"><FONT Id=\"0\" Name=\"함초롬바탕\" Type=\"ttf\"/></FONTFACE></FACENAMELIST></MAPPINGTABLE></HEAD><BODY><SECTION Id=\"0\">{first}{body}</SECTION></BODY><TAIL><BINDATASTORAGE><BINDATA Encoding=\"Base64\" Id=\"1\" Size=\"30\">iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk</BINDATA></BINDATASTORAGE></TAIL></HWPML>"
    )
    .into_bytes()
}

/// A notebook as Jupyter saves it: a line per string, the program's output, a pasted picture.
pub fn ipynb_from_text(src: &str) -> Vec<u8> {
    let mut lines = String::new();
    for l in src.lines() {
        lines.push_str(if lines.is_empty() { "" } else { ", " });
        simdoc::json::escape(&mut lines, &format!("{l}\n"));
    }
    format!(
        "{{\n \"cells\": [\n  {{\"cell_type\": \"markdown\", \"id\": \"a1\", \"metadata\": {{\"source\": \"수업용으로 나눠 준 공책 파일입니다\"}},\n   \"source\": [{lines}]}},\n  {{\"cell_type\": \"code\", \"execution_count\": 1, \"metadata\": {{}},\n   \"outputs\": [{{\"name\": \"stdout\", \"output_type\": \"stream\", \"text\": [\"파이썬 3.12 준비가 끝났습니다. 다음 칸으로 가세요.\\n\"]}}],\n   \"source\": []}}\n ],\n \"metadata\": {{\"kernelspec\": {{\"display_name\": \"Python 3 (ipykernel)\", \"language\": \"python\", \"name\": \"python3\"}}, \"language_info\": {{\"codemirror_mode\": {{\"name\": \"ipython\", \"version\": 3}}, \"file_extension\": \".py\"}}}},\n \"nbformat\": 4,\n \"nbformat_minor\": 5\n}}\n"
    )
    .into_bytes()
}

/// The text in CP949 with CRLF line ends.
pub fn cp949(src: &str) -> Vec<u8> {
    hanenc::cp949::encode(&src.replace('\n', "\r\n"), hanenc::cp949::Fallback::Question).bytes
}

/// The text in UTF-16LE with a byte order mark.
pub fn utf16(src: &str) -> Vec<u8> {
    let mut v = vec![0xFF, 0xFE];
    v.extend(src.encode_utf16().flat_map(|u| u.to_le_bytes()));
    v
}

/// A ZIP archive of `(name, bytes)`; `utf8` sets the UTF-8 name flag, else the names are
/// written as CP949 (as Windows' Korean archivers do).
pub fn zip(entries: &[(String, Vec<u8>)], utf8: bool) -> Vec<u8> {
    let mut z = zipkit::write::Writer::new();
    for (name, data) in entries {
        let raw = if utf8 { name.as_bytes().to_vec() } else { cp949(name) };
        let opt = zipkit::write::FileOptions { utf8, ..zipkit::write::FileOptions::default() };
        z.add_file(&raw, data, &opt).unwrap();
    }
    z.finish(b"")
}

/// The entries of a document package (a ZIP archive).
pub fn entries(package: &[u8]) -> Vec<(String, Vec<u8>)> {
    let a = zipkit::read::Archive::open(package).unwrap();
    a.entries
        .iter()
        .map(|e| (String::from_utf8(e.name.clone()).unwrap(), a.extract(package, e, 1 << 24).unwrap()))
        .collect()
}

/// A document package with one more entry.
pub fn with_entry(package: &[u8], name: &str, data: &[u8]) -> Vec<u8> {
    let mut all = entries(package);
    all.push((name.to_string(), data.to_vec()));
    zip(&all, true)
}

/// A document package with the first `from` in the part `name` replaced by `to`.
pub fn with_edit(package: &[u8], name: &str, from: &str, to: &str) -> Vec<u8> {
    let mut all = entries(package);
    let part = &mut all.iter_mut().find(|(n, _)| n == name).unwrap_or_else(|| panic!("no {name}")).1;
    let s = String::from_utf8(std::mem::take(part)).unwrap();
    assert!(s.contains(from), "{from} not in {name}");
    *part = s.replacen(from, to, 1).into_bytes();
    zip(&all, true)
}

/// The class file `name.ext`: committed fixtures, the .hwp from the writer.
pub fn class_file(name: &str, ext: &str) -> Vec<u8> {
    match ext {
        "docxwrite" => docx_from_text(&text(&format!("class/{name}.txt"))),
        "hwpxwrite" => hwpx_from_text(&text(&format!("class/{name}.txt"))),
        "utf16.txt" => utf16(&text(&format!("class/{name}.txt"))),
        _ => read(&format!("class/{name}.{ext}")),
    }
}

/// The class in one format, with the assignment sheet in `handout_ext` (or none).
pub fn class_check(ext: &str, handout_ext: Option<&str>, opts: &Options) -> Check {
    let files: Vec<(String, Vec<u8>)> = STUDENTS.iter().map(|s| (format!("{s}.{ext}"), class_file(s, ext))).collect();
    let inputs: Vec<Input> = files.iter().map(|(n, b)| Input::new(n, b)).collect();
    let h = handout_ext.map(|e| (format!("handout.{e}"), class_file("handout", e)));
    let handouts: Vec<Input> = h.iter().map(|(n, b)| Input::new(n, b)).collect();
    check(&inputs, &handouts, opts)
}

/// The P25 corpus (research/simdoc/p25_corpus.py): 40 essays with a common prompt and 30
/// planted copies.
pub struct P25 {
    pub prompt: String,
    pub docs: Vec<String>,
}

pub fn p25() -> P25 {
    let text = include_str!("../../../simdoc/tests/data/p25.tsv");
    let mut p = P25 { prompt: String::new(), docs: Vec::new() };
    for line in text.lines() {
        let f: Vec<&str> = line.split('\t').collect();
        match f[0] {
            "prompt" => p.prompt = f[1].to_string(),
            "doc" => p.docs.push(f[2].to_string()),
            _ => {}
        }
    }
    assert_eq!(p.docs.len(), 40);
    p
}

/// xorshift64*: a small deterministic generator.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }

    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }
}

/// Random Hangul words, about `chars` characters, a line end now and then.
pub fn random_text(r: &mut Rng, chars: usize) -> String {
    let mut s = String::new();
    let mut n = 0;
    while n < chars {
        let w = r.range(1, 4);
        for _ in 0..w {
            s.push(char::from_u32(0xAC00 + r.below(11172) as u32).unwrap());
        }
        n += w + 1;
        s.push(if r.below(12) == 0 { '\n' } else { ' ' });
    }
    s
}

/// Whether `s` is one valid JSON value (RFC 8259), with nothing after it.
pub fn json_ok(s: &str) -> bool {
    fn ws(b: &[u8], mut i: usize) -> usize {
        while i < b.len() && matches!(b[i], b' ' | b'\t' | b'\n' | b'\r') {
            i += 1;
        }
        i
    }
    fn value(b: &[u8], i: usize, depth: usize) -> Option<usize> {
        if depth > 64 {
            return None;
        }
        let i = ws(b, i);
        match *b.get(i)? {
            b'{' => {
                let mut i = ws(b, i + 1);
                if b.get(i) == Some(&b'}') {
                    return Some(i + 1);
                }
                loop {
                    i = string(b, ws(b, i))?;
                    i = ws(b, i);
                    if b.get(i) != Some(&b':') {
                        return None;
                    }
                    i = ws(b, value(b, i + 1, depth + 1)?);
                    match b.get(i)? {
                        b',' => i += 1,
                        b'}' => return Some(i + 1),
                        _ => return None,
                    }
                }
            }
            b'[' => {
                let mut i = ws(b, i + 1);
                if b.get(i) == Some(&b']') {
                    return Some(i + 1);
                }
                loop {
                    i = ws(b, value(b, i, depth + 1)?);
                    match b.get(i)? {
                        b',' => i += 1,
                        b']' => return Some(i + 1),
                        _ => return None,
                    }
                }
            }
            b'"' => string(b, i),
            b't' => b[i..].starts_with(b"true").then_some(i + 4),
            b'f' => b[i..].starts_with(b"false").then_some(i + 5),
            b'n' => b[i..].starts_with(b"null").then_some(i + 4),
            _ => {
                let mut j = i;
                if b.get(j) == Some(&b'-') {
                    j += 1;
                }
                let start = j;
                while j < b.len() && (b[j].is_ascii_digit() || matches!(b[j], b'.' | b'e' | b'E' | b'+' | b'-')) {
                    j += 1;
                }
                (j > start).then_some(j)
            }
        }
    }
    fn string(b: &[u8], i: usize) -> Option<usize> {
        if b.get(i) != Some(&b'"') {
            return None;
        }
        let mut i = i + 1;
        while i < b.len() {
            match b[i] {
                b'"' => return Some(i + 1),
                b'\\' => i += 2,
                c if c < 0x20 => return None,
                _ => i += 1,
            }
        }
        None
    }
    let b = s.as_bytes();
    matches!(value(b, 0, 0), Some(i) if ws(b, i) == b.len())
}
