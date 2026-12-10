//! Random corpora checked against a brute-force reference: every run of at least
//! t = w + k - 1 normalized letters that two documents share (outside excluded text) must be
//! inside the reported spans of that pair, on both sides; every reported span is real text
//! both documents have; the result does not depend on the order documents are added.
mod common;

use common::{Rng, check, common_runs};
use simdoc::{Corpus, Options};
use std::collections::BTreeMap;

const SYL: &[&str] =
    &["가", "나", "다", "라", "마", "한", "글", "의", "는", "을", "a", "B", "Ｃ", "1", "e\u{301}", "\u{1100}\u{1161}"];
const GAPS: &[&str] = &["", "", "", " ", ", ", ".\n", "  ", "!"];

fn text(r: &mut Rng, alphabet: &[&str], n: usize) -> String {
    let mut s = String::new();
    for _ in 0..n {
        s.push_str(r.pick(alphabet));
        s.push_str(r.pick(GAPS));
    }
    s
}

/// Documents built from a few shared sources with edits, so they share runs of all lengths.
fn corpus_texts(r: &mut Rng) -> (Vec<String>, Option<String>) {
    let size = r.range(2, SYL.len());
    let off = r.below(SYL.len() - size + 1);
    let alphabet = &SYL[off..off + size];
    let sources: Vec<String> = (0..3)
        .map(|_| {
            let n = r.range(20, 200);
            text(r, alphabet, n)
        })
        .collect();
    let n = r.range(2, 6);
    let mut docs = Vec::new();
    for _ in 0..n {
        let mut d = String::new();
        for _ in 0..r.range(1, 4) {
            let s = &sources[r.below(3)];
            let chars: Vec<char> = s.chars().collect();
            let a = r.below(chars.len());
            let b = (a + r.range(0, chars.len())).min(chars.len());
            d.extend(&chars[a..b]);
            let filler_len = r.range(0, 40);
            d.push_str(&text(r, alphabet, filler_len));
        }
        docs.push(d);
    }
    let exclude =
        if r.below(3) == 0 { Some(sources[r.below(3)].chars().take(r.range(10, 80)).collect()) } else { None };
    (docs, exclude)
}

fn build(opts: Options, docs: &[String], exclude: &Option<String>, order: &[usize]) -> Corpus {
    let mut c = Corpus::new(opts);
    if let Some(e) = exclude {
        c.exclude(e);
    }
    for &i in order {
        c.add(&i.to_string(), &docs[i]);
    }
    c
}

#[test]
fn against_brute_force() {
    let mut r = Rng(0xb0_7e_f0_7c_e5);
    let (mut corpora, mut runs_checked, mut pairs_seen) = (0, 0, 0);
    for round in 0..1500 {
        let (k, w) = *r.pick(&[(12, 8), (12, 8), (5, 4), (3, 2), (8, 1), (6, 10)]);
        let opts = Options { k, w, fold_case: r.below(4) != 0, fold_width: r.below(4) != 0 };
        let t = opts.guarantee();
        let (docs, exclude) = corpus_texts(&mut r);
        let order: Vec<usize> = (0..docs.len()).collect();
        let c = build(opts, &docs, &exclude, &order);
        let min_shared = *r.pick(&[1, 2, 3]);
        let pairs = c.pairs(min_shared);
        check(&c, &pairs, min_shared);
        corpora += 1;
        pairs_seen += pairs.len();
        // Excluded characters: those inside any k-gram of the excluded text.
        let ex_grams: std::collections::BTreeSet<Vec<char>> = match &exclude {
            Some(e) => {
                let (n, _) = simdoc::normalize(e, &opts);
                let n: Vec<char> = n.chars().collect();
                n.windows(k).map(|g| g.to_vec()).collect()
            }
            None => Default::default(),
        };
        let norm: Vec<Vec<char>> = (0..c.len()).map(|i| c.normalized(i).chars().collect()).collect();
        let excluded: Vec<Vec<bool>> = norm
            .iter()
            .map(|n| {
                let mut v = vec![false; n.len()];
                for (j, g) in n.windows(k).enumerate() {
                    if ex_grams.contains(g) {
                        v[j..j + k].iter_mut().for_each(|x| *x = true);
                    }
                }
                v
            })
            .collect();
        for x in 0..c.len() {
            for y in x + 1..c.len() {
                for (s, u, len) in common_runs(&norm[x], &norm[y], t) {
                    // Pieces of the run outside excluded text (in either document).
                    let mut start = None;
                    for i in 0..=len {
                        let free = i < len && !excluded[x][s + i] && !excluded[y][u + i];
                        match (free, start) {
                            (true, None) => start = Some(i),
                            (false, Some(b)) => {
                                if i - b >= t {
                                    let p = pairs.iter().find(|p| (p.a, p.b) == (x, y)).unwrap_or_else(|| {
                                        panic!(
                                            "round {round}: run of {} letters at {}/{} not reported (k={k} w={w})",
                                            i - b,
                                            s + b,
                                            u + b
                                        )
                                    });
                                    let in_a = (s + b..s + i).all(|q| p.spans.iter().any(|sp| sp.a_norm.contains(&q)));
                                    let in_b = (u + b..u + i).all(|q| p.spans.iter().any(|sp| sp.b_norm.contains(&q)));
                                    assert!(
                                        in_a && in_b,
                                        "round {round}: run {}..{} / {}..{} not inside the spans {:?}",
                                        s + b,
                                        s + i,
                                        u + b,
                                        u + i,
                                        p.spans
                                    );
                                    runs_checked += 1;
                                }
                                start = None;
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        // The same documents added in reverse order: the same pairs, the same coverage.
        let rev: Vec<usize> = (0..docs.len()).rev().collect();
        let c2 = build(opts, &docs, &exclude, &rev);
        let pairs2 = c2.pairs(min_shared);
        check(&c2, &pairs2, min_shared);
        let key = |c: &Corpus, p: &simdoc::Pair| {
            let (ia, ib): (usize, usize) = (c.id(p.a).parse().unwrap(), c.id(p.b).parse().unwrap());
            if ia < ib {
                ((ia, ib), (p.shared_a, p.shared_b, p.shared_fingerprints))
            } else {
                ((ib, ia), (p.shared_b, p.shared_a, p.shared_fingerprints))
            }
        };
        let m1: BTreeMap<_, _> = pairs.iter().map(|p| key(&c, p)).collect();
        let m2: BTreeMap<_, _> = pairs2.iter().map(|p| key(&c2, p)).collect();
        assert_eq!(m1, m2, "round {round}: order of adding changed the result");
        // Deterministic.
        assert_eq!(c.pairs(min_shared), pairs);
    }
    println!(
        "properties: {corpora} random corpora ({pairs_seen} pairs): every shared run of t+ letters outside excluded text inside the spans ({runs_checked} runs, brute force), spans real and mapped back, same result in reverse order"
    );
}

#[test]
fn normalization() {
    let o = Options::default();
    let n = |s: &str| simdoc::normalize(s, &o).0;
    assert_eq!(n("Hello, World! 123"), "helloworld123");
    assert_eq!(n("ＡＢＣ１２３"), "abc123");
    assert_eq!(n("\u{1112}\u{1161}\u{11AB}\u{1100}\u{1173}\u{11AF}"), "한글"); // NFD Hangul
    assert_eq!(n("한 글. 한,글!"), "한글한글");
    assert_eq!(n("e\u{301}\u{323}"), "\u{1EB9}"); // NFC ẹ + U+0301; the mark is not a letter
    assert_eq!(n("İ"), "i"); // lowercases to i + U+0307; the mark is not a letter
    assert_eq!(n("ß ΣΑΣ"), "ßσασ");
    assert_eq!(n("①②"), "①②"); // characters with a numeric value count
    assert_eq!(n("ㅋㅋㅋ ^^ ㅠㅠ"), "ㅋㅋㅋㅠㅠ");
    assert_eq!(n("\u{FEFF}\u{200B}가"), "가"); // BOM, zero-width space
    let keep = Options { fold_case: false, fold_width: false, ..o };
    assert_eq!(simdoc::normalize("ＡBc", &keep).0, "ＡBc");
    // Source ranges: a composed character covers every part it came from.
    let (s, src) = simdoc::normalize("x\u{1100}\u{1161}\u{11A8}y", &o);
    assert_eq!(s, "x각y");
    assert_eq!(src, [0..1, 1..10, 10..11]);
    assert_eq!(simdoc::nfc("\u{1100}\u{1161}\u{11A8}"), "각");
    assert_eq!(simdoc::nfc("a\u{323}\u{302}"), "ậ");
    assert_eq!(simdoc::nfc("a\u{302}\u{323}"), "ậ");
    assert_eq!(simdoc::UNICODE_VERSION, "15.1.0");
}

#[test]
fn excluded_text_and_via() {
    let o = Options::default();
    let prompt = "다음 글을 읽고 자신의 생각을 논리적으로 서술하시오. 근거를 두 가지 이상 제시할 것.";
    let own = [
        "나는 학교 급식에 채식 선택지를 늘려야 한다고 생각한다",
        "스마트폰 사용 시간을 스스로 정하는 습관이 중요하다고 본다",
        "지역 도서관이 주말에도 늦게까지 문을 열면 좋겠다",
        "학생회 선거는 공약을 비교할 수 있는 토론회가 꼭 필요하다",
    ];
    let shared = "기후 변화는 먼 미래의 일이 아니라 지금 우리 생활을 바꾸고 있는 현실이다";
    let mut c = Corpus::new(o);
    c.exclude(prompt);
    c.add("0", &format!("{prompt} {} {shared}. 끝.", own[0]));
    c.add("1", &format!("{prompt} {}", own[1]));
    c.add("2", &format!("{prompt}\n{} 그리고 {shared}", own[2]));
    c.add("3", &format!("{prompt} {}", own[3]));
    let pairs = c.pairs(2);
    check(&c, &pairs, 2);
    assert_eq!(pairs.len(), 1, "only 0 and 2 share text of their own: {pairs:?}");
    let p = &pairs[0];
    assert_eq!((p.a, p.b, p.spans.len()), (0, 2, 1));
    assert_eq!(&c.text(0)[p.spans[0].a.clone()], shared);
    assert_eq!(p.len_a, c.own_len(0));
    assert!(c.own_len(0) < c.normalized_len(0));
    // Without the exclusion every pair matches on the assignment.
    let mut c2 = Corpus::new(o);
    for i in 0..4 {
        c2.add(c.id(i), c.text(i));
    }
    assert_eq!(c2.pairs(2).len(), 6);
    // A chain: x copies a long piece of a, y copies part of x's copy with some of x's own
    // words. a–y share only what x passed on: "via x".
    let a = "가나다라마바사아자차카타파하 거너더러머버서어저처커터퍼허 고노도로모보소오조초코토포호 구누두루무부수우주추쿠투푸후";
    let x = format!("엑스의 글 시작 {} 엑스의 글 끝", &a[..a.char_indices().nth(45).unwrap().0]);
    let y = format!(
        "와이의 글 시작 {} 와이의 끝",
        &x[x.char_indices().nth(3).unwrap().0..x.char_indices().nth(40).unwrap().0]
    );
    let mut c3 = Corpus::new(o);
    c3.add("a", a);
    c3.add("x", &x);
    c3.add("y", &y);
    let pairs = c3.pairs(2);
    check(&c3, &pairs, 2);
    let ay = pairs.iter().find(|p| (p.a, p.b) == (0, 2)).expect("a–y");
    assert_eq!(ay.via, Some(1));
    assert!(pairs.iter().filter(|p| p.via.is_some()).count() == 1);
}
