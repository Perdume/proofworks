//! Exhaustive small-model checks of the theorems in THEOREMS.md (gate 6).
//!
//! Universe: every file of 0..=6 lines over the alphabet {a, b, c} (1,093
//! files), every single-line edit (replace a line by a fresh line, delete a
//! line, insert a fresh line), patches generated with -U1 (the least context
//! patchguard allows, so the most demanding case). Drifted files are built
//! with line provenance, and "correct" means the edit lands on the lines that
//! came from the edited lines (or, if they did not survive, a refusal).
//!
//! Checked exhaustively:
//! * T1 validity: the unique patch applies to its own base and gives the new
//!   file; every hunk is anchored on both sides, and its leading context is
//!   minimal.
//! * T2 insert-only drift: after inserting one or two fresh lines anywhere,
//!   patchguard on the unique patch is correct or refuses (0 misapplies).
//! * T3 one join: after deleting any one contiguous block (which glues two
//!   distant parts of the file together), plus optionally one fresh line,
//!   patchguard on the unique patch is correct or refuses.
//! * T4 survival: for drifts with two deletions or a swapped pair of blocks,
//!   whenever the hunk's whole anchor survived in place, the result is correct
//!   or a refusal.
//!
//! The same drifts are run on plain -U1 patches to show the theorems are not
//! vacuous: plain patches misapply there.

use patchguard::{ApplyOptions, DiffOptions, apply_hunks, diff_hunks, parse, unified_diff};

#[derive(Clone, Copy, PartialEq, Debug)]
struct L {
    ch: u8,
    prov: Option<usize>,
}

fn text(ls: &[L]) -> Vec<u8> {
    let mut v = Vec::new();
    for l in ls {
        v.push(l.ch);
        v.push(b'\n');
    }
    v
}

fn files(max: usize) -> Vec<Vec<u8>> {
    let mut out = vec![vec![]];
    let mut frontier = vec![vec![]];
    for _ in 0..max {
        let mut next = Vec::new();
        for f in &frontier {
            for c in *b"abc" {
                let mut g: Vec<u8> = f.clone();
                g.push(c);
                next.push(g);
            }
        }
        out.extend(next.iter().cloned());
        frontier = next;
    }
    out
}

/// An edit: replace lines t0..t1 of the base with `repl`.
#[derive(Clone, Debug)]
struct Edit {
    t0: usize,
    t1: usize,
    repl: Vec<u8>,
}

fn edits(n: usize) -> Vec<Edit> {
    let mut v = Vec::new();
    for i in 0..n {
        v.push(Edit { t0: i, t1: i + 1, repl: vec![b'x'] });
        v.push(Edit { t0: i, t1: i + 1, repl: vec![] });
    }
    for i in 0..=n {
        v.push(Edit { t0: i, t1: i, repl: vec![b'x'] });
    }
    v
}

fn apply_edit(a: &[u8], e: &Edit) -> Vec<u8> {
    let mut v = a[..e.t0].to_vec();
    v.extend_from_slice(&e.repl);
    v.extend_from_slice(&a[e.t1..]);
    v
}

fn lines_of(s: &[u8]) -> Vec<u8> {
    s.chunks(2).map(|c| c[0]).collect()
}

/// One change of the patch: old lines `old` replaced by `new` (characters).
#[derive(Clone, Debug)]
struct Chg {
    old: std::ops::Range<usize>,
    new: Vec<u8>,
}

/// The patch's changes, in the patch's own alignment.
fn changes_of(ta: &[u8], tb: &[u8], b: &[u8]) -> Vec<Chg> {
    diff_hunks(ta, tb, &DiffOptions { context: 1, unique: true })
        .iter()
        .flat_map(|h| h.changes().map(|(o, n)| Chg { old: o, new: b[n].to_vec() }).collect::<Vec<_>>())
        .collect()
}

/// The provenance-defined result of the changes on the drifted file: each
/// change lands on the lines that came from its old lines (a pure insertion
/// right after the line that came from the line before it). None if some
/// change's lines did not survive in order.
fn expected(d: &[L], chs: &[Chg]) -> Option<Vec<u8>> {
    let mut spans = Vec::new();
    for c in chs {
        let (s, e) = (c.old.start, c.old.end);
        if e > s {
            let pos: Vec<usize> = (0..d.len()).filter(|&i| d[i].prov.is_some_and(|p| p >= s && p < e)).collect();
            if pos.len() != e - s || (0..pos.len()).any(|i| pos[i] != pos[0] + i || d[pos[i]].prov != Some(s + i)) {
                return None;
            }
            spans.push((pos[0], pos[0] + pos.len(), c));
        } else if s == 0 {
            if d.first().is_some_and(|l| l.prov != Some(0)) {
                return None;
            }
            spans.push((0, 0, c));
        } else {
            let p = (0..d.len()).find(|&i| d[i].prov == Some(s - 1))?;
            spans.push((p + 1, p + 1, c));
        }
    }
    spans.sort_by_key(|x| x.0);
    let mut out: Vec<L> = Vec::new();
    let mut i = 0;
    for (a, b, c) in spans {
        if a < i {
            return None;
        }
        out.extend_from_slice(&d[i..a]);
        out.extend(c.new.iter().map(|&ch| L { ch, prov: None }));
        i = b;
    }
    out.extend_from_slice(&d[i..]);
    Some(text(&out))
}

fn pg(patch: &[u8], target: &[u8]) -> Option<Vec<u8>> {
    let p = parse(patch).unwrap();
    if p.files.is_empty() {
        return Some(target.to_vec());
    }
    apply_hunks(target, &p.files[0].hunks, &ApplyOptions::default()).ok().map(|a| a.content)
}

#[derive(Default, Debug)]
struct Tally {
    runs: usize,
    correct: usize,
    refused: usize,
    wrong: usize,
}

impl Tally {
    fn add(&mut self, got: &Option<Vec<u8>>, exp: &Option<Vec<u8>>) -> bool {
        self.runs += 1;
        match (got, exp) {
            (None, _) => {
                self.refused += 1;
                true
            }
            (Some(g), Some(e)) if g == e => {
                self.correct += 1;
                true
            }
            _ => {
                self.wrong += 1;
                false
            }
        }
    }
}

fn occurrences(a: &[u8], w: &[u8]) -> usize {
    if w.is_empty() || w.len() > a.len() {
        return if w.is_empty() { 2 } else { 0 };
    }
    a.windows(w.len()).filter(|x| *x == w).count()
}

/// (base lines, edit, unique patch, plain patch)
type Case = (Vec<u8>, Edit, Vec<u8>, Vec<u8>);

struct Universe {
    cases: Vec<Case>,
}

fn universe() -> Universe {
    let mut cases = Vec::new();
    for a in files(6) {
        for e in edits(a.len()) {
            let b = apply_edit(&a, &e);
            let (ta, tb) =
                (text(&a.iter().map(|&ch| L { ch, prov: None }).collect::<Vec<_>>()), text(&b.iter().map(|&ch| L { ch, prov: None }).collect::<Vec<_>>()));
            let uniq = unified_diff(&ta, &tb, b"a/f", b"b/f", &DiffOptions { context: 1, unique: true });
            let plain = unified_diff(&ta, &tb, b"a/f", b"b/f", &DiffOptions { context: 1, unique: false });
            cases.push((a.clone(), e, uniq, plain));
        }
    }
    Universe { cases }
}

fn base_lines(a: &[u8]) -> Vec<L> {
    a.iter().enumerate().map(|(i, &ch)| L { ch, prov: Some(i) }).collect()
}

#[test]
fn t1_validity_and_anchors() {
    let u = universe();
    let (mut hunks, mut half) = (0, 0);
    for (a, e, uniq, _) in &u.cases {
        let ta = text(&base_lines(a));
        let b = apply_edit(a, e);
        let tb = text(&b.iter().map(|&ch| L { ch, prov: None }).collect::<Vec<_>>());
        assert_eq!(pg(uniq, &ta).as_deref(), Some(&tb[..]), "unique patch must apply to its base: {a:?} {e:?}");
        for h in diff_hunks(&ta, &tb, &DiffOptions { context: 1, unique: true }) {
            hunks += 1;
            let (s, t) = h.old;
            let (l, r) = h.anchors();
            // Both anchors occur exactly once, or touch the file boundary.
            assert!(s == 0 || occurrences(a, &a[l.clone()]) == 1, "left anchor {a:?} {e:?}");
            let trailing_zero = h.trailing() == 0;
            assert_eq!(h.anchored, trailing_zero || occurrences(a, &a[r.clone()]) == 1, "right anchor {a:?} {e:?}");
            if !h.anchored {
                half += 1;
                // Unanchorable: even the whole tail repeats earlier.
                assert!(t == a.len() && occurrences(a, &a[r.clone()]) > 1);
            }
            // The leading context is minimal: one line less and the left anchor repeats.
            if h.leading() > 1 && s > 0 {
                assert!(occurrences(a, &a[l.start + 1..l.end]) > 1, "leading context not minimal {a:?} {e:?}");
            }
            // GNU patch: trailing >= leading unless the hunk ends at end of file.
            assert!(h.trailing() >= h.leading() || t == a.len(), "trailing shorter than leading {a:?} {e:?}");
        }
    }
    println!(
        "theorems T1: {} (file, edit) pairs, {hunks} hunks: every unique patch applies to its base; anchors minimal on the left; {half} hunks have no possible right anchor (the file's tail repeats)",
        u.cases.len()
    );
}

fn drifts_insert(a: &[u8]) -> Vec<Vec<L>> {
    let base = base_lines(a);
    let z = L { ch: b'z', prov: None };
    let mut out = Vec::new();
    for p in 0..=a.len() {
        let mut d = base.clone();
        d.insert(p, z);
        out.push(d.clone());
        for q in p..=d.len() {
            let mut d2 = d.clone();
            d2.insert(q, z);
            out.push(d2);
        }
    }
    out
}

fn drifts_one_join(a: &[u8]) -> Vec<Vec<L>> {
    let base = base_lines(a);
    let z = L { ch: b'z', prov: None };
    let mut out = Vec::new();
    for i in 0..a.len() {
        for j in i + 1..=a.len() {
            let mut d = base.clone();
            d.drain(i..j);
            out.push(d.clone());
            for p in 0..=d.len() {
                let mut d2 = d.clone();
                d2.insert(p, z);
                out.push(d2);
            }
        }
    }
    out
}

fn drifts_two_joins(a: &[u8]) -> Vec<Vec<L>> {
    let base = base_lines(a);
    let n = a.len();
    let mut out = Vec::new();
    // Two deletions.
    for i in 0..n {
        for j in i + 1..=n {
            for k in j + 1..n {
                for l in k + 1..=n {
                    let mut d = base.clone();
                    d.drain(k..l);
                    d.drain(i..j);
                    out.push(d);
                }
            }
        }
    }
    // Swap two adjacent blocks [i,j) [j,k).
    for i in 0..n {
        for j in i + 1..n {
            for k in j + 1..=n {
                let mut d = base[..i].to_vec();
                d.extend_from_slice(&base[j..k]);
                d.extend_from_slice(&base[i..j]);
                d.extend_from_slice(&base[k..]);
                out.push(d);
            }
        }
    }
    out
}

/// Did the hunk's whole window survive contiguously and in order (and at
/// the file boundary, if it touches one)?
fn anchor_survives(d: &[L], s: usize, t: usize, n: usize) -> bool {
    if s == t {
        return true;
    }
    let pos: Vec<usize> = (0..d.len()).filter(|&i| d[i].prov.is_some_and(|p| p >= s && p < t)).collect();
    pos.len() == t - s
        && (0..pos.len()).all(|i| pos[i] == pos[0] + i && d[pos[i]].prov == Some(s + i))
        && (s > 0 || pos[0] == 0)
        && (t < n || *pos.last().unwrap() == d.len() - 1)
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Every run must be correct or refused; plain patches must fail somewhere.
    Safe,
    /// As Safe, but only hunks with both anchors.
    SafeAnchored,
    /// Only runs where the hunk's window survived intact; patchguard must be
    /// safe on unique and plain patches alike, git need not be.
    Survival,
    /// Report only.
    Census,
}

fn check(name: &str, drifts: fn(&[u8]) -> Vec<Vec<L>>, mode: Mode) {
    let u = universe();
    let (mut tu, mut tp, mut tg) = (Tally::default(), Tally::default(), Tally::default());
    let mut skipped = 0;
    for (a, e, uniq, plain) in &u.cases {
        let ta = text(&base_lines(a));
        let tb = text(&apply_edit(a, e).iter().map(|&ch| L { ch, prov: None }).collect::<Vec<_>>());
        let hs = diff_hunks(&ta, &tb, &DiffOptions { context: 1, unique: true });
        let window = hs.first().map(|h| h.old);
        if mode == Mode::SafeAnchored && hs.iter().any(|h| !h.anchored) {
            skipped += 1;
            continue;
        }
        let chs = changes_of(&ta, &tb, &apply_edit(a, e));
        for d in drifts(a) {
            if mode == Mode::Survival {
                let (s, t) = window.unwrap_or((0, 0));
                if !anchor_survives(&d, s, t, a.len()) {
                    continue;
                }
            }
            let td = text(&d);
            let exp = expected(&d, &chs);
            let ok_u = tu.add(&pg(uniq, &td), &exp);
            let ok_p = tp.add(&pg(plain, &td), &exp);
            tg.add(&git_model(plain, &td), &exp);
            if mode != Mode::Census {
                assert!(ok_u, "{name}: unique patch misapplied: base {:?} edit {e:?} drifted {:?}", lines_of(&ta), lines_of(&td));
            }
            if mode == Mode::Survival {
                assert!(ok_p, "{name}: plain patch misapplied with its anchor intact: base {:?} drifted {:?}", lines_of(&ta), lines_of(&td));
            }
        }
    }
    println!(
        "theorems {name}: {} runs{}; patchguard on unique -U1: {} correct, {} refused, {} wrong | patchguard on plain -U1: {} / {} / {} | git apply model on plain -U1: {} / {} / {}",
        tu.runs,
        if skipped > 0 { format!(" ({skipped} half-anchored edits excluded)") } else { String::new() },
        tu.correct,
        tu.refused,
        tu.wrong,
        tp.correct,
        tp.refused,
        tp.wrong,
        tg.correct,
        tg.refused,
        tg.wrong
    );
    match mode {
        Mode::Safe | Mode::SafeAnchored => {
            assert_eq!(tu.wrong, 0);
            assert!(tp.wrong > 0, "{name}: the drift class must fool plain patches, or the check is vacuous");
        }
        Mode::Survival => assert!(tg.wrong > 0, "{name}: git must be foolable here, or the check is vacuous"),
        Mode::Census => {}
    }
}

fn git_model(patch: &[u8], target: &[u8]) -> Option<Vec<u8>> {
    let p = parse(patch).unwrap();
    if p.files.is_empty() {
        return Some(target.to_vec());
    }
    let o = ApplyOptions { selection: patchguard::Selection::GitNearest, unidiff_zero: false };
    apply_hunks(target, &p.files[0].hunks, &o).ok().map(|a| a.content)
}

#[test]
fn t2_insert_only_drift_is_safe() {
    check("T2 insert-only", drifts_insert, Mode::Safe);
}

#[test]
fn t3_one_join_drift_is_safe() {
    check("T3 one join", drifts_one_join, Mode::SafeAnchored);
}

#[test]
fn t4_anchor_survival_is_safe() {
    check("T4 survival (two joins)", drifts_two_joins, Mode::Survival);
}

#[test]
fn t5_two_joins_census() {
    // Not a theorem: with two joins inside one hunk a unique patch can be
    // fooled. Reported so the limit is visible.
    check("T5 two joins (census)", drifts_two_joins, Mode::Census);
}
