//! The text the rules look at, and a multi-pattern matcher over it.
//!
//! Text is read into a *stream*: one entry per visible character, whitespace dropped (with a
//! mark on the next character), ASCII and full-width letters lowercased to ASCII, middle-dot
//! and dash look-alikes folded, decomposed Hangul (conjoining jamo) composed. Every entry
//! keeps the byte range it came from, so matches map back to the original text. Terms are
//! read the same way; a space in a term marks where whitespace may appear in the text.
//!
//! [`Automaton`] is Aho–Corasick over `char`s: one pass over the stream finds every
//! occurrence of every term, in time linear in the text plus the number of matches.

use alloc::vec::Vec;

/// One visible character of the text.
#[derive(Clone, Debug, Default)]
pub(crate) struct Stream {
    pub chars: Vec<char>,
    /// Byte range of the original text each entry came from.
    pub start: Vec<usize>,
    pub end: Vec<usize>,
    /// Whitespace came between this entry and the previous one.
    pub gap: Vec<bool>,
    /// Sentence number of each entry (sentences end at `.`, `!`, `?`, `。` and line breaks).
    pub sentence: Vec<u32>,
}

/// Folds one character for matching. `None`: whitespace. `Some('\0')`: invisible, dropped
/// without a gap.
#[inline]
pub(crate) fn fold(c: char) -> Option<char> {
    let u = c as u32;
    Some(match c {
        'A'..='Z' => c.to_ascii_lowercase(),
        '\u{FF01}'..='\u{FF5E}' => {
            let a = char::from_u32(u - 0xFEE0).unwrap_or(c);
            a.to_ascii_lowercase()
        }
        '\u{00B7}' | '\u{2027}' | '\u{2219}' | '\u{22C5}' | '\u{30FB}' | '\u{FF65}' | '\u{318D}' | '\u{2022}' => '·',
        '\u{2010}'..='\u{2015}' | '\u{2212}' | '\u{FE63}' => '-',
        '\u{200B}' | '\u{200C}' | '\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\u{00AD}' => '\0',
        _ if c.is_whitespace() => return None,
        _ => c,
    })
}

const L_BASE: u32 = 0x1100;
const V_BASE: u32 = 0x1161;
const T_BASE: u32 = 0x11A7;
const S_BASE: u32 = 0xAC00;

#[inline]
pub(crate) fn is_hangul_syllable(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

impl Stream {
    pub(crate) fn new(text: &str) -> Stream {
        let n = text.len();
        let mut st = Stream {
            chars: Vec::with_capacity(n / 2),
            start: Vec::with_capacity(n / 2),
            end: Vec::with_capacity(n / 2),
            gap: Vec::with_capacity(n / 2),
            sentence: Vec::with_capacity(n / 2),
        };
        let mut it = text.char_indices().peekable();
        let mut gap = false;
        let mut sentence: u32 = 0;
        // A sentence ended (terminator seen); the next visible non-closer starts a new one.
        let mut ended = false;
        let mut prev_char: Option<char> = None;
        while let Some((i, c)) = it.next() {
            let mut end = i + c.len_utf8();
            let mut ch = c;
            // Compose a conjoining-jamo syllable: L V (T).
            let u = c as u32;
            if (L_BASE..L_BASE + 19).contains(&u) {
                if let Some(&(_, v)) = it.peek() {
                    let vu = v as u32;
                    if (V_BASE..V_BASE + 21).contains(&vu) {
                        it.next();
                        end += v.len_utf8();
                        let mut s = S_BASE + ((u - L_BASE) * 21 + (vu - V_BASE)) * 28;
                        if let Some(&(_, t)) = it.peek() {
                            let tu = t as u32;
                            if (T_BASE + 1..T_BASE + 28).contains(&tu) {
                                it.next();
                                end += t.len_utf8();
                                s += tu - T_BASE;
                            }
                        }
                        ch = char::from_u32(s).unwrap_or(c);
                    }
                }
            }
            match fold(ch) {
                None => {
                    gap = true;
                    if ch == '\n' || ch == '\r' || ch == '\u{2028}' || ch == '\u{2029}' {
                        ended = true;
                    }
                }
                Some('\0') => {}
                Some(f) => {
                    if ended && !crate::bytes::is_closer(ch) {
                        sentence += 1;
                        ended = false;
                    }
                    if crate::bytes::is_terminator(ch) {
                        let next = it.peek().map(|&(_, n)| n);
                        let decimal = ch == '.'
                            && prev_char.is_some_and(|p| p.is_ascii_digit())
                            && next.is_some_and(|n| n.is_ascii_digit());
                        if !decimal {
                            ended = true;
                        }
                    }
                    st.chars.push(f);
                    st.start.push(i);
                    st.end.push(end);
                    st.gap.push(gap);
                    st.sentence.push(sentence);
                    gap = false;
                }
            }
            prev_char = Some(ch);
        }
        st
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.chars.len()
    }
}

/// A term as written in a rules file, read for matching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Term {
    pub chars: Vec<char>,
    /// `gap_ok[i]`: whitespace may come before `chars[i]` (a space in the term).
    pub gap_ok: Vec<bool>,
    /// `^`: the character before the match is not a letter or digit (Hangul included).
    pub word_start: bool,
    /// `$`: the character after the match is not a letter or digit.
    pub word_end: bool,
}

impl Term {
    /// Reads a term. `None` if nothing is left to match.
    pub(crate) fn parse(src: &str) -> Option<Term> {
        let mut s = src.trim();
        let word_start = s.starts_with('^');
        if word_start {
            s = &s[1..];
        }
        let word_end = s.ends_with('$') && s.len() > 1;
        if word_end {
            s = &s[..s.len() - 1];
        }
        let st = Stream::new(s);
        if st.chars.is_empty() {
            return None;
        }
        let mut gap_ok = st.gap.clone();
        gap_ok[0] = false;
        Some(Term { chars: st.chars, gap_ok, word_start, word_end })
    }
}

#[derive(Clone, Debug)]
struct Node {
    /// Sorted by char.
    next: Vec<(char, u32)>,
    fail: u32,
    /// Pattern id + 1 ending here, or 0.
    out: u32,
    /// Nearest node on the fail chain with an output, or `NONE`.
    dict: u32,
}

const NONE: u32 = u32::MAX;

/// Aho–Corasick automaton over `char`s.
#[derive(Clone, Debug)]
pub(crate) struct Automaton {
    nodes: Vec<Node>,
    lens: Vec<u32>,
}

impl Automaton {
    pub(crate) fn new() -> Automaton {
        Automaton { nodes: alloc::vec![Node { next: Vec::new(), fail: 0, out: 0, dict: NONE }], lens: Vec::new() }
    }

    #[inline]
    fn child(&self, node: u32, c: char) -> Option<u32> {
        let next = &self.nodes[node as usize].next;
        next.binary_search_by(|&(k, _)| k.cmp(&c)).ok().map(|i| next[i].1)
    }

    /// Adds a pattern and returns its id; the same chars give the same id.
    pub(crate) fn insert(&mut self, chars: &[char]) -> u32 {
        let mut node = 0u32;
        for &c in chars {
            node = match self.child(node, c) {
                Some(n) => n,
                None => {
                    let id = self.nodes.len() as u32;
                    self.nodes.push(Node { next: Vec::new(), fail: 0, out: 0, dict: NONE });
                    let next = &mut self.nodes[node as usize].next;
                    let at = next.partition_point(|&(k, _)| k < c);
                    next.insert(at, (c, id));
                    id
                }
            };
        }
        let n = &mut self.nodes[node as usize];
        if n.out == 0 {
            self.lens.push(chars.len() as u32);
            n.out = self.lens.len() as u32;
        }
        n.out - 1
    }

    /// Number of distinct patterns.
    pub(crate) fn patterns(&self) -> usize {
        self.lens.len()
    }

    /// Computes fail and dictionary links. Call after the last `insert`.
    pub(crate) fn build(&mut self) {
        let mut queue: Vec<u32> = Vec::with_capacity(self.nodes.len());
        let root_children: Vec<u32> = self.nodes[0].next.iter().map(|&(_, n)| n).collect();
        for n in root_children {
            self.nodes[n as usize].fail = 0;
            self.nodes[n as usize].dict = NONE;
            queue.push(n);
        }
        let mut head = 0;
        while head < queue.len() {
            let u = queue[head];
            head += 1;
            let children: Vec<(char, u32)> = self.nodes[u as usize].next.clone();
            for (c, v) in children {
                let mut f = self.nodes[u as usize].fail;
                let target = loop {
                    if let Some(t) = self.child(f, c) {
                        if t != v {
                            break t;
                        }
                    }
                    if f == 0 {
                        break 0;
                    }
                    f = self.nodes[f as usize].fail;
                };
                self.nodes[v as usize].fail = target;
                let t = &self.nodes[target as usize];
                self.nodes[v as usize].dict = if t.out != 0 { target } else { t.dict };
                queue.push(v);
            }
        }
    }

    /// Calls `f(pattern, start, end)` for every occurrence in `text` (`end` exclusive), in
    /// order of `end`.
    pub(crate) fn find_all(&self, text: &[char], mut f: impl FnMut(u32, usize, usize)) {
        let mut node = 0u32;
        for (i, &c) in text.iter().enumerate() {
            loop {
                if let Some(n) = self.child(node, c) {
                    node = n;
                    break;
                }
                if node == 0 {
                    break;
                }
                node = self.nodes[node as usize].fail;
            }
            let mut m = if self.nodes[node as usize].out != 0 { node } else { self.nodes[node as usize].dict };
            while m != NONE {
                let p = self.nodes[m as usize].out - 1;
                let len = self.lens[p as usize] as usize;
                f(p, i + 1 - len, i + 1);
                m = self.nodes[m as usize].dict;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn stream_folds_and_composes() {
        let s = Stream::new("ＴＯＥＩＣ 가\u{1100}\u{1161}\u{11A8}.나");
        assert_eq!(s.chars, vec!['t', 'o', 'e', 'i', 'c', '가', '각', '.', '나']);
        assert_eq!(s.gap, vec![false, false, false, false, false, true, false, false, false]);
        assert_eq!(s.sentence, vec![0, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!((s.start[6], s.end[6]), (19, 28));
        let s = Stream::new("3.5점");
        assert_eq!(s.sentence, vec![0, 0, 0, 0]);
    }

    #[test]
    fn automaton_finds_overlaps() {
        let mut a = Automaton::new();
        let he = a.insert(&['h', 'e']);
        let she = a.insert(&['s', 'h', 'e']);
        let hers = a.insert(&['h', 'e', 'r', 's']);
        assert_eq!(a.insert(&['h', 'e']), he);
        a.build();
        let text: Vec<char> = "ushers".chars().collect();
        let mut got = vec![];
        a.find_all(&text, |p, s, e| got.push((p, s, e)));
        got.sort();
        let mut want = vec![(she, 1, 4), (he, 2, 4), (hers, 2, 6)];
        want.sort();
        assert_eq!(got, want);
    }
}
