//! Properties over random revisions of contract-like documents: exact reconstruction, the
//! defaults equal the exact diff minus spacing changes, every edit is found (recall) with the
//! right class for a changed number, every moved paragraph is reported as a move, and nothing
//! is reported that was not edited (precision).
mod common;

use common::*;
use wdiff::{Class, Diff, Kind, Options, diff};

fn touches(h: &std::ops::Range<usize>, r: &std::ops::Range<usize>) -> bool {
    h.start <= r.end && r.start <= h.end
}

struct Tally {
    cases: usize,
    edits: usize,
    found: usize,
    classed: usize,
    class_ok: usize,
    moves: usize,
    moves_found: usize,
    hunks: usize,
    as_moves: usize,
}

fn run_case(seed: u64, paras: usize, edits: usize, moves: usize, templated: bool, t: &mut Tally) {
    let mut g = Gen::new(seed);
    let da = if templated { g.templated_doc(paras) } else { g.doc(paras) };
    let (db, eds) = revise_with(&mut g, &da, edits, moves, templated);
    let (a, at_a) = render(&da);
    let (b, at_b) = render(&db);
    let ctx = || format!("seed {seed}\nA:\n{a}\nB:\n{b}");

    let exact = diff(&a, &b, &Options::EXACT);
    check(&a, &b, &exact, &Options::EXACT).unwrap_or_else(|e| panic!("exact: {e}\n{}", ctx()));
    let d: Diff = diff(&a, &b, &Options::default());
    check(&a, &b, &d, &Options::default()).unwrap_or_else(|e| panic!("default: {e}\n{}", ctx()));
    let without_space: Vec<_> = shape(&exact).into_iter().filter(|h| h.3 != Class::Space).collect();
    assert_eq!(shape(&d), without_space, "default != exact minus spacing\n{}", ctx());

    t.cases += 1;
    t.hunks += d.hunks.len();
    let mut explained = vec![false; d.hunks.len()];
    for e in &eds {
        let ar: Vec<_> = e.a_ids.iter().filter_map(|id| at_a.get(id).cloned()).collect();
        let br: Vec<_> = e.b_ids.iter().filter_map(|id| at_b.get(id).cloned()).collect();
        match &e.expect {
            Expect::Change(class) => {
                t.edits += 1;
                // A deleted and an inserted paragraph that differ in a few tokens (templated
                // clauses whose numbers happen to agree) may be reported as one edited move:
                // the move's halves then cover the edits.
                let mut hit = None;
                for (k, h) in d.hunks.iter().enumerate() {
                    if h.kind == Kind::Move && class.is_some() {
                        continue;
                    }
                    if ar.iter().any(|r| touches(&h.a_range, r)) || br.iter().any(|r| touches(&h.b_range, r)) {
                        explained[k] = true;
                        if let Some(p) = h.pair {
                            explained[p] = true;
                        }
                        if h.kind == Kind::Move {
                            t.as_moves += 1;
                        }
                        hit.get_or_insert(k);
                    }
                }
                let Some(k) = hit else { panic!("edit not found: {e:?}\n{}", ctx()) };
                t.found += 1;
                if let Some(c) = class {
                    t.classed += 1;
                    assert_eq!(d.hunks[k].class, *c, "class of {:?}\n{}", &a[d.hunks[k].a_range.clone()], ctx());
                    t.class_ok += 1;
                }
            }
            Expect::Move { edited } => {
                t.moves += 1;
                let span_a = ar.first().unwrap().start..ar.last().unwrap().end;
                let span_b = br.first().unwrap().start..br.last().unwrap().end;
                let k = d
                    .hunks
                    .iter()
                    .position(|h| {
                        h.kind == Kind::Move && h.a_range.start <= span_a.start && h.a_range.end >= span_a.end
                    })
                    .unwrap_or_else(|| panic!("move not found: {e:?}\n{}", ctx()));
                let p = d.hunks[k].pair.unwrap();
                let o = &d.hunks[p];
                assert!(
                    o.b_range.start <= span_b.start && o.b_range.end >= span_b.end,
                    "move lands elsewhere\n{}",
                    ctx()
                );
                assert_eq!(!d.hunks[k].parts.is_empty(), *edited, "edited move parts\n{}", ctx());
                explained[k] = true;
                explained[p] = true;
                t.moves_found += 1;
            }
        }
    }
    for (k, h) in d.hunks.iter().enumerate() {
        assert!(
            explained[k],
            "hunk {k} {:?} {:?} -> {:?} matches no edit\n{}",
            h.kind,
            &a[h.a_range.clone()],
            h.new,
            ctx()
        );
    }
}

#[test]
fn random_revisions() {
    let mut t = Tally {
        cases: 0,
        edits: 0,
        found: 0,
        classed: 0,
        class_ok: 0,
        moves: 0,
        moves_found: 0,
        hunks: 0,
        as_moves: 0,
    };
    let mut r = Rng(0x5EED_0001);
    for case in 0..3000u64 {
        let paras = r.range(1, 40);
        let edits = r.range(0, 8);
        let moves = r.range(0, 2);
        run_case(case * 7919 + 13, paras, edits, moves, false, &mut t);
    }
    println!(
        "properties: {} revisions of random clauses, exact apply and structure ok, default = exact minus spacing; recall {}/{} edits, \
         class {}/{} number changes, moves {}/{}; precision: all {} reported hunks match an edit",
        t.cases, t.found, t.edits, t.class_ok, t.classed, t.moves_found, t.moves, t.hunks
    );
    assert_eq!(t.found, t.edits);
    assert_eq!(t.moves_found, t.moves);
}

/// The probe's documents: every clause the same template, only numbers differ, so every
/// paragraph is similar to every other one.
#[test]
fn templated_revisions() {
    let mut t = Tally {
        cases: 0,
        edits: 0,
        found: 0,
        classed: 0,
        class_ok: 0,
        moves: 0,
        moves_found: 0,
        hunks: 0,
        as_moves: 0,
    };
    let mut r = Rng(0x5EED_0002);
    for case in 0..1500u64 {
        let paras = r.range(1, 60);
        let edits = r.range(0, 8);
        let moves = r.range(0, 2);
        run_case(case * 104_729 + 7, paras, edits, moves, true, &mut t);
    }
    println!(
        "properties: {} revisions of templated clauses (p10), recall {}/{} edits, class {}/{} number changes, \
         moves {}/{}; precision: all {} reported hunks match an edit ({} paragraph insertions or deletions \
         read as an edited move of a look-alike clause)",
        t.cases, t.found, t.edits, t.class_ok, t.classed, t.moves_found, t.moves, t.hunks, t.as_moves
    );
    assert_eq!(t.found, t.edits);
    assert_eq!(t.moves_found, t.moves);
}

/// Line breaks ignored: hard-wrapped text compares equal to the same text wrapped elsewhere.
#[test]
fn rewrapped_paragraphs() {
    let mut r = Rng(77);
    let opts = Options { ignore_line_breaks: true, ..Options::default() };
    for _ in 0..300 {
        let words: Vec<String> = (0..r.range(5, 80)).map(|_| word(&mut r)).collect();
        let wrap = |r: &mut Rng| {
            let mut s = String::new();
            for (i, w) in words.iter().enumerate() {
                if i > 0 {
                    s.push(if r.chance(0.15) { '\n' } else { ' ' });
                }
                s.push_str(w);
            }
            s
        };
        let a = wrap(&mut r);
        let b = wrap(&mut r);
        let d = diff(&a, &b, &opts);
        assert!(d.is_empty(), "{a:?} vs {b:?}: {:?}", d.hunks);
        let e = diff(&a, &b, &Options { ignore_space: false, ..opts });
        check(&a, &b, &e, &Options { ignore_space: false, ..opts }).unwrap();
        assert!(e.hunks.iter().all(|h| h.class == Class::Space));
    }
    println!("properties: 300 re-wrapped paragraphs equal with ignore_line_breaks");
}
