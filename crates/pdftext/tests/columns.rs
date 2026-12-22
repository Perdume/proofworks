//! Pages set in columns: what is read first, and what stays in rows. The pages
//! are content streams written here, in the order a word processor paints.
mod common;
use pdftext::{
    Encoding, FontInput, FontKind, Line, Mode, Options, PageInput, PageText, Part, Resources,
    WItem, columns, lines, page, tables,
};

/// Text at (x, y) in a Korean font whose codes are Unicode.
fn show(x: f64, y: f64, size: f64, text: &str) -> String {
    let hex: String = text.encode_utf16().map(|u| format!("{u:04X}")).collect();
    format!("BT /F1 {size} Tf {x} {y} Td <{hex}> Tj ET\n")
}

fn read(content: &str, rotate: i32) -> PageText {
    let font = FontInput {
        subtype: FontKind::Type0,
        base_font: b"Batang".to_vec(),
        encoding: Encoding::CMapName(b"UniKS-UCS2-H".to_vec()),
        cid_widths: vec![WItem::Num(1.0), WItem::Num(95.0), WItem::Num(500.0)],
        cid_system_info: Some((b"Adobe".to_vec(), b"Korea1".to_vec(), 1)),
        ..FontInput::default()
    };
    let p = PageInput {
        media_box: [0.0, 0.0, 595.0, 842.0],
        rotate,
        content: content.as_bytes().to_vec(),
        resources: Resources {
            fonts: vec![(b"F1".to_vec(), font)],
            ..Resources::default()
        },
    };
    page(&p, &Options::default())
}

fn parts(t: &PageText) -> Vec<Part> {
    columns(t, lines(t), &tables(t, Mode::Lattice))
}

/// The lines in the order they are read, and which parts are columns.
fn order(t: &PageText) -> (Vec<String>, Vec<bool>) {
    let p = parts(t);
    let text = |l: &Line| l.text.trim().to_string();
    let all = p.iter().flat_map(|q| q.lines.iter().map(text)).collect();
    (all, p.iter().map(|q| q.column).collect())
}

/// The letters in the order they are read, however the lines fall.
fn joined(lines: &[String]) -> String {
    common::squash(&lines.concat())
}

/// `n` lines of `letters` letters, each told from the others.
fn words(name: &str, n: usize, letters: usize) -> Vec<String> {
    let line = |i: usize| {
        let s = format!("{name}{:02}{}", i + 1, "가나다라마바사 ".repeat(9));
        s.chars().take(letters).collect::<String>()
    };
    (0..n).map(|i| line(i).trim().to_string()).collect()
}

/// How wide a line of [`words`] is, in font sizes.
fn em(s: &str) -> f64 {
    let wide = |c: char| if c.is_ascii() { 0.5 } else { 1.0 };
    s.chars().map(wide).sum()
}

/// Lines of text from (x, y) down.
fn block(x: f64, y: f64, size: f64, ls: &[String]) -> String {
    let at = |i: usize| y - i as f64 * size * 1.6;
    let line = |(i, s): (usize, &String)| show(x, at(i), size, s);
    ls.iter().enumerate().map(line).collect()
}

#[test]
fn a_column_is_read_to_its_end() {
    let title = "두 단으로 짠 보고서의 긴 제목이 가운데를 지난다";
    let end = "아래에는 다시 쪽 너비로 쓴 문단이 한 줄로 이어진다";
    let mut n = 0;
    for size in [8.0, 10.0, 12.0] {
        for gap in [size, 14.2, 22.7, 35.4] {
            // a column's lines may stand between those of the one before
            for lower in [0.0, 0.2, 0.5, 0.9] {
                for cols in [2, 3, 4] {
                    let wide = (451.0 - gap * (cols - 1) as f64) / cols as f64;
                    let letters = (wide / size) as usize;
                    let mut s = show(130.0, 780.0, 14.0, title);
                    s += &show(480.0, 750.0, 10.0, "김하나");
                    let mut want = vec![title.to_string(), "김하나".to_string()];
                    let mut x = 72.0;
                    for i in 0..cols {
                        // the last column of a text can be one line
                        let high = if i + 1 < cols { 20 } else { 1 };
                        let mut ls = words(["가", "나", "다", "라"][i], high, letters);
                        let edge = em(&ls[0]) * size;
                        let y = 700.0 - if i % 2 == 1 { lower * size } else { 0.0 };
                        if high > 1 {
                            // one line sticks out into the gutter
                            ls[2] += "1";
                        }
                        s += &block(x, y, size, &ls);
                        if high > 1 {
                            // and one ends in a small digit under its baseline
                            let low = y - 5.0 * size * 1.6 - 0.2 * size;
                            s += &show(x + edge, low, 0.7 * size, "2");
                            ls[5] += "2";
                        }
                        want.extend(ls);
                        x += edge + gap;
                    }
                    s += &show(72.0, 300.0, 11.0, end);
                    want.push(end.to_string());
                    let label = format!("{cols} columns {gap} apart, {size} pt, {lower} lower");
                    let (got, column) = order(&read(&s, 0));
                    assert_eq!(got, want, "{label}");
                    let mut set = vec![true; cols + 2];
                    (set[0], set[cols + 1]) = (false, false);
                    assert_eq!(column, set, "{label}");
                    n += 1;
                }
            }
        }
    }
    println!("columns: {n} pages of 2 to 4 columns under a title are read a column at a time");
}

/// Two pages of columns with a short heading between them, a wide line in the
/// middle, a page turned by /Rotate, a line painted late, and a heading beside
/// its text.
#[test]
fn sections_and_turned_pages() {
    let [a, b, c, d] = ["가", "나", "다", "라"].map(|n| words(n, 8, 21));
    let head = vec!["2. 본론".to_string()];
    let page = |between: &[String]| {
        block(72.0, 560.0, 10.0, &a)
            + &block(310.0, 560.0, 10.0, &b)
            + &block(72.0, 400.0, 10.0, between)
            + &block(72.0, 350.0, 10.0, &c)
            + &block(310.0, 350.0, 10.0, &d)
    };
    let all = |between: &[String]| [&a, &b, between, &c, &d].concat();
    assert_eq!(order(&read(&page(&head), 0)).0, all(&head));
    let wide = words("넓은 줄", 2, 45);
    let (got, column) = order(&read(&page(&wide), 0));
    assert_eq!(got, all(&wide));
    assert_eq!(column, [true, true, false, true, true]);
    // drawn up the page, and level again as it is shown
    let turned = format!("q 0 1 -1 0 595 0 cm\n{}Q", page(&wide));
    assert_eq!(order(&read(&turned, 90)).0, all(&wide));
    // a line of the first column painted last, a filled-in field say
    let (a, b) = (words("가", 16, 21), words("나", 16, 21));
    let mut without = a.clone();
    without[4] = " ".into();
    let late = show(72.0, 560.0 - 4.0 * 16.0, 10.0, &a[4]);
    let s = block(72.0, 560.0, 10.0, &without) + &block(310.0, 560.0, 10.0, &b) + &late;
    assert_eq!(order(&read(&s, 0)).0, [a, b].concat());
    // a heading in the margin, painted before the text it stands beside or after
    let head = ["사업의 목적과", "기대 효과"].map(String::from);
    let text = words("글", 6, 36);
    let h = block(72.0, 560.0, 10.0, &head);
    let x = block(180.0, 560.0, 10.0, &text);
    for s in [format!("{h}{x}"), format!("{x}{h}")] {
        assert_eq!(
            joined(&order(&read(&s, 0)).0),
            joined(&[&head[..], &text].concat())
        );
    }
    println!(
        "columns: a heading or a wide line between two sections, a page turned by /Rotate, \
         a line painted late, a heading beside its text"
    );
}

/// What is painted row by row stays in rows, whatever lines up in it.
#[test]
fn rows_stay_rows() {
    let cells = |x: [f64; 3], letters: [usize; 3]| -> Vec<String> {
        let c = [0, 1, 2].map(|i| words(["가", "나", "다"][i], 24, letters[i]));
        let at = |r: usize| 760.0 - r as f64 * 16.0;
        (0..24 * 3)
            .map(|k| show(x[k % 3], at(k / 3), 10.0, &c[k % 3][k / 3]))
            .collect()
    };
    let table = cells([72.0, 230.0, 390.0], [14, 14, 14]);
    let up: Vec<String> = table.rchunks(3).map(|row| row.concat()).collect();
    let numbers: Vec<String> = (1..=9).map(|i| format!("{i}.")).collect();
    let pages = [
        ("a table without rulings", table.concat()),
        ("the same painted from its last row up", up.concat()),
        (
            "a list with tabs",
            cells([72.0, 120.0, 460.0], [3, 30, 5]).concat(),
        ),
        // the numbers first, then the items
        (
            "numbers",
            block(72.0, 700.0, 10.0, &numbers) + &block(90.0, 700.0, 10.0, &words("항목", 9, 40)),
        ),
        (
            "a paragraph",
            block(72.0, 700.0, 10.0, &words("문단", 40, 44)),
        ),
        // over the line, under it, then what it equals
        (
            "a fraction",
            show(100.0, 700.0, 10.0, "사과와 배의 무게를 더한 값")
                + &show(135.0, 686.0, 10.0, "사과와 배의 수")
                + &show(260.0, 693.0, 10.0, "= 한 개의 평균 무게"),
        ),
        (
            "a line with two long indices",
            show(72.0, 700.0, 10.0, "물건마다 낸 값의 합은")
                + &show(80.0, 694.5, 6.0, "첫째부터 마지막까지")
                + &show(260.0, 700.0, 10.0, "저울로 잰 무게의 합과")
                + &show(266.0, 694.5, 6.0, "첫째부터 마지막까지"),
        ),
        // no two begin at one edge
        (
            "the labels of a drawing",
            show(100.0, 700.0, 10.0, "첫째 상자에 든 것")
                + &show(72.0, 680.0, 10.0, "둘째 상자에 든 것")
                + &show(130.0, 660.0, 10.0, "셋째 상자에 든 것")
                + &show(86.0, 640.0, 10.0, "넷째 상자에 든 것")
                + &show(300.0, 700.0, 10.0, "상자 넷을 실은 수레"),
        ),
    ];
    for (name, content) in &pages {
        let t = read(content, 0);
        let p = parts(&t);
        assert_eq!(p.len(), 1, "{name}");
        assert_eq!((&p[0].lines, p[0].column), (&lines(&t), false), "{name}");
    }
    println!(
        "columns: {} pages painted row by row stay in rows",
        pages.len()
    );
}

/// A cell of several lines is read to its end, as in the document. In a table
/// drawn with rulings the cells are known: no gutter runs through it.
#[test]
fn cells_and_ruled_tables() {
    let (mut s, mut want) = (String::new(), Vec::new());
    for (i, (q, a)) in [(1, 4), (2, 3), (3, 1)].into_iter().enumerate() {
        let y = 760.0 - i as f64 * 80.0;
        let q = words(&format!("물음{i}"), q, 14);
        let a = words(&format!("답{i}"), a, 26);
        s += &(block(72.0, y, 10.0, &q) + &block(240.0, y, 10.0, &a));
        want.extend([q, a].concat());
    }
    // the only line of a question and the first of its answer are one row
    assert_eq!(joined(&order(&read(&s, 0)).0), joined(&want));

    // the same rows ruled, in the first of two columns
    let rule = |x0: f64, y0: f64, x1: f64, y1: f64| format!("{x0} {y0} m {x1} {y1} l S\n");
    let cells = |x: f64, y: f64| {
        let mut s = String::new();
        for r in 0..2 {
            let y = y - r as f64 * 56.0;
            s += &block(x + 4.0, y - 14.0, 10.0, &words("왼", 3, 8));
            s += &block(x + 114.0, y - 14.0, 10.0, &words("오", 3, 8));
        }
        s += &(0..3)
            .map(|r| rule(x, y - r as f64 * 56.0, x + 220.0, y - r as f64 * 56.0))
            .collect::<String>();
        s + &(0..3)
            .map(|c| rule(x + c as f64 * 110.0, y, x + c as f64 * 110.0, y - 112.0))
            .collect::<String>()
    };
    let t = read(&cells(72.0, 700.0), 0);
    assert_eq!(tables(&t, Mode::Lattice).len(), 1);
    assert_eq!(
        parts(&t),
        [Part {
            lines: lines(&t),
            column: false
        }]
    );
    let (a, b) = (words("가", 10, 21), words("나", 20, 21));
    let two = block(72.0, 760.0, 10.0, &a[..3])
        + &cells(72.0, 700.0)
        + &block(72.0, 560.0, 10.0, &a[3..])
        + &block(310.0, 760.0, 10.0, &b);
    let p = parts(&read(&two, 0));
    assert_eq!(p.len(), 2);
    let text = |q: &Part| q.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>();
    let first = text(&p[0]);
    assert_eq!((&first[..3], &first[3 + 6..]), (&a[..3], &a[3..]));
    assert_eq!(text(&p[1]), b);
    println!("columns: cells of several lines, a ruled table alone and inside a column");
}

/// The parts hold each line's glyphs once, on every fixture.
#[test]
fn nothing_is_lost() {
    let (mut n, mut set) = (0, 0);
    for f in common::dumps() {
        for t in common::run(&common::pages(&f), &Options::default()) {
            let glyphs = |ls: &[Line]| {
                ls.iter()
                    .flat_map(|l| l.chars.clone())
                    .collect::<Vec<u32>>()
            };
            let p = parts(&t);
            let mut got: Vec<u32> = p.iter().flat_map(|q| glyphs(&q.lines)).collect();
            let mut all = glyphs(&lines(&t));
            for v in [&mut got, &mut all] {
                v.retain(|i| *i != u32::MAX);
                v.sort_unstable();
            }
            assert_eq!(got, all, "{f}");
            n += 1;
            set += usize::from(p.len() > 1);
        }
    }
    println!("columns: every glyph once on {n} fixture pages, {set} of them in columns");
}
