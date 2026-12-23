//! Properties, on simdoc's P25 corpus and on random classes.
//!
//! - p25: the 40 essays, each in a random format (text in UTF-8, CP949 or UTF-16, Word,
//!   Hangul .hwpx and .hwp), some of them inside a ZIP archive, the assignment text in a
//!   random format: the same pairs, fingerprints, shared characters, normalized passages and
//!   chains as simdoc on the raw texts; every planted copy of 19 letters or more is found.
//! - random classes: 60 classes of 4 to 14 essays of random Hangul words, the assignment
//!   lines in every essay, copies planted between disjoint pairs (as written, with the spaces
//!   removed, with other punctuation): exactly the planted pairs, each with a passage that
//!   holds the whole copy; the order of the files changes nothing, and which of them sit in an
//!   archive changes only their names; the JSON line is valid and the workbook is the same
//!   bytes every time.
mod common;

use common::*;
use copycheck::{Check, Input, Options, check, json, xlsx};
use simdoc::Corpus;
use std::cmp::Reverse;

#[derive(Clone, Copy, Debug)]
enum F {
    Txt,
    Cp949,
    Utf16,
    Docx,
    Hwpx,
    Hwp,
}

const ALL: [F; 6] = [F::Txt, F::Cp949, F::Utf16, F::Docx, F::Hwpx, F::Hwp];

/// The text as a file of format `f`: its extension and bytes.
fn write(f: F, text: &str) -> (&'static str, Vec<u8>) {
    match f {
        F::Txt => ("txt", text.as_bytes().to_vec()),
        F::Cp949 => {
            let e = hanenc::cp949::encode(&text.replace('\n', "\r\n"), hanenc::cp949::Fallback::Question);
            if e.unmappable.is_empty() { ("txt", e.bytes) } else { ("txt", text.as_bytes().to_vec()) }
        }
        F::Utf16 => ("txt", utf16(text)),
        F::Docx => ("docx", docx_from_text(text)),
        F::Hwpx => ("hwpx", hwpx_from_text(text)),
        F::Hwp => ("hwp", hwp_from_text(text)),
    }
}

/// Everything about a pair that depends only on the normalized texts, by document name, most
/// shared text first. The earlier name is written first, whichever document came first (the
/// name of an archive in front of its files' moves them in the order).
fn shape(names: &[String], pairs: &[simdoc::Pair]) -> Vec<String> {
    assert!(pairs.windows(2).all(|w| w[0].shared_chars >= w[1].shared_chars));
    let mut out: Vec<(Reverse<usize>, String)> = pairs
        .iter()
        .map(|p| {
            let flip = names[p.a] > names[p.b];
            let (a, b, in_a, in_b) =
                if flip { (p.b, p.a, p.shared_b, p.shared_a) } else { (p.a, p.b, p.shared_a, p.shared_b) };
            let mut spans: Vec<_> = p
                .spans
                .iter()
                .map(|s| (s.a_norm.clone(), s.b_norm.clone()))
                .map(|(a, b)| if flip { (b.start, b.end, a) } else { (a.start, a.end, b) })
                .collect();
            spans.sort_by_key(|s| (s.0, s.1, s.2.start));
            let line = format!(
                "{} {} fp={} chars={} a={in_a} b={in_b} via={:?} also={} spans={spans:?}",
                names[a],
                names[b],
                p.shared_fingerprints,
                p.shared_chars,
                p.via.map(|v| names[v].as_str()),
                p.also_in,
            );
            (Reverse(p.shared_chars), line)
        })
        .collect();
    out.sort();
    out.into_iter().map(|(_, line)| line).collect()
}

fn doc_names(c: &Check) -> Vec<String> {
    c.docs.iter().map(|d| d.name.rsplit('/').next().unwrap().split('.').next().unwrap().to_string()).collect()
}

#[test]
fn p25_in_every_format_is_simdoc_on_the_raw_texts() {
    let p = p25();
    let o = Options::default();
    let mut raw = Corpus::new(o.compare);
    raw.exclude(&p.prompt);
    let names: Vec<String> = (0..p.docs.len()).map(|i| format!("p{i:02}")).collect();
    for (n, d) in names.iter().zip(&p.docs) {
        raw.add(n, d);
    }
    let want = shape(&names, &raw.pairs(o.min_shared));
    assert_eq!(want.len(), 24, "23 planted copies of 19+ letters and one chain");
    let mut r = Rng(0x5eed_2525);
    let mut runs = 0;
    for round in 0..6 {
        let files: Vec<(String, Vec<u8>)> = names
            .iter()
            .zip(&p.docs)
            .map(|(n, d)| {
                let (ext, b) = write(ALL[r.below(ALL.len())], d);
                (format!("{n}.{ext}"), b)
            })
            .collect();
        // a third of the essays in an archive (the second round: all of them)
        let (zipped, loose): (Vec<_>, Vec<_>) = files.iter().cloned().partition(|_| round == 1 || r.below(3) == 0);
        let z = zip(&zipped, r.below(2) == 0);
        let mut inputs: Vec<Input> = loose.iter().map(|(n, b)| Input::new(n, b)).collect();
        if !zipped.is_empty() {
            inputs.push(Input::new("class.zip", &z));
        }
        let (hext, hb) = write(ALL[r.below(ALL.len())], &p.prompt);
        let c = check(&inputs, &[Input::new(&format!("prompt.{hext}"), &hb)], &o);
        assert!(c.skipped.is_empty(), "{:?}", c.skipped.iter().map(|s| (&s.name, s.error.id())).collect::<Vec<_>>());
        assert_eq!(c.docs.len(), 40);
        assert_eq!(shape(&doc_names(&c), &c.pairs), want, "round {round}");
        runs += 1;
    }
    println!(
        "properties: P25 (40 essays) in random formats and archives, {runs} rounds: the 24 pairs of simdoc on the raw texts, passage for passage"
    );
}

const PUNCT: [&str; 6] = [".", ",", "!", "?", "…", ";"];

fn word(r: &mut Rng) -> String {
    (0..r.range(1, 4)).map(|_| char::from_u32(0xAC00 + r.below(11172) as u32).unwrap()).collect()
}

fn sentence(r: &mut Rng) -> String {
    let n = r.range(4, 11);
    let mut s: Vec<String> = (0..n).map(|_| word(r)).collect();
    if r.below(3) == 0 {
        let k = r.below(n);
        s[k].push(',');
    }
    s.join(" ") + PUNCT[r.below(4)]
}

struct Class {
    handout: String,
    essays: Vec<String>,
    /// (from, to, the passage as written in `to`)
    plants: Vec<(usize, usize, String)>,
}

/// A random class: the assignment sheet (prompt and instructions), essays that open with the
/// prompt and sometimes quote an instruction, and copies planted between disjoint pairs.
fn class(r: &mut Rng) -> Class {
    let handout_lines: Vec<String> = (0..r.range(2, 5)).map(|_| sentence(r)).collect();
    let n = r.range(4, 14);
    let mut paras: Vec<Vec<String>> = (0..n)
        .map(|_| {
            (0..r.range(3, 7)).map(|_| (0..r.range(2, 5)).map(|_| sentence(r)).collect::<Vec<_>>().join(" ")).collect()
        })
        .collect();
    let mut order: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        order.swap(i, r.below(i + 1));
    }
    let mut plants = Vec::new();
    for pair in order.chunks(2).take(r.range(1, n / 2)) {
        let [from, to] = pair else { continue };
        let src = paras[*from][r.below(paras[*from].len())].clone();
        let words: Vec<&str> = src.split(' ').collect();
        let len = r.range(8, words.len().max(8)).min(words.len());
        let start = r.below(words.len() - len + 1);
        let mut piece = words[start..start + len].join(" ");
        match r.below(3) {
            0 => {}
            1 => piece = piece.replace(' ', ""),
            _ => {
                for p in PUNCT {
                    piece = piece.replace(p, "");
                }
                piece = piece.replace(' ', " , ");
            }
        }
        let norm = simdoc::normalize(&piece, &Options::default().compare).0;
        if norm.chars().count() < 30 {
            continue;
        }
        let k = r.below(paras[*to].len() + 1);
        paras[*to].insert(k, piece.clone());
        plants.push((*from, *to, piece));
    }
    let essays = paras
        .into_iter()
        .map(|mut ps| {
            ps.insert(0, handout_lines[0].clone());
            if r.below(2) == 0 {
                // a word of the essay's own before the quote: a lead-in shared by many essays
                // ("안내문에 따르면") would run into the quote and match across them
                let q = format!("{} {}", word(r), handout_lines[r.below(handout_lines.len())]);
                let k = r.below(ps.len() + 1);
                ps.insert(k, q);
            }
            ps.join("\n")
        })
        .collect();
    Class { handout: handout_lines.join("\n"), essays, plants }
}

#[test]
fn random_classes_give_exactly_the_planted_pairs() {
    let mut r = Rng(0xC0_FFEE_2026);
    let o = Options::default();
    let (mut classes, mut essays, mut planted) = (0, 0, 0);
    while classes < 60 {
        let cl = class(&mut r);
        if cl.plants.is_empty() {
            continue;
        }
        let names: Vec<String> = (0..cl.essays.len()).map(|i| format!("e{i:02}")).collect();
        let files: Vec<(String, Vec<u8>)> = names
            .iter()
            .zip(&cl.essays)
            .map(|(n, t)| {
                let (ext, b) = write(ALL[r.below(ALL.len())], t);
                (format!("{n}.{ext}"), b)
            })
            .collect();
        let (hext, hb) = write(ALL[r.below(ALL.len())], &cl.handout);
        let hname = format!("안내문.{hext}");
        let inputs: Vec<Input> = files.iter().map(|(n, b)| Input::new(n, b)).collect();
        let c = check(&inputs, &[Input::new(&hname, &hb)], &o);
        assert!(c.skipped.is_empty() && c.handouts.len() == 1);
        let dn = doc_names(&c);
        let mut want: Vec<(String, String)> =
            cl.plants.iter().map(|&(a, b, _)| (names[a.min(b)].clone(), names[a.max(b)].clone())).collect();
        want.sort();
        let got: Vec<(String, String)> = c.pairs.iter().map(|p| (dn[p.a].clone(), dn[p.b].clone())).collect();
        let mut got_sorted = got.clone();
        got_sorted.sort();
        assert_eq!(got_sorted, want, "class {classes}");
        for (from, to, piece) in &cl.plants {
            let p = c
                .pairs
                .iter()
                .find(|p| {
                    (dn[p.a] == names[*from] && dn[p.b] == names[*to])
                        || (dn[p.b] == names[*from] && dn[p.a] == names[*to])
                })
                .unwrap();
            assert!(p.via.is_none());
            let to_i = dn.iter().position(|n| n == &names[*to]).unwrap();
            let norm = simdoc::normalize(piece, &o.compare).0;
            let held = p.spans.iter().any(|s| {
                let r = if p.a == to_i { s.a.clone() } else { s.b.clone() };
                simdoc::normalize(&c.corpus.text(to_i)[r], &o.compare).0.contains(&norm)
            });
            assert!(held, "class {classes}: the copy {piece:?} is in no passage");
        }
        // the same files in another order: the same result; some in an archive: the same but for
        // the names
        let mut shuffled = files.clone();
        for i in (1..shuffled.len()).rev() {
            shuffled.swap(i, r.below(i + 1));
        }
        let other: Vec<Input> = shuffled.iter().map(|(n, b)| Input::new(n, b)).collect();
        let c1 = check(&other, &[Input::new(&hname, &hb)], &o);
        assert_eq!(json::report(&c1, true), json::report(&c, true));
        let (zipped, loose): (Vec<_>, Vec<_>) = shuffled.into_iter().partition(|_| r.below(2) == 0);
        let z = zip(&zipped, true);
        let mut again: Vec<Input> = loose.iter().map(|(n, b)| Input::new(n, b)).collect();
        if !zipped.is_empty() {
            again.push(Input::new("모음.zip", &z));
        }
        let c2 = check(&again, &[Input::new(&hname, &hb)], &o);
        let mut dn2 = doc_names(&c2);
        assert_eq!(shape(&dn2, &c2.pairs), shape(&dn, &c.pairs));
        dn2.sort();
        assert_eq!(dn2, dn);
        // reports
        let line = json::line(&c, &names, classes % 2 == 0);
        assert!(json_ok(&line), "{line}");
        if classes % 6 == 0 {
            assert_eq!(xlsx::workbook(&c), xlsx::workbook(&c1));
        }
        classes += 1;
        essays += cl.essays.len();
        planted += cl.plants.len();
    }
    println!(
        "properties: {classes} random classes ({essays} essays in 6 formats, {planted} planted copies): exactly the planted pairs, each copy inside one passage; the order changes nothing, an archive only the names"
    );
}

/// The handout really is left out: with every k-gram of it excluded, an essay that is only
/// the handout is empty of matches, and two essays that share only handout text are no pair.
#[test]
fn only_the_handout_in_common_is_no_pair() {
    let mut r = Rng(77);
    let o = Options::default();
    for _ in 0..40 {
        let handout: Vec<String> = (0..r.range(3, 8)).map(|_| sentence(&mut r)).collect();
        let a = format!("{}\n{}\n{}", handout[0], sentence(&mut r), handout.join(" "));
        let b = format!("{}\n{}\n{}", sentence(&mut r), handout[1..].join("\n"), sentence(&mut r));
        let h = handout.join("\n");
        let (ea, ba) = write(ALL[r.below(6)], &a);
        let (eb, bb) = write(ALL[r.below(6)], &b);
        let (eh, bh) = write(ALL[r.below(6)], &h);
        let c = check(
            &[Input::new(&format!("a.{ea}"), &ba), Input::new(&format!("b.{eb}"), &bb)],
            &[Input::new(&format!("h.{eh}"), &bh)],
            &Options { min_shared: 1, ..o },
        );
        assert!(c.pairs.is_empty(), "{:?}", c.pairs);
        let plain = check(&[Input::new(&format!("a.{ea}"), &ba), Input::new(&format!("b.{eb}"), &bb)], &[], &o);
        assert_eq!(plain.pairs.len(), 1);
    }
    println!("properties: 40 essay pairs sharing only the handout: no pair with it left out, one pair without");
}
