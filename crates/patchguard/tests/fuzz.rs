//! Property fuzzing (gate 5): 100,000 random (old, new) pairs.
//!
//! * round trip: the unique patch applies to its own base and yields `new`;
//!   the plain patch does too under the git model; both survive
//!   write -> parse unchanged in meaning;
//! * every unique hunk carries its anchors (checked by brute force);
//! * insert-only drift: patchguard never misapplies a unique patch;
//! * one cut-and-join drift (plus fresh lines): never misapplies a fully
//!   anchored unique patch;
//! * refinement: whenever patchguard applies, the git model applies too and
//!   writes the same bytes;
//! * robustness: 100,000 mutated patches parse or fail cleanly, and applying
//!   whatever parses never panics.

mod common;

use common::drift::Rng;
use patchguard::{ApplyOptions, DiffOptions, Selection, apply_hunks, diff_hunks, parse, unified_diff};

#[derive(Clone, Debug)]
struct L {
    text: String,
    prov: Option<usize>,
}

fn join(ls: &[L], final_newline: bool) -> Vec<u8> {
    let mut v = Vec::new();
    for (i, l) in ls.iter().enumerate() {
        v.extend_from_slice(l.text.as_bytes());
        if i + 1 < ls.len() || final_newline {
            v.push(b'\n');
        }
    }
    v
}

fn token(r: &mut Rng, vocab: usize) -> String {
    // Skewed toward a few very common lines, as in real code.
    let x = r.range(0, 99);
    let t = if x < 40 {
        r.range(0, 1)
    } else if x < 75 {
        r.range(0, 3.min(vocab - 1))
    } else {
        r.range(0, vocab - 1)
    };
    match t {
        0 => String::from("}"),
        1 => String::new(),
        _ => {
            if r.chance(0.05) {
                format!("    tok{t}\r")
            } else {
                format!("    tok{t}")
            }
        }
    }
}

fn random_file(r: &mut Rng) -> Vec<String> {
    let vocab = r.range(2, 12);
    (0..r.range(0, 60)).map(|_| token(r, vocab)).collect()
}

fn random_edit(r: &mut Rng, a: &[String]) -> Vec<String> {
    let mut b = a.to_vec();
    for _ in 0..r.range(1, 4) {
        let n = b.len();
        match r.range(0, 3) {
            0 if n > 0 => {
                let i = r.range(0, n - 1);
                b[i] = format!("edited {}", r.range(0, 9999));
            }
            1 if n > 0 => {
                let i = r.range(0, n - 1);
                let j = (i + r.range(1, 3)).min(n);
                b.drain(i..j);
            }
            _ => {
                let i = r.range(0, n);
                b.insert(i, format!("added {}", r.range(0, 9999)));
            }
        }
    }
    b
}

/// The provenance-defined result of the patch's changes on a drifted file.
fn expected(d: &[L], changes: &[(std::ops::Range<usize>, Vec<String>)], final_newline: bool) -> Option<Vec<u8>> {
    let mut spans = Vec::new();
    for (old, new) in changes {
        let (s, e) = (old.start, old.end);
        if e > s {
            let pos: Vec<usize> = (0..d.len()).filter(|&i| d[i].prov.is_some_and(|p| p >= s && p < e)).collect();
            if pos.len() != e - s || (0..pos.len()).any(|i| pos[i] != pos[0] + i || d[pos[i]].prov != Some(s + i)) {
                return None;
            }
            spans.push((pos[0], pos[0] + pos.len(), new));
        } else if s == 0 {
            if d.first().is_some_and(|l| l.prov != Some(0)) {
                return None;
            }
            spans.push((0, 0, new));
        } else {
            let p = (0..d.len()).find(|&i| d[i].prov == Some(s - 1))?;
            spans.push((p + 1, p + 1, new));
        }
    }
    spans.sort_by_key(|x| x.0);
    let mut out: Vec<L> = Vec::new();
    let mut i = 0;
    for (a, b, new) in spans {
        if a < i {
            return None;
        }
        out.extend_from_slice(&d[i..a]);
        out.extend(new.iter().map(|t| L { text: t.clone(), prov: None }));
        i = b;
    }
    out.extend_from_slice(&d[i..]);
    Some(join(&out, final_newline))
}

fn apply(patch: &[u8], target: &[u8], sel: Selection) -> Option<Vec<u8>> {
    let p = parse(patch).expect("generated patches parse");
    if p.files.is_empty() {
        return Some(target.to_vec());
    }
    apply_hunks(target, &p.files[0].hunks, &ApplyOptions { selection: sel, unidiff_zero: false }).ok().map(|a| a.content)
}

fn occurrences(a: &[&[u8]], w: &[&[u8]]) -> usize {
    if w.is_empty() || w.len() > a.len() {
        return 0;
    }
    a.windows(w.len()).filter(|x| *x == w).count()
}

const N: usize = 100_000;

#[test]
fn properties() {
    let mut r = Rng::new(0x5eed_fa22);
    let (mut ins_runs, mut join_runs, mut refine, mut plain_wrong_ins, mut plain_wrong_join, mut half) = (0, 0, 0, 0, 0, 0);
    for it in 0..N {
        let a = random_file(&mut r);
        let b = random_edit(&mut r, &a);
        // A missing final newline on either side exercises "\ No newline".
        let (mut fa, mut fb) = (!r.chance(0.1), !r.chance(0.1));
        // An empty last line without a newline does not exist in the text.
        fa |= a.last().is_some_and(|l| l.is_empty());
        fb |= b.last().is_some_and(|l| l.is_empty());
        let la: Vec<L> = a.iter().enumerate().map(|(i, t)| L { text: t.clone(), prov: Some(i) }).collect();
        let lb: Vec<L> = b.iter().map(|t| L { text: t.clone(), prov: None }).collect();
        let (ta, tb) = (join(&la, fa), join(&lb, fb));
        let ctx = r.range(1, 3);
        let uo = DiffOptions { context: ctx, unique: true };
        let uniq = unified_diff(&ta, &tb, b"a/f", b"b/f", &uo);
        let plain = unified_diff(&ta, &tb, b"a/f", b"b/f", &DiffOptions { context: ctx, unique: false });
        assert_eq!(apply(&uniq, &ta, Selection::Unique).as_deref(), Some(&tb[..]), "round trip (unique) #{it}");
        assert_eq!(apply(&plain, &ta, Selection::GitNearest).as_deref(), Some(&tb[..]), "round trip (plain) #{it}");

        let hunks = diff_hunks(&ta, &tb, &uo);
        // Anchors, by brute force over the old file's lines.
        let lines: Vec<&[u8]> = ta.split_inclusive(|&c| c == b'\n').collect();
        for h in &hunks {
            let (l, rr) = h.anchors();
            assert!(h.old.0 == 0 || occurrences(&lines, &lines[l]) == 1, "left anchor #{it}");
            assert!(!h.anchored || h.trailing() == 0 || occurrences(&lines, &lines[rr]) == 1, "right anchor #{it}");
            if !h.anchored {
                half += 1;
            }
        }
        // Changes with their new text, for provenance-based expectations. A
        // final line whose newline changed is not modelled; skip drift then.
        if fa != fb && !a.is_empty() && !b.is_empty() {
            continue;
        }
        let changes: Vec<(std::ops::Range<usize>, Vec<String>)> =
            hunks.iter().flat_map(|h| h.changes().map(|(o, n)| (o, b[n].to_vec())).collect::<Vec<_>>()).collect();
        let fresh = |r: &mut Rng| L { text: format!("fresh {}", r.range(0, 1 << 20)), prov: None };

        // Insert-only drift.
        let mut d = la.clone();
        for _ in 0..r.range(1, 3) {
            let p = r.range(0, d.len());
            let f = fresh(&mut r);
            d.insert(p, f);
        }
        let td = join(&d, fa);
        let exp = expected(&d, &changes, fa);
        let got = apply(&uniq, &td, Selection::Unique);
        assert!(
            got.is_none() || got == exp,
            "insert-only drift misapplied #{it}\n--- base\n{}\n--- drifted\n{}\n--- patch\n{}\n--- expected\n{:?}\n--- got\n{:?}",
            String::from_utf8_lossy(&ta),
            String::from_utf8_lossy(&td),
            String::from_utf8_lossy(&uniq),
            exp.as_ref().map(|e| String::from_utf8_lossy(e).into_owned()),
            got.as_ref().map(|e| String::from_utf8_lossy(e).into_owned())
        );
        let gp = apply(&plain, &td, Selection::GitNearest);
        plain_wrong_ins += (gp.is_some() && gp != exp) as usize;
        if let Some(g) = &got {
            assert_eq!(apply(&uniq, &td, Selection::GitNearest).as_ref(), Some(g), "refinement #{it}");
            refine += 1;
        }
        ins_runs += 1;

        // One cut-and-join (a deleted block) plus a fresh line.
        if a.len() >= 2 && hunks.iter().all(|h| h.anchored) {
            let mut d = la.clone();
            let i = r.range(0, a.len() - 1);
            let j = r.range(i + 1, a.len());
            d.drain(i..j);
            let p = r.range(0, d.len());
            let f = fresh(&mut r);
            d.insert(p, f);
            let td = join(&d, fa);
            let exp = expected(&d, &changes, fa);
            let got = apply(&uniq, &td, Selection::Unique);
            assert!(got.is_none() || got == exp, "one-join drift misapplied #{it}");
            let gp = apply(&plain, &td, Selection::GitNearest);
            plain_wrong_join += (gp.is_some() && gp != exp) as usize;
            if let Some(g) = &got {
                assert_eq!(apply(&uniq, &td, Selection::GitNearest).as_ref(), Some(g), "refinement #{it}");
                refine += 1;
            }
            join_runs += 1;
        }
    }
    println!(
        "fuzz: {N} random edits round-trip; insert-only drift {ins_runs} runs, 0 misapplies (git model on plain patches: {plain_wrong_ins}); one-join drift {join_runs} runs, 0 misapplies (git model on plain: {plain_wrong_join}); refinement on {refine} applications; {half} half-anchored hunks"
    );
}

#[test]
fn mutated_patches_never_panic() {
    let mut r = Rng::new(0xbad_cafe);
    let mut parsed = 0;
    for _ in 0..N {
        let a = random_file(&mut r);
        let b = random_edit(&mut r, &a);
        let ta = a.join("\n").into_bytes();
        let tb = b.join("\n").into_bytes();
        let mut p = unified_diff(&ta, &tb, b"a/f", b"b/f", &DiffOptions::default());
        for _ in 0..r.range(1, 4) {
            if p.is_empty() {
                break;
            }
            let i = r.range(0, p.len() - 1);
            match r.range(0, 4) {
                0 => p[i] = *r.pick(b" +-@\\\n,0123456789"),
                1 => {
                    p.remove(i);
                }
                2 => p.insert(i, *r.pick(b" +-@\\\n")),
                3 => {
                    let j = r.range(i, p.len());
                    let chunk = p[i..j].to_vec();
                    p.splice(i..i, chunk);
                }
                _ => p.truncate(i),
            }
        }
        if let Ok(pt) = parse(&p) {
            parsed += 1;
            for f in &pt.files {
                for sel in [Selection::Unique, Selection::GitNearest, Selection::Exact] {
                    let _ = apply_hunks(&ta, &f.hunks, &ApplyOptions { selection: sel, unidiff_zero: r.chance(0.2) });
                }
            }
        }
    }
    println!("robustness: {N} mutated patches, {parsed} parsed, no panics");
}
