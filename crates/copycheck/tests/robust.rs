//! Damaged files, forged archives and speed.
//!
//! - damage: 4,200 mutated copies of the class files (text, CP949, Word, ODT, PDF, a PDF in
//!   columns, scanned PDF, .hwpx, .hwp, .html, .hml, .ipynb and a ZIP archive of the class), each
//!   read alone, compared with a good essay and given as the assignment sheet: no panic, every
//!   file read or refused.
//! - forged archive: an entry that claims 4 GB is refused as too big, the rest is read.
//! - speed: P25 (40 essays of about 2,200 characters) in mixed formats; 120 essays of about
//!   4,000 characters; two theses of 400,000 characters with 20 shared passages; PDFs whose
//!   pages and forms share one resource dictionary; a web page whose tags never end; ten long
//!   files with 7,000 passages in common; 2,000 essays that copied from one long text.
mod common;

use common::pdfw::*;
use common::*;
use copycheck::{Input, Options, check, input, xlsx};
use std::time::Instant;

fn mutate(r: &mut Rng, base: &[u8]) -> Vec<u8> {
    let mut m = base.to_vec();
    if m.is_empty() {
        return m;
    }
    match r.below(6) {
        0 => {
            for _ in 0..r.range(1, 16) {
                let i = r.below(m.len());
                m[i] ^= 1 << r.below(8);
            }
        }
        1 => m.truncate(r.below(m.len())),
        2 => {
            let i = r.below(m.len());
            let junk: Vec<u8> = (0..r.range(1, 64)).map(|_| r.next() as u8).collect();
            m.splice(i..i, junk);
        }
        3 => {
            let i = r.below(m.len());
            let n = r.range(1, 256).min(m.len() - i);
            m[i..i + n].fill(0);
        }
        4 => {
            let i = r.below(m.len());
            let n = r.range(1, 512).min(m.len() - i);
            let chunk = m[i..i + n].to_vec();
            let j = r.below(m.len());
            m.splice(j..j, chunk);
        }
        _ => {
            for _ in 0..r.range(1, 4) {
                let i = r.below(m.len());
                m[i] = [0x00, 0xFF, 0x7F, 0x80, b'<', b'"', b'\\'][r.below(7)];
            }
        }
    }
    m
}

#[test]
fn damaged_files_never_panic() {
    let class_zip = zip(
        &[
            (String::from("a/s01.hwp"), class_file("s01", "hwp")),
            (String::from("a/s02.docx"), class_file("s02", "docx")),
            (String::from("a/s03.txt"), class_file("s03", "txt")),
        ],
        true,
    );
    let bases: Vec<(&str, Vec<u8>)> = vec![
        ("txt", class_file("s01", "txt")),
        ("txt", class_file("s01", "cp949.txt")),
        ("docx", class_file("s01", "docx")),
        ("odt", class_file("s01", "odt")),
        ("pdf", class_file("s01", "pdf")),
        ("pdf", read("columns.pdf")),
        ("pdf", read("class/scan.pdf")),
        ("hwpx", class_file("s01", "hwpx")),
        ("hwp", class_file("s01", "hwp")),
        ("html", class_file("s01", "html")),
        ("hml", hml_from_text(&text("class/s01.txt"))),
        ("ipynb", ipynb_from_text(&text("class/s01.txt"))),
        ("zip", class_zip),
        ("hwp", class_file("handout", "hwp")),
    ];
    let good = class_file("s03", "txt");
    let o = Options::default();
    let mut r = Rng(0xDA_4A6E);
    let (mut read_ok, mut refused, mut n) = (0, 0, 0);
    for (ext, base) in &bases {
        for _ in 0..300 {
            let m = mutate(&mut r, base);
            match input::load(&m) {
                Ok(_) => read_ok += 1,
                Err(e) => {
                    assert!(!e.message_ko().is_empty() && !e.id().is_empty());
                    refused += 1;
                }
            }
            let name = format!("m.{ext}");
            let c = check(&[Input::new(&name, &m), Input::new("s03.txt", &good)], &[], &o);
            assert!(c.docs.len() + c.skipped.len() >= 2);
            let c = check(
                &[Input::new("s03.txt", &good), Input::new("s01.txt", &bases[0].1)],
                &[Input::new(&name, &m)],
                &o,
            );
            assert_eq!(c.docs.len(), 2);
            n += 1;
        }
    }
    println!(
        "damage: {n} mutated files ({} bases) read alone, compared and used as the assignment sheet: no panic ({read_ok} read, {refused} refused)",
        bases.len()
    );
}

/// Patches the uncompressed size of the entry `name` in a ZIP's central directory and local
/// header.
fn forge_size(z: &mut [u8], name: &str, size: u32) {
    let mut i = 0;
    while i + 46 <= z.len() {
        if z[i..i + 4] == *b"PK\x01\x02" {
            let n = u16::from_le_bytes([z[i + 28], z[i + 29]]) as usize;
            if z[i + 46..i + 46 + n] == *name.as_bytes() {
                z[i + 24..i + 28].copy_from_slice(&size.to_le_bytes());
                let local = u32::from_le_bytes([z[i + 42], z[i + 43], z[i + 44], z[i + 45]]) as usize;
                z[local + 22..local + 26].copy_from_slice(&size.to_le_bytes());
                return;
            }
        }
        i += 1;
    }
    panic!("{name} not in the archive");
}

#[test]
fn an_entry_that_claims_4_gb_is_refused() {
    let entries: Vec<(String, Vec<u8>)> =
        ["s01", "s02", "s03"].iter().map(|s| (format!("{s}.txt"), class_file(s, "txt"))).collect();
    let mut z = zip(&entries, true);
    forge_size(&mut z, "s02.txt", 0xFFFF_FFF0);
    let c = check(&[Input::new("class.zip", &z)], &[], &Options::default());
    let names: Vec<&str> = c.docs.iter().map(|d| d.name.as_str()).collect();
    assert_eq!(
        names,
        ["class.zip/s01.txt", "class.zip/s03.txt"],
        "{:?}",
        c.skipped.iter().map(|s| (&s.name, s.error.id())).collect::<Vec<_>>()
    );
    assert_eq!(c.skipped.len(), 1);
    assert!(matches!(c.skipped[0].error.id(), "too-big" | "broken"), "{}", c.skipped[0].error.id());
    assert_eq!(c.pairs.len(), 1, "s01 and s03 still compared");
    println!(
        "forged: an archive entry that claims 4 GB is refused ({}), the other two essays compared",
        c.skipped[0].error.id()
    );
}

#[test]
fn speed() {
    let o = Options::default();
    // P25 in mixed formats
    let p = p25();
    let mut r = Rng(25);
    let files: Vec<(String, Vec<u8>)> = p
        .docs
        .iter()
        .enumerate()
        .map(|(i, d)| match r.below(4) {
            0 => (format!("{i:02}.hwp"), hwp_from_text(d)),
            1 => (format!("{i:02}.docx"), docx_from_text(d)),
            2 => (format!("{i:02}.hwpx"), hwpx_from_text(d)),
            _ => (format!("{i:02}.txt"), d.as_bytes().to_vec()),
        })
        .collect();
    let inputs: Vec<Input> = files.iter().map(|(n, b)| Input::new(n, b)).collect();
    let prompt = hwp_from_text(&p.prompt);
    let t = Instant::now();
    let c = check(&inputs, &[Input::new("prompt.hwp", &prompt)], &o);
    let p25_ms = t.elapsed().as_secs_f64() * 1e3;
    assert_eq!(c.pairs.len(), 24);
    assert!(p25_ms < 10_000.0, "P25 took {p25_ms:.0} ms");

    // 120 essays of 4,000 characters, a few copies planted
    let mut essays: Vec<String> = (0..120).map(|_| random_text(&mut r, 4000)).collect();
    for k in 0..10 {
        let piece: String = essays[k].chars().skip(500).take(300).collect();
        essays[60 + k].push_str(&piece);
    }
    let bytes: Vec<(String, Vec<u8>)> =
        essays.iter().enumerate().map(|(i, e)| (format!("{i:03}.txt"), e.as_bytes().to_vec())).collect();
    let inputs: Vec<Input> = bytes.iter().map(|(n, b)| Input::new(n, b)).collect();
    let t = Instant::now();
    let c = check(&inputs, &[], &o);
    let big_ms = t.elapsed().as_secs_f64() * 1e3;
    assert_eq!(c.pairs.len(), 10);
    assert!(big_ms < 30_000.0, "120 essays took {big_ms:.0} ms");

    // two theses of 400,000 characters with 20 shared passages
    let a = random_text(&mut r, 400_000);
    let mut b = random_text(&mut r, 400_000);
    let ac: Vec<char> = a.chars().collect();
    for k in 0..20 {
        let at = 10_000 + k * 19_000;
        let piece: String = ac[at..at + 200].iter().collect();
        b.push_str(&piece);
        b.push('\n');
        b.push_str(&random_text(&mut r, 2_000));
    }
    let t = Instant::now();
    let c = check(&[Input::new("a.txt", a.as_bytes()), Input::new("b.txt", b.as_bytes())], &[], &o);
    let long_ms = t.elapsed().as_secs_f64() * 1e3;
    assert_eq!(c.pairs.len(), 1);
    assert!(c.pairs[0].spans.len() >= 20, "{}", c.pairs[0].spans.len());
    assert!(long_ms < 30_000.0, "the theses took {long_ms:.0} ms");
    println!(
        "speed: P25 (40 essays, 4 formats, sheet left out) {p25_ms:.0} ms; 120 essays x 4,000 characters {big_ms:.0} ms; two theses of 400,000 characters, 20 shared passages {long_ms:.0} ms"
    );
}

/// What `f` gives and its milliseconds, under ten seconds.
fn timed<T>(what: &str, f: impl FnOnce() -> T) -> (T, f64) {
    let t = Instant::now();
    let got = f();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    assert!(ms < 10_000.0, "{what} took {ms:.0} ms");
    (got, ms)
}

/// FPDF, TCPDF and the tools that import pages with them give every page one dictionary with
/// all fonts and forms of the file, and a form may name it as its own.
#[test]
fn pdfs_that_share_their_resources() {
    let mut r = Rng(41);
    let mut line = |y: usize| show(60.0, y as f64, 11.0, &random_text(&mut r, 40).replace('\n', " "));
    let draw = |i: usize| format!("q /X{i} Do Q\n");
    let read = |pdf: &[u8]| input::load(pdf).map(|l| (l.text, l.unread)).unwrap();
    let forms: Vec<String> = (0..10).map(|i| line(780 - 20 * i)).collect();
    let all: String = (0..10).map(draw).collect();
    let plain = read(&pdf(&[forms.concat()]));

    // ten forms on a page that name the page's dictionary
    let shared = pdf_shared(std::slice::from_ref(&all), &forms, "/Resources 5 0 R");
    let (got, ring_ms) = timed("ten forms that share a dictionary", || read(&shared));
    assert_eq!(got, plain);

    // forms without one draw with the page's, one through another
    let through = |i: usize| if i < 2 { draw(i + 1) } else { String::new() };
    let nested: Vec<String> = (0..3).map(|i| forms[i].clone() + &through(i)).collect();
    assert_eq!(read(&pdf_shared(&[draw(0)], &nested, "")), read(&pdf(&[forms[..3].concat()])));

    // every form draws all of them: read as far as the limit, which is said
    let each: Vec<String> = forms.iter().map(|f| f.clone() + &all).collect();
    let shared = pdf_shared(&[all], &each, "/Resources 5 0 R");
    let (got, knot_ms) = timed("ten forms that draw one another", || read(&shared));
    assert!(got.1.is_some_and(|u| u.contains("1쪽 가운데 1쪽")), "cut without a word");

    // 800 imported pages, a form each
    let forms: Vec<String> = (0..800).map(|_| (0..40).map(|i| line(780 - 18 * i)).collect()).collect();
    let pages: Vec<String> = (0..800).map(draw).collect();
    let shared = pdf_shared(&pages, &forms, "/Resources << /Font << /F1 3 0 R >> >>");
    let (got, pages_ms) = timed("800 imported pages", || read(&shared));
    assert!(got == read(&pdf(&forms)), "the imported pages read otherwise");
    println!(
        "speed: PDFs: ten forms that share a dictionary {ring_ms:.0} ms, that draw one another {knot_ms:.0} ms; 800 imported pages {pages_ms:.0} ms"
    );
}

/// A web page cut or damaged so that no tag ends outside a quoted value.
#[test]
fn a_page_whose_tags_never_end() {
    let essay = random_text(&mut Rng(44), 60).replace('\n', " ");
    let page = format!("<p>{essay}</p>{}", "<a title=\">\" ".repeat(60_000));
    let (l, ms) = timed("a page of 60,000 tags that never end", || input::load(page.as_bytes()).unwrap());
    let letters = |s: &str| simdoc::normalize(s, &simdoc::Options::default()).0;
    assert_eq!(letters(&l.text), letters(&essay));
    println!("speed: a web page of 60,000 tags that never end {ms:.0} ms");
}

/// Ten long files that have 7,000 passages in common, each in an order of its own.
#[test]
fn long_files_with_much_in_common() {
    let mut r = Rng(42);
    let passages: Vec<String> = (0..7000).map(|_| random_text(&mut r, 40)).collect();
    let files: Vec<String> = (0..10)
        .map(|_| {
            let mut order: Vec<&String> = passages.iter().collect();
            (1..order.len()).rev().for_each(|i| order.swap(i, r.below(i + 1)));
            order.into_iter().map(|p| p.clone() + &random_text(&mut r, 10)).collect()
        })
        .collect();
    let names: Vec<String> = (0..10).map(|i| format!("{i}.txt")).collect();
    let inputs: Vec<Input> = names.iter().zip(&files).map(|(n, f)| Input::new(n, f.as_bytes())).collect();
    let (c, ms) = timed("ten files with 7,000 common passages", || check(&inputs, &[], &Options::default()));
    assert_eq!((c.pairs.len(), c.common.len()), (0, 7000));
    assert!(c.common.iter().all(|p| p.files.len() == 10));
    println!("speed: ten files with 7,000 common passages {ms:.0} ms");
}

/// 2,000 essays that each copied another piece of one long text.
#[test]
fn many_pairs_with_one_long_text() {
    let mut r = Rng(43);
    let source: Vec<String> = (0..2000).map(|_| random_text(&mut r, 600)).collect();
    let dir = std::env::temp_dir().join(format!("copycheck-long-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut files = vec![(String::from("source.txt"), source.concat())];
    for (i, s) in source.iter().enumerate() {
        let piece: String = s.chars().take(60).collect();
        files.push((format!("{i:04}.txt"), random_text(&mut r, 100) + &piece));
    }
    for (name, text) in &files {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let inputs: Vec<Input> = files.iter().map(|(n, t)| Input::new(n, t.as_bytes())).collect();
    let c = check(&inputs, &[], &Options::default());
    assert_eq!(c.pairs.len(), 2000);
    let (book, book_ms) = timed("a workbook of 2,000 pairs", || xlsx::workbook(&c));
    assert!(input::is_zip(&book));
    let (out, text_ms) = timed("a report of 2,000 pairs", || {
        std::process::Command::new(env!("CARGO_BIN_EXE_copycheck")).arg(&dir).output().unwrap()
    });
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap().matches("줄 ↔ ").count(), 2000);
    println!(
        "speed: 2,000 pairs with one text of 1,200,000 characters: workbook {book_ms:.0} ms, report {text_ms:.0} ms"
    );
}
