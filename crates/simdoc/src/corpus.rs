//! The corpus: documents, excluded text, pairs and their shared passages.

use crate::norm::{Normalized, normalize};
use crate::winnow::{kgram_hashes, winnow};
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

/// How documents are compared.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Characters per k-gram (default 12). Shorter shared runs than `k` are never seen.
    pub k: usize,
    /// Winnowing window, in k-grams (default 8).
    pub w: usize,
    /// Compare letters regardless of case (`A` = `a`; default on).
    pub fold_case: bool,
    /// Compare full-width ASCII as ASCII (`Ａ１` = `A1`; default on).
    pub fold_width: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { k: 12, w: 8, fold_case: true, fold_width: true }
    }
}

impl Options {
    /// The guarantee threshold `t = w + k - 1`: every passage of at least `t` normalized
    /// characters that two documents share is found.
    pub fn guarantee(&self) -> usize {
        self.w.max(1) + self.k.max(1) - 1
    }
}

/// One passage two documents share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    /// Byte range in the original text of document `a` (from its first to its last shared
    /// letter or digit; the spaces and punctuation between them included).
    pub a: Range<usize>,
    /// Byte range in the original text of document `b`.
    pub b: Range<usize>,
    /// Range in the normalized text of `a` (what is compared).
    pub a_norm: Range<usize>,
    /// Range in the normalized text of `b`; as long as `a_norm` and equal to it.
    pub b_norm: Range<usize>,
}

impl Span {
    /// Normalized characters in the passage.
    pub fn len(&self) -> usize {
        self.a_norm.len()
    }

    /// Always false: a reported passage has at least `k` characters.
    pub fn is_empty(&self) -> bool {
        self.a_norm.is_empty()
    }
}

/// Two documents that share passages. `a < b`, indices in the order of [`Corpus::add`].
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub a: usize,
    pub b: usize,
    /// Distinct fingerprints the two share (excluded text never counts).
    pub shared_fingerprints: usize,
    /// Normalized characters the two share: the smaller of `shared_a` and `shared_b`.
    pub shared_chars: usize,
    /// Normalized characters of `a` inside a shared passage.
    pub shared_a: usize,
    /// Normalized characters of `b` inside a shared passage.
    pub shared_b: usize,
    /// Normalized characters of `a` outside excluded text (the denominator of `score_a`).
    pub len_a: usize,
    /// Normalized characters of `b` outside excluded text.
    pub len_b: usize,
    /// The shared passages, sorted by position in `a`, then in `b`.
    pub spans: Vec<Span>,
    /// Some(c) when everything `a` and `b` share is also in document `c`, and `a`–`c` and
    /// `b`–`c` each share more than `a`–`b` do: the likely story is that `a` and `b` each
    /// copied from (or into) `c`, not from each other ("다른 글을 거쳐").
    pub via: Option<usize>,
    /// How many other documents contain everything `a` and `b` share.
    pub also_in: usize,
}

impl Pair {
    /// Share of `a`'s own text that is in a shared passage, 0.0..=1.0.
    pub fn score_a(&self) -> f64 {
        if self.len_a == 0 { 0.0 } else { self.shared_a as f64 / self.len_a as f64 }
    }

    /// Share of `b`'s own text that is in a shared passage, 0.0..=1.0.
    pub fn score_b(&self) -> f64 {
        if self.len_b == 0 { 0.0 } else { self.shared_b as f64 / self.len_b as f64 }
    }
}

struct Doc {
    id: String,
    text: String,
    norm: Normalized,
    hashes: Vec<u64>,
}

/// Documents to compare with one another.
///
/// ```
/// use simdoc::{Corpus, Options};
/// let mut c = Corpus::new(Options::default());
/// c.exclude("다음 글을 읽고 생각을 쓰시오.");
/// c.add("민수", "다음 글을 읽고 생각을 쓰시오. 기후 위기는 우리 모두가 함께 해결해야 할 과제이다.");
/// c.add("지아", "나는 이렇게 생각한다. 기후위기는 우리 모두가, 함께 해결해야 할 과제이다!");
/// c.add("서준", "다음 글을 읽고 생각을 쓰시오. 나는 반대한다.");
/// let pairs = c.pairs(1);
/// assert_eq!(pairs.len(), 1); // the assignment text everyone has does not count
/// let p = &pairs[0];
/// assert_eq!((c.id(p.a), c.id(p.b)), ("민수", "지아"));
/// assert_eq!(&c.text(p.a)[p.spans[0].a.clone()], "기후 위기는 우리 모두가 함께 해결해야 할 과제이다");
/// assert_eq!(&c.text(p.b)[p.spans[0].b.clone()], "기후위기는 우리 모두가, 함께 해결해야 할 과제이다");
/// ```
pub struct Corpus {
    opts: Options,
    docs: Vec<Doc>,
    excluded: Vec<u64>,
}

/// A fingerprint that occurs `m` times in one document and `n` times in the other seeds
/// `m * n` candidate passages. Beyond `REPEAT_CAP * REPEAT_CAP` of them (a refrain, a run of
/// ㅋㅋㅋ…) only its first `REPEAT_CAP` occurrences on each side seed.
const REPEAT_CAP: usize = 64;

/// Seeds tried per pair at most (only text that repeats itself hundreds of times gets near).
const SEED_BUDGET: usize = 1 << 16;

/// Sorted, disjoint half-open intervals.
#[derive(Clone, Debug, Default)]
struct Intervals(Vec<(u32, u32)>);

impl Intervals {
    fn insert(&mut self, s: u32, e: u32) {
        if s >= e {
            return;
        }
        let v = &mut self.0;
        let i = v.partition_point(|&(_, ve)| ve < s);
        let mut j = i;
        let (mut ns, mut ne) = (s, e);
        while j < v.len() && v[j].0 <= ne {
            ns = ns.min(v[j].0);
            ne = ne.max(v[j].1);
            j += 1;
        }
        v.splice(i..j, [(ns, ne)]);
    }

    fn covers(&self, s: u32, e: u32) -> bool {
        if s >= e {
            return true;
        }
        let i = self.0.partition_point(|&(vs, _)| vs <= s);
        i > 0 && self.0[i - 1].1 >= e
    }

    fn total(&self) -> usize {
        self.0.iter().map(|&(s, e)| (e - s) as usize).sum()
    }

    /// Pieces of [s, e) outside these intervals (shifted by `-shift`).
    fn subtract(&self, s: u32, e: u32, shift: i64, out: &mut Vec<(u32, u32)>) {
        let mut cur = s;
        for &(vs, ve) in &self.0 {
            let (vs, ve) = ((vs as i64 - shift).max(0) as u32, (ve as i64 - shift).max(0) as u32);
            if ve <= cur {
                continue;
            }
            if vs >= e {
                break;
            }
            if vs > cur {
                out.push((cur, vs));
            }
            cur = cur.max(ve);
            if cur >= e {
                break;
            }
        }
        if cur < e {
            out.push((cur, e));
        }
    }
}

/// Pair counters: a triangular table while it is small, a map beyond.
enum PairTable {
    Dense { n: usize, v: Vec<u32> },
    Sparse(BTreeMap<(u32, u32), u32>),
}

impl PairTable {
    fn new(n: usize) -> PairTable {
        let cells = n.saturating_mul(n.saturating_sub(1)) / 2;
        if cells <= 1 << 22 {
            PairTable::Dense { n, v: alloc::vec![0; cells] }
        } else {
            PairTable::Sparse(BTreeMap::new())
        }
    }

    fn idx(n: usize, a: usize, b: usize) -> usize {
        // Row a holds b in a+1..n.
        a * (2 * n - a - 1) / 2 + (b - a - 1)
    }

    fn bump(&mut self, a: usize, b: usize) {
        match self {
            PairTable::Dense { n, v } => v[Self::idx(*n, a, b)] += 1,
            PairTable::Sparse(m) => *m.entry((a as u32, b as u32)).or_insert(0) += 1,
        }
    }

    fn set(&mut self, a: usize, b: usize, x: u32) {
        match self {
            PairTable::Dense { n, v } => v[Self::idx(*n, a, b)] = x,
            PairTable::Sparse(m) => {
                m.insert((a as u32, b as u32), x);
            }
        }
    }

    fn get(&self, a: usize, b: usize) -> u32 {
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        match self {
            PairTable::Dense { n, v } => v[Self::idx(*n, a, b)],
            PairTable::Sparse(m) => m.get(&(a as u32, b as u32)).copied().unwrap_or(0),
        }
    }

    fn nonzero(&self) -> Vec<(usize, usize, u32)> {
        let mut out = Vec::new();
        match self {
            PairTable::Dense { n, v } => {
                let mut i = 0;
                for a in 0..*n {
                    for b in a + 1..*n {
                        if v[i] > 0 {
                            out.push((a, b, v[i]));
                        }
                        i += 1;
                    }
                }
            }
            PairTable::Sparse(m) => {
                out.extend(m.iter().filter(|&(_, &x)| x > 0).map(|(&(a, b), &x)| (a as usize, b as usize, x)))
            }
        }
        out
    }
}

/// Per-document winnowing result for one `pairs` call.
struct Prepared {
    /// Fingerprints (hash, position), sorted by hash then position.
    by_hash: Vec<(u64, u32)>,
    /// Normalized characters covered by excluded k-grams.
    excluded: Intervals,
}

impl Corpus {
    pub fn new(opts: Options) -> Corpus {
        let opts = Options { k: opts.k.max(1), w: opts.w.max(1), ..opts };
        Corpus { opts, docs: Vec::new(), excluded: Vec::new() }
    }

    pub fn options(&self) -> &Options {
        &self.opts
    }

    /// Adds a document; returns its index (0, 1, 2, … in the order of adding).
    pub fn add(&mut self, id: &str, text: &str) -> usize {
        let norm = normalize(text, self.opts.fold_case, self.opts.fold_width);
        let hashes = kgram_hashes(&norm.chars, self.opts.k);
        self.docs.push(Doc { id: String::from(id), text: String::from(text), norm, hashes });
        self.docs.len() - 1
    }

    /// Text everyone was given (the assignment, a reading passage, a form): none of its
    /// k-grams is ever a fingerprint, so copying it is not a match.
    ///
    /// Every k-gram is removed, not just the fingerprints the excluded text would have on its
    /// own: where a document's window straddles the edge of the excluded text, it may pick
    /// a k-gram of it that was not one of those fingerprints.
    pub fn exclude(&mut self, text: &str) {
        let norm = normalize(text, self.opts.fold_case, self.opts.fold_width);
        self.excluded.extend(kgram_hashes(&norm.chars, self.opts.k));
        self.excluded.sort_unstable();
        self.excluded.dedup();
    }

    pub fn len(&self) -> usize {
        self.docs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.docs.is_empty()
    }

    pub fn id(&self, i: usize) -> &str {
        &self.docs[i].id
    }

    pub fn text(&self, i: usize) -> &str {
        &self.docs[i].text
    }

    /// The normalized text of document `i` (what is compared).
    pub fn normalized(&self, i: usize) -> String {
        self.docs[i].norm.chars.iter().collect()
    }

    /// Length of the normalized text of document `i`, in characters.
    pub fn normalized_len(&self, i: usize) -> usize {
        self.docs[i].norm.chars.len()
    }

    /// Normalized characters of document `i` outside excluded text.
    pub fn own_len(&self, i: usize) -> usize {
        self.normalized_len(i) - self.prepare(&self.docs[i]).excluded.total()
    }

    /// The original byte range of each normalized character of document `i`.
    pub fn normalized_sources(&self, i: usize) -> Vec<Range<usize>> {
        self.docs[i].norm.src.iter().map(|&(s, e)| s as usize..e as usize).collect()
    }

    /// The fingerprints of document `i`: (hash, position in the normalized text), in order
    /// of position.
    pub fn fingerprints(&self, i: usize) -> Vec<(u64, usize)> {
        let d = &self.docs[i];
        let masked = self.masked(&d.hashes);
        winnow(&d.hashes, &masked, self.opts.w).into_iter().map(|(h, p)| (h, p as usize)).collect()
    }

    fn masked(&self, hashes: &[u64]) -> Vec<bool> {
        if self.excluded.is_empty() {
            return alloc::vec![false; hashes.len()];
        }
        hashes.iter().map(|h| self.excluded.binary_search(h).is_ok()).collect()
    }

    fn prepare(&self, d: &Doc) -> Prepared {
        let masked = self.masked(&d.hashes);
        let mut by_hash = winnow(&d.hashes, &masked, self.opts.w);
        by_hash.sort_unstable();
        let mut excluded = Intervals::default();
        let k = self.opts.k as u32;
        for (j, &m) in masked.iter().enumerate() {
            if m {
                excluded.insert(j as u32, j as u32 + k);
            }
        }
        Prepared { by_hash, excluded }
    }

    /// Every pair of documents that shares a passage, with the passages; most shared text
    /// first. A pair is reported when it shares at least `min_shared` fingerprints, or a
    /// passage of at least `t = w + k - 1` normalized characters (19 by default).
    ///
    /// The guarantee: any passage of at least `t` characters that two documents share
    /// makes them share a fingerprint, so it is always reported, whatever `min_shared` is
    /// (excluded text is cut out first; what is left of the passage must still be `t`
    /// long). A shorter shared passage may or may not be found. A pair whose only match is
    /// one fingerprint and a passage shorter than `t` is usually chance (two students
    /// writing the same dozen letters): `min_shared = 2` hides those, `1` shows them.
    pub fn pairs(&self, min_shared: usize) -> Vec<Pair> {
        let n = self.docs.len();
        let prep: Vec<Prepared> = self.docs.iter().map(|d| self.prepare(d)).collect();
        // Inverted index: every (hash, document) once, grouped by hash.
        let mut entries: Vec<(u64, u32)> = Vec::new();
        for (i, p) in prep.iter().enumerate() {
            let mut last = None;
            for &(h, _) in &p.by_hash {
                if last != Some(h) {
                    entries.push((h, i as u32));
                    last = Some(h);
                }
            }
        }
        entries.sort_unstable();
        let mut table = PairTable::new(n);
        let mut g = 0;
        while g < entries.len() {
            let mut e = g + 1;
            while e < entries.len() && entries[e].0 == entries[g].0 {
                e += 1;
            }
            for x in g..e {
                for y in x + 1..e {
                    table.bump(entries[x].1 as usize, entries[y].1 as usize);
                }
            }
            g = e;
        }
        let min_shared = min_shared.max(1);
        let t = self.opts.guarantee();
        let mut pairs: Vec<Pair> = Vec::new();
        let mut unions: Vec<(Intervals, Intervals)> = Vec::new();
        for (a, b, count) in table.nonzero() {
            if let Some((pair, ua, ub)) = self.pair(a, b, count as usize, &prep) {
                if pair.shared_fingerprints >= min_shared || pair.spans.iter().any(|s| s.len() >= t) {
                    pairs.push(pair);
                    unions.push((ua, ub));
                }
            }
        }
        // "Via another document": index the reported pairs, then look at common neighbours.
        let mut index = PairTable::new(n);
        let mut adj: Vec<Vec<usize>> = alloc::vec![Vec::new(); n];
        for (i, p) in pairs.iter().enumerate() {
            index.set(p.a, p.b, i as u32 + 1);
            adj[p.a].push(p.b);
            adj[p.b].push(p.a);
        }
        for v in &mut adj {
            v.sort_unstable();
        }
        for i in 0..pairs.len() {
            let (x, y) = (pairs[i].a, pairs[i].b);
            let (mut via, mut also) = (None, 0);
            let (mut p, mut q) = (0, 0);
            while p < adj[x].len() && q < adj[y].len() {
                let (zx, zy) = (adj[x][p], adj[y][q]);
                if zx < zy {
                    p += 1;
                    continue;
                }
                if zy < zx {
                    q += 1;
                    continue;
                }
                let z = zx;
                p += 1;
                q += 1;
                let (ixz, iyz) = (index.get(x, z) as usize - 1, index.get(y, z) as usize - 1);
                // x's side of x–z and y's side of y–z.
                let ux = if x < z { &unions[ixz].0 } else { &unions[ixz].1 };
                let uy = if y < z { &unions[iyz].0 } else { &unions[iyz].1 };
                let covered = pairs[i].spans.iter().all(|s| {
                    ux.covers(s.a_norm.start as u32, s.a_norm.end as u32)
                        && uy.covers(s.b_norm.start as u32, s.b_norm.end as u32)
                });
                if covered {
                    also += 1;
                    let c = pairs[i].shared_chars;
                    if via.is_none() && c < pairs[ixz].shared_chars && c < pairs[iyz].shared_chars {
                        via = Some(z);
                    }
                }
            }
            pairs[i].via = via;
            pairs[i].also_in = also;
        }
        pairs.sort_by(|p, q| q.shared_chars.cmp(&p.shared_chars).then(p.a.cmp(&q.a)).then(p.b.cmp(&q.b)));
        pairs
    }

    /// The passages of one pair, or None when nothing is left once excluded text is cut out.
    fn pair(&self, a: usize, b: usize, count: usize, prep: &[Prepared]) -> Option<(Pair, Intervals, Intervals)> {
        let k = self.opts.k;
        let (da, db) = (&self.docs[a], &self.docs[b]);
        let (ca, cb) = (&da.norm.chars, &db.norm.chars);
        let (fa, fb) = (&prep[a].by_hash, &prep[b].by_hash);
        // Seeds: positions of shared fingerprints, merge-joined by hash.
        let mut seeds: Vec<(u32, u32)> = Vec::new();
        let (mut i, mut j) = (0, 0);
        while i < fa.len() && j < fb.len() {
            let (ha, hb) = (fa[i].0, fb[j].0);
            if ha < hb {
                i += 1;
                continue;
            }
            if hb < ha {
                j += 1;
                continue;
            }
            let ie = i + fa[i..].partition_point(|&(h, _)| h == ha);
            let je = j + fb[j..].partition_point(|&(h, _)| h == ha);
            let (ia, jb) = if (ie - i) * (je - j) > REPEAT_CAP * REPEAT_CAP {
                ((ie - i).min(REPEAT_CAP), (je - j).min(REPEAT_CAP))
            } else {
                (ie - i, je - j)
            };
            'add: for x in &fa[i..i + ia] {
                for y in &fb[j..j + jb] {
                    if seeds.len() == SEED_BUDGET {
                        break 'add;
                    }
                    seeds.push((x.1, y.1));
                }
            }
            i = ie;
            j = je;
        }
        seeds.sort_unstable();
        // Extend every seed to the longest equal run on its diagonal; skip seeds inside a run
        // already found on the same diagonal.
        let mut runs: BTreeSet<(i64, u32, u32)> = BTreeSet::new();
        let mut raw: Vec<(u32, u32, i64)> = Vec::new(); // (start in a, end in a, b - a)
        for &(pa, pb) in &seeds {
            let d = pb as i64 - pa as i64;
            if let Some(&(rd, _, re)) = runs.range(..=(d, pa, u32::MAX)).next_back() {
                if rd == d && re > pa {
                    continue;
                }
            }
            let (pa, pb) = (pa as usize, pb as usize);
            if ca[pa..pa + k] != cb[pb..pb + k] {
                continue; // hash collision
            }
            let (mut s, mut t) = (pa, pb);
            while s > 0 && t > 0 && ca[s - 1] == cb[t - 1] {
                s -= 1;
                t -= 1;
            }
            let (mut e, mut f) = (pa + k, pb + k);
            while e < ca.len() && f < cb.len() && ca[e] == cb[f] {
                e += 1;
                f += 1;
            }
            runs.insert((d, s as u32, e as u32));
            raw.push((s as u32, e as u32, d));
        }
        // Cut out excluded text (as either document has it), keep pieces of at least k.
        let mut pieces: Vec<(u32, u32, i64)> = Vec::new();
        let mut tmp = Vec::new();
        let mut tmp2 = Vec::new();
        for &(s, e, d) in &raw {
            tmp.clear();
            prep[a].excluded.subtract(s, e, 0, &mut tmp);
            for &(s1, e1) in &tmp {
                tmp2.clear();
                prep[b].excluded.subtract(s1, e1, d, &mut tmp2);
                for &(s2, e2) in &tmp2 {
                    if (e2 - s2) as usize >= k {
                        pieces.push((s2, e2, d));
                    }
                }
            }
        }
        // Longest first; keep a piece only if it adds text on one side or the other (a passage
        // repeated in one document is reported once per place, a periodic run once).
        pieces.sort_by(|x, y| (y.1 - y.0).cmp(&(x.1 - x.0)).then(x.0.cmp(&y.0)).then(x.2.cmp(&y.2)));
        let (mut ua, mut ub) = (Intervals::default(), Intervals::default());
        let mut kept: Vec<(u32, u32, i64)> = Vec::new();
        for &(s, e, d) in &pieces {
            let (bs, be) = ((s as i64 + d) as u32, (e as i64 + d) as u32);
            if ua.covers(s, e) && ub.covers(bs, be) {
                continue;
            }
            ua.insert(s, e);
            ub.insert(bs, be);
            kept.push((s, e, d));
        }
        if kept.is_empty() {
            return None;
        }
        kept.sort_by_key(|&(s, _, d)| (s, d));
        let spans = kept
            .iter()
            .map(|&(s, e, d)| {
                let (bs, be) = ((s as i64 + d) as usize, (e as i64 + d) as usize);
                Span {
                    a: source_range(&da.norm.src[s as usize..e as usize]),
                    b: source_range(&db.norm.src[bs..be]),
                    a_norm: s as usize..e as usize,
                    b_norm: bs..be,
                }
            })
            .collect();
        let (shared_a, shared_b) = (ua.total(), ub.total());
        let pair = Pair {
            a,
            b,
            shared_fingerprints: count,
            shared_chars: shared_a.min(shared_b),
            shared_a,
            shared_b,
            len_a: ca.len() - prep[a].excluded.total(),
            len_b: cb.len() - prep[b].excluded.total(),
            spans,
            via: None,
            also_in: 0,
        };
        Some((pair, ua, ub))
    }
}

fn source_range(src: &[(u32, u32)]) -> Range<usize> {
    let s = src.iter().map(|x| x.0).min().unwrap_or(0);
    let e = src.iter().map(|x| x.1).max().unwrap_or(0);
    s as usize..e as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals() {
        let mut v = Intervals::default();
        v.insert(5, 10);
        v.insert(20, 25);
        v.insert(9, 12);
        assert_eq!(v.0, [(5, 12), (20, 25)]);
        v.insert(12, 20);
        assert_eq!(v.0, [(5, 25)]);
        assert!(v.covers(5, 25) && v.covers(7, 8) && !v.covers(4, 6) && !v.covers(24, 26));
        let mut out = Vec::new();
        let mut w = Intervals::default();
        w.insert(3, 5);
        w.insert(8, 9);
        w.subtract(0, 10, 0, &mut out);
        assert_eq!(out, [(0, 3), (5, 8), (9, 10)]);
        out.clear();
        w.subtract(0, 10, 3, &mut out); // the intervals seen 3 to the left: (0, 2), (5, 6)
        assert_eq!(out, [(2, 5), (6, 10)]);
    }

    #[test]
    fn pair_table_index() {
        for n in 2..8 {
            let mut seen = alloc::vec![false; n * (n - 1) / 2];
            for a in 0..n {
                for b in a + 1..n {
                    let i = PairTable::idx(n, a, b);
                    assert!(!seen[i]);
                    seen[i] = true;
                }
            }
            assert!(seen.iter().all(|&x| x));
        }
    }
}
