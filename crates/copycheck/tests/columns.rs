//! PDF pages set in columns: the text is read down one column and then down the next, not
//! across them.
mod common;

use common::pdfw::{column, pdf, show};
use common::*;
use copycheck::{Check, Input, Options, check, input};

/// One paragraph of `n` letters.
fn essay(r: &mut Rng, n: usize) -> String {
    random_text(r, n).replace('\n', " ").trim_end().to_string()
}

/// Pages of `cols` columns `gap` points apart, on the first one under a title and a name line,
/// the right columns `shift` points lower.
fn in_columns(text: &str, cols: usize, gap: f64, size: f64, shift: f64) -> Vec<u8> {
    let (left, right, top, bottom) = (72.0, 523.0, 700.0, 90.0);
    let width = (right - left - gap * (cols - 1) as f64) / cols as f64;
    let per_line = (width / size) as usize;
    let rows = ((top - bottom) / (size * 1.6)) as usize;
    let letters: Vec<char> = text.chars().collect();
    let mut pages = Vec::new();
    for sheet in letters.chunks(per_line * rows * cols) {
        let mut page = String::new();
        if pages.is_empty() {
            page += &show(180.0, 780.0, 18.0, "나의 진로 탐색 보고서");
            page += &show(400.0, 740.0, 11.0, "2학년 3반 7번 김하나");
        }
        // the last page's columns are of one height, as before a new section
        let high = sheet.len().div_ceil(per_line).div_ceil(cols).min(rows);
        for (i, part) in sheet.chunks(per_line * high).enumerate() {
            let part: String = part.iter().collect();
            let x = left + (width + gap) * i as f64;
            page += &column(x, top - if i > 0 { shift } else { 0.0 }, size, per_line, &part);
        }
        pages.push(page);
    }
    pdf(&pages)
}

fn run(files: &[(&str, Vec<u8>)], sheets: &[(&str, Vec<u8>)]) -> Check {
    let inputs = |v: &[(&str, Vec<u8>)]| v.iter().map(|(n, b)| (n.to_string(), b.clone())).collect::<Vec<_>>();
    let (files, sheets) = (inputs(files), inputs(sheets));
    let a: Vec<Input> = files.iter().map(|(n, b)| Input::new(n, b)).collect();
    let b: Vec<Input> = sheets.iter().map(|(n, b)| Input::new(n, b)).collect();
    check(&a, &b, &Options::default())
}

fn normal(s: &str) -> String {
    simdoc::normalize(s, &simdoc::Options::default()).0
}

#[test]
fn an_essay_in_columns_is_the_essay() {
    let mut r = Rng(0xC01);
    let mut n = 0;
    for cols in [2, 3] {
        // 5 mm, 6 mm, 8 mm (Hangul's own), 1 cm, 1.25 cm (Word's own)
        for gap in [14.2, 17.0, 22.7, 28.3, 35.4] {
            for size in [9.0, 10.0, 11.0, 12.0] {
                for shift in [0.0, size * 0.8] {
                    let text = essay(&mut r, 2600);
                    let file = in_columns(&text, cols, gap, size, shift);
                    let got = normal(&input::load(&file).unwrap().text);
                    let page = format!("{cols} columns, {gap} pt apart, {size} pt, {shift} pt lower");
                    assert!(got.contains(&normal(&text)), "{page}");
                    let c = run(&[("원본.docx", docx_from_text(&text)), ("두 단.pdf", file)], &[]);
                    let p = &c.pairs[0];
                    assert_eq!((p.shared_chars, p.spans.len()), (normal(&text).chars().count(), 1), "{page}");
                    n += 1;
                }
            }
        }
    }
    println!("columns: {n} essays in PDFs of 2 and 3 columns are one passage with the same essay in .docx");
}

/// LibreOffice's page: essay s01 in two columns under its title.
#[test]
fn a_page_from_a_word_processor() {
    let file = read("columns.pdf");
    let (got, want) = (input::load(&file).unwrap().text, text("class/s01.txt"));
    assert_eq!(normal(&got), normal(&want));
    let c = run(&[("s01.docx", class_file("s01", "docx")), ("columns.pdf", file)], &[]);
    let p = &c.pairs[0];
    assert_eq!((p.shared_chars, p.spans.len()), (normal(&want).chars().count(), 1));
    println!("columns: LibreOffice's two-column page of s01 reads letter for letter as s01.txt");
}

/// What two essays took from a sheet in columns is left out as from any other sheet.
#[test]
fn a_sheet_in_columns_is_left_out() {
    let mut r = Rng(0xC02);
    let mut n = 0;
    for cols in [2, 3] {
        for _ in 0..20 {
            let sheet = essay(&mut r, 1500);
            let (from, len) = (r.below(1200), r.range(80, 200));
            let quote: String = sheet.chars().skip(from).take(len).collect();
            let [a, b] =
                [0, 1].map(|_| docx_from_text(&format!("{}\n{quote}\n{}", essay(&mut r, 300), essay(&mut r, 300))));
            let files = [("가.docx", a), ("나.docx", b)];
            assert_eq!(run(&files, &[]).pairs.len(), 1);
            let c = run(&files, &[("안내문.pdf", in_columns(&sheet, cols, 22.7, 10.0, 0.0))]);
            assert!(c.pairs.is_empty(), "{cols} columns, {len} letters from {from}: {:?}", c.pairs[0].spans);
            n += 1;
        }
    }
    println!("columns: a passage from an assignment sheet in 2 or 3 columns is no pair ({n} classes)");
}
