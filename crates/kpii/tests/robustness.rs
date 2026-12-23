//! No panics, well-formed findings and exact round trips on random texts over
//! the characters the scanners care about; linear time on adversarial input.
mod common;
use common::Rng;
use kpii::{mask, restore, scan, scan_csv, Confidence, KindSet, Options, Style};
use std::time::Instant;

const ALPHABET: &[&str] = &[
    "0", "1", "2", "8", "9", "0", "1", "3", "-", " ", ".", "@", "+", "(", ")", ":", ",", "_", "[", "]", "\n", "\"", "님", "씨", "로",
    "길", "동", "가", "구", "시", "성", "명", "이", "름", "주", "소", "김", "홍", "길동", "고객", "과장", "M", "a", "b", "f", "x",
    "－", "–", "１", "［", "］", "\u{3000}", "주민", "계좌", "국민", "번지", "호", "층", "카드", "운송장", "IP", "::", "82", "010",
    "02", "서울", "강남구", "테헤란로", "\t", ";", "é", "😀", "\u{a0}", "\u{ad}", "\u{200b}", "ㅡ", "０", "．", "\r\n", "900101",
    "1234568", "법인등록번호",
];

fn random_text(r: &mut Rng, max: u64) -> String {
    let n = r.below(max + 1);
    (0..n).map(|_| ALPHABET[r.below(ALPHABET.len() as u64) as usize]).collect()
}

#[test]
fn random_texts() {
    let mut r = Rng::new(99);
    let o = Options { kinds: KindSet::all(), min_confidence: Confidence::Low, latest_birth_year: 2026 };
    let n = 300_000;
    let mut found = 0;
    for _ in 0..n {
        let t = random_text(&mut r, 40);
        let f = scan(&t, &o);
        let mut prev = 0;
        for x in &f {
            assert!(x.start < x.end && x.end <= t.len() && x.start >= prev, "{t:?} {f:?}");
            assert!(t.is_char_boundary(x.start) && t.is_char_boundary(x.end), "{t:?} {x:?}");
            prev = x.end;
        }
        found += f.len();
        for st in [Style::Partial, Style::Full] {
            let _ = mask(&t, &f, st);
        }
        let m = mask(&t, &f, Style::Token);
        assert_eq!(restore(&m.text, &m.table).text, t, "masked {:?}", m.text);
        let (_, cf) = scan_csv(&t, &o);
        let mut prev = 0;
        for x in &cf {
            assert!(x.start < x.end && x.start >= prev && t.is_char_boundary(x.start) && t.is_char_boundary(x.end));
            prev = x.end;
        }
    }
    println!("robustness: {n} random texts, no panic, {found} well-formed findings, exact token round trips");
}

#[test]
fn linear_time() {
    let o = Options { kinds: KindSet::all(), min_confidence: Confidence::Low, ..Options::default() };
    let pats = [
        "1-", "1 ", "12.", "@", "a@", "a.", "님", "가 1 ", "로 1, ", "010-", "[이름_", "：", "::", "1:", "0-1-", "성명: ", "－", "1－", "1\u{200b}",
        "\u{a0}", "1 - ", "1\n", "１", "900101 ", "900101-\n", "\u{a0}－", "\"", "번호 900101-1234568 ",
    ];
    let time = |t: &str| {
        let t0 = Instant::now();
        let _ = scan(t, &o);
        t0.elapsed().as_secs_f64()
    };
    let mut worst = 0f64;
    for p in pats {
        let small = p.repeat(200_000 / p.len());
        let big = p.repeat(800_000 / p.len());
        // Other programs may be at work beside this one: the best of three runs of each, and of
        // up to 20 while a limit below is not met.
        let (mut a, mut b) = (f64::INFINITY, f64::INFINITY);
        for run in 1..=20 {
            (a, b) = (a.min(time(&small)), b.min(time(&big)));
            if run >= 3 && b < 12.0 * a.max(1e-4) && b < big.len() as f64 / 2e6 {
                break;
            }
        }
        let f = scan(&big, &o);
        let m = mask(&big, &f, Style::Token);
        let _ = restore(&m.text, &m.table);
        let mbs = big.len() as f64 / 1e6 / b;
        worst = worst.max(b / a.max(1e-4));
        assert!(mbs > 2.0, "{p:?}: {mbs:.1} MB/s");
        assert!(b / a.max(1e-4) < 12.0, "{p:?}: x4 input took {:.1}x the time", b / a);
    }
    println!("linear time: {} adversarial patterns, 4x input costs at most {worst:.1}x", pats.len());
}
