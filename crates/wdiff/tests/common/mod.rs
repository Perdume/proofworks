#![allow(dead_code)]
//! Shared test helpers: a seeded generator of contract-like Korean documents, a random editor
//! that records what it changed (word insertions, deletions and replacements, changed amounts,
//! dates, periods, ratios, clause numbers and counts, inserted and deleted paragraphs, moved
//! paragraphs with and without edits), and a checker of every structural promise of a Diff.

use std::ops::Range;

use wdiff::{Class, Diff, Kind, Options, apply};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
    pub fn range(&mut self, lo: usize, hi: usize) -> usize {
        lo + self.below(hi - lo + 1)
    }
    pub fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
    pub fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

pub fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

const SYL: &[&str] = &[
    "가", "나", "다", "라", "마", "바", "사", "아", "자", "차", "카", "타", "파", "하", "계", "약", "서", "명", "정",
    "산", "용", "역", "대", "금", "지", "급", "기", "간", "해", "제", "통", "보", "책", "임", "손", "배", "상", "의",
    "무", "권", "리", "관", "리", "검", "수", "납", "품", "설", "치", "운", "영", "유", "지", "비", "밀", "준", "수",
    "변", "경",
];
const PARTICLES: &[&str] =
    &["은", "는", "이", "가", "을", "를", "에", "에게", "의", "로", "으로", "와", "과", "도", ""];
const VERBS: &[&str] = &["한다.", "하여야 한다.", "할 수 있다.", "하지 아니한다.", "본다.", "정한다."];

/// A word of 2–4 random syllables with an optional particle: rarely equal to another word.
pub fn word(r: &mut Rng) -> String {
    let mut w = String::new();
    for _ in 0..r.range(2, 4) {
        w.push_str(r.pick(SYL));
    }
    w.push_str(r.pick(PARTICLES));
    w
}

/// What an edit changed, for the recall check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Expect {
    /// A change somewhere in these words; with a class when the edit changes one number.
    Change(Option<Class>),
    /// A paragraph that moved (edited or not).
    Move { edited: bool },
}

#[derive(Clone, Debug)]
pub struct Word {
    pub text: String,
    pub id: u64,
    /// Kind of number slot: the class a change of this word must get.
    pub slot: Option<Class>,
}

pub type Doc = Vec<Vec<Word>>;

pub struct Gen {
    pub r: Rng,
    next_id: u64,
}

impl Gen {
    pub fn new(seed: u64) -> Gen {
        Gen { r: Rng(seed), next_id: 1 }
    }

    fn w(&mut self, text: String, slot: Option<Class>) -> Word {
        self.next_id += 1;
        Word { text, id: self.next_id, slot }
    }

    pub fn plain(&mut self) -> Word {
        let t = word(&mut self.r);
        self.w(t, None)
    }

    /// A number slot of the given class, freshly drawn.
    pub fn slot(&mut self, c: Class) -> Vec<Word> {
        let r = &mut self.r;
        let texts: Vec<(String, Option<Class>)> = match c {
            Class::Amount => match r.below(3) {
                0 => vec![
                    ("금".into(), None),
                    (format!("{}원(부가세", commas(r.range(1, 999) as u64 * 10_000)), Some(c)),
                    ("별도)을".into(), None),
                ],
                1 => vec![(format!("{}원을", commas(r.range(1, 99_999) as u64 * 100)), Some(c))],
                _ => vec![(format!("{}만", r.range(1, 9_999)), Some(c)), ("원으로".into(), None)],
            },
            Class::Date => match r.below(2) {
                0 => vec![
                    (format!("{}.", r.range(2020, 2030)), None),
                    (format!("{}.", r.range(1, 12)), None),
                    (format!("{}.까지", r.range(1, 28)), Some(c)),
                ],
                _ => vec![(format!("{}월", r.range(1, 12)), None), (format!("{}일까지", r.range(1, 28)), Some(c))],
            },
            Class::Period => match r.below(3) {
                0 => vec![(format!("{}일", r.range(1, 365)), Some(c)), ("이내에".into(), None)],
                1 => vec![(format!("{}개월간", r.range(1, 60)), Some(c))],
                _ => vec![(format!("{}영업일", r.range(1, 30)), Some(c)), ("이내".into(), None)],
            },
            Class::Ratio => vec![(format!("{}%의", r.range(1, 99)), Some(c))],
            Class::Clause => vec![(format!("제{}조에", r.range(1, 99)), Some(c))],
            Class::Number => vec![(format!("{}명의", r.range(2, 500)), Some(c))],
            _ => vec![],
        };
        texts.into_iter().map(|(t, s)| self.w(t, s)).collect()
    }

    /// A clause: a number slot or two among plain words, ending with a verb.
    pub fn paragraph(&mut self, no: usize) -> Vec<Word> {
        let mut p = Vec::new();
        let head = format!("제{}조({}{})", no, self.r.pick(SYL), self.r.pick(SYL));
        p.push(self.w(head, None));
        let n = self.r.range(5, 14);
        let classes = [Class::Amount, Class::Date, Class::Period, Class::Ratio, Class::Clause, Class::Number];
        let slot_at = self.r.below(n);
        for k in 0..n {
            if k == slot_at || self.r.chance(0.08) {
                let c = *self.r.pick(&classes);
                let s = self.slot(c);
                p.extend(s);
            } else {
                p.push(self.plain());
            }
        }
        let v = self.r.pick(VERBS).to_string();
        for t in v.split(' ') {
            let w = self.w(t.into(), None);
            p.push(w);
        }
        p
    }

    pub fn doc(&mut self, paras: usize) -> Doc {
        (0..paras).map(|i| self.paragraph(i + 1)).collect()
    }

    /// The clause of the p10 probe: every paragraph the same words, only the numbers differ.
    pub fn templated(&mut self, no: usize) -> Vec<Word> {
        let r = &mut self.r;
        let amount = format!("{}원(부가세", commas(r.range(1, 98) as u64 * 100_000));
        let (m, d) = (r.range(1, 12), r.range(1, 28));
        let days = *r.pick(&[7usize, 10, 14, 30, 60]);
        let spec: Vec<(String, Option<Class>)> = vec![
            (format!("제{no}조(대금)"), None),
            ("갑은".into(), None),
            ("을에게".into(), None),
            ("용역".into(), None),
            ("대금으로".into(), None),
            ("금".into(), None),
            (amount, Some(Class::Amount)),
            ("별도)을".into(), None),
            ("2026.".into(), None),
            (format!("{m}."), None),
            (format!("{d}.까지"), Some(Class::Date)),
            ("지급한다.".into(), None),
            ("지급은".into(), None),
            ("계좌".into(), None),
            ("이체로".into(), None),
            ("하며".into(), None),
            ("세금계산서".into(), None),
            ("발행일로부터".into(), None),
            (format!("{days}일"), Some(Class::Period)),
            ("이내로".into(), None),
            ("한다.".into(), None),
        ];
        spec.into_iter().map(|(t, c)| self.w(t, c)).collect()
    }

    pub fn templated_doc(&mut self, paras: usize) -> Doc {
        (0..paras).map(|i| self.templated(i + 1)).collect()
    }

    /// A new value for a number slot, different from the old one.
    fn change_slot(&mut self, w: &Word) -> String {
        loop {
            let t = &w.text;
            // Replace the first run of digits (and commas) by another number of the same kind.
            let s = t.find(|c: char| c.is_ascii_digit()).unwrap();
            let e = s + t[s..].find(|c: char| !(c.is_ascii_digit() || c == ',')).unwrap_or(t.len() - s);
            let old: u64 = t[s..e].replace(',', "").parse().unwrap();
            let new = match w.slot {
                Some(Class::Amount) if t[s..e].contains(',') => old + (self.r.range(1, 50) as u64) * 10_000,
                Some(Class::Date) => (old % 28) + 1,
                _ => old + self.r.range(1, 9) as u64,
            };
            if new == old {
                continue;
            }
            let ns = if t[s..e].contains(',') { commas(new) } else { new.to_string() };
            return format!("{}{}{}", &t[..s], ns, &t[e..]);
        }
    }
}

/// A random revision of `a`: edits on distinct paragraphs, and moves over at least two
/// untouched paragraphs. Returns the new document and the expectations, keyed by the word ids
/// the edit touched on the old side and on the new side.
#[derive(Debug)]
pub struct Edit {
    pub expect: Expect,
    pub a_ids: Vec<u64>,
    pub b_ids: Vec<u64>,
}

pub fn revise(g: &mut Gen, a: &Doc, edits: usize, moves: usize) -> (Doc, Vec<Edit>) {
    revise_with(g, a, edits, moves, false)
}

/// `templated`: inserted paragraphs follow the probe's template too.
pub fn revise_with(g: &mut Gen, a: &Doc, edits: usize, moves: usize, templated: bool) -> (Doc, Vec<Edit>) {
    let mut b: Doc = a.clone();
    let mut out = Vec::new();
    let n = a.len();
    let mut touched = vec![false; n];
    // Moves first, on b's paragraph order: pick a source and a destination at least 3 apart,
    // spans of different moves disjoint, nothing else touched in the span.
    let mut order: Vec<usize> = (0..n).collect();
    for _ in 0..moves {
        if n < 8 {
            break;
        }
        let mut tries = 0;
        loop {
            tries += 1;
            if tries > 50 {
                break;
            }
            let s = g.r.below(n);
            let d = g.r.below(n);
            let (lo, hi) = (s.min(d), s.max(d));
            if hi - lo < 3 || (lo..=hi).any(|k| touched[k]) {
                continue;
            }
            touched[lo..=hi].iter_mut().for_each(|t| *t = true);
            let edited = g.r.chance(0.4);
            let p = order.remove(s);
            order.insert(d, p);
            let a_ids: Vec<u64> = a[p].iter().map(|w| w.id).collect();
            let mut b_ids = a_ids.clone();
            if edited {
                // Change one plain word (not the clause head) or one number slot.
                let k = g.r.range(1, b[p].len() - 2);
                let w = b[p][k].clone();
                let t = if w.slot.is_some() { g.change_slot(&w) } else { word(&mut g.r) };
                let nw = g.w(t, w.slot);
                b_ids[k] = nw.id;
                b[p][k] = nw;
            }
            out.push(Edit { expect: Expect::Move { edited }, a_ids, b_ids });
            break;
        }
    }
    // Word and paragraph edits on untouched paragraphs.
    let mut inserted: Vec<(usize, Vec<Word>)> = Vec::new();
    let mut deleted: Vec<usize> = Vec::new();
    for _ in 0..edits {
        let free: Vec<usize> = (0..n).filter(|&k| !touched[k]).collect();
        if free.is_empty() {
            break;
        }
        let p = *g.r.pick(&free);
        touched[p] = true;
        if p > 0 {
            touched[p - 1] = true;
        }
        if p + 1 < n {
            touched[p + 1] = true;
        }
        let para = &mut b[p];
        let len = para.len();
        match g.r.below(8) {
            0 | 1 => {
                // Change a number slot.
                let slots: Vec<usize> = (0..len).filter(|&k| para[k].slot.is_some()).collect();
                if slots.is_empty() {
                    continue;
                }
                let k = *g.r.pick(&slots);
                let old = para[k].clone();
                let t = g.change_slot(&old);
                let nw = g.w(t, old.slot);
                out.push(Edit { expect: Expect::Change(old.slot), a_ids: vec![old.id], b_ids: vec![nw.id] });
                b[p][k] = nw;
            }
            2 => {
                // Replace a plain word.
                let plain: Vec<usize> = (1..len - 1).filter(|&k| para[k].slot.is_none()).collect();
                if plain.is_empty() {
                    continue;
                }
                let k = *g.r.pick(&plain);
                let old = para[k].clone();
                let nw = g.plain();
                out.push(Edit { expect: Expect::Change(None), a_ids: vec![old.id], b_ids: vec![nw.id] });
                b[p][k] = nw;
            }
            3 => {
                // Insert words.
                let k = g.r.range(1, len - 1);
                let ws: Vec<Word> = (0..g.r.range(1, 3)).map(|_| g.plain()).collect();
                out.push(Edit {
                    expect: Expect::Change(None),
                    a_ids: vec![],
                    b_ids: ws.iter().map(|w| w.id).collect(),
                });
                for (i, w) in ws.into_iter().enumerate() {
                    b[p].insert(k + i, w);
                }
            }
            4 => {
                // Delete words.
                let k = g.r.range(1, len - 2);
                let m = g.r.range(1, 2.min(len - 1 - k));
                let gone: Vec<Word> = b[p].drain(k..k + m).collect();
                out.push(Edit {
                    expect: Expect::Change(None),
                    a_ids: gone.iter().map(|w| w.id).collect(),
                    b_ids: vec![],
                });
            }
            5 => {
                // A new paragraph after p.
                let np = if templated { g.templated(900 + p) } else { g.paragraph(900 + p) };
                out.push(Edit {
                    expect: Expect::Change(None),
                    a_ids: vec![],
                    b_ids: np.iter().map(|w| w.id).collect(),
                });
                inserted.push((p, np));
            }
            6 => {
                deleted.push(p);
                out.push(Edit {
                    expect: Expect::Change(None),
                    a_ids: a[p].iter().map(|w| w.id).collect(),
                    b_ids: vec![],
                });
            }
            _ => {
                // Spacing only: join two words (a 띄어쓰기 change) — must not be reported by
                // default, so it is not an expectation.
                let k = g.r.range(1, len - 2);
                if para[k].slot.is_some() || para[k + 1].slot.is_some() {
                    continue;
                }
                let joined = format!("{}{}", para[k].text, para[k + 1].text);
                let id = para[k].id;
                para[k] = Word { text: joined, id, slot: None };
                let next_id = para[k + 1].id;
                para.remove(k + 1);
                // Keep the second word's id findable on the a side only.
                let _ = next_id;
            }
        }
    }
    // Assemble b in the moved order, with inserted and without deleted paragraphs.
    let mut nb: Doc = Vec::new();
    for &p in &order {
        if !deleted.contains(&p) {
            nb.push(b[p].clone());
        }
        for (q, np) in &inserted {
            if *q == p {
                nb.push(np.clone());
            }
        }
    }
    (nb, out)
}

/// Renders a document and the byte range of every word id.
pub fn render(d: &Doc) -> (String, std::collections::HashMap<u64, Range<usize>>) {
    let mut s = String::new();
    let mut at = std::collections::HashMap::new();
    for (i, p) in d.iter().enumerate() {
        if i > 0 {
            s.push('\n');
        }
        for (k, w) in p.iter().enumerate() {
            if k > 0 {
                s.push(' ');
            }
            at.insert(w.id, s.len()..s.len() + w.text.len());
            s.push_str(&w.text);
        }
    }
    (s, at)
}

fn strip_ws(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\u{200B}' | '\u{2060}' | '\u{FEFF}')).collect()
}

/// Every structural promise of a diff. `exact`: made with ignore_space and
/// ignore_number_format both false.
pub fn check(a: &str, b: &str, d: &Diff, opts: &Options) -> Result<(), String> {
    let exact = !opts.ignore_space && !opts.ignore_number_format;
    let (mut pa, mut pb) = (0usize, 0usize);
    for (k, h) in d.hunks.iter().enumerate() {
        let (ra, rb) = (&h.a_range, &h.b_range);
        if ra.start < pa || rb.start < pb || ra.start > ra.end || rb.start > rb.end {
            return Err(format!("hunk {k} out of order: {ra:?} {rb:?} after {pa} {pb}"));
        }
        if !a.is_char_boundary(ra.start)
            || !a.is_char_boundary(ra.end)
            || !b.is_char_boundary(rb.start)
            || !b.is_char_boundary(rb.end)
        {
            return Err(format!("hunk {k} not on character boundaries"));
        }
        if h.new != b[rb.clone()] {
            return Err(format!("hunk {k}: new text differs from b"));
        }
        let (ua, ub) = (&a[pa..ra.start], &b[pb..rb.start]);
        if exact && ua != ub {
            return Err(format!("unchanged text before hunk {k} differs: {ua:?} vs {ub:?}"));
        }
        if !exact && opts.ignore_space && !opts.ignore_number_format && strip_ws(ua) != strip_ws(ub) {
            return Err(format!("unchanged text before hunk {k} differs beyond spacing: {ua:?} vs {ub:?}"));
        }
        match h.kind {
            Kind::Insert if !(ra.is_empty() && !rb.is_empty()) => return Err(format!("hunk {k}: bad insert")),
            Kind::Delete if !(rb.is_empty() && !ra.is_empty()) => return Err(format!("hunk {k}: bad delete")),
            Kind::Replace if ra.is_empty() || rb.is_empty() => return Err(format!("hunk {k}: bad replace")),
            Kind::Move => {
                let Some(p) = h.pair else { return Err(format!("hunk {k}: move without pair")) };
                let o = &d.hunks[p];
                if o.kind != Kind::Move || o.pair != Some(k) {
                    return Err(format!("hunk {k}: pair not linked back"));
                }
                if ra.is_empty() == rb.is_empty() || o.a_range.is_empty() == ra.is_empty() {
                    return Err(format!("hunk {k}: move halves malformed"));
                }
                if h.parts.is_empty() && h.a_range.is_empty() {
                    // Unedited move: the texts differ at most in what the options ignore.
                    let inner = wdiff::diff(&a[o.a_range.clone()], &b[rb.clone()], &Options::EXACT);
                    let allowed = |c: Class| c == Class::Space || (c == Class::Format && opts.ignore_number_format);
                    if inner.hunks.iter().any(|x| !allowed(x.class)) {
                        return Err(format!("hunk {k}: unedited move with different text"));
                    }
                }
            }
            _ => {}
        }
        if h.kind != Kind::Move {
            if (h.class == Class::Space && opts.ignore_space) || (h.class == Class::Format && opts.ignore_number_format)
            {
                return Err(format!("hunk {k}: ignored class {:?} reported", h.class));
            }
            let (mut qa, mut qb) = (ra.start, rb.start);
            for p in &h.parts {
                if p.a_range.start < qa || p.a_range.end > ra.end || p.b_range.start < qb || p.b_range.end > rb.end {
                    return Err(format!("hunk {k}: part outside the hunk or out of order"));
                }
                if p.a_range.is_empty() && p.b_range.is_empty() {
                    return Err(format!("hunk {k}: empty part"));
                }
                qa = p.a_range.end;
                qb = p.b_range.end;
            }
        }
        pa = ra.end;
        pb = rb.end;
    }
    let (ua, ub) = (&a[pa..], &b[pb..]);
    if exact && ua != ub {
        return Err(format!("unchanged tail differs: {ua:?} vs {ub:?}"));
    }
    if exact && apply(a, d) != b {
        return Err("apply(a, diff) != b".into());
    }
    if !exact && opts.ignore_space && !opts.ignore_number_format && strip_ws(&apply(a, d)) != strip_ws(b) {
        return Err("apply(a, diff) differs from b beyond spacing".into());
    }
    Ok(())
}

/// A hunk without its move pair index.
pub type Shape = (Range<usize>, Range<usize>, Kind, Class, String, Vec<(Range<usize>, Range<usize>)>);

/// The hunks of a diff without move pair indices, for comparing two diffs.
pub fn shape(d: &Diff) -> Vec<Shape> {
    d.hunks
        .iter()
        .map(|h| {
            (
                h.a_range.clone(),
                h.b_range.clone(),
                h.kind,
                h.class,
                h.new.clone(),
                h.parts.iter().map(|p| (p.a_range.clone(), p.b_range.clone())).collect(),
            )
        })
        .collect()
}
