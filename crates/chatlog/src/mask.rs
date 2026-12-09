//! Hiding other people's names and personal numbers in what is exported.
//!
//! Names of the people chosen are replaced everywhere (sender column, message
//! text, system lines, room name, file name) with `[이름_N]`, numbered in the
//! order the people first appear in the chat. A three-syllable Korean name
//! also hides its two-syllable given name (`김민수` → `민수야` becomes
//! `[이름_1]야`), unless that text is part of a name that stays visible; a
//! name with a trailing tag also hides the name before it (`서준 (총무)`:
//! `서준`); a name in Latin letters of several words also hides each word (`Mina Park`:
//! `Mina`, `Park`), and Latin names match whole words only (`Jun`, not `June`).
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

/// The name without a trailing tag: `서준 (총무)` → `서준`, `민지[3반]` → `민지`
/// (the name itself when there is no tag).
pub fn base_name(p: &str) -> &str {
    let t = p.trim_end();
    for (open, close) in [('(', ')'), ('[', ']'), ('（', '）')] {
        if t.ends_with(close) {
            if let Some(i) = t.rfind(open) {
                let b = t[..i].trim_end();
                if !b.is_empty() {
                    return b;
                }
            }
        }
    }
    p
}

/// `Mina`, `O'Neil`: a capitalized word of two or more Latin letters.
fn latin_name_part(w: &str) -> bool {
    w.len() >= 2 && w.starts_with(|c: char| c.is_ascii_uppercase()) && w.chars().all(|c| c.is_ascii_alphabetic() || c == '\'' || c == '-')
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
            for form in [p.as_str(), base_name(p)] {
                if form.chars().count() < 2 {
                    continue;
                }
                needles.push((form.to_string(), Some(token.clone())));
                let cs: Vec<char> = form.chars().collect();
                if o.given && cs.len() == 3 && cs.iter().all(|&c| hangul_syllable(c)) {
                    needles.push((cs[1..].iter().collect(), Some(token.clone())));
                }
                // `Mina Park`: also `Mina` and `Park` as whole words (either can
                // be the one people are called by)
                let parts: Vec<&str> = form.split(' ').collect();
                if o.given && parts.len() > 1 && parts.iter().all(|w| latin_name_part(w)) {
                    for w in parts {
                        needles.push((w.to_string(), Some(token.clone())));
                    }
                }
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
                // a name in Latin letters matches whole words only (`Jun`, not `June`)
                let whole = |n: &str| {
                    let (first, last) = (n.as_bytes()[0], n.as_bytes()[n.len() - 1]);
                    let end = i + n.len();
                    (!first.is_ascii_alphanumeric() || i == 0 || !b[i - 1].is_ascii_alphanumeric())
                        && (!last.is_ascii_alphanumeric() || end >= b.len() || !b[end].is_ascii_alphanumeric())
                };
                if let Some((n, r)) = v.iter().find(|(n, _)| s[i..].starts_with(n.as_str()) && whole(n)) {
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
    fn latin_names_match_whole_words() {
        let all = people(&["Mina Park", "Jun", "Sora Lee"]);
        let o = MaskOptions { people: people(&["Mina Park", "Jun"]), given: true, pii: false };
        let m = Masker::new(&o, &all);
        assert_eq!(m.sender("Mina Park"), "[이름_1]");
        assert_eq!(
            m.text("Mina Park said June is fine, ask Jun. Mina? Park님, Minami, Sora Lee stays"),
            "[이름_1] said June is fine, ask [이름_2]. [이름_1]? [이름_1]님, Minami, Sora Lee stays"
        );
        let o = MaskOptions { people: people(&["Mina Park"]), given: false, pii: false };
        assert_eq!(Masker::new(&o, &all).text("Mina Park, Mina"), "[이름_1], Mina");
    }

    #[test]
    fn tagged_names() {
        assert_eq!(base_name("서준 (총무)"), "서준");
        assert_eq!(base_name("박[총무]"), "박");
        assert_eq!(base_name("(총무)"), "(총무)");
        assert_eq!(base_name("이: 서연"), "이: 서연");
        let all = people(&["서준 (총무)", "한별", "강지우[3반]"]);
        let o = MaskOptions { people: people(&["서준 (총무)", "강지우[3반]"]), given: true, pii: false };
        let m = Masker::new(&o, &all);
        assert_eq!(m.text("월: 한별, 화: 서준, 수: 지우야 강지우"), "월: 한별, 화: [이름_1], 수: [이름_2]야 [이름_2]");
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
