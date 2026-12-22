//! Pairing deposits with people, with a reason for every pair.
//!
//! Pass 1 makes every `sure` (and decided) pairing; it looks only at the deposit and the dues,
//! never at other deposits, so it does not depend on order. What it leaves owed then says how a
//! deposit decided to be several people's is shared. Pass 2 lists the candidates and the
//! suggestion of every other deposit against what is still owed.

use crate::norm::{self, is_syllable, jamo, norm, won};
use crate::table::{Person, Roster, Statement, split_aliases};
use crate::{Decision, Error};
use std::collections::{HashMap, HashSet};

/// The verdict on one deposit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// 확실: paired with reasons.
    Sure,
    /// 확인 필요: a person has to choose.
    Check,
    /// 모르는 입금: nobody on the roster.
    None,
    /// 관계없음: decided to be unrelated.
    Skip,
}

impl Verdict {
    /// `sure`, `check`, `none`, `skip`.
    pub fn id(self) -> &'static str {
        match self {
            Verdict::Sure => "sure",
            Verdict::Check => "check",
            Verdict::None => "none",
            Verdict::Skip => "skip",
        }
    }
    /// 확실, 확인 필요, 모르는 입금, 관계없음.
    pub fn ko(self) -> &'static str {
        match self {
            Verdict::Sure => "확실",
            Verdict::Check => "확인 필요",
            Verdict::None => "모르는 입금",
            Verdict::Skip => "관계없음",
        }
    }
}

/// What became of one deposit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The verdict.
    pub verdict: Verdict,
    /// People (indices into the roster's people) and the amount each got.
    pub to: Vec<(usize, i64)>,
    /// Reasons, in Korean.
    pub why: Vec<String>,
    /// Candidates of a `check` deposit, with their reasons.
    pub candidates: Vec<(usize, Vec<String>)>,
    /// The engine's pick, when exactly one choice fits.
    pub suggest: Vec<usize>,
}

/// Where a person stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    /// 냄.
    Paid,
    /// 덜 냄.
    Short,
    /// 더 냄.
    Over,
    /// 안 냄.
    Unpaid,
    /// 모름: paid something, but the roster's due cannot be read.
    Unknown,
}

impl Status {
    /// `paid`, `short`, `over`, `unpaid`, `unknown`.
    pub fn id(self) -> &'static str {
        match self {
            Status::Paid => "paid",
            Status::Short => "short",
            Status::Over => "over",
            Status::Unpaid => "unpaid",
            Status::Unknown => "unknown",
        }
    }
    /// 냄, 덜 냄, 더 냄, 안 냄, 모름.
    pub fn ko(self) -> &'static str {
        match self {
            Status::Paid => "냄",
            Status::Short => "덜 냄",
            Status::Over => "더 냄",
            Status::Unpaid => "안 냄",
            Status::Unknown => "모름",
        }
    }
}

/// One person's result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonResult {
    /// Paid in all (sure and decided deposits).
    pub paid: i64,
    /// Status.
    pub status: Status,
    /// Deposits (indices into the statement's deposits) and the amount from each.
    pub deposits: Vec<(usize, i64)>,
    /// `check` deposits that list this person as a candidate.
    pub pending: Vec<usize>,
    /// A remark (`2번에 나눠 냈어요`), may be empty.
    pub note: String,
}

/// Counts and totals.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    /// People on the roster.
    pub people: usize,
    /// 냄.
    pub paid: usize,
    /// 덜 냄.
    pub short: usize,
    /// 더 냄.
    pub over: usize,
    /// 안 냄.
    pub unpaid: usize,
    /// 모름.
    pub unknown: usize,
    /// Deposits.
    pub deposits: usize,
    /// 확실.
    pub sure: usize,
    /// 확인 필요.
    pub check: usize,
    /// 모르는 입금.
    pub none: usize,
    /// 관계없음.
    pub skip: usize,
    /// Sum of the known dues.
    pub due_total: i64,
    /// Sum paid by people on the roster.
    pub paid_total: i64,
    /// Sum of all deposits.
    pub in_total: i64,
}

/// The whole result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Matched {
    /// One per deposit, in statement order.
    pub outcomes: Vec<Outcome>,
    /// One per person, in roster order.
    pub people: Vec<PersonResult>,
    /// Counts.
    pub summary: Summary,
    /// Depositor names learned from decisions: person index and the text.
    pub learned: Vec<(usize, String)>,
}

/// Words beside a name that say nothing of who it is.
const TITLES: [&str; 7] = ["님", "씨", "학생", "회원", "원생", "어린이", "회원님"];
/// Units that name a class, a group or a home after a number or a letter.
const GROUPS: [&str; 10] = ["학년", "반", "조", "팀", "기", "부", "번", "동", "층", "호"];

/// How many letters at the start of a word are classes, groups or homes: `1학년2반`, `A조`, `101호`.
fn groups(w: &[char]) -> usize {
    let mut i = 0;
    loop {
        let digits = w[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        let letter = digits == 0 && w[i..].first().is_some_and(char::is_ascii_alphabetic);
        let at = i + digits + usize::from(letter);
        let unit = GROUPS.iter().find(|u| at > i && w[at..].iter().take(u.chars().count()).copied().eq(u.chars()));
        match unit {
            Some(u) => i = at + u.chars().count(),
            None => return i,
        }
    }
}

/// Whether a word beside a name is no part of it: `Some(true)` for what tells people apart (`1반`,
/// `해님반`, `1234`), `Some(false)` for a running number or a title.
fn beside(word: &str, rest: &str, after: bool) -> Option<bool> {
    let (w, rest): (Vec<char>, String) = (norm(word).chars().collect(), norm(rest));
    if norm::generic(&rest) {
        return None;
    }
    if w.is_empty() || TITLES.contains(&w.iter().collect::<String>().as_str()) {
        return Some(false);
    }
    if w.iter().all(char::is_ascii_digit) {
        // `01 김철수`, `김철수 1234`; but 365 약국 and 1004 마트
        let short = w.len() < 3 || w[0] == '0';
        return (after || short || rest.chars().count() == 3).then_some(w.len() > 3);
    }
    let class = w.len() > 2 && w.iter().all(|c| is_syllable(*c)) && matches!(w.last(), Some('반' | '팀'));
    (class || groups(&w) == w.len()).then_some(true)
}

/// A roster name without what stands beside it, and out of that what tells people of one name
/// apart: `1반 김철수`, `김철수(3반)`, `3. 김철수 회원` → 김철수.
pub fn name_parts(name: &str) -> (String, Vec<String>) {
    const OPEN: [char; 3] = ['(', '（', '['];
    const CLOSE: [char; 3] = [')', '）', ']'];
    let mut tags: Vec<String> = Vec::new();
    let mut s = name.trim();
    if let Some((tag, rest)) = s.strip_prefix(OPEN).and_then(|x| x.split_once(CLOSE))
        && !norm(rest).is_empty()
    {
        tags.push(String::from(tag.trim()));
        s = rest.trim();
    }
    if let Some(i) = s.find(OPEN).filter(|&i| i > 0) {
        tags.push(String::from(s[i..].trim_start_matches(OPEN).trim_end().trim_end_matches(CLOSE).trim()));
        s = s[..i].trim_end();
    }
    let number = s.trim_start_matches(|c: char| c.is_ascii_digit());
    if let Some(rest) = number.strip_prefix(['.', ')'])
        && number.len() < s.len()
        && !norm::generic(rest)
    {
        s = rest.trim_start();
    }
    let mut words: Vec<&str> = s.split_whitespace().collect();
    while words.len() > 1 {
        let last = words.len() - 1;
        let first = beside(words[0], &words[1..].concat(), false).map(|t| (0, t));
        let found = first.or_else(|| beside(words[last], &words[..last].concat(), true).map(|t| (last, t)));
        let Some((i, tells)) = found else { break };
        let w = words.remove(i);
        if tells {
            tags.push(String::from(w));
        }
    }
    // glued to it: 1반김철수, 김철수3반, 김철수님
    let mut key: Vec<char> = words.join(" ").chars().collect();
    let name_only = |w: &[char]| (2..=4).contains(&w.len()) && w.iter().all(|c| is_syllable(*c));
    let lead = groups(&key);
    if lead > 0 && name_only(&key[lead..]) {
        tags.push(key.drain(..lead).collect());
    }
    let end = key.iter().take_while(|c| is_syllable(**c)).count();
    if end < key.len() && name_only(&key[..end]) && groups(&key[end..]) == key.len() - end {
        tags.push(key.drain(end..).collect());
    }
    let key: String = key.into_iter().collect();
    let titled = TITLES.iter().filter_map(|t| key.strip_suffix(t)).find(|x| x.chars().count() == 3);
    let key = titled.filter(|x| x.chars().all(is_syllable)).map_or(key.clone(), String::from);
    (key, tags)
}

/// The part of a roster name used for matching: `김민수(3반)` → `김민수`.
pub fn name_key(name: &str) -> String {
    name_parts(name).0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Who,
    Memo,
}

impl Field {
    fn label(self) -> &'static str {
        match self {
            Field::Who => "입금자명",
            Field::Memo => "메모",
        }
    }
    fn cut(self, text: &str, name: &str) -> String {
        format!("{} 잘린 것 같아요: {text} → {name}", self.subject())
    }
    fn part(self, without: &str, key: &str) -> String {
        format!("{}에 {without} 뺀 이름({key})이 있어요", self.label())
    }
    fn subject(self) -> &'static str {
        match self {
            Field::Who => "입금자명이",
            Field::Memo => "메모가",
        }
    }
}

/// A deposit's text as names are looked for in it.
struct Text<'a> {
    raw: &'a str,
    t: Vec<char>,
    /// Whether something was left out before each character, and after the last.
    gaps: Vec<bool>,
}

impl Text<'_> {
    fn new(raw: &str) -> Text<'_> {
        let (t, gaps) = norm::spaced(raw);
        Text { raw: raw.trim(), t, gaps }
    }

    /// Whether what stands at `i..j` does not break a number: 김민수1 is neither in 김민수12 nor in
    /// `김민수1월`, and 101호 is not in 1101호.
    fn whole(&self, i: usize, j: usize) -> bool {
        let digit = |k: usize| self.t.get(k).is_some_and(char::is_ascii_digit);
        let before = i > 0 && !self.gaps[i] && digit(i - 1) && digit(i);
        // 101 and 101호 are one home
        let unit = || self.t.get(j) != Some(&'호') && norm::unit(&self.t[j..]) > 0;
        let after = !self.gaps[j] && digit(j - 1) && (digit(j) || unit());
        !before && !after
    }

    /// Whether the bank may have cut its end off.
    fn may_be_cut(&self) -> bool {
        self.raw.chars().count() >= CUT
    }

    /// Whether a word ends before `i`.
    fn ends(&self, i: usize) -> bool {
        self.gaps[i] || self.t.get(i).is_none_or(|c| !is_syllable(*c))
    }

    /// The number of one or two digits at `i` and where it ends.
    fn number(&self, i: usize) -> (Option<u32>, usize) {
        let d = (i..self.t.len()).take_while(|&k| self.t[k].is_ascii_digit() && (k == i || !self.gaps[k])).count();
        let v = self.t[i..i + d].iter().collect::<String>();
        (v.parse().ok().filter(|_| d <= 2), i + d)
    }

    /// Whether a roster's value stands in it: `2반`, but not in `12반`; `2026`, but not in `2026년`.
    fn holds(&self, value: &str) -> bool {
        let v: Vec<char> = value.chars().collect();
        !v.is_empty() && (0..self.t.len()).any(|i| self.t[i..].starts_with(&v) && self.whole(i, i + v.len()))
    }
}

/// Whom a name key stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Whose {
    p: usize,
    /// A depositor name, not their own.
    alias: bool,
    /// Their name without the number that tells them from someone else (김민수2 → 김민수).
    stem: bool,
}

#[derive(Clone, Debug)]
struct Hit {
    p: usize,
    alias: bool,
    /// What the text leaves out of their name.
    without: Option<&'static str>,
    key: String,
    exact: bool,
    field: Field,
}

const SURNAME: &str = "성을";
const NUMBER: &str = "번호를";

impl Whose {
    fn hit(self, key: &str, exact: bool, field: Field) -> Hit {
        let without = self.stem.then_some(NUMBER);
        Hit { p: self.p, alias: self.alias, without, key: String::from(key), exact, field }
    }
}

#[derive(Clone, Debug)]
struct Weak {
    p: usize,
    why: String,
}

/// What one text says.
#[derive(Default)]
struct Seen {
    /// Names that stand clearly in it.
    hits: Vec<Hit>,
    /// Names glued to unknown syllables, or perhaps cut short.
    weak: Vec<Weak>,
    /// What it says of others it is also for.
    others: Option<Others>,
}

/// `외1`, `외`, or `3명` with the one named.
struct Others {
    /// How many (0: it does not say).
    n: u32,
    /// Whether that counts the people named.
    all: bool,
    said: String,
}

const MASK: u32 = u32::MAX;
/// One-letter glue words that also end given names: 이건모, 박정의, 김아랑.
const NAME_ENDS: [char; 4] = ['모', '부', '의', '랑'];
/// The shortest text whose end a bank may have cut off.
const CUT: usize = 7;

/// Of names that overlap, keep the longest; `len` holds how long a name stands at each place.
fn longest(names: &mut Vec<(usize, usize)>, len: &mut [usize]) {
    for &(i, j) in names.iter() {
        len[i..j].iter_mut().for_each(|l| *l = (*l).max(j - i));
    }
    names.retain(|&(i, j)| len[i..j].iter().all(|&l| l == j - i));
}

struct Index {
    keys: HashMap<Vec<char>, Vec<Whose>>,
    /// The lengths of the keys that are looked for inside a text.
    lens: Vec<usize>,
    /// What may stand next to a name: glue words and the other names.
    words: HashSet<Vec<char>>,
    /// What else the roster says of each person ([`tags`]).
    tags: Vec<Vec<String>>,
    surnames: Vec<Option<String>>,
    given: HashMap<Vec<char>, Vec<usize>>,
    prefixes: HashMap<Vec<char>, Vec<(usize, String)>>,
    sigs: HashMap<Vec<u32>, Vec<(usize, Vec<char>)>>,
}

fn flat(cs: &[char]) -> Option<Vec<u32>> {
    let mut v = Vec::with_capacity(cs.len() * 3 + 1);
    v.push(cs.len() as u32);
    for &c in cs {
        let (a, b, d) = jamo(c)?;
        v.extend([a, b, d]);
    }
    Some(v)
}

/// See [`Index::cuts`].
struct Cuts {
    before: Vec<bool>,
    after: Vec<bool>,
    unit: Vec<bool>,
}

impl Index {
    fn new(people: &[Person]) -> Index {
        let mut ix = Index {
            keys: HashMap::new(),
            lens: Vec::new(),
            words: norm::GLUE.iter().map(|w| w.chars().collect()).collect(),
            tags: people.iter().map(tags).collect(),
            surnames: people.iter().map(|p| norm::surname(&norm(&name_key(&p.name)))).collect(),
            given: HashMap::new(),
            prefixes: HashMap::new(),
            sigs: HashMap::new(),
        };
        let mut stems: HashMap<Vec<char>, Vec<usize>> = HashMap::new();
        for (p, person) in people.iter().enumerate() {
            let nk = norm(&name_key(&person.name));
            let mut own: Vec<(String, bool, &str)> = Vec::new();
            if !nk.is_empty() {
                own.push((nk.clone(), false, &person.name));
            }
            let whole = norm(&person.name);
            if whole != nk && !whole.is_empty() {
                own.push((whole, false, &person.name));
            }
            for a in &person.aliases {
                let ak = norm(a);
                if !ak.is_empty() && !norm::says_nothing(a) && !own.iter().any(|x| x.0 == ak) {
                    own.push((ak, true, a));
                }
            }
            for (k, alias, shown) in own {
                let cs: Vec<char> = k.chars().collect();
                if cs.len() >= 2 {
                    ix.words.insert(cs.clone());
                    for l in 2..cs.len() {
                        if norm::generic(&cs[..l].iter().collect::<String>()) {
                            continue;
                        }
                        let e = ix.prefixes.entry(cs[..l].to_vec()).or_default();
                        if e.last().is_none_or(|(q, _)| *q != p) {
                            e.push((p, String::from(shown)));
                        }
                    }
                }
                if cs.len() >= 3
                    && let Some(v) = flat(&cs)
                {
                    for m in 1..v.len() {
                        let mut s = v.clone();
                        s[m] = MASK;
                        let e = ix.sigs.entry(s).or_default();
                        if e.last().is_none_or(|(q, _)| *q != p) {
                            e.push((p, cs.clone()));
                        }
                    }
                }
                let e = ix.keys.entry(cs).or_default();
                if e.last().is_none_or(|x| x.p != p) {
                    e.push(Whose { p, alias, stem: false });
                }
            }
            let stem = stem(&nk);
            if let Some(g) = crate::table::given(stem.unwrap_or(&nk)) {
                ix.given.entry(g.chars().collect()).or_default().push(p);
            }
            if let Some(s) = stem {
                stems.entry(s.chars().collect()).or_default().push(p);
            }
        }
        // 김민수1 and 김민수2 (or 김민수 and 김민수2) are two people of one name to the bank
        for (s, ps) in stems {
            let same = ix.keys.get(&s).map_or(&[][..], Vec::as_slice);
            if ps.len() + same.iter().filter(|x| !x.alias).count() < 2 {
                continue;
            }
            ix.words.insert(s.clone());
            let e = ix.keys.entry(s).or_default();
            e.extend(ps.into_iter().map(|p| Whose { p, alias: false, stem: true }));
        }
        ix.lens = ix.keys.keys().map(Vec::len).filter(|&l| l >= 2).collect();
        ix.lens.sort_unstable();
        ix.lens.dedup();
        ix
    }

    /// For each place in a text, whether the syllables from the start of their run up to it, and
    /// from it to the end, can be cut into glue words and names; and whether what stands before it
    /// is only the unit of a number (`3월`, `1반`). Each run is cut once, however many names it holds.
    fn cuts(&self, x: &Text) -> Cuts {
        let (t, n) = (&x.t[..], x.t.len());
        let mut c = Cuts { before: vec![false; n + 1], after: vec![false; n + 1], unit: vec![false; n + 1] };
        for i in 0..=n {
            if i == 0 || !is_syllable(t[i - 1]) {
                c.before[i] = true;
                let u = if i > 0 && t[i - 1].is_ascii_digit() { norm::unit(&t[i..]) } else { 0 };
                if u > 0 {
                    (c.before[i + u], c.unit[i + u]) = (true, !self.words.contains(&t[i..i + u]));
                }
            }
            if c.before[i] {
                self.words_at(t, i).for_each(|j| c.before[j] = true);
            }
        }
        for i in (0..=n).rev() {
            c.after[i] = i == n || !is_syllable(t[i]) || self.words_at(t, i).any(|j| c.after[j]);
        }
        c
    }

    /// Where the glue words and names that begin at `i` end.
    fn words_at<'a>(&'a self, t: &'a [char], i: usize) -> impl Iterator<Item = usize> + 'a {
        let run = t[i..].iter().take(12).take_while(|c| is_syllable(**c)).count();
        (i + 1..=i + run).filter(move |&j| self.words.contains(&t[i..j]))
    }

    /// People whose names go on after `t[i..]`, where the bank may have cut the text.
    fn longer(&self, x: &Text, i: usize) -> &[(usize, String)] {
        self.prefixes.get(&x.t[i..]).filter(|_| x.may_be_cut()).map_or(&[], Vec::as_slice)
    }

    /// What a text says of others it is also for; `name` is where the first name in it ends.
    fn others(&self, x: &Text, name: usize, cuts: &Cuts) -> Option<Others> {
        let (t, n) = (&x.t[..], x.t.len());
        let person = |j: usize| j < n && !x.gaps[j] && matches!(t[j], '명' | '인');
        let some = |n: u32, all: bool, w: &[char]| Some(Others { n, all, said: w.iter().collect() });
        for i in 0..n {
            if t[i] == '외' && i >= name {
                let e = if t.get(i + 1) == Some(&'에') && !x.gaps[i + 1] { i + 2 } else { i + 1 };
                let lesson = i > 0 && t[i - 1] == '과' && !x.gaps[i];
                let named = || self.lens.iter().any(|l| e + l <= n && self.keys.contains_key(&t[e..e + l]));
                if !x.ends(e) || lesson || named() {
                    continue;
                }
                match x.number(e) {
                    // not `외 3월`
                    (Some(v), j) if v > 0 && (person(j) || x.gaps[j] || norm::unit(&t[j..]) == 0) => {
                        return some(v, false, &t[i..j]);
                    }
                    _ if cuts.before[i] || x.gaps[i] => return some(0, false, &t[i..e]),
                    _ => {}
                }
            } else if t[i].is_ascii_digit() && (i == 0 || x.gaps[i] || !t[i - 1].is_ascii_digit()) {
                // not `2인실`
                let (v, j) = x.number(i);
                if let Some(v @ 2..=20) = v.filter(|_| person(j)) {
                    let e = if t.get(j + 1) == Some(&'분') && !x.gaps[j + 1] { j + 2 } else { j + 1 };
                    if x.ends(e) || cuts.after[e] {
                        return some(v, true, &t[i..e]);
                    }
                }
            }
        }
        None
    }

    /// The people a text names.
    fn strong(&self, x: &Text, field: Field) -> Seen {
        let (t, n) = (&x.t[..], x.t.len());
        let mut seen = Seen::default();
        // 김민 at a cut end may be 김민수
        let cut = |weak: &mut Vec<Weak>, whose: &[Whose], i: usize| {
            let key: String = t[i..].iter().collect();
            let more = self.longer(x, i).iter().filter(|(p, _)| !whose.iter().any(|w| w.p == *p));
            let more: Vec<Weak> = more.map(|(p, name)| Weak { p: *p, why: field.cut(&key, name) }).collect();
            if !more.is_empty() {
                let why = format!("{}에 이름({key})이 있지만 잘린 이름일 수 있어요", field.label());
                weak.extend(whose.iter().map(|w| Weak { p: w.p, why: why.clone() }));
                weak.extend(more);
                return true;
            }
            false
        };
        if let Some(ps) = self.keys.get(t) {
            let key: String = t.iter().collect();
            if !cut(&mut seen.weak, ps, 0) {
                seen.hits = ps.iter().map(|w| w.hit(&key, true, field)).collect();
            }
            return seen;
        }
        let ends = |i: usize| self.lens.iter().map(move |l| i + l).take_while(move |&j| j <= n);
        let mut found: Vec<(usize, usize)> = Vec::new();
        for i in 0..n {
            found.extend(ends(i).filter(|&j| self.keys.contains_key(&t[i..j]) && x.whole(i, j)).map(|j| (i, j)));
        }
        if found.is_empty() && !t.iter().any(|c| matches!(c, '외' | '명' | '인')) {
            return seen;
        }
        let cuts = self.cuts(x);
        // of names that overlap, the clear ones win (이서 and 민이하 in 이서민이하, not 이서민), then the
        // longer one
        let (mut names, mut rest): (Vec<_>, Vec<_>) = found.into_iter().partition(|&(i, j)| self.clear(x, i, j, &cuts));
        let mut len = vec![0; n];
        longest(&mut names, &mut len);
        rest.retain(|&(i, j)| len[i..j].iter().all(|&l| l == 0));
        longest(&mut rest, &mut len);
        // 이민민이민 is 이민민 and 이민, or 이민 and 민이민
        let crossed = |k: usize| k > 0 && k < names.len() && names[k].0 < names[k - 1].1;
        let (doubtful, clear): (Vec<usize>, Vec<usize>) = (0..names.len()).partition(|&k| crossed(k) || crossed(k + 1));
        rest.extend(doubtful.into_iter().map(|k| names[k]));
        for (i, j) in rest {
            for w in &self.keys[&t[i..j]] {
                if !seen.weak.iter().any(|x| x.p == w.p) {
                    let key: String = t[i..j].iter().collect();
                    let why = format!("이름 앞뒤에 다른 글자가 붙어 있어요: {} / {key}", x.raw);
                    seen.weak.push(Weak { p: w.p, why });
                }
            }
        }
        let mut first = None;
        for (i, j) in clear.into_iter().map(|k| names[k]) {
            let whose = &self.keys[&t[i..j]];
            let key: String = t[i..j].iter().collect();
            // 서진맘 may be 김서진's as well as 서진's
            let called = self.given.get(&t[i..j]).into_iter().flatten().filter(|p| !whose.iter().any(|w| w.p == **p));
            if j == n && cut(&mut seen.weak, whose, i) {
                seen.weak.extend(called.map(|&p| Weak { p, why: field.part(SURNAME, &key) }));
                continue;
            }
            let called = called.map(|&p| Hit {
                without: Some(SURNAME),
                ..Whose { p, alias: false, stem: false }.hit(&key, false, field)
            });
            for hit in whose.iter().map(|w| w.hit(&key, false, field)).chain(called) {
                if !seen.hits.iter().any(|h| h.p == hit.p && h.key == key) {
                    seen.hits.push(hit);
                }
            }
            first = first.or(Some(j));
        }
        seen.others = self.others(x, first.unwrap_or(0), &cuts);
        seen
    }

    /// Whether nothing but known words, numbers and its person's own values stands beside the name
    /// at `i..j`.
    fn clear(&self, x: &Text, i: usize, j: usize, cuts: &Cuts) -> bool {
        let t = &x.t[..];
        if !is_syllable(t[i]) {
            return !(i > 0 && t[i - 1].is_ascii_alphabetic() || t.get(j).is_some_and(char::is_ascii_alphabetic));
        }
        // 1조이수 is not 이수 for sure, nor is 이건모 이건
        let short = j - i == 2;
        if short && !x.gaps[j] && t.get(j).is_some_and(|c| NAME_ENDS.contains(c)) {
            return cuts.before[i] && self.words_at(t, j).any(|k| k > j + 1 && cuts.after[k]);
        }
        let first_group = short && cuts.unit[i] && !x.gaps[i];
        cuts.before[i] && !first_group && cuts.after[j] || self.keys[&t[i..j]].iter().any(|w| self.own(t, i, j, w.p))
    }

    /// Whether a name stands among glue words and this person's own values: `김민수준회원`.
    fn own(&self, t: &[char], i: usize, j: usize, p: usize) -> bool {
        let own: Vec<Vec<char>> = self.tags[p].iter().map(|x| x.chars().collect()).collect();
        let near = |c: &&char| is_syllable(**c);
        let b = i - t[..i].iter().rev().take(40).take_while(near).count();
        let e = j + t[j..].iter().take(40).take_while(near).count();
        let word = |w: &[char]| self.words.contains(w) || own.iter().any(|x| x == w);
        let u = if b > 0 && t[b - 1].is_ascii_digit() { norm::unit(&t[b..i]) } else { 0 };
        !own.is_empty()
            && i - b < 40
            && e - j < 40
            && norm::made_of(&t[j..e], word)
            && (norm::made_of(&t[b..i], word) || norm::made_of(&t[b + u..i], word))
    }

    fn fuzzy(&self, x: &Text, field: Field, people: &[Person], out: &mut Vec<Weak>) {
        let (t, n) = (&x.t[..], x.t.len());
        // given name only, with no syllable right before it
        for i in 0..n {
            if i > 0 && is_syllable(t[i - 1]) {
                continue;
            }
            for j in i + 2..=n.min(i + 4) {
                if let Some(ps) = self.given.get(&t[i..j]) {
                    let g: String = t[i..j].iter().collect();
                    for &p in ps {
                        out.push(Weak { p, why: format!("성을 뺀 이름만 같아요: {g} / {}", people[p].name) });
                    }
                }
            }
        }
        // a name the bank cut short: the whole text, or the end of a long one
        let cut = |i: usize, ps: &[(usize, String)]| -> Vec<Weak> {
            let key: String = t[i..].iter().collect();
            ps.iter().map(|(p, name)| Weak { p: *p, why: field.cut(&key, name) }).collect()
        };
        if let Some(ps) = self.prefixes.get(t) {
            out.extend(cut(0, ps));
        } else if x.may_be_cut() {
            let cuts = self.cuts(x);
            let from = n.saturating_sub(self.lens.last().copied().unwrap_or(0));
            let ends = (from..n).find(|&i| (cuts.before[i] || x.gaps[i]) && !self.longer(x, i).is_empty());
            out.extend(ends.map(|i| cut(i, self.longer(x, i))).into_iter().flatten());
        }
        // one jamo away
        for &len in self.lens.iter().filter(|&&l| (3..=n.min(8)).contains(&l)) {
            for i in 0..=n - len {
                let Some(v) = flat(&t[i..i + len]) else { continue };
                let mut s = v.clone();
                for m in 1..v.len() {
                    s[m - 1] = v[m - 1];
                    s[m] = MASK;
                    if let Some(list) = self.sigs.get(&s) {
                        for (p, key) in list {
                            if norm::jamo_distance(&t[i..i + len], key) == Some(1) {
                                let w: String = t[i..i + len].iter().collect();
                                let k: String = key.iter().collect();
                                out.push(Weak { p: *p, why: format!("한 글자만 달라요: {w} / {k}") });
                            }
                        }
                    }
                }
            }
        }
    }
}

fn dedupe_weak(mut w: Vec<Weak>) -> Vec<Weak> {
    let mut seen = HashSet::new();
    w.retain(|x| seen.insert(x.p));
    w
}

/// The part of a name with a number or a letter at its end that is a name by itself (김민수2,
/// 김민수A → 김민수).
fn stem(name: &str) -> Option<&str> {
    let s = name.trim_end_matches(|c: char| c.is_ascii_digit());
    let s = if s.len() < name.len() { s } else { s.strip_suffix(|c: char| c.is_ascii_lowercase())? };
    (s.chars().count() >= 2 && s.chars().all(is_syllable)).then_some(s)
}

/// Distinguishing values of a person: bracket tag and extra cells that are at least 2
/// characters with a non-digit, or at least 4 digits. A month, an amount or a word like
/// 회원 and 현금 tells nobody apart.
fn tags(p: &Person) -> Vec<String> {
    let mut v: Vec<String> = p.extra.iter().filter(|x| !norm::says_nothing(x)).map(|x| norm(x)).collect();
    v.extend(name_parts(&p.name).1.iter().filter(|t| !norm::says_nothing(t)).map(|t| norm(t)));
    v.retain(|t| {
        let n = t.chars().count();
        (n >= 2 && !t.chars().all(|c| c.is_ascii_digit())) || n >= 4
    });
    v.sort_unstable();
    v.dedup();
    v
}

/// Each one's share of a deposit for several people: their due, when it is all the dues together
/// or 2 to 12 times that; else what each still owes, one after the other, and the rest to the
/// last. People without a due share what is left equally.
fn split(amount: i64, persons: &[usize], people: &[Person], paid: &[i64]) -> Vec<(usize, i64)> {
    let dues: Option<i64> = persons.iter().map(|&p| people[p].due).sum();
    if let Some(sum) = dues.filter(|&s| s > 0 && amount % s == 0 && amount / s <= 12) {
        return persons.iter().map(|&p| (p, people[p].due.unwrap_or(0) * (amount / sum))).collect();
    }
    let mut out: Vec<(usize, i64)> = persons.iter().map(|&p| (p, 0)).collect();
    let mut left = amount;
    for (p, got) in out.iter_mut() {
        if let Some(due) = people[*p].due {
            *got = (due - paid[*p]).clamp(0, left);
            left -= *got;
        }
    }
    let nodue: Vec<usize> = (0..out.len()).filter(|&i| people[out[i].0].due.is_none()).collect();
    if !nodue.is_empty() {
        let n = nodue.len() as i64;
        for (k, &i) in nodue.iter().enumerate() {
            out[i].1 += left / n + if k == 0 { left % n } else { 0 };
        }
    } else if left > 0
        && let Some(last) = out.last_mut()
    {
        last.1 += left;
    }
    out
}

fn hit_reason(h: &Hit, people: &[Person]) -> String {
    let p = &people[h.p];
    if let Some(without) = h.without {
        return h.field.part(without, &h.key);
    }
    let shown = if h.alias {
        p.aliases.iter().find(|a| norm(a) == h.key).cloned().unwrap_or_else(|| h.key.clone())
    } else {
        Some(name_key(&p.name)).filter(|k| norm(k) == h.key).unwrap_or_else(|| p.name.clone())
    };
    match (h.exact, h.alias) {
        (true, false) => format!("{} 이름({shown})과 같아요", h.field.subject()),
        (true, true) => format!("{} {}의 입금자명({shown})과 같아요", h.field.subject(), p.name),
        (false, false) => format!("{}에 이름({shown})이 들어 있어요", h.field.label()),
        (false, true) => format!("{}에 {}의 입금자명({shown})이 들어 있어요", h.field.label(), p.name),
    }
}

/// Why nothing can be said about what a person owes, when the roster's amount cell is no amount.
fn unread_due(p: &Person) -> Option<String> {
    p.due_text.as_ref().map(|t| format!("명단의 낼 돈('{t}')을 읽지 못했어요"))
}

fn amount_reason(amount: i64, person: &Person) -> (bool, String) {
    if let Some(why) = unread_due(person) {
        return (false, why);
    }
    match person.due {
        None => (true, String::from("명단에 낼 돈이 없어 금액은 따지지 않았어요")),
        Some(d) if amount == d => (true, format!("낼 돈({})과 같아요", won(d))),
        Some(d) if amount < d => (true, format!("낼 돈({})보다 {} 적어요", won(d), won(d - amount))),
        Some(d) if d > 0 && amount % d == 0 && (2..=12).contains(&(amount / d)) => {
            (true, format!("낼 돈({})의 {}배예요", won(d), amount / d))
        }
        Some(d) => (false, format!("낼 돈({})보다 {} 많아요", won(d), won(amount - d))),
    }
}

enum Pending {
    /// Strong evidence that does not settle it: the people named, the reasons, and what kind.
    Strong { named: Vec<usize>, reasons: Vec<(usize, Vec<String>)>, why: Vec<String>, kind: CheckKind },
    /// Only weak evidence or none.
    Weak(Vec<Weak>),
}

enum CheckKind {
    /// People one text names, and whether it is one person's name and the others' depositor name.
    SameName(Vec<usize>, bool),
    /// So many more people, not named (0: unknown).
    Others(u32),
    Over(usize),
    Sum,
    /// The deposit itself is in doubt.
    Doubt,
}

fn rows_text(rows: &[usize]) -> String {
    rows.iter().map(|r| format!("{r}행")).collect::<Vec<_>>().join(", ")
}

/// Pair every deposit of a statement with people on a roster.
pub fn run(st: &Statement, ro: &Roster, decide: &[Decision], fuzzy: bool) -> Result<Matched, Error> {
    let people = &ro.people;
    let ix = Index::new(people);
    let by_row: HashMap<usize, usize> = people.iter().enumerate().map(|(i, p)| (p.row, i)).collect();
    let roster_row = |&p: &usize| people[p].row;
    let mut decisions: HashMap<usize, Vec<usize>> = HashMap::new();
    for d in decide {
        if !st.deposits.iter().any(|x| x.row == d.row) {
            return Err(Error::new("input", &format!("정한 입금({}행)이 거래내역의 입금에 없어요.", d.row)));
        }
        let mut to = Vec::new();
        for r in &d.to {
            match by_row.get(r) {
                Some(&i) if !to.contains(&i) => to.push(i),
                Some(_) => {}
                None => return Err(Error::new("input", &format!("정한 사람({r}행)이 명단에 없어요."))),
            }
        }
        decisions.insert(d.row, to);
    }
    let n = st.deposits.len();
    let mut outcomes: Vec<Option<Outcome>> = vec![None; n];
    let mut pending: Vec<Option<Pending>> = (0..n).map(|_| None).collect();
    let mut learned: Vec<(usize, String)> = Vec::new();
    let mut shared: Vec<(usize, &[usize])> = Vec::new();
    // ---- pass 1
    for (k, d) in st.deposits.iter().enumerate() {
        let (tw, tm) = (Text::new(&d.who), Text::new(&d.memo));
        let (who, memo) = (ix.strong(&tw, Field::Who), ix.strong(&tm, Field::Memo));
        // names in doubt beside a clear one
        let beside = [&who, &memo].into_iter().filter(|s| !s.hits.is_empty()).flat_map(|s| s.weak.clone());
        let mut beside = dedupe_weak(beside.collect());
        let hits: Vec<Hit> = who.hits.into_iter().chain(memo.hits).collect();
        let mut weak: Vec<Weak> = who.weak.into_iter().chain(memo.weak).collect();
        if let Some(to) = decisions.get(&d.row) {
            if to.is_empty() {
                outcomes[k] = Some(Outcome {
                    verdict: Verdict::Skip,
                    to: Vec::new(),
                    why: vec![String::from("관계없는 입금으로 직접 정했어요")],
                    candidates: Vec::new(),
                    suggest: Vec::new(),
                });
            } else {
                let mut why = vec![String::from("직접 정했어요")];
                if to.len() > 1 {
                    why.push(format!("{}명 몫으로 나눴어요", to.len()));
                }
                // the text stands for all of them: taught to the unnamed ones alone, it would give
                // them the whole deposit next month. The roster cell holds several names, so what
                // splits them there is left out.
                let text = split_aliases(&d.who).join(" ");
                let plain = who.others.is_none();
                let by_name = |h: &Hit| h.field == Field::Who && h.without != Some(SURNAME);
                let named = |p: &usize| plain && hits.iter().any(|h| h.p == *p && by_name(h));
                if !norm::generic(&text) && !to.iter().all(named) {
                    let key = norm(&text);
                    let has = |p: usize| {
                        norm(&name_key(&people[p].name)) == key || people[p].aliases.iter().any(|a| norm(a) == key)
                    };
                    for &p in to {
                        if !has(p) && !learned.iter().any(|(q, a)| *q == p && norm(a) == key) {
                            learned.push((p, text.clone()));
                        }
                    }
                }
                if to.len() > 1 {
                    shared.push((k, to));
                }
                outcomes[k] = Some(Outcome {
                    verdict: Verdict::Sure,
                    to: if to.len() > 1 { Vec::new() } else { vec![(to[0], d.amount)] },
                    why,
                    candidates: Vec::new(),
                    suggest: Vec::new(),
                });
            }
            continue;
        }
        if hits.is_empty() {
            if fuzzy {
                ix.fuzzy(&tw, Field::Who, people, &mut weak);
                if !tm.t.is_empty() {
                    ix.fuzzy(&tm, Field::Memo, people, &mut weak);
                }
            }
            pending[k] = Some(Pending::Weak(dedupe_weak(weak)));
            continue;
        }
        // strong evidence: one reason per person
        let mut order: Vec<usize> = Vec::new();
        let mut reasons: HashMap<usize, Vec<String>> = HashMap::new();
        for h in &hits {
            if !order.contains(&h.p) {
                order.push(h.p);
            }
            let r = reasons.entry(h.p).or_default();
            let s = hit_reason(h, people);
            if !r.contains(&s) {
                r.push(s);
            }
        }
        // same-name groups: a name key shared by several people
        let mut ambiguous: Vec<usize> = Vec::new();
        let mut payer = false;
        let mut drop: HashSet<usize> = HashSet::new();
        let mut keys: Vec<&String> = hits.iter().map(|h| &h.key).collect();
        keys.sort_unstable();
        keys.dedup();
        for key in keys {
            let group: Vec<&Hit> = hits.iter().filter(|h| &h.key == key).collect();
            let mut ps: Vec<usize> = group.iter().map(|h| h.p).collect();
            ps.sort_unstable();
            ps.dedup();
            if ps.len() < 2 || group.iter().all(|h| h.alias) {
                continue;
            }
            // 서진 and 김서진 in 서진맘
            let called = group.iter().any(|h| h.without == Some(SURNAME));
            let same = if called { "이름이 맞는" } else { "같은 이름" };
            let found: Vec<(usize, Vec<String>)> = ps
                .iter()
                .map(|&p| {
                    let others: HashSet<&String> = ps.iter().filter(|&&q| q != p).flat_map(|&q| &ix.tags[q]).collect();
                    let told = |t: &&String| !others.contains(t) && (tw.holds(t) || tm.holds(t));
                    (p, ix.tags[p].iter().filter(told).cloned().collect())
                })
                .collect();
            let told: Vec<&(usize, Vec<String>)> = found.iter().filter(|(_, f)| !f.is_empty()).collect();
            if told.len() == 1 {
                let (p, f) = told[0];
                reasons.entry(*p).or_default().push(format!(
                    "{same} {}명({}) 가운데 이 사람의 값이 입금자명에 있어요: {}",
                    ps.len(),
                    rows_text(&ps.iter().map(|&q| people[q].row).collect::<Vec<_>>()),
                    f[0]
                ));
                for &q in &ps {
                    if q != *p {
                        drop.insert(q);
                    }
                }
            } else {
                let own = |q: &&usize| group.iter().any(|h| h.p == **q && !h.alias);
                payer = !called && ps.iter().filter(own).count() == 1;
                for &q in &ps {
                    if !ambiguous.contains(&q) {
                        ambiguous.push(q);
                    }
                }
            }
        }
        let named: Vec<usize> = {
            let mut v: Vec<usize> = order.iter().copied().filter(|p| !drop.contains(p)).collect();
            v.sort_by_key(roster_row);
            v
        };
        // 강도윤외1 with 강서아 in the memo: the other one is named
        let others = who.others.map(|o| (o, Field::Who)).or(memo.others.map(|o| (o, Field::Memo)));
        let others = others.and_then(|(o, f)| {
            let here = |p: &&usize| hits.iter().any(|h| h.p == **p && h.field == f);
            let told = match named.iter().filter(here).count() {
                _ if o.all => named.len(),
                0 => 0,
                n => named.len() - n,
            };
            let more = o.n.saturating_sub(told as u32);
            (more > 0 || o.n == 0 && told == 0).then_some((more, o.said))
        });
        let why_of = |ps: &[usize]| -> Vec<String> {
            let mut w = Vec::new();
            for p in ps {
                for r in reasons.get(p).into_iter().flatten() {
                    if !w.contains(r) {
                        w.push(r.clone());
                    }
                }
            }
            w
        };
        let mut cand_reasons: Vec<(usize, Vec<String>)> =
            named.iter().map(|&p| (p, reasons.get(&p).cloned().unwrap_or_default())).collect();
        beside.retain(|w| !order.contains(&w.p));
        cand_reasons.extend(beside.iter().map(|w| (w.p, vec![w.why.clone()])));
        if d.doubt.is_some() {
            let why = why_of(&named);
            pending[k] = Some(Pending::Strong { named, reasons: cand_reasons, why, kind: CheckKind::Doubt });
            continue;
        }
        if !ambiguous.is_empty() {
            let mut why = why_of(&named);
            let rows: Vec<usize> = ambiguous.iter().map(|&p| people[p].row).collect();
            let called = hits.iter().any(|h| h.without == Some(SURNAME));
            let same = if called { "이름이 맞는 사람이" } else { "같은 이름이" };
            why.push(format!("{same} {}명이에요({})", ambiguous.len(), rows_text(&rows)));
            pending[k] = Some(Pending::Strong {
                named: named.clone(),
                reasons: cand_reasons,
                why,
                kind: CheckKind::SameName(ambiguous, payer),
            });
            continue;
        }
        if let Some((more, said)) = others {
            let mut why = why_of(&named);
            let whom = if more > 0 { format!("{more}명") } else { String::from("사람") };
            why.push(format!("'{said}': 다른 {whom} 몫도 함께 낸 것 같아요"));
            let kind = CheckKind::Others(more);
            pending[k] = Some(Pending::Strong { named: named.clone(), reasons: cand_reasons, why, kind });
            continue;
        }
        if !beside.is_empty() {
            let mut why = why_of(&named);
            why.extend(beside.iter().map(|w| w.why.clone()));
            let all = named.iter().copied().chain(beside.iter().map(|w| w.p)).collect();
            pending[k] = Some(Pending::Strong { named: all, reasons: cand_reasons, why, kind: CheckKind::Sum });
            continue;
        }
        if named.len() == 1 {
            let p = named[0];
            let (ok, r) = amount_reason(d.amount, &people[p]);
            let mut why = why_of(&named);
            why.push(r);
            if ok {
                outcomes[k] = Some(Outcome {
                    verdict: Verdict::Sure,
                    to: vec![(p, d.amount)],
                    why,
                    candidates: Vec::new(),
                    suggest: Vec::new(),
                });
            } else {
                pending[k] = Some(Pending::Strong {
                    named: named.clone(),
                    reasons: cand_reasons,
                    why,
                    kind: CheckKind::Over(p),
                });
            }
            continue;
        }
        let dues: Option<i64> = named.iter().map(|&p| people[p].due).sum();
        let mut why = why_of(&named);
        match dues {
            Some(s) if s == d.amount => {
                why.push(format!("{}명 몫을 합친 금액({})과 같아요", named.len(), won(s)));
                outcomes[k] = Some(Outcome {
                    verdict: Verdict::Sure,
                    to: named.iter().map(|&p| (p, people[p].due.unwrap_or(0))).collect(),
                    why,
                    candidates: Vec::new(),
                    suggest: Vec::new(),
                });
            }
            Some(s) => {
                why.push(format!("{}명 몫을 합치면 {}인데 입금은 {}이에요", named.len(), won(s), won(d.amount)));
                pending[k] =
                    Some(Pending::Strong { named: named.clone(), reasons: cand_reasons, why, kind: CheckKind::Sum });
            }
            None => {
                why.push(String::from("낼 돈을 모르는 사람이 있어 나눌 수 없어요"));
                pending[k] =
                    Some(Pending::Strong { named: named.clone(), reasons: cand_reasons, why, kind: CheckKind::Sum });
            }
        }
    }
    // what pass 1 left owed, and out of that the shares of the deposits decided for several people
    let mut paid1 = vec![0i64; people.len()];
    for &(p, a) in outcomes.iter().flatten().flat_map(|o| &o.to) {
        paid1[p] += a;
    }
    for (k, to) in shared {
        let shares = split(st.deposits[k].amount, to, people, &paid1);
        for &(p, a) in &shares {
            paid1[p] += a;
        }
        if let Some(o) = &mut outcomes[k] {
            o.to = shares;
        }
    }
    let owed = |p: usize| people[p].due.map(|d| d - paid1[p]);
    // ---- pass 2
    for k in 0..n {
        let Some(pd) = pending[k].take() else { continue };
        let d = &st.deposits[k];
        let mut o = match pd {
            Pending::Strong { named, reasons, why, kind } => {
                let mut candidates = reasons;
                let suggest = match kind {
                    CheckKind::SameName(group, payer) => {
                        for &p in &group {
                            if !candidates.iter().any(|(q, _)| *q == p) {
                                candidates.push((p, vec![String::from("같은 이름이에요")]));
                            }
                        }
                        let fits: Vec<usize> = group.iter().copied().filter(|&p| owed(p) == Some(d.amount)).collect();
                        let sum: Option<i64> = group.iter().map(|&p| owed(p)).sum();
                        if !named.iter().all(|p| group.contains(p)) {
                            Vec::new()
                        } else if fits.len() == 1 {
                            fits
                        } else if payer && sum == Some(d.amount) {
                            named
                        } else {
                            Vec::new()
                        }
                    }
                    CheckKind::Over(p) => vec![p],
                    CheckKind::Doubt => Vec::new(),
                    CheckKind::Sum => subset_fit(&named, d.amount, &owed),
                    CheckKind::Others(more) => {
                        let surnames: HashSet<&String> =
                            named.iter().filter_map(|&p| ix.surnames[p].as_ref()).collect();
                        let others: Vec<usize> = (0..people.len())
                            .filter(|p| !named.contains(p) && paid1[*p] == 0 && people[*p].due.is_some())
                            .filter(|&p| ix.surnames[p].as_ref().is_some_and(|s| surnames.contains(s)))
                            .collect();
                        for &p in &others {
                            candidates.push((p, vec![String::from("성이 같고 아직 안 냈어요")]));
                        }
                        let base: Option<i64> = named.iter().map(|&p| owed(p)).sum();
                        match base {
                            Some(b) if more > 0 && (more as usize) <= others.len() => {
                                let fits = combos(&others, more as usize, d.amount - b, &owed);
                                if fits.len() == 1 {
                                    let mut s = named.clone();
                                    s.extend(&fits[0]);
                                    s.sort_by_key(roster_row);
                                    s
                                } else {
                                    Vec::new()
                                }
                            }
                            _ => Vec::new(),
                        }
                    }
                };
                Outcome { verdict: Verdict::Check, to: Vec::new(), why, candidates, suggest }
            }
            Pending::Weak(w) => {
                if !w.is_empty() {
                    let why: Vec<String> = w.iter().map(|x| x.why.clone()).fold(Vec::new(), |mut a, s| {
                        if !a.contains(&s) {
                            a.push(s);
                        }
                        a
                    });
                    let suggest = if w.len() == 1 { vec![w[0].p] } else { Vec::new() };
                    let candidates = w.iter().map(|x| (x.p, vec![x.why.clone()])).collect();
                    Outcome { verdict: Verdict::Check, to: Vec::new(), why, candidates, suggest }
                } else {
                    let fits: Vec<usize> =
                        (0..people.len()).filter(|&p| owed(p).is_some_and(|o| o > 0 && o == d.amount)).collect();
                    if fits.len() == 1 && d.doubt.is_none() {
                        let nameless = norm::generic(&d.who) && norm::generic(&d.memo);
                        let who = if nameless { "이름은 없지만" } else { "명단에 없는 이름이지만" };
                        let why =
                            vec![format!("{who} 남은 돈({})이 입금액과 같은 사람이 한 명뿐이에요", won(d.amount))];
                        Outcome {
                            verdict: Verdict::Check,
                            to: Vec::new(),
                            why: why.clone(),
                            candidates: vec![(fits[0], why)],
                            suggest: fits,
                        }
                    } else {
                        Outcome {
                            verdict: Verdict::None,
                            to: Vec::new(),
                            why: vec![String::from("명단의 이름이나 입금자명이 보이지 않아요")],
                            candidates: Vec::new(),
                            suggest: Vec::new(),
                        }
                    }
                }
            }
        };
        if let Some(doubt) = &d.doubt {
            o.why.push(doubt.clone());
            o.suggest.clear();
        }
        outcomes[k] = Some(o);
    }
    let outcomes: Vec<Outcome> = outcomes.into_iter().map(|o| o.expect("every deposit judged")).collect();
    // ---- people
    let mut res: Vec<PersonResult> = people
        .iter()
        .map(|_| PersonResult {
            paid: 0,
            status: Status::Unpaid,
            deposits: Vec::new(),
            pending: Vec::new(),
            note: String::new(),
        })
        .collect();
    for (k, o) in outcomes.iter().enumerate() {
        for &(p, a) in o.to.iter().filter(|x| x.1 > 0) {
            res[p].paid += a;
            res[p].deposits.push((k, a));
        }
        if o.verdict == Verdict::Check {
            for (p, _) in &o.candidates {
                if !res[*p].pending.contains(&k) {
                    res[*p].pending.push(k);
                }
            }
        }
    }
    let mut s = Summary { people: people.len(), deposits: n, in_total: st.in_total, ..Summary::default() };
    for (p, r) in res.iter_mut().enumerate() {
        r.status = match people[p].due {
            Some(d) if r.paid == d && r.paid > 0 => Status::Paid,
            Some(0) if r.paid == 0 => Status::Paid,
            Some(d) if r.paid > d => Status::Over,
            Some(_) if r.paid > 0 => Status::Short,
            None if r.paid > 0 && people[p].due_text.is_some() => Status::Unknown,
            None if r.paid > 0 => Status::Paid,
            _ => Status::Unpaid,
        };
        let mut note = Vec::new();
        if r.deposits.len() >= 2 {
            note.push(format!("{}번에 나눠 냈어요", r.deposits.len()));
        }
        if let Some(d) = people[p].due {
            if r.paid > d {
                note.push(format!("{} 더 냈어요", won(r.paid - d)));
            } else if r.paid > 0 && r.paid < d {
                note.push(format!("{} 덜 냈어요", won(d - r.paid)));
            }
            s.due_total += d;
        }
        note.extend(unread_due(&people[p]));
        if !r.pending.is_empty() {
            note.push(format!("확인할 입금 {}건", r.pending.len()));
        }
        r.note = note.join(" · ");
        s.paid_total += r.paid;
        match r.status {
            Status::Paid => s.paid += 1,
            Status::Short => s.short += 1,
            Status::Over => s.over += 1,
            Status::Unpaid => s.unpaid += 1,
            Status::Unknown => s.unknown += 1,
        }
    }
    for o in &outcomes {
        match o.verdict {
            Verdict::Sure => s.sure += 1,
            Verdict::Check => s.check += 1,
            Verdict::None => s.none += 1,
            Verdict::Skip => s.skip += 1,
        }
    }
    Ok(Matched { outcomes, people: res, summary: s, learned })
}

/// The one subset of `named` (people with something owed) whose owed amounts add up to
/// `amount`, in roster order; empty when none or several fit.
fn subset_fit(named: &[usize], amount: i64, owed: &dyn Fn(usize) -> Option<i64>) -> Vec<usize> {
    let ps: Vec<usize> = named.iter().copied().filter(|&p| owed(p).is_some_and(|o| o > 0)).collect();
    if ps.is_empty() || ps.len() > 12 {
        return Vec::new();
    }
    let mut found: Vec<Vec<usize>> = Vec::new();
    for mask in 1u32..(1 << ps.len()) {
        let set: Vec<usize> = (0..ps.len()).filter(|i| mask & (1 << i) != 0).map(|i| ps[i]).collect();
        if set.iter().map(|&p| owed(p).unwrap_or(0)).sum::<i64>() == amount {
            found.push(set);
            if found.len() > 1 {
                return Vec::new();
            }
        }
    }
    found.pop().unwrap_or_default()
}

/// Every choice of `m` people from `pool` whose owed amounts add up to `target` (stops after
/// two, and after 20,000 tries).
fn combos(pool: &[usize], m: usize, target: i64, owed: &dyn Fn(usize) -> Option<i64>) -> Vec<Vec<usize>> {
    let mut out = Vec::new();
    let mut tries = 0usize;
    let mut idx: Vec<usize> = (0..m).collect();
    if m == 0 || m > pool.len() {
        return out;
    }
    loop {
        tries += 1;
        if tries > 20_000 {
            return Vec::new();
        }
        let set: Vec<usize> = idx.iter().map(|&i| pool[i]).collect();
        if set.iter().map(|&p| owed(p).unwrap_or(0)).sum::<i64>() == target {
            out.push(set);
            if out.len() > 1 {
                return out;
            }
        }
        // next combination
        let mut i = m;
        loop {
            if i == 0 {
                return out;
            }
            i -= 1;
            if idx[i] < pool.len() - m + i {
                idx[i] += 1;
                for j in i + 1..m {
                    idx[j] = idx[j - 1] + 1;
                }
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_and_split() {
        assert_eq!(name_key("김민수(3반)"), "김민수");
        let parts = |n: &str| {
            let (key, tags) = name_parts(n);
            format!("{key}/{}", tags.join(","))
        };
        assert_eq!(parts("김민수(3반)"), "김민수/3반");
        assert_eq!(parts("김민수"), "김민수/");
        assert_eq!(parts("1학년2반김민수"), "김민수/1학년2반");
        assert_eq!(parts("3. 해님반 김민수 어린이"), "김민수/해님반");
        assert_eq!(parts("김민수 1234"), "김민수/1234");
        for whole in
            ["365 약국", "1004마트", "101동 202호", "김반", "서원생", "남궁민수", "주식회사 한빛", "(김민수)", "3"]
        {
            assert_eq!(parts(whole), format!("{whole}/"));
        }
        let people = vec![
            Person { row: 2, name: "가".into(), aliases: vec![], extra: vec![], due: Some(30000), due_text: None },
            Person { row: 3, name: "나".into(), aliases: vec![], extra: vec![], due: Some(20000), due_text: None },
            Person { row: 4, name: "다".into(), aliases: vec![], extra: vec![], due: None, due_text: None },
        ];
        let none = [0; 3];
        assert_eq!(split(60000, &[0, 1], &people, &none), vec![(0, 30000), (1, 30000)]);
        assert_eq!(split(40000, &[0, 1], &people, &none), vec![(0, 30000), (1, 10000)]);
        assert_eq!(split(60001, &[0, 2], &people, &none), vec![(0, 30000), (2, 30001)]);
        assert_eq!(split(100000, &[0, 1], &people, &none), vec![(0, 60000), (1, 40000)]);
        assert_eq!(split(30000, &[0, 1], &people, &[10000, 0, 0]), vec![(0, 20000), (1, 10000)]);
        assert_eq!(split(20000, &[0, 1], &people, &[40000, 0, 0]), vec![(0, 0), (1, 20000)]);
        let owed = |p: usize| [Some(30000), Some(20000), Some(10000)][p];
        assert_eq!(subset_fit(&[0, 1, 2], 30000, &owed), Vec::<usize>::new());
        assert_eq!(subset_fit(&[0, 1, 2], 50000, &owed), vec![0, 1]);
        assert_eq!(subset_fit(&[0, 1, 2], 60000, &owed), vec![0, 1, 2]);
        assert_eq!(combos(&[0, 1, 2], 1, 20000, &owed), vec![vec![1]]);
    }
}
