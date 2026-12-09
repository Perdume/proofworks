//! Hiding other people's names and personal numbers in what is exported.
//!
//! Names of the people chosen are replaced everywhere (sender column, message
//! text, system lines, room name, file name) with `[이름_N]`, numbered in the
//! order the people first appear in the chat. A three-syllable Korean name
//! also hides its two-syllable given name (`김민수` → `민수야` becomes
//! `[이름_1]야`), unless that text is part of a name that stays visible.
//! Phone numbers, resident numbers, e-mail addresses, card and account
//! numbers and names that `kpii` finds by context are display-limited
//! (`010-****-5678`, `홍*동`).
use std::collections::BTreeMap;

/// What to hide.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MaskOptions {
    /// People whose names are hidden.
    pub people: Vec<String>,
    /// Also hide the given name of three-syllable Korean names.
    pub given: bool,
    /// Also hide phone numbers and other personal data found by `kpii`.
    pub pii: bool,
}

impl MaskOptions {
    /// Whether anything is hidden.
    pub fn is_empty(&self) -> bool {
        self.people.is_empty() && !self.pii
    }
}

/// A prepared masker.
pub struct Masker {
    /// Needles by first char, longest first: (needle, replacement or `None`
    /// to keep the needle as is).
    by_first: BTreeMap<char, Vec<(String, Option<String>)>>,
    /// Exact sender names to replace.
    senders: BTreeMap<String, String>,
    pii: bool,
    /// Hidden people in token order.
    pub hidden: Vec<(String, String)>,
}

fn hangul_syllable(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

impl Masker {
    /// `everyone`: every participant name, in order of first appearance (to
    /// number tokens and to protect names that stay visible).
    pub fn new(o: &MaskOptions, everyone: &[String]) -> Masker {
        let hide: Vec<&String> =
            everyone.iter().filter(|p| o.people.contains(p)).chain(o.people.iter().filter(|p| !everyone.contains(p))).collect();
        let mut needles: Vec<(String, Option<String>)> = Vec::new();
        let mut senders = BTreeMap::new();
        let mut hidden = Vec::new();
        for (i, p) in hide.iter().enumerate() {
            let token = format!("[이름_{}]", i + 1);
            senders.insert((*p).clone(), token.clone());
            hidden.push(((*p).clone(), token.clone()));
            if p.chars().count() >= 2 {
                needles.push(((*p).clone(), Some(token.clone())));
            }
            let cs: Vec<char> = p.chars().collect();
            if o.given && cs.len() == 3 && cs.iter().all(|&c| hangul_syllable(c)) {
                needles.push((cs[1..].iter().collect(), Some(token.clone())));
            }
        }
        if !needles.is_empty() {
            // names that stay visible win over a hidden given name inside them
            for p in everyone.iter().filter(|p| !o.people.contains(p) && p.chars().count() >= 2) {
                needles.push((p.clone(), None));
            }
        }
        let mut by_first: BTreeMap<char, Vec<(String, Option<String>)>> = BTreeMap::new();
        for (n, r) in needles {
            let Some(c) = n.chars().next() else { continue };
            let v = by_first.entry(c).or_default();
            if !v.iter().any(|(m, _)| *m == n) {
                v.push((n, r));
            }
        }
        for v in by_first.values_mut() {
            v.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then(b.1.is_none().cmp(&a.1.is_none())));
        }
        Masker { by_first, senders, pii: o.pii, hidden }
    }

    /// Whether this masker changes anything.
    pub fn is_noop(&self) -> bool {
        self.senders.is_empty() && !self.pii
    }

    /// A sender name.
    pub fn sender(&self, s: &str) -> String {
        match self.senders.get(s) {
            Some(t) => t.clone(),
            None => self.text(s),
        }
    }

    /// Any text: message, system line, room name, file name.
    pub fn text(&self, s: &str) -> String {
        if self.is_noop() {
            return s.to_string();
        }
        let named = self.names(s);
        if !self.pii {
            return named;
        }
        let found = kpii::scan(&named, &kpii::Options::default());
        let found: Vec<kpii::Finding> = found.into_iter().filter(|f| !inside_token(&named, f.start, f.end)).collect();
        if found.is_empty() {
            return named;
        }
        kpii::mask(&named, &found, kpii::Style::Partial).text
    }

    fn names(&self, s: &str) -> String {
        if self.by_first.is_empty() {
            return s.to_string();
        }
        let mut out = String::with_capacity(s.len());
        let mut i = 0;
        let b = s.as_bytes();
        while i < s.len() {
            let c = s[i..].chars().next().unwrap_or('\0');
            if let Some(v) = self.by_first.get(&c) {
                if let Some((n, r)) = v.iter().find(|(n, _)| s[i..].starts_with(n.as_str())) {
                    out.push_str(r.as_deref().unwrap_or(n));
                    i += n.len();
                    continue;
                }
            }
            let w = utf8_width(b[i]);
            out.push_str(&s[i..i + w]);
            i += w;
        }
        out
    }
}

fn utf8_width(b: u8) -> usize {
    match b {
        0xF0..=0xFF => 4,
        0xE0..=0xEF => 3,
        0xC0..=0xDF => 2,
        _ => 1,
    }
}

/// Whether `start..end` lies in a `[이름_N]` token written by [`Masker`].
fn inside_token(s: &str, start: usize, end: usize) -> bool {
    let open = s[..start].rfind('[');
    let close = s[..start].rfind(']');
    match open {
        Some(o) if close.is_none_or(|c| c < o) => {
            let rest = &s[o..];
            rest.starts_with("[이름_") && rest.find(']').is_some_and(|c| o + c >= end - 1)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn names_and_given_names() {
        let all = people(&["김민수", "이민수", "박[팀장]", "a"]);
        let o = MaskOptions { people: people(&["김민수", "박[팀장]", "a"]), given: true, pii: false };
        let m = Masker::new(&o, &all);
        assert_eq!(m.sender("김민수"), "[이름_1]");
        assert_eq!(m.sender("a"), "[이름_3]");
        assert_eq!(m.text("민수야 김민수님, 이민수는 남김"), "[이름_1]야 [이름_1]님, 이민수는 남김");
        assert_eq!(m.text("박[팀장]님이 김민수님을 내보냈습니다."), "[이름_2]님이 [이름_1]님을 내보냈습니다.");
        // a one-letter name is hidden as a sender only
        assert_eq!(m.text("abc"), "abc");
        assert!(Masker::new(&MaskOptions::default(), &all).is_noop());
    }

    #[test]
    fn numbers() {
        let o = MaskOptions { people: people(&["김민수"]), given: false, pii: true };
        let m = Masker::new(&o, &people(&["김민수"]));
        let t = m.text("김민수 번호 010-1234-5678 로 연락");
        assert!(!t.contains("1234") && !t.contains("김민수"), "{t}");
        assert!(t.starts_with("[이름_1] "), "{t}");
    }
}
