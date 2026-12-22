//! A passage many files share (a form nobody gave as the handout, a paragraph ten students took
//! from one place) is said once with its files, and the real copies are not lost among the
//! pairs it would make.
mod common;

use common::*;
use copycheck::{Check, Input, Options, check, json, xlsx};

const FORM: [&str; 4] = [
    "2026학년도 1학기 국어 수행평가: 나의 진로 탐색 보고서",
    "1. 내가 관심을 가진 직업과 그 까닭을 구체적으로 쓰시오.",
    "2. 그 직업을 가지려면 무엇을 준비해야 하는지 조사하여 쓰시오.",
    "3. 이 활동을 하며 새로 알게 된 점과 느낀 점을 쓰시오.",
];
const PARAGRAPH: &str = "인공지능이 발달하면 사라지는 직업도 있지만 새로 생기는 직업도 많다고 한다. 그래서 나는 어떤 직업이든 계속 배우는 태도가 가장 중요하다고 생각한다.";

/// `n` essays of random words, each with the lines of `form` between its answers.
fn class(r: &mut Rng, form: &[&str], n: usize) -> Vec<String> {
    (0..n)
        .map(|_| {
            let parts: Vec<String> = form.iter().map(|l| format!("{l}\n{}", random_text(r, 160))).collect();
            if parts.is_empty() { random_text(r, 600) } else { parts.join("\n") }
        })
        .collect()
}

fn run(essays: &[String], o: &Options) -> Check {
    let names: Vec<String> = (1..=essays.len()).map(|i| format!("{i:02}번.txt")).collect();
    let inputs: Vec<Input> = names.iter().zip(essays).map(|(n, e)| Input::new(n, e.as_bytes())).collect();
    check(&inputs, &[], o)
}

fn pairs(c: &Check) -> Vec<(usize, usize)> {
    let mut v: Vec<_> = c.pairs.iter().map(|p| (p.a, p.b)).collect();
    v.sort_unstable();
    v
}

fn normal(s: &str) -> String {
    simdoc::normalize(s, &simdoc::Options::default()).0
}

#[test]
fn a_form_nobody_gave_is_said_once() {
    let mut r = Rng(0x30F0_4144);
    let mut essays = class(&mut r, &FORM, 30);
    // two real copies: a piece of 04번's first answer in 18번, one of 06번's in 22번
    for (from, to) in [(3, 17), (5, 21)] {
        let piece: String = essays[from].chars().skip(60).take(60).collect();
        essays[to].push_str(&format!("\n{piece}"));
    }
    let o = Options::default();
    let c = run(&essays, &o);
    assert_eq!(pairs(&c), [(3, 17), (5, 21)], "only the two copies are pairs");
    let mut got: Vec<(usize, String)> = c.common.iter().map(|p| (p.files.len(), normal(c.common_text(p)))).collect();
    let mut want: Vec<(usize, String)> = FORM.iter().map(|l| (30, normal(l))).collect();
    got.sort();
    want.sort();
    assert_eq!(got, want, "the lines of the form, in all 30 files");
    // said in every output, and never a clean result
    assert!(!c.ok());
    let line = json::line(&c, &[], true);
    assert!(json_ok(&line));
    assert_eq!(line.matches("\"rule\":\"copycheck/common-passage\"").count(), 4);
    assert!(line.contains("\"common\":10,") && line.contains("\"files\":[0,1,2,"));
    let with = xlsx::workbook(&c);
    let bare = run(&class(&mut r, &[], 30), &o);
    assert!(bare.common.is_empty() && bare.pairs.is_empty() && bare.ok());
    let sheets = |book: &[u8]| entries(book).iter().filter(|(n, _)| n.starts_with("xl/worksheets/sheet")).count();
    assert_eq!((sheets(&with), sheets(&xlsx::workbook(&bare))), (5, 4));
    // asked for, every pair
    let all = run(&essays, &Options { common: Some(0), ..o });
    assert_eq!((all.pairs.len(), all.common.len()), (435, 0));
    println!("common: 30 essays on a form nobody gave: its 4 lines said once and the 2 real copies, not 435 pairs");
}

/// A paragraph ten students of thirty took from one place, right after a line of the form.
#[test]
fn a_paragraph_ten_students_copied() {
    let mut r = Rng(0x10_30);
    let o = Options::default();
    let plant = |essays: &mut [String], n: usize| {
        for e in essays.iter_mut().take(2 * n).step_by(2) {
            *e = e.replacen(FORM[1], &format!("{}\n{PARAGRAPH}", FORM[1]), 1);
        }
    };
    let mut essays = class(&mut r, &FORM, 30);
    plant(&mut essays, 10);
    let c = run(&essays, &o);
    assert!(c.pairs.is_empty(), "{:?}", pairs(&c));
    assert_eq!(c.common.len(), 5);
    let ten = &c.common[4];
    assert_eq!(ten.files, (0..20).step_by(2).collect::<Vec<_>>(), "whose they are");
    assert!(normal(c.common_text(ten)).ends_with(&normal(PARAGRAPH)), "{}", c.common_text(ten));
    assert!(ten.chars < normal(PARAGRAPH).chars().count() + 12, "without the line of the form before it");
    // nine of thirty are pairs
    let mut essays = class(&mut r, &FORM, 30);
    plant(&mut essays, 9);
    let c = run(&essays, &o);
    assert_eq!((c.pairs.len(), c.common.len()), (36, 4));
    println!("common: a paragraph in 10 of 30 essays is one passage with its 10 files; in 9 it is 36 pairs");
}

/// In a small group everything stays a pair, and a short title everyone wrote is no passage.
#[test]
fn small_groups_and_short_titles() {
    let mut r = Rng(5);
    let o = Options::default();
    let c = run(&class(&mut r, &FORM, 5), &o);
    assert_eq!((c.pairs.len(), c.common.len()), (10, 0));
    let c = run(&class(&mut r, &["주제: 기후 위기와 우리의 실천"], 12), &o);
    assert!(c.pairs.is_empty() && c.common.is_empty() && c.ok(), "{:?}", c.common);
    // the whole essay the same in six files: one passage with all six names
    let one = random_text(&mut r, 400);
    let c = run(&(1..=6).map(|i| format!("{one}\n{i}")).collect::<Vec<_>>(), &o);
    assert_eq!((c.pairs.len(), c.common.len(), c.common[0].files.len()), (0, 1, 6));
    println!("common: 5 files stay pairs, a title of 12 letters is no passage, 6 equal essays are one passage");
}
