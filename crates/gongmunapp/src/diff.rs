//! Before/after comparison for the page's 전후 비교: lines first, then the
//! characters inside each changed block (Myers' O(ND) algorithm), with short
//! equal runs between two changes folded into one change, so that a rewritten
//! word (`오후 3시` → `15:00`) reads as one replacement rather than a
//! scatter of single letters.
//!
//! The result always rebuilds both texts: the `Same` and `Del` segments in
//! order are `before`, the `Same` and `Ins` segments are `after`.

/// What a segment is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// In both texts.
    Same,
    /// Only in the text before.
    Del,
    /// Only in the text after.
    Ins,
}

impl Kind {
    /// `=`, `-` or `+`.
    pub fn sign(self) -> &'static str {
        match self {
            Kind::Same => "=",
            Kind::Del => "-",
            Kind::Ins => "+",
        }
    }
}

/// A run of text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Seg {
    pub kind: Kind,
    pub text: String,
}

/// Edit distance limits. A block that needs more edits is shown as removed
/// and added whole; the trace costs (D + 1)^2 words, 4 MB at 1000.
const LINE_D: usize = 1000;
const CHAR_D: usize = 1000;
/// Equal runs of at most this many characters between two changes that both
/// remove something are folded into one replacement (`9시 30분` → `09:30`
/// reads as one change, while inserted spaces in `2026.12.9` stay apart).
const FOLD: usize = 2;

/// Myers' shortest edit script of `a` into `b` as runs of (kind, length), or
/// `None` when it needs more than `max_d` insertions and deletions.
fn myers<T: PartialEq>(a: &[T], b: &[T], max_d: usize) -> Option<Vec<(Kind, usize)>> {
    let (n, m) = (a.len(), b.len());
    if n > (i32::MAX / 4) as usize || m > (i32::MAX / 4) as usize {
        return None;
    }
    let dmax = (n + m).min(max_d);
    let off = dmax as isize + 1;
    let mut v = vec![0i32; 2 * dmax + 3];
    let mut trace: Vec<Vec<i32>> = Vec::new();
    let at = |k: isize| (k + off) as usize;
    let mut done = false;
    'outer: for d in 0..=dmax as isize {
        trace.push(v[at(-d)..=at(d)].to_vec());
        let mut k = -d;
        while k <= d {
            let mut x = if k == -d || (k != d && v[at(k - 1)] < v[at(k + 1)]) {
                v[at(k + 1)]
            } else {
                v[at(k - 1)] + 1
            } as isize;
            let mut y = x - k;
            while (x as usize) < n && (y as usize) < m && y >= 0 && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[at(k)] = x as i32;
            if x as usize >= n && y as usize >= m {
                done = true;
                break 'outer;
            }
            k += 2;
        }
    }
    if !done {
        return None;
    }
    // walk back through the snapshots
    let mut ops: Vec<Kind> = Vec::with_capacity(n + m);
    let (mut x, mut y) = (n as isize, m as isize);
    for d in (0..trace.len() as isize).rev() {
        let snap = &trace[d as usize];
        let get = |k: isize| snap[(k + d) as usize] as isize;
        let k = x - y;
        let prev_k = if k == -d || (k != d && get(k - 1) < get(k + 1)) {
            k + 1
        } else {
            k - 1
        };
        let prev_x = if d == 0 { 0 } else { get(prev_k) };
        let prev_y = prev_x - prev_k;
        while x > prev_x && y > prev_y {
            ops.push(Kind::Same);
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            ops.push(if x == prev_x { Kind::Ins } else { Kind::Del });
        }
        x = prev_x;
        y = prev_y;
    }
    ops.reverse();
    let mut runs: Vec<(Kind, usize)> = Vec::new();
    for o in ops {
        match runs.last_mut() {
            Some((k, l)) if *k == o => *l += 1,
            _ => runs.push((o, 1)),
        }
    }
    Some(runs)
}

/// A region of the comparison: equal text, or one change.
enum Region {
    Same(String),
    Change(String, String),
}

fn push_same(out: &mut Vec<Region>, s: &str) {
    if s.is_empty() {
        return;
    }
    if let Some(Region::Same(t)) = out.last_mut() {
        t.push_str(s);
    } else {
        out.push(Region::Same(s.to_string()));
    }
}

fn push_change(out: &mut Vec<Region>, del: &str, ins: &str) {
    if del.is_empty() && ins.is_empty() {
        return;
    }
    if let Some(Region::Change(d, i)) = out.last_mut() {
        d.push_str(del);
        i.push_str(ins);
    } else {
        out.push(Region::Change(del.to_string(), ins.to_string()));
    }
}

/// Characters of one changed block.
fn char_block(out: &mut Vec<Region>, a: &str, b: &str) {
    let ac: Vec<char> = a.chars().collect();
    let bc: Vec<char> = b.chars().collect();
    let Some(runs) = myers(&ac, &bc, CHAR_D) else {
        push_change(out, a, b);
        return;
    };
    let (mut i, mut j) = (0usize, 0usize);
    for (k, l) in runs {
        match k {
            Kind::Same => {
                let s: String = ac[i..i + l].iter().collect();
                push_same(out, &s);
                i += l;
                j += l;
            }
            Kind::Del => {
                let s: String = ac[i..i + l].iter().collect();
                push_change(out, &s, "");
                i += l;
            }
            Kind::Ins => {
                let s: String = bc[j..j + l].iter().collect();
                push_change(out, "", &s);
                j += l;
            }
        }
    }
}

/// Folds short equal runs that sit between two changes into one change.
fn fold(regions: Vec<Region>) -> Vec<Region> {
    let mut out: Vec<Region> = Vec::with_capacity(regions.len());
    let mut it = regions.into_iter().peekable();
    while let Some(r) = it.next() {
        match r {
            Region::Same(s) => {
                let short = s.chars().count() <= FOLD && !s.contains('\n');
                let between = matches!(out.last(), Some(Region::Change(d, _)) if !d.is_empty())
                    && matches!(it.peek(), Some(Region::Change(d, _)) if !d.is_empty());
                if short && between {
                    if let Some(Region::Change(d, i)) = out.last_mut() {
                        d.push_str(&s);
                        i.push_str(&s);
                    }
                } else {
                    push_same(&mut out, &s);
                }
            }
            Region::Change(d, i) => push_change(&mut out, &d, &i),
        }
    }
    out
}

/// Compares `before` with `after`.
pub fn diff(before: &str, after: &str) -> Vec<Seg> {
    let mut regions: Vec<Region> = Vec::new();
    if before == after {
        push_same(&mut regions, before);
    } else {
        let al: Vec<&str> = before.split_inclusive('\n').collect();
        let bl: Vec<&str> = after.split_inclusive('\n').collect();
        match myers(&al, &bl, LINE_D) {
            None => char_block(&mut regions, before, after),
            Some(runs) => {
                let (mut i, mut j) = (0usize, 0usize);
                let (mut del, mut ins) = (String::new(), String::new());
                for (k, l) in runs {
                    match k {
                        Kind::Same => {
                            char_block(&mut regions, &del, &ins);
                            del.clear();
                            ins.clear();
                            push_same(&mut regions, &al[i..i + l].concat());
                            i += l;
                            j += l;
                        }
                        Kind::Del => {
                            del.push_str(&al[i..i + l].concat());
                            i += l;
                        }
                        Kind::Ins => {
                            ins.push_str(&bl[j..j + l].concat());
                            j += l;
                        }
                    }
                }
                char_block(&mut regions, &del, &ins);
            }
        }
    }
    let mut out = Vec::new();
    for r in fold(regions) {
        match r {
            Region::Same(s) => out.push(Seg {
                kind: Kind::Same,
                text: s,
            }),
            Region::Change(d, i) => {
                if !d.is_empty() {
                    out.push(Seg {
                        kind: Kind::Del,
                        text: d,
                    });
                }
                if !i.is_empty() {
                    out.push(Seg {
                        kind: Kind::Ins,
                        text: i,
                    });
                }
            }
        }
    }
    out
}

/// Number of changes (a removal, an addition, or a replacement).
pub fn changes(segs: &[Seg]) -> usize {
    let mut n = 0;
    let mut prev = Kind::Same;
    for s in segs {
        if s.kind != Kind::Same && prev == Kind::Same {
            n += 1;
        }
        prev = s.kind;
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rebuild(segs: &[Seg]) -> (String, String) {
        let mut a = String::new();
        let mut b = String::new();
        for s in segs {
            if s.kind != Kind::Ins {
                a.push_str(&s.text);
            }
            if s.kind != Kind::Del {
                b.push_str(&s.text);
            }
        }
        (a, b)
    }

    fn show(segs: &[Seg]) -> String {
        segs.iter()
            .map(|s| match s.kind {
                Kind::Same => s.text.clone(),
                Kind::Del => format!("[-{}-]", s.text),
                Kind::Ins => format!("{{+{}+}}", s.text),
            })
            .collect()
    }

    #[test]
    fn examples() {
        assert_eq!(
            show(&diff(
                "일시: 2026.12.9 오후 3시\n",
                "일시: 2026. 12. 9. 15:00\n"
            )),
            "일시: 2026.{+ +}12.{+ +}9{+.+} [-오후 3시-]{+15:00+}\n"
        );
        assert_eq!(show(&diff("9시 30분", "09:30")), "{+0+}9[-시 30분-]{+:30+}");
        assert_eq!(show(&diff("a\nb\n", "a\nb\n")), "a\nb\n");
        assert_eq!(show(&diff("", "x")), "{+x+}");
        assert_eq!(show(&diff("x", "")), "[-x-]");
        assert_eq!(
            show(&diff("바랍니다.\n", "바랍니다.  끝.\n")),
            "바랍니다.{+  끝.+}\n"
        );
        let d = diff("가\n나\n다\n", "가\n다\n라\n");
        assert_eq!(rebuild(&d), ("가\n나\n다\n".into(), "가\n다\n라\n".into()));
        assert_eq!(changes(&d), 2);
    }

    #[test]
    fn random_pairs_rebuild_both_texts() {
        let alphabet: Vec<char> = "가나 다\n.12:금원\t\u{3000}".chars().collect();
        let mut s: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut rnd = |n: usize| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % n as u64) as usize
        };
        for _ in 0..3000 {
            let la = rnd(40);
            let a: String = (0..la).map(|_| alphabet[rnd(alphabet.len())]).collect();
            // b: a with a few edits
            let mut bc: Vec<char> = a.chars().collect();
            for _ in 0..rnd(6) {
                let p = rnd(bc.len() + 1);
                match rnd(3) {
                    0 if p < bc.len() => {
                        bc.remove(p);
                    }
                    1 => bc.insert(p, alphabet[rnd(alphabet.len())]),
                    _ if p < bc.len() => bc[p] = alphabet[rnd(alphabet.len())],
                    _ => {}
                }
            }
            let b: String = bc.into_iter().collect();
            let d = diff(&a, &b);
            assert_eq!(rebuild(&d), (a.clone(), b.clone()), "{a:?} -> {b:?}");
            assert_eq!(changes(&d) > 0, a != b);
            for w in d.windows(2) {
                assert!(
                    w[0].kind != w[1].kind && !(w[0].kind == Kind::Ins && w[1].kind == Kind::Del),
                    "segments out of order: {d:?}"
                );
            }
        }
    }

    #[test]
    fn big_blocks_fall_back_to_whole_replacement() {
        let a: String = (0..5000)
            .map(|i| if i % 2 == 0 { '가' } else { '\n' })
            .collect();
        let b: String = (0..5000)
            .map(|i| if i % 2 == 0 { '나' } else { '\n' })
            .collect();
        let d = diff(&a, &b);
        assert_eq!(rebuild(&d), (a, b));
    }
}
