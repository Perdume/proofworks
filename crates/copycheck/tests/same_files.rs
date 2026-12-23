//! The same file handed in twice is the strongest finding there is: it is never dropped as "a
//! file given twice", it is told apart by its archive or by its number, and it is reported even
//! when nothing in it can be compared.
mod common;

use common::*;
use copycheck::{Check, Input, Options, check, json, xlsx};
use std::collections::BTreeSet;

const REPORT: &str =
    "나는 이 책을 읽고 주인공이 끝까지 친구를 믿은 까닭을 오래 생각했다. 거짓말을 한 친구를 다시 믿는 일은 어렵다.";
const OTHER: &str =
    "도서관에서 고른 소설은 바닷가 마을 이야기였다. 등대를 지키는 할머니의 말투가 우리 할머니와 닮아서 좋았다.";

fn names(c: &Check) -> Vec<&str> {
    c.docs.iter().map(|d| d.name.as_str()).collect()
}

/// A learning platform hands out one archive per student, and everyone's file has the name the
/// teacher asked for.
#[test]
fn the_same_file_in_two_students_archives() {
    let entry = |text: &str| zip(&[(String::from("독후감.txt"), text.as_bytes().to_vec())], true);
    let (a, b, c3) = (entry(REPORT), entry(OTHER), entry(REPORT));
    let inputs =
        [Input::new("20101 김하나.zip", &a), Input::new("20102 이두리.zip", &b), Input::new("20103 박세찬.zip", &c3)];
    let c = check(&inputs, &[], &Options::default());
    assert_eq!(
        names(&c),
        ["20101 김하나.zip/독후감.txt", "20102 이두리.zip/독후감.txt", "20103 박세찬.zip/독후감.txt"]
    );
    assert_eq!(c.pairs.len(), 1);
    assert!((c.pairs[0].a, c.pairs[0].b) == (0, 2) && c.identical(&c.pairs[0]) && c.same_file(&c.pairs[0]));
    assert_eq!(c.same_files, [["20101 김하나.zip/독후감.txt", "20103 박세찬.zip/독후감.txt"]]);
    assert!(!c.ok());
    let line = json::line(&c, &[], false);
    assert!(json_ok(&line), "{line}");
    assert_eq!(line.matches("\"rule\":\"copycheck/same-file\"").count(), 1, "{line}");
    assert!(line.contains("\"same_file\":true"), "{line}");
    // the two of them alone are still two files
    let c = check(&[inputs[0].clone(), inputs[2].clone()], &[], &Options::default());
    assert_eq!((c.docs.len(), c.pairs.len(), c.same_files.len()), (2, 1, 1));
    println!("same files: one file in two students' archives: both kept with the archive's name, one pair, said");
}

/// Two files with one name and the same bytes (dropped from two folders: a browser gives no
/// path) are two files; two with one name and other bytes keep their own numbers.
#[test]
fn one_name_twice() {
    let o = Options::default();
    let (a, b) = (REPORT.as_bytes(), OTHER.as_bytes());
    let c = check(&[Input::new("독후감.txt", a), Input::new("독후감.txt", a)], &[], &o);
    assert_eq!(names(&c), ["독후감.txt", "독후감.txt (2)"]);
    assert_eq!((c.pairs.len(), c.same_files.len()), (1, 1));
    // the numbers never land on a name that is taken, and do not depend on the order given
    let files = [("a.txt", a), ("a.txt", b), ("a.txt (2)", a), ("a.txt", a)];
    let inputs: Vec<Input> = files.iter().map(|(n, b)| Input::new(n, b)).collect();
    let mut back = inputs.clone();
    back.reverse();
    let (c, d) = (check(&inputs, &[], &o), check(&back, &[], &o));
    assert_eq!(names(&c).into_iter().collect::<BTreeSet<_>>().len(), 4, "{:?}", names(&c));
    assert_eq!(names(&c), names(&d));
    let texts = |c: &Check| (0..4).map(|i| c.corpus.text(i).to_string()).collect::<Vec<_>>();
    assert_eq!(texts(&c), texts(&d));
    println!("same files: one name twice is two files with their own numbers, whatever the order");
}

/// Files whose text cannot be compared, or is too short for a passage, are still the same file.
#[test]
fn files_with_nothing_to_compare() {
    let photo = b"\xFF\xD8\xFF\xE0\x00\x10JFIF\x00\x01 a photo of an essay".to_vec();
    let scan = read("class/scan.pdf");
    let short = "2학년 3반".as_bytes();
    let inputs = [
        Input::new("김하나.jpg", &photo),
        Input::new("이두리.jpg", &photo),
        Input::new("김하나.pdf", &scan),
        Input::new("박세찬.pdf", &scan),
        Input::new("이두리.pdf", &scan),
        Input::new("김하나.txt", short),
        Input::new("이두리.txt", short),
        // no evidence: files with nothing in them
        Input::new("김하나.md", b""),
        Input::new("이두리.md", b""),
    ];
    let c = check(&inputs, &[], &Options::default());
    assert!(c.pairs.is_empty());
    let mut got = c.same_files.clone();
    got.sort();
    let want: [&[&str]; 3] =
        [&["김하나.jpg", "이두리.jpg"], &["김하나.pdf", "박세찬.pdf", "이두리.pdf"], &["김하나.txt", "이두리.txt"]];
    assert_eq!(got, want);
    let line = json::line(&c, &[], false);
    assert!(json_ok(&line));
    assert_eq!(line.matches("\"rule\":\"copycheck/same-file\"").count(), 3, "{line}");
    assert!(!xlsx::workbook(&c).is_empty());
    // only the same short note, everything read: no pair, and still not a clean result
    let c = check(&inputs[5..7], &[], &Options::default());
    assert!(c.skipped.is_empty() && c.pairs.is_empty() && !c.ok());
    println!("same files: the same photo, the same scan and the same nine letters are said though nothing is compared");
}
