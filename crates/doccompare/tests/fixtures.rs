//! The fixture pairs: one service contract, two versions, written as .txt (UTF-8 and CP949),
//! .docx (python-docx, LibreOffice, by hand with automatic article numbers), .hwpx
//! (python-hwpx), .odt (LibreOffice), .hwp (hwp5read's writer), .pdf (LibreOffice's export, and
//! v2 on A5 pages with a header and page numbers), and with tracked changes (Word,
//! LibreOffice, python-hwpx). `research/doccompare/make_fixtures.py` wrote them from
//! one list of edits.
//!
//! Every old-version file against every new-version file gives the same change list
//! (`tests/data/expected.tsv`), with the same places; files of one version compare equal.
mod common;

use common::*;
use doccompare::{Input, Kind, Options, Tracked, compare, csv, json, report, view};

const OLD: [&str; 7] = [
    "contract-v1.txt",
    "contract-v1.docx",
    "contract-v1-numbered.docx",
    "contract-v1.hwpx",
    "contract-v1.odt",
    "contract-v1.hwp",
    "contract-v1.pdf",
];
const NEW: [&str; 10] = [
    "contract-v2.txt",
    "contract-v2.docx",
    "contract-v2-lo.docx",
    "contract-v2.hwpx",
    "contract-v2.odt",
    "contract-v2.hwp",
    "contract-v2.pdf",
    "contract-v2-paged.pdf",
    "contract-tracked.docx",
    "contract-tracked.odt",
];

fn expected() -> (Vec<String>, Vec<String>) {
    let t = String::from_utf8(read("expected.tsv")).unwrap();
    let mut canon = Vec::new();
    let mut wheres = Vec::new();
    for line in t.lines().filter(|l| !l.starts_with('#')) {
        let (w, rest) = line.split_once('\t').unwrap();
        wheres.push(w.to_string());
        canon.push(rest.to_string());
    }
    (canon, wheres)
}

#[test]
fn hwp_fixtures_are_current() {
    // contract-v{1,2}.hwp are written from the text fixtures by hwp5read's test writer;
    // DOCCOMPARE_WRITE_HWP=1 rewrites them.
    for v in ["v1", "v2"] {
        let t = hanenc::detect::decode_auto(&read(&format!("contract-{v}.txt"))).1.text;
        let made = hwp_from_text(&t.replace("\r\n", "\n"));
        let path = data(&format!("contract-{v}.hwp"));
        if std::env::var_os("DOCCOMPARE_WRITE_HWP").is_some() {
            std::fs::write(&path, &made).unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), made, "contract-{v}.hwp is stale: run with DOCCOMPARE_WRITE_HWP=1");
    }
}

#[test]
fn every_format_pair_finds_the_same_changes() {
    let (want, want_where) = expected();
    let o = Options::default();
    let mut pairs = 0;
    for a in OLD {
        for b in NEW {
            let c = cmp(a, b, &o);
            assert_eq!(canon(&c), want, "{a} vs {b}");
            let w = wheres(&c);
            for (k, (got, exp)) in w.iter().zip(&want_where).enumerate() {
                // text has no headings: the title paragraph has no section label there
                if exp.starts_with("용역계약서") && (a.ends_with(".txt") || a.ends_with(".hwp")) {
                    continue;
                }
                assert_eq!(got, exp, "{a} vs {b}: place of change {}", k + 1);
            }
            pairs += 1;
        }
    }
    let c = cmp("contract-v1.docx", "contract-v2.hwpx", &o);
    let s = c.stats();
    assert_eq!(
        (
            s.count(doccompare::Class::Amount),
            s.count(doccompare::Class::Date),
            s.count(doccompare::Class::Period),
            s.count(doccompare::Class::Ratio)
        ),
        (3, 3, 3, 3)
    );
    assert_eq!(c.key_changes().count(), 12);
    assert_eq!(c.changes.iter().filter(|x| x.in_table).count(), 5);
    let mv = c.changes.iter().find(|x| x.kind == Kind::Move).unwrap();
    assert_eq!(mv.from_ko.as_deref(), Some("제7조(지체상금)"));
    println!(
        "fixtures: {pairs} old × new format pairs (txt, docx ×3, hwpx, odt, hwp, pdf ×2, tracked docx/odt) give the same {} changes and places",
        want.len()
    );
}

#[test]
fn one_version_in_every_format_compares_equal() {
    let o = Options::default();
    let reject = Options { tracked: Tracked::Reject, ..Options::default() };
    let mut n = 0;
    let v1: Vec<(&str, Options)> = OLD
        .iter()
        .map(|f| (*f, o))
        .chain([("contract-tracked.docx", reject), ("contract-tracked.odt", reject), ("contract-tracked.hwpx", reject)])
        .collect();
    let v2: Vec<(&str, Options)> = NEW.iter().map(|f| (*f, o)).collect();
    for group in [&v1, &v2] {
        for (a, oa) in group.iter() {
            for (b, ob) in group.iter() {
                if a >= b {
                    continue;
                }
                let sa = doccompare::read_side(&Input::file(a, &read(a)), oa).unwrap();
                let sb = doccompare::read_side(&Input::file(b, &read(b)), ob).unwrap();
                let c = doccompare::compare_sides(sa, sb, &o);
                assert!(c.changes.is_empty(), "{a} vs {b}: {:?}", canon(&c));
                n += 1;
            }
        }
    }
    // tracked changes counted where a reader sees them (an insertion right after a deletion is
    // one replacement): Word's file has 7 paragraph edits, an inserted paragraph, a move (two
    // places) and the table cells (not counted: a cell is text without marks)
    let c = cmp("contract-v1.txt", "contract-tracked.docx", &o);
    assert_eq!(c.b.tracked, 11);
    assert!(c.notes_ko()[0].contains("변경 추적 표시가 11곳"));
    let lo = cmp("contract-v1.txt", "contract-tracked.odt", &o);
    assert_eq!(lo.b.tracked, 11);
    // python-hwpx's tracked replacements: accepted = the seven paragraph edits
    let c = cmp("contract-v1.txt", "contract-tracked.hwpx", &o);
    assert_eq!(c.b.tracked, 7);
    let edits: Vec<String> = canon(&c);
    let (want, _) = expected();
    let paragraph_edits: Vec<String> = want
        .iter()
        .filter(|l| l.starts_with("replace") && !l.contains('%') && !l.contains("일\t14일"))
        .cloned()
        .collect();
    // the table cells were not tracked in python-hwpx's file
    assert_eq!(edits.len(), 8, "{edits:#?}");
    for e in &edits {
        assert!(paragraph_edits.contains(e), "{e}");
    }
    println!(
        "fixtures: {n} same-version pairs equal (tracked changes: Word 11, LibreOffice 11, python-hwpx 7; rejected readings = the old version)"
    );
}

#[test]
fn views_cover_both_versions() {
    for (a, b) in [
        ("contract-v1.docx", "contract-v2.hwpx"),
        ("contract-v1.txt", "contract-v2.txt"),
        ("contract-v1.hwp", "contract-tracked.odt"),
    ] {
        let c = cmp(a, b, &Options::default());
        // rows partition both unit lists
        let rows = view::rows(&c);
        let (mut ea, mut eb) = (0, 0);
        for (ra, rb) in &rows {
            assert_eq!((ra.start, rb.start), (ea, eb), "{a} vs {b}: rows are contiguous");
            ea = ra.end;
            eb = rb.end;
        }
        assert_eq!((ea, eb), (c.a.lin.units.len(), c.b.lin.units.len()));
        let side = view::side(&c);
        let inline = view::inline(&c, false);
        for ch in &c.changes {
            let tag = format!("data-c=\"{}\"", ch.n);
            assert!(side.contains(&tag), "{a} vs {b}: change {} not in the side view", ch.n);
            assert!(inline.contains(&tag), "{a} vs {b}: change {} not inline", ch.n);
        }
        // the text of each side is in its column of the side view, once, in order
        let strip = |h: &str| {
            let mut h = h.to_string();
            for (open, close) in [
                ("<span class=\"tl\">", "</span>"),
                ("<div class=\"skip\">", "</div>"),
                ("<span class=\"tag\">", "</span>"),
            ] {
                while let Some(i) = h.find(open) {
                    let j = i + h[i..].find(close).unwrap() + close.len();
                    h.replace_range(i..j, "");
                }
            }
            let mut out = String::new();
            let mut in_tag = false;
            for ch in h.chars() {
                match ch {
                    '<' => in_tag = true,
                    '>' => in_tag = false,
                    c if !in_tag => out.push(c),
                    _ => {}
                }
            }
            out.replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#39;", "'")
                .replace("&amp;", "&")
        };
        for (lin, cls) in [(&c.a.lin, "a"), (&c.b.lin, "b")] {
            let mut got = String::new();
            for piece in side.split(&format!("<div class=\"col {cls}\">")).skip(1) {
                let body = piece.split("<div class=\"col ").next().unwrap();
                got.push_str(&strip(body));
            }
            let want: String = lin.units.iter().map(|u| &lin.text[u.start..u.end]).collect();
            let squeeze = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            assert_eq!(squeeze(&got), squeeze(&want), "{a} vs {b}: column {cls}");
        }
        // balanced markup
        for v in [&side, &inline] {
            for t in ["div", "p", "del", "ins", "span"] {
                assert_eq!(
                    v.matches(&format!("<{t}")).count() - if t == "p" { v.matches("<pre").count() } else { 0 },
                    v.matches(&format!("</{t}>")).count(),
                    "{a} vs {b}: <{t}>"
                );
            }
        }
    }
    println!("views: rows partition both versions, every change marked in both views, markup balanced");
}

#[test]
fn report_and_csv() {
    let c = cmp("contract-v1.docx", "contract-v2.hwpx", &Options::default());
    let r = report::html(&c, Some("2026. 12. 9. 15:30"));
    assert!(r.starts_with("<!DOCTYPE html>"));
    assert!(r.contains("Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\""));
    for bad in ["http:", "https:", "//", "<script", "url(", "@import", "src=", "<link"] {
        let n = r.matches(bad).count();
        // `//` appears only inside the CSP-free text? It must not appear at all.
        assert_eq!(n, 0, "report contains {bad:?}");
    }
    for ch in &c.changes {
        assert!(r.contains(&format!("id=\"c{}\"", ch.n)), "anchor of change {}", ch.n);
        assert!(r.contains(&format!("href=\"#c{}\"", ch.n)));
    }
    assert!(r.contains("바뀐 곳 16곳, 그중 꼭 확인할 곳 12곳"));
    assert!(r.contains("2026. 12. 9. 15:30"));
    assert_eq!(report::html(&c, None), report::html(&c, None), "same inputs, same bytes");
    let csv = String::from_utf8(csv::changes(&c)).unwrap();
    assert!(csv.starts_with("\u{FEFF}번호,종류,분류,꼭 확인,위치"));
    assert_eq!(csv.matches("\r\n").count(), c.changes.len() + 1);
    assert!(csv.contains("4,바꿈,금액,예,제4조(계약 금액),,\"9,400,000원\",\"9,900,000원\""), "{csv}");
    // formula-looking cells are defused, numbers are not
    let old = "=HYPERLINK(\"x\")\n-10%\n@SUM(A1)\n+82 10\n";
    let new = "=HYPERLINK(\"y\")\n-20%\n@SUM(A2)\n+82 11\n";
    let c = compare(&Input::paste(old), &Input::paste(new), &Options::default()).unwrap();
    let csv = String::from_utf8(csv::changes(&c)).unwrap();
    assert!(!csv.contains(",=") && !csv.contains(",@") && !csv.contains(",\"=") && !csv.contains(",\"@"), "{csv}");
    println!("report: no external address, CSP, {} anchors; csv: BOM, CRLF, formula cells defused", 16);
}

#[test]
fn json_meta_shape() {
    let c = cmp("contract-v1.hwp", "contract-v2.docx", &Options::default());
    let j = json::meta(&c, true);
    for k in [
        "\"a\":{\"name\":\"contract-v1.hwp\"",
        "\"format\":\"hwp\"",
        "\"stats\":{\"changes\":16,\"key\":12",
        "\"side\":\"<div class=\\\"sv\\\">",
        "\"inline\":\"<div class=\\\"iv\\\">",
        "\"where\":\"제4조(계약 금액)\"",
    ] {
        assert!(j.contains(k), "missing {k}");
    }
    let o = json::parse_options(
        "{\"ignore_space\":false,\"ignore_number_format\":true,\"ignore_line_breaks\":true,\"moves\":false,\"tracked\":\"reject\",\"date\":\"2026. 1. 2. \\uD55C\\u0022\"}",
    );
    assert_eq!(
        o,
        Options {
            ignore_space: false,
            ignore_number_format: true,
            ignore_line_breaks: true,
            moves: false,
            tracked: Tracked::Reject
        }
    );
    assert_eq!(
        json::string_field("{\"date\":\"2026. 1. 2. \\uD55C\\u0022\"}", "date").as_deref(),
        Some("2026. 1. 2. 한\"")
    );
}

#[test]
fn options_change_what_is_reported() {
    let a = "제4조(계약 금액) 금 9,400,000원으로 한다.\n제5조 계좌 이체로 지급한다.";
    let b = "제4조(계약 금액) 금 9400000원으로 한다.\n제5조 계좌이체로 지급한다.";
    let c = compare(&Input::paste(a), &Input::paste(b), &Options::default()).unwrap();
    assert_eq!(canon(&c), ["replace\tformat\t9,400,000원으로\t9400000원으로"]);
    let o = Options { ignore_number_format: true, ..Options::default() };
    assert!(compare(&Input::paste(a), &Input::paste(b), &o).unwrap().changes.is_empty());
    let o = Options { ignore_space: false, ..Options::default() };
    assert_eq!(compare(&Input::paste(a), &Input::paste(b), &o).unwrap().changes.len(), 2);
    // text copied out of a PDF: lines wrapped at other places
    let pdf_a = "제1조(목적) 이 계약은 갑이 을에게 맡기는\n용역의 범위를 정한다.\n\n제2조(대금) 금 100원";
    let pdf_b = "제1조(목적) 이 계약은 갑이\n을에게 맡기는 용역의 범위를 정한다.\n\n제2조(대금) 금 200원";
    let o = Options { ignore_line_breaks: true, ..Options::default() };
    let c = compare(&Input::paste(pdf_a), &Input::paste(pdf_b), &o).unwrap();
    assert_eq!(canon(&c), ["replace\tamount\t100원\t200원"]);
    // moves off: a deletion and an insertion
    let o = Options { moves: false, ..Options::default() };
    let c = cmp("contract-v1.txt", "contract-v2.txt", &o);
    assert!(c.changes.iter().all(|x| x.kind != Kind::Move));
    // the paragraph that left 제7조 is a deletion; where it arrived it replaces the
    // paragraph deleted from 제9조
    assert_eq!(c.changes.len(), 16);
    assert_eq!(c.changes.iter().filter(|x| x.kind == Kind::Delete).count(), 1);
}

#[test]
fn a_word_file_and_its_pdf_compare_equal() {
    // the Word file on A5 pages with a header and page numbers, and LibreOffice's PDF of it:
    // the PDF is read without what repeats on every page, the Word file without its header
    // and footer, and both say so
    let c = cmp("contract-v2-paged.docx", "contract-v2-paged.pdf", &Options::default());
    assert!(c.changes.is_empty(), "{:?}", canon(&c));
    let notes = c.notes_ko();
    assert!(notes.iter().any(|n| n.starts_with("옛 판: 머리말·꼬리말은 빼고")), "{notes:?}");
    assert!(notes.iter().any(|n| n.starts_with("새 판: 쪽마다 되풀이되는") && n.contains("4줄")), "{notes:?}");
    // two Word files keep their headers and footers
    let c = cmp("contract-v2.docx", "contract-v2-paged.docx", &Options::default());
    assert!(c.changes.iter().any(|x| x.new.contains("대외비")), "{:?}", canon(&c));
}
