//! The message template: text with `{열 이름}` fields and particles that follow them.
//!
//! - `{이름}` is the value of the column `이름` (spaces and case aside); `{이름|고객}` uses
//!   `고객` when the cell is empty. `{{` and `}}` are literal braces.
//! - A particle written with both forms right after a field, or after text attached to a
//!   field (`{이름}님이/가`), is chosen for each row: `이/가`, `가/이`, `이(가)`, `(이)가` for
//!   the fourteen pairs es-hangul knows (`을/를`, `은/는`, `와/과`, `(으)로`, `(이)나`, `(이)랑`,
//!   `이에요/예요`, `(으)로서`, `(으)로부터`, ...).
//! - A particle written in one form only right after a field (`{이름}이 왔어요`) is found
//!   and reported ([`Seg::Josa`] with `bare`); it is chosen per row only when asked
//!   (`fix_josa`), since the text may mean what it says.

use hangulkit::Josa;

use crate::particle;

/// One piece of a template.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Seg {
    /// Text written as is.
    Text(String),
    /// A column's value; `default` when the cell is empty.
    Field { name: String, default: Option<String> },
    /// A particle chosen per row. `written` is the template's spelling; `bare` when it was
    /// written in one form only.
    Josa { pair: Josa, written: String, bare: bool },
}

/// A parsed template.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Template {
    pub segs: Vec<Seg>,
    /// `{` without a closing `}` on the same line (written as text).
    pub unclosed: usize,
}

/// Both-form spellings: (spelling, pair), longest first.
fn notations() -> Vec<(String, Josa)> {
    let mut v: Vec<(String, Josa)> = Vec::new();
    for j in Josa::ALL {
        let (c, w) = particle::forms(j);
        let mut add = |s: String| {
            if !v.iter().any(|(x, _)| *x == s) {
                v.push((s, j));
            }
        };
        add(format!("{c}/{w}"));
        add(format!("{w}/{c}"));
        add(format!("{c}({w})"));
        add(format!("{w}({c})"));
        add(format!("({c}){w}"));
        add(format!("({w}){c}"));
        for lead in ["이", "으"] {
            if c.strip_prefix(lead) == Some(w) {
                add(format!("({lead}){w}"));
            }
        }
    }
    v.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(&b.0)));
    v
}

/// One-form spellings: (form, pair), longest first.
fn bare_forms() -> Vec<(&'static str, Josa)> {
    let mut v: Vec<(&'static str, Josa)> = Vec::new();
    for j in Josa::ALL {
        let (c, w) = particle::forms(j);
        for f in [c, w] {
            if !v.iter().any(|(x, _)| *x == f) {
                v.push((f, j));
            }
        }
    }
    v.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.0.cmp(b.0)));
    v
}

/// Whether a one-form particle ends here: the end, a space or a punctuation mark.
fn boundary(rest: &str) -> bool {
    match rest.chars().next() {
        None => true,
        Some(c) => c.is_whitespace() || ".,!?;:~…·)]>\"'”’」』》〉。、！？".contains(c),
    }
}

/// Parses a template.
pub fn parse(s: &str) -> Template {
    let pats = notations();
    let bares = bare_forms();
    let mut t = Template::default();
    let mut lit = String::new();
    let flush = |lit: &mut String, segs: &mut Vec<Seg>| {
        if !lit.is_empty() {
            segs.push(Seg::Text(std::mem::take(lit)));
        }
    };
    let mut i = 0;
    // in the same word as a field (a particle may follow); right after the field itself
    let mut attached = false;
    let mut after_field = false;
    while i < s.len() {
        let rest = &s[i..];
        if rest.starts_with("{{") || rest.starts_with("}}") {
            lit.push(rest.as_bytes()[0] as char);
            i += 2;
            attached = false;
            after_field = false;
            continue;
        }
        if rest.starts_with('{') {
            let end = rest[1..].find(['}', '\n', '{']).map(|e| e + 1).filter(|&e| rest.as_bytes()[e] == b'}');
            if let Some(end) = end.filter(|&e| !rest[1..e].trim().is_empty()) {
                flush(&mut lit, &mut t.segs);
                let inner = &rest[1..end];
                let (name, default) = match inner.split_once('|') {
                    Some((n, d)) => (n.trim(), Some(String::from(d))),
                    None => (inner.trim(), None),
                };
                t.segs.push(Seg::Field { name: String::from(name), default });
                i += end + 1;
                attached = true;
                after_field = true;
                continue;
            }
            t.unclosed += 1;
        }
        if attached {
            if let Some((p, j)) = pats.iter().find(|(p, _)| rest.starts_with(p.as_str())) {
                flush(&mut lit, &mut t.segs);
                t.segs.push(Seg::Josa { pair: *j, written: p.clone(), bare: false });
                i += p.len();
                after_field = false;
                continue;
            }
            if after_field {
                if let Some((f, j)) = bares.iter().find(|(f, _)| rest.starts_with(f) && boundary(&rest[f.len()..])) {
                    flush(&mut lit, &mut t.segs);
                    t.segs.push(Seg::Josa { pair: *j, written: String::from(*f), bare: true });
                    i += f.len();
                    after_field = false;
                    continue;
                }
            }
        }
        let c = rest.chars().next().unwrap_or(' ');
        lit.push(c);
        i += c.len_utf8();
        after_field = false;
        if c.is_whitespace() || c == '{' {
            attached = false;
        }
    }
    flush(&mut lit, &mut t.segs);
    t
}

impl Template {
    /// The field names, each once, in order.
    pub fn fields(&self) -> Vec<&str> {
        let mut v: Vec<&str> = Vec::new();
        for s in &self.segs {
            if let Seg::Field { name, .. } = s {
                if !v.contains(&name.as_str()) {
                    v.push(name);
                }
            }
        }
        v
    }

    /// Particles chosen per row (both-form spellings).
    pub fn particles(&self) -> usize {
        self.segs.iter().filter(|s| matches!(s, Seg::Josa { bare: false, .. })).count()
    }

    /// One-form particles right after a field, as (written, both-form spelling).
    pub fn bare(&self) -> Vec<(String, String)> {
        self.segs
            .iter()
            .filter_map(|s| match s {
                Seg::Josa { pair, written, bare: true } => {
                    let (c, w) = particle::forms(*pair);
                    Some((written.clone(), format!("{c}/{w}")))
                }
                _ => None,
            })
            .collect()
    }

    /// The template written back, with one-form particles after fields given both forms
    /// (`{이름}이` → `{이름}이/가`).
    pub fn with_both_forms(&self) -> String {
        let mut out = String::new();
        for s in &self.segs {
            match s {
                Seg::Text(t) => out.push_str(&t.replace('{', "{{").replace('}', "}}")),
                Seg::Field { name, default } => {
                    out.push('{');
                    out.push_str(name);
                    if let Some(d) = default {
                        out.push('|');
                        out.push_str(d);
                    }
                    out.push('}');
                }
                Seg::Josa { pair, written, bare } => {
                    if *bare {
                        let (c, w) = particle::forms(*pair);
                        out.push_str(&format!("{c}/{w}"));
                    } else {
                        out.push_str(written);
                    }
                }
            }
        }
        out
    }
}

/// A header made comparable: no spaces or underscores, lower case.
pub fn key(h: &str) -> String {
    h.chars().filter(|c| !c.is_whitespace() && *c != '_').flat_map(char::to_lowercase).collect()
}

/// The column a field names: the exact header, else the header equal up to spaces and case.
pub fn find_column(columns: &[String], name: &str) -> Option<usize> {
    columns.iter().position(|c| c == name).or_else(|| {
        let k = key(name);
        columns.iter().position(|c| key(c) == k)
    })
}

/// The header most like `name`, for "did you mean" (one contains the other, or few edits).
pub fn closest_column<'a>(columns: &'a [String], name: &str) -> Option<&'a str> {
    let k: Vec<char> = key(name).chars().collect();
    let mut best: Option<(usize, &str)> = None;
    for c in columns {
        let ck: Vec<char> = key(c).chars().collect();
        if ck.is_empty() {
            continue;
        }
        let contains = |a: &[char], b: &[char]| !b.is_empty() && a.windows(b.len()).any(|w| w == b);
        let d = if contains(&ck, &k) || contains(&k, &ck) { 0 } else { edits(&k, &ck) };
        if d <= (k.len().max(ck.len()) / 2).max(1) && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, c));
        }
    }
    best.map(|(_, c)| c)
}

fn edits(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1; b.len() + 1];
        for (j, cb) in b.iter().enumerate() {
            cur[j + 1] = (prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1);
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn josas(t: &Template) -> Vec<(Josa, &str, bool)> {
        t.segs
            .iter()
            .filter_map(|s| match s {
                Seg::Josa { pair, written, bare } => Some((*pair, written.as_str(), *bare)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn spellings() {
        let t = parse(
            "{이름}이/가 {이름}을(를) {이름}(으)로 {이름}와/과 {이름}은(는) {이름}님이/가 {이름}(이)나 {이름}으로부터/로부터",
        );
        assert_eq!(t.fields(), ["이름"]);
        let j: Vec<Josa> = josas(&t).iter().map(|x| x.0).collect();
        assert_eq!(
            j,
            [
                Josa::IGa,
                Josa::EulReul,
                Josa::EuroRo,
                Josa::WaGwa,
                Josa::EunNeun,
                Josa::IGa,
                Josa::INaNa,
                Josa::EurobuteoRobuteo
            ]
        );
        assert!(josas(&t).iter().all(|x| !x.2));
        let t = parse(
            "{이름}(이)가 {이름}(가)이 {이름}(을)를 {이름}(은)는 {이름}(와)과 {이름}(과)와 {이름}(아)야 {이름}(으)로",
        );
        let j: Vec<Josa> = josas(&t).iter().map(|x| x.0).collect();
        assert_eq!(
            j,
            [Josa::IGa, Josa::IGa, Josa::EulReul, Josa::EunNeun, Josa::WaGwa, Josa::WaGwa, Josa::AYa, Josa::EuroRo]
        );
        assert!(josas(&t).iter().all(|x| !x.2));
    }

    #[test]
    fn literal_text_is_left_alone() {
        let t = parse("아이/가방 {{이름}} 안녕 이/가 {");
        assert!(josas(&t).is_empty());
        assert_eq!(t.segs, [Seg::Text(String::from("아이/가방 {이름} 안녕 이/가 {"))]);
        assert_eq!(t.unclosed, 1);
    }

    #[test]
    fn bare_particles() {
        let t = parse("{이름}이 신청한 {강좌}는 {날짜}에 열려요. {이름}아, {이름}이다");
        assert_eq!(
            t.bare(),
            [
                (String::from("이"), String::from("이/가")),
                (String::from("는"), String::from("은/는")),
                (String::from("아"), String::from("아/야"))
            ]
        );
        assert_eq!(t.with_both_forms(), "{이름}이/가 신청한 {강좌}은/는 {날짜}에 열려요. {이름}아/야, {이름}이다");
    }

    #[test]
    fn defaults_and_columns() {
        let t = parse("{ 직함 | 고객 }님");
        assert_eq!(t.segs[0], Seg::Field { name: String::from("직함"), default: Some(String::from(" 고객 ")) });
        let cols: Vec<String> = ["학생 이름", "Phone", "반"].iter().map(|s| s.to_string()).collect();
        assert_eq!(find_column(&cols, "학생이름"), Some(0));
        assert_eq!(find_column(&cols, "phone"), Some(1));
        assert_eq!(find_column(&cols, "이름"), None);
        assert_eq!(closest_column(&cols, "이름"), Some("학생 이름"));
        assert_eq!(closest_column(&cols, "주소"), None);
    }
}
