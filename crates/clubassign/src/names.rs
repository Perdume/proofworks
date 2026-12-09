//! Names as people type them: club names with stray spaces (`코딩반` / `코딩 반`), full-width
//! letters, Hangul decomposed by a Mac (NFD), upper and lower case; student numbers sorted the
//! way a school list is.

use std::cmp::Ordering;

/// A cell as a name: decomposed Hangul composed (what a Mac writes: NFD jamo become the
/// syllables of NFC), spaces trimmed, runs of white space (full-width and no-break spaces
/// included) made one space.
pub fn norm(s: &str) -> String {
    let t = crate::table::norm(s);
    if t.is_ascii() { t } else { compose_hangul(&t) }
}

/// Unicode's Hangul composition (the algorithmic part of NFC, chapter 3.12): a leading
/// consonant and a vowel (and a trailing consonant) become one syllable; a syllable without a
/// final takes a following trailing consonant. Everything else is left as it is. The full NFC
/// tables would add 100 KB to the page for names that, in a Korean school, are Hangul.
pub fn compose_hangul(s: &str) -> String {
    const S_BASE: u32 = 0xAC00;
    const L_BASE: u32 = 0x1100;
    const V_BASE: u32 = 0x1161;
    const T_BASE: u32 = 0x11A7;
    const L_COUNT: u32 = 19;
    const V_COUNT: u32 = 21;
    const T_COUNT: u32 = 28;
    let mut out: Vec<char> = Vec::with_capacity(s.len());
    for c in s.chars() {
        let u = c as u32;
        if let Some(&last) = out.last() {
            let l = last as u32;
            if (L_BASE..L_BASE + L_COUNT).contains(&l) && (V_BASE..V_BASE + V_COUNT).contains(&u) {
                let syl = S_BASE + ((l - L_BASE) * V_COUNT + (u - V_BASE)) * T_COUNT;
                *out.last_mut().unwrap() = char::from_u32(syl).unwrap_or(last);
                continue;
            }
            if (S_BASE..S_BASE + 11172).contains(&l) && (l - S_BASE) % T_COUNT == 0 && (T_BASE + 1..T_BASE + T_COUNT).contains(&u) {
                *out.last_mut().unwrap() = char::from_u32(l + (u - T_BASE)).unwrap_or(last);
                continue;
            }
        }
        out.push(c);
    }
    out.into_iter().collect()
}

/// The key two spellings of one name share: [`norm`], then no spaces or separators
/// (`·`, `-`, `_`, `.`), full-width ASCII made ASCII, ASCII in lower case. `코딩 반`, `코딩반`,
/// `ＡＩ반` and `ai반` each meet their twin.
pub fn key(s: &str) -> String {
    let mut out = String::new();
    for c in norm(s).chars() {
        let c = match c as u32 {
            0xFF01..=0xFF5E => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            _ => c,
        };
        if c.is_whitespace() || matches!(c, '·' | 'ㆍ' | '・' | '-' | '_' | '.' | '‧' | '•') {
            continue;
        }
        out.push(c.to_ascii_lowercase());
    }
    out
}

/// Levenshtein distance in characters, stopping early above `limit` (returns `limit + 1`).
pub fn distance(a: &str, b: &str, limit: usize) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > limit {
        return limit + 1;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        let mut best = cur[0];
        for j in 1..=b.len() {
            let sub = prev[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            cur[j] = sub.min(prev[j] + 1).min(cur[j - 1] + 1);
            best = best.min(cur[j]);
        }
        if best > limit {
            return limit + 1;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()].min(limit + 1)
}

/// School-list order: runs of digits compare as numbers (`2` before `10`, `10102` before
/// `10110`), the rest by character.
pub fn natural(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        if a[i].is_ascii_digit() && b[j].is_ascii_digit() {
            let (si, sj) = (i, j);
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let x = trim_zeros(&a[si..i]);
            let y = trim_zeros(&b[sj..j]);
            let o = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
            if o != Ordering::Equal {
                return o;
            }
            continue;
        }
        // compare one UTF-8 character at a time (byte order = code point order)
        let ci = char_len(a[i]);
        let cj = char_len(b[j]);
        let o = a[i..(i + ci).min(a.len())].cmp(&b[j..(j + cj).min(b.len())]);
        if o != Ordering::Equal {
            return o;
        }
        i += ci;
        j += cj;
    }
    (a.len() - i.min(a.len())).cmp(&(b.len() - j.min(b.len())))
}

fn trim_zeros(d: &[u8]) -> &[u8] {
    let k = d.iter().position(|&c| c != b'0').unwrap_or(d.len().saturating_sub(1));
    &d[k..]
}

fn char_len(b: u8) -> usize {
    match b {
        0xF0..=0xFF => 4,
        0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        _ => 1,
    }
}

/// A choice rank written in a heading or a cell: `1지망`, `제2지망`, `3순위`, `1st`, `첫째`,
/// `2`; `None` when there is none.
pub fn rank_of(s: &str) -> Option<u32> {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    let words = [("첫", 1), ("둘", 2), ("두", 2), ("셋", 3), ("세", 3), ("넷", 4), ("네", 4), ("다섯", 5), ("여섯", 6)];
    for (w, n) in words {
        if t.starts_with(w) && (t.contains("째") || t.contains("번째")) {
            return Some(n);
        }
    }
    let digits: String = t.chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
    let n: u32 = digits.parse().ok()?;
    (1..=99).contains(&n).then_some(n)
}

/// Whether a cell or heading reads as a rank word (`1지망`, `2순위`, `3`), the values of a grid
/// question with one column per club.
pub fn is_rank_word(s: &str) -> bool {
    let t: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    if t.is_empty() || rank_of(&t).is_none() {
        return false;
    }
    let rest: String = t.chars().filter(|c| !c.is_ascii_digit()).collect();
    matches!(rest.as_str(), "" | "지망" | "순위" | "위" | "제지망" | "제순위" | "번" | "st" | "nd" | "rd" | "th" | "희망" | "번째")
        || ["첫째", "둘째", "셋째", "넷째", "다섯째"].iter().any(|w| t.starts_with(w))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(key("코딩 반"), key("코딩반"));
        assert_eq!(key("  ＡＩ  반 "), key("ai반"));
        assert_eq!(key("로봇·공학부"), key("로봇공학부"));
        let nfd = hanenc::nfd("코딩반"); // as a Mac writes it
        assert_eq!(nfd.chars().count(), 8);
        assert_eq!(norm(&nfd), "코딩반");
        assert_eq!(key(&format!(" {nfd} ")), key("코딩반"));
        assert_ne!(key("코딩반A"), key("코딩반B"));
        // every syllable round-trips through its decomposition
        for u in 0xAC00u32..0xAC00 + 11172 {
            let c = char::from_u32(u).unwrap().to_string();
            assert_eq!(compose_hangul(&hanenc::nfd(&c)), c);
        }
        assert_eq!(compose_hangul("e\u{301}\u{1100}"), "e\u{301}\u{1100}");
    }

    #[test]
    fn order() {
        assert_eq!(natural("2", "10"), Ordering::Less);
        assert_eq!(natural("10102", "10110"), Ordering::Less);
        assert_eq!(natural("김민수", "김민수"), Ordering::Equal);
        assert_eq!(natural("가", "나"), Ordering::Less);
        assert_eq!(natural("a2b", "a10a"), Ordering::Less);
        assert_eq!(natural("007", "7"), Ordering::Equal);
    }

    #[test]
    fn ranks() {
        assert_eq!(rank_of("희망 동아리 [2지망]"), Some(2));
        assert_eq!(rank_of("제3지망"), Some(3));
        assert_eq!(rank_of("첫째"), Some(1));
        assert_eq!(rank_of("동아리"), None);
        assert!(is_rank_word("1지망") && is_rank_word("2 순위") && is_rank_word("3") && is_rank_word("첫째"));
        assert!(!is_rank_word("코딩반") && !is_rank_word("3D프린팅반") && !is_rank_word(""));
        assert_eq!(distance("코딩반", "코딩부", 2), 1);
        assert_eq!(distance("코딩반", "댄스부", 1), 2);
    }
}
