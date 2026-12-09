//! Workbooks written by the workspace's `ooxml` writer (the round 1 engine that the office
//! tools use to save their results) read back cell for cell.
//!
//! 400 workbooks of random tables: adversarial text (control characters, a literal
//! `_x000D_`, CR/LF/tab, leading and trailing spaces, emoji, NFD Hangul, U+FFFE, formula- and
//! date-like text, 1,000-character cells) and canonical numbers of up to 15 digits, in text
//! columns (`@`), header rows and colored cells. Every text comes back exactly as written;
//! every number's raw text is what was written and its shown text is the number as given
//! (the writer picks `0`, `0.0`, `0.00`, ... so that it shows in full).

use xlsxread::{SheetState, Value, Workbook};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const PIECES: &[&str] = &[
    "김민준",
    "주문",
    "010-1234-5678",
    "00123",
    "1-2",
    "1E5",
    "=SUM(A1:A3)",
    "+82",
    "TRUE",
    "#N/A",
    "_x000D_",
    "_x005F_",
    "_x",
    "\r\n",
    "\n",
    "\r",
    "\t",
    " ",
    "  ",
    "\u{1}",
    "\u{8}",
    "\u{1f}",
    "\u{7f}",
    "\u{fffe}",
    "😀",
    "👨\u{200d}👩\u{200d}👧",
    "\u{1112}\u{1161}\u{11ab}",
    "&amp;",
    "<b>",
    "\"'",
    "]]>",
    "é",
    "\u{a0}",
    "2026-12-09",
    "12:30",
    "1,000",
    "3.10",
    "₩",
    "%",
    "\u{feff}",
];

fn text(rng: &mut Rng) -> String {
    let mut s = String::new();
    match rng.below(20) {
        0 => {
            for _ in 0..1000 {
                s.push(char::from(b'a' + rng.below(26) as u8));
            }
        }
        _ => {
            for _ in 0..1 + rng.below(4) {
                s.push_str(PIECES[rng.below(PIECES.len())]);
            }
        }
    }
    s
}

fn number(rng: &mut Rng) -> String {
    loop {
        let digits = 1 + rng.below(15);
        let mut d: String = (0..digits).map(|_| char::from(b'0' + rng.below(10) as u8)).collect();
        let point = rng.below(digits + 4);
        let mut s = if point >= digits {
            d
        } else if point == 0 {
            // 0.000ddd
            let zeros = rng.below(4);
            while d.ends_with('0') {
                d.pop();
            }
            format!("0.{}{}", "0".repeat(zeros), d)
        } else {
            let (a, b) = d.split_at(point);
            format!("{a}.{b}")
        };
        if rng.below(3) == 0 {
            s.insert(0, '-');
        }
        // canonical or try again
        if ooxml::number_shape(&s).is_some() {
            return s;
        }
    }
}

enum Want {
    Empty,
    Text(String),
    Number(String),
}

#[test]
fn ooxml_writer_round_trip() {
    let mut rng = Rng(0x00dd_ba11_2026_1209);
    let (mut texts, mut numbers, mut sheets_seen) = (0usize, 0usize, 0usize);
    for _ in 0..400 {
        let mut w = ooxml::WorkbookWriter::new();
        let mut want: Vec<(String, Vec<Vec<Want>>)> = Vec::new();
        for s in 0..1 + rng.below(3) {
            let name = format!("표{s} {}", ["주문", "명단", "Sheet", "결과"][rng.below(4)]);
            let cols = 1 + rng.below(8);
            let text_columns: Vec<usize> = (0..cols).filter(|_| rng.below(4) == 0).collect();
            let header_rows = rng.below(2);
            w.start_sheet(&name, ooxml::SheetOptions { header_rows, text_columns, autofilter: rng.below(2) == 0 });
            let mut rows = Vec::new();
            for r in 0..rng.below(40) {
                let row: Vec<Want> = (0..cols)
                    .map(|_| match rng.below(10) {
                        0 => Want::Empty,
                        1..=5 => Want::Text(text(&mut rng)),
                        // header rows hold text, as a header does
                        _ if r < header_rows => Want::Text(text(&mut rng)),
                        _ => Want::Number(number(&mut rng)),
                    })
                    .collect();
                let values: Vec<ooxml::Value<'_>> = row
                    .iter()
                    .map(|c| match c {
                        Want::Empty => ooxml::Value::Empty,
                        Want::Text(t) => ooxml::Value::Text(t),
                        Want::Number(n) => ooxml::Value::Number(n),
                    })
                    .collect();
                if rng.below(3) == 0 {
                    let fills = [ooxml::Fill::None, ooxml::Fill::Added, ooxml::Fill::Removed, ooxml::Fill::Changed];
                    let styled: Vec<_> = values
                        .iter()
                        .map(|v| {
                            let look = ooxml::Look {
                                fill: fills[rng.below(4)],
                                bold: rng.below(2) == 0,
                                text: rng.below(3) == 0,
                            };
                            (*v, look)
                        })
                        .collect();
                    w.push_row_styled(&styled);
                } else {
                    w.push_row(&values);
                }
                rows.push(row);
            }
            want.push((name, rows));
        }
        let pkg = w.finish();
        assert!(pkg.report.is_clean(), "{:?}", pkg.report);
        let wb = Workbook::open(&|name: &str| pkg.part(name)).expect("ooxml output opens");
        assert!(!wb.date1904);
        assert_eq!(wb.sheets().len(), want.len());
        for (i, (name, rows)) in want.iter().enumerate() {
            let info = &wb.sheets()[i];
            assert_eq!((&info.name, info.state, info.index), (name, SheetState::Visible, i));
            sheets_seen += 1;
            let table = wb.read(i).expect("sheet reads");
            assert!(table.merged.is_empty());
            for (r, row) in rows.iter().enumerate() {
                for (c, cell) in row.iter().enumerate() {
                    let got = table.get(r, c);
                    let at = format!("sheet {name:?} row {r} col {c}");
                    match (cell, got) {
                        (Want::Empty, None) => {}
                        (Want::Empty, Some(g)) => assert_eq!(g.value, Value::Empty, "{at}"),
                        (Want::Text(t), Some(g)) => {
                            assert_eq!(g.value, Value::Str(t.clone()), "{at}");
                            assert_eq!(&g.display, t, "{at}");
                            texts += 1;
                        }
                        (Want::Number(n), Some(g)) => {
                            let Value::Num(v, raw) = &g.value else { panic!("{at}: {:?}", g.value) };
                            assert_eq!(raw, n, "{at}");
                            assert_eq!(*v, n.parse::<f64>().unwrap(), "{at}");
                            assert_eq!(&g.display, n, "{at}: shown text");
                            numbers += 1;
                        }
                        (_, None) => panic!("{at}: missing"),
                    }
                    assert!(got.is_none_or(|g| g.formula.is_none()));
                }
            }
            // nothing past the written rows
            assert!(table.rows.len() <= rows.len(), "sheet {name:?}");
        }
    }
    println!(
        "ooxml writer: 400 workbooks, {sheets_seen} sheets, {texts} texts and {numbers} numbers read back exactly"
    );
}
