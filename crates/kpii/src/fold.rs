//! Numbers as they are typed and stored: full-width digits, the dashes and
//! spaces of word processors, marks that take no room. The scanner reads a
//! copy in which each is the ASCII char it stands for, so that no matcher has
//! to know them, and the findings are mapped back to the text as given.

use alloc::string::String;
use alloc::vec::Vec;

use crate::chars::{decode, prev_start};

/// A copy of a text in ASCII digits, dashes and spaces.
pub(crate) struct Folded {
    pub text: String,
    /// (offset in `text`, offset in the original) wherever the two move apart.
    at: Vec<(usize, usize)>,
}

impl Folded {
    /// Where the char at `p` of the copy starts in the original.
    fn back(&self, p: usize) -> usize {
        match self.at.partition_point(|a| a.0 <= p) {
            0 => p,
            k => self.at[k - 1].1 + (p - self.at[k - 1].0),
        }
    }

    /// The bytes of the original that `start..end` of the copy stands for.
    pub fn span(&self, original: &[u8], start: usize, end: usize) -> (usize, usize) {
        let last = self.back(prev_start(self.text.as_bytes(), start, end));
        (self.back(start), last + decode(original, last).1)
    }
}

/// The ASCII char a number is meant to have where `c` stands, 0 for a mark that takes no room.
fn plain(c: u32) -> Option<u8> {
    Some(match c {
        // ０..９ and ．
        0xFF10..=0xFF19 => b'0' + (c - 0xFF10) as u8,
        0xFF0E => b'.',
        // soft hyphen, hyphens and dashes, hyphen bullet, minus, box lines, the vowels ー and ㅡ
        // (a Korean or Japanese keyboard), small and full-width hyphens
        0xAD | 0x2010..=0x2015 | 0x2043 | 0x2212 | 0x2500 | 0x2501 | 0x30FC | 0x3161 | 0xFE58 | 0xFE63 | 0xFF0D => b'-',
        // no-break space and the fixed-width spaces
        0xA0 | 0x2000..=0x200A | 0x202F | 0x205F | 0x3000 => b' ',
        // zero-width spaces and joiners, direction marks, byte order mark
        0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x2069 | 0xFEFF => 0,
        _ => return None,
    })
}

/// Marks that can stand between two groups of a number besides those of [`plain`].
fn is_gap(c: u8) -> bool {
    matches!(c, b' ' | b'-' | b'\t' | b'\r' | b'\n')
}

fn is_number(c: u32) -> bool {
    (0x30..=0x39).contains(&c) || (0xFF10..=0xFF19).contains(&c)
}

/// The copy of `t`, or `None` if `t` has nothing to replace. Digits and spaces are replaced
/// anywhere; a dash, a dot or a mark without room only between two digits (`１－２`, not `ㅡ`).
pub(crate) fn fold(t: &str) -> Option<Folded> {
    let b = t.as_bytes();
    let mut out: Option<Folded> = None;
    let mut done = 0; // the original is copied up to here
    let mut i = 0;
    let mut run = 0; // the end of the run of marks whose `between` is known
    let mut between = false;
    // every char of `plain` starts with one of four bytes
    while let Some(k) = b[i..].iter().position(|c| matches!(c, 0xC2 | 0xE2 | 0xE3 | 0xEF)) {
        i += k;
        let (c, l) = decode(b, i);
        let Some(p) = plain(c) else {
            i += l;
            continue;
        };
        if !(p.is_ascii_digit() || p == b' ') {
            if i >= run {
                (run, between) = marks(b, i);
            }
            if !between {
                i += l;
                continue;
            }
        }
        let o = out.get_or_insert_with(|| Folded { text: String::with_capacity(t.len()), at: Vec::new() });
        o.text.push_str(&t[done..i]);
        if p != 0 {
            o.text.push(p as char);
        }
        i += l;
        done = i;
        o.at.push((o.text.len(), i));
    }
    if let Some(o) = &mut out {
        o.text.push_str(&t[done..]);
    }
    out
}

/// The run of marks around `i`: where it ends, and whether a digit stands on both sides.
fn marks(b: &[u8], i: usize) -> (usize, bool) {
    let mut s = i;
    let mut before = false;
    while s > 0 {
        let q = prev_start(b, 0, s);
        let c = decode(b, q).0;
        if (c < 0x80 && is_gap(c as u8)) || (c >= 0x80 && plain(c).is_some_and(|p| !p.is_ascii_digit())) {
            s = q;
            continue;
        }
        before = is_number(c);
        break;
    }
    let mut e = i;
    while e < b.len() {
        let (c, l) = decode(b, e);
        if (c < 0x80 && is_gap(c as u8)) || (c >= 0x80 && plain(c).is_some_and(|p| !p.is_ascii_digit())) {
            e += l;
            continue;
        }
        return (e, before && is_number(c));
    }
    (e, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_and_maps_back() {
        for (t, want) in [
            ("９００１０１－１", "900101-1"),
            ("가 1\u{a0}\u{2013}\u{a0}2 나", "가 1 - 2 나"),
            ("1\u{200b}2\u{ad}3", "12-3"),
            ("１．５", "1.5"),
            ("1\u{2011}\r\n2", "1-\r\n2"),
        ] {
            let f = fold(t).unwrap();
            assert_eq!(f.text, want);
            // every char of the copy maps to the char it stands for
            for (p, c) in f.text.char_indices() {
                let (s, e) = f.span(t.as_bytes(), p, p + c.len_utf8());
                let o = t[s..e].chars().next().unwrap();
                assert!(t[s..e].chars().count() == 1 && (o == c || plain(o as u32) == Some(c as u8)), "{t:?} {p} {o:?}");
            }
        }
        for t in ["", "900101-1234568", "ㅡ 한 줄 ㅡ", "– 끝 1", "“인용” · 가나다 → 라", "\u{feff}이름,번호"] {
            assert!(fold(t).is_none(), "{t:?}");
        }
    }
}
