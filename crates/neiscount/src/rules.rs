//! Rule sets: one rules file per school year (`rules/<year>.toml`), read for one school
//! level. See the crate README for the file format and how to update it each year.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use crate::bytes::ByteRules;
use crate::matcher::{Automaton, Term};
use crate::toml::{self, Value};

/// Longest term a rules file may hold, in characters (spaces and `^`/`$` not counted).
pub(crate) const MAX_TERM: usize = 64;

/// School level (학교급).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Level {
    /// 초등학교
    Elementary,
    /// 중학교
    Middle,
    /// 고등학교
    High,
}

impl Level {
    pub const ALL: [Level; 3] = [Level::Elementary, Level::Middle, Level::High];

    /// `elementary`, `middle` or `high` (the spelling rules files use).
    pub fn as_str(self) -> &'static str {
        match self {
            Level::Elementary => "elementary",
            Level::Middle => "middle",
            Level::High => "high",
        }
    }

    /// `초등학교`, `중학교` or `고등학교`.
    pub fn korean(self) -> &'static str {
        match self {
            Level::Elementary => "초등학교",
            Level::Middle => "중학교",
            Level::High => "고등학교",
        }
    }

    /// Reads `elementary`/`middle`/`high`, `초`/`중`/`고`, `초등학교`/`중학교`/`고등학교`.
    pub fn parse(s: &str) -> Option<Level> {
        Some(match s.trim() {
            "elementary" | "초" | "초등" | "초등학교" => Level::Elementary,
            "middle" | "중" | "중학교" => Level::Middle,
            "high" | "고" | "고등" | "고등학교" => Level::High,
            _ => return None,
        })
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The maximum length of one area (영역별 입력 가능 최대 글자수).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// Area id, e.g. `subject_note` (과목별 세부능력 및 특기사항). The README lists them.
    pub area: String,
    /// 영역, e.g. `교과학습발달상황`.
    pub group: String,
    /// 세부항목, e.g. `과목별 세부능력 및 특기사항`.
    pub name: String,
    /// Maximum length in Hangul characters (최대 글자수, 한글 기준), or `None` when the guide
    /// sets no limit (elementary school since 2026).
    pub chars: Option<u32>,
    /// The guide's remark (비고), e.g. `과목별` or `실적별`.
    pub per: String,
    pub note: String,
    /// Page of the guide, e.g. `p.208`.
    pub page: String,
}

impl Limit {
    /// The limit in NEIS bytes: 3 bytes per Hangul character.
    pub fn bytes(&self) -> Option<usize> {
        self.chars.map(|c| c as usize * 3)
    }
}

/// How a rule looks for a name before its term (see the README).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NameBefore {
    No,
    /// Hangul attached to the term (`한빛고등학교`) that is not made of generic words.
    Attached,
    /// Attached, or a separate word of 2 to 5 Hangul syllables (`한빛 고등학교`).
    Word,
    /// Like `Word`, and the word starts with a Korean surname (`김철수 교수`).
    Person,
}

/// One rule of a rules file, as read for one school level.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    pub id: String,
    /// Category id, e.g. `lang-test`; several rules may share one.
    pub category: String,
    /// Category name for people, e.g. `공인어학시험`.
    pub label: String,
    pub message: String,
    /// Item of the guide, e.g. `3.가`.
    pub item: String,
    /// Page of the guide, e.g. `p.18`.
    pub page: String,
    /// `"<year> 기재요령 <page> <item>"`, e.g. `2026 기재요령 p.18 3.가`.
    pub source: String,
    /// Areas where the rule does not apply (e.g. contests in `award_name`).
    pub allow_in: Vec<String>,
    /// Terms that, alone or with a `near` term, make a finding.
    pub terms: Vec<String>,
    pub near: Vec<String>,
    /// How far a `near` term may be, in visible characters between the two; 0: anywhere in
    /// the same sentence.
    pub window: u32,
    /// The `near` term must come after the term.
    pub near_after: bool,
    pub unless: Vec<String>,
    pub after_not: Vec<String>,
    pub name_before: NameBefore,
    pub generic_before: Vec<String>,
    /// Rule or category ids whose overlapping findings this rule's findings replace.
    pub overrides: Vec<String>,
}

/// An error in a rules file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RuleError {
    Toml(toml::TomlError),
    /// A schema error: what is wrong, and where (`rule lang-test`, `limit 3`).
    Schema(String),
    /// No built-in rules for that year and level.
    NoBuiltin {
        year: u16,
        level: Level,
    },
}

impl fmt::Display for RuleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RuleError::Toml(e) => write!(f, "rules file: {e}"),
            RuleError::Schema(s) => write!(f, "rules file: {s}"),
            RuleError::NoBuiltin { year, level } => {
                write!(f, "no built-in rules for {year} {}; built in: {}", level.korean(), builtin_list())
            }
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for RuleError {}

fn builtin_list() -> String {
    let mut out = String::new();
    for (i, (y, _)) in BUILTIN.iter().enumerate() {
        if i > 0 {
            out.push_str(", ");
        }
        out.push_str(&y.to_string());
    }
    out
}

/// The built-in rules files, oldest first.
pub const BUILTIN: [(u16, &str); 3] = [
    (2024, include_str!("../rules/2024.toml")),
    (2025, include_str!("../rules/2025.toml")),
    (2026, include_str!("../rules/2026.toml")),
];

/// The built-in dictionaries a rule can name in `terms_from`.
pub const DICTS: [(&str, &str); 1] = [("universities", include_str!("../rules/universities.toml"))];

/// How a term of a rule is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    Term,
    Near,
    Unless,
}

#[derive(Clone, Debug)]
pub(crate) struct Use {
    pub rule: u32,
    pub role: Role,
    pub term: Term,
    pub ascii_left: bool,
    pub ascii_right: bool,
}

/// The rules of one year for one school level, ready to [`check`](crate::check) text.
#[derive(Clone, Debug)]
pub struct RuleSet {
    pub year: u16,
    pub level: Level,
    pub title: String,
    pub url: String,
    /// The byte rule the file states (always [`ByteRules::OFFICIAL`] so far).
    pub byte_rules: ByteRules,
    pub limits: Vec<Limit>,
    pub rules: Vec<Rule>,
    pub(crate) automaton: Automaton,
    /// For each pattern id, the rules and roles it serves.
    pub(crate) uses: Vec<Vec<Use>>,
    /// `after_not` of each rule, folded.
    pub(crate) after_not: Vec<Vec<Vec<char>>>,
    /// `generic_before` of each rule, folded.
    pub(crate) generic: Vec<Vec<Vec<char>>>,
    /// `overrides[i]`: indices of the rules rule `i` replaces.
    pub(crate) overrides: Vec<Vec<u32>>,
}

impl RuleSet {
    /// The built-in rules of `year` for `level`.
    pub fn builtin(year: u16, level: Level) -> Result<RuleSet, RuleError> {
        let src =
            BUILTIN.iter().find(|(y, _)| *y == year).map(|(_, s)| *s).ok_or(RuleError::NoBuiltin { year, level })?;
        let set = RuleSet::from_toml(src, level)?;
        if set.limits.is_empty() && set.rules.is_empty() {
            return Err(RuleError::NoBuiltin { year, level });
        }
        Ok(set)
    }

    /// The newest built-in rules for `level`.
    pub fn latest(level: Level) -> RuleSet {
        for (y, _) in BUILTIN.iter().rev() {
            if let Ok(set) = RuleSet::builtin(*y, level) {
                return set;
            }
        }
        // Every built-in file covers every level from 2025 on; the tests check it.
        RuleSet::empty(level)
    }

    /// Years with built-in rules for `level`.
    pub fn builtin_years(level: Level) -> Vec<u16> {
        BUILTIN.iter().filter(|(y, _)| RuleSet::builtin(*y, level).is_ok()).map(|(y, _)| *y).collect()
    }

    fn empty(level: Level) -> RuleSet {
        let mut automaton = Automaton::new();
        automaton.build();
        RuleSet {
            year: 0,
            level,
            title: String::new(),
            url: String::new(),
            byte_rules: ByteRules::OFFICIAL,
            limits: Vec::new(),
            rules: Vec::new(),
            automaton,
            uses: Vec::new(),
            after_not: Vec::new(),
            generic: Vec::new(),
            overrides: Vec::new(),
        }
    }

    /// Reads a rules file for `level`. Built-in dictionaries ([`DICTS`]) can be named in
    /// `terms_from`.
    pub fn from_toml(src: &str, level: Level) -> Result<RuleSet, RuleError> {
        let doc = toml::parse(src).map_err(RuleError::Toml)?;
        let mut set = RuleSet::empty(level);
        check_keys(&doc, "the file", &["year", "title", "url", "levels", "bytes", "limit", "rule"])?;
        let year = int(&doc, "year", "the file")?;
        set.year = u16::try_from(year).map_err(|_| schema("the file: year is out of range"))?;
        set.title = req_str(&doc, "title", "the file")?;
        set.url = opt_str(&doc, "url", "the file")?;
        let levels = levels(&doc, "the file")?;
        if let Some(b) = doc.get("bytes") {
            check_keys(b, "[bytes]", &["hangul", "ascii", "enter"])?;
            let hangul = int(b, "hangul", "[bytes]")?;
            let ascii = int(b, "ascii", "[bytes]")?;
            let enter = int(b, "enter", "[bytes]")?;
            if hangul != 3 || ascii != 1 {
                return Err(schema("[bytes]: only hangul = 3 and ascii = 1 (UTF-8) are supported"));
            }
            set.byte_rules.newline =
                u32::try_from(enter).ok().filter(|&n| n <= 8).ok_or_else(|| schema("[bytes]: enter must be 0..8"))?;
        } else {
            return Err(schema("the file: missing [bytes]"));
        }
        if !levels.contains(&level) {
            return Ok(set);
        }
        if let Some(list) = doc.get("limit") {
            let list = list.as_array().ok_or_else(|| schema("limit must be [[limit]] tables"))?;
            for (i, l) in list.iter().enumerate() {
                let at = format!("limit {}", i + 1);
                check_keys(l, &at, &["levels", "area", "group", "name", "chars", "per", "note", "page"])?;
                if !levels_of(l, &at, &levels)?.contains(&level) {
                    continue;
                }
                let chars = match l.get("chars") {
                    None => None,
                    Some(v) => Some(
                        v.as_int()
                            .and_then(|n| u32::try_from(n).ok())
                            .filter(|&n| n > 0)
                            .ok_or_else(|| schema(&format!("{at}: chars must be a positive integer")))?,
                    ),
                };
                let limit = Limit {
                    area: req_str(l, "area", &at)?,
                    group: req_str(l, "group", &at)?,
                    name: req_str(l, "name", &at)?,
                    chars,
                    per: opt_str(l, "per", &at)?,
                    note: opt_str(l, "note", &at)?,
                    page: req_str(l, "page", &at)?,
                };
                if set.limits.iter().any(|x| x.area == limit.area) {
                    return Err(schema(&format!("{at}: area {:?} is listed twice for {level}", limit.area)));
                }
                set.limits.push(limit);
            }
        }
        if let Some(list) = doc.get("rule") {
            let list = list.as_array().ok_or_else(|| schema("rule must be [[rule]] tables"))?;
            let mut all_ids: Vec<String> = Vec::new();
            for (i, r) in list.iter().enumerate() {
                let id = req_str(r, "id", &format!("rule {}", i + 1))?;
                if all_ids.contains(&id) {
                    return Err(schema(&format!("rule {id}: id is used twice")));
                }
                all_ids.push(id.clone());
                let at = format!("rule {id}");
                check_keys(
                    r,
                    &at,
                    &[
                        "id",
                        "category",
                        "label",
                        "message",
                        "item",
                        "page",
                        "levels",
                        "allow_in",
                        "terms",
                        "terms_from",
                        "near",
                        "window",
                        "near_after",
                        "unless",
                        "after_not",
                        "name_before",
                        "generic_before",
                        "overrides",
                    ],
                )?;
                if !levels_of(r, &at, &levels)?.contains(&level) {
                    continue;
                }
                let mut terms = strs(r, "terms", &at)?;
                for name in strs(r, "terms_from", &at)? {
                    terms.extend(dict_terms(&name).map_err(|e| schema(&format!("{at}: {e}")))?);
                }
                let item = req_str(r, "item", &at)?;
                let page = req_str(r, "page", &at)?;
                let name_before = match opt_str(r, "name_before", &at)?.as_str() {
                    "" | "no" => NameBefore::No,
                    "attached" => NameBefore::Attached,
                    "word" => NameBefore::Word,
                    "person" => NameBefore::Person,
                    other => {
                        return Err(schema(&format!(
                            "{at}: name_before must be \"attached\", \"word\" or \"person\", not {other:?}"
                        )));
                    }
                };
                let window = match r.get("window") {
                    None => 0,
                    Some(v) => v
                        .as_int()
                        .and_then(|n| u32::try_from(n).ok())
                        .ok_or_else(|| schema(&format!("{at}: window must be a non-negative integer")))?,
                };
                let near_after = match r.get("near_after") {
                    None => false,
                    Some(v) => v.as_bool().ok_or_else(|| schema(&format!("{at}: near_after must be true or false")))?,
                };
                let rule = Rule {
                    source: format!("{} 기재요령 {} {}", set.year, page, item),
                    id,
                    category: req_str(r, "category", &at)?,
                    label: req_str(r, "label", &at)?,
                    message: req_str(r, "message", &at)?,
                    item,
                    page,
                    allow_in: strs(r, "allow_in", &at)?,
                    terms,
                    near: strs(r, "near", &at)?,
                    window,
                    near_after,
                    unless: strs(r, "unless", &at)?,
                    after_not: strs(r, "after_not", &at)?,
                    name_before,
                    generic_before: strs(r, "generic_before", &at)?,
                    overrides: strs(r, "overrides", &at)?,
                };
                for (what, list) in [("terms", &rule.terms), ("near", &rule.near), ("unless", &rule.unless)] {
                    for t in list.iter() {
                        match Term::parse(t) {
                            None => return Err(schema(&format!("{at}: {what} has an empty term {t:?}"))),
                            // The near search looks back a fixed distance (check::near_ok).
                            Some(term) if term.chars.len() > MAX_TERM => {
                                return Err(schema(&format!(
                                    "{at}: {what} term {t:?} is longer than {MAX_TERM} characters"
                                )));
                            }
                            Some(_) => {}
                        }
                    }
                }
                set.rules.push(rule);
            }
            // Overrides must name a rule or a category of the file (perhaps one for another level).
            for r in &set.rules {
                for o in &r.overrides {
                    let known = all_ids.contains(o)
                        || list.iter().any(|x| x.get("category").and_then(Value::as_str) == Some(o.as_str()));
                    if !known {
                        return Err(schema(&format!("rule {}: overrides unknown rule or category {o:?}", r.id)));
                    }
                }
            }
        }
        set.compile();
        Ok(set)
    }

    /// Adds terms to a rule, e.g. the school's own name, its short name and its festival to
    /// `school-own`. Terms use the rules-file syntax; empty terms and terms longer than 64
    /// characters are skipped.
    pub fn add_terms(&mut self, rule_id: &str, terms: &[&str]) -> Result<(), RuleError> {
        let rule = self
            .rules
            .iter_mut()
            .find(|r| r.id == rule_id)
            .ok_or_else(|| schema(&format!("no rule {rule_id:?} for {}", self.level)))?;
        for t in terms {
            if Term::parse(t).is_some_and(|term| term.chars.len() <= MAX_TERM) {
                rule.terms.push((*t).to_owned());
            }
        }
        self.compile();
        Ok(())
    }

    /// The limit of an area, if the level has that area.
    pub fn limit(&self, area: &str) -> Option<&Limit> {
        self.limits.iter().find(|l| l.area == area)
    }

    /// Distinct categories, in file order: `(id, label)`.
    pub fn categories(&self) -> Vec<(&str, &str)> {
        let mut out: Vec<(&str, &str)> = Vec::new();
        for r in &self.rules {
            if !out.iter().any(|(c, _)| *c == r.category) {
                out.push((&r.category, &r.label));
            }
        }
        out
    }

    /// Every area id `check_area` knows for this level: the areas of the limits table, then
    /// areas named only in rules' `allow_in` (`award_issuer`, `volunteer_place`, …).
    pub fn areas(&self) -> Vec<&str> {
        let mut out: Vec<&str> = self.limits.iter().map(|l| l.area.as_str()).collect();
        for r in &self.rules {
            for a in &r.allow_in {
                if !out.contains(&a.as_str()) {
                    out.push(a);
                }
            }
        }
        out
    }

    fn compile(&mut self) {
        let mut automaton = Automaton::new();
        let mut uses: Vec<Vec<Use>> = Vec::new();
        for (ri, r) in self.rules.iter().enumerate() {
            for (role, list) in [(Role::Term, &r.terms), (Role::Near, &r.near), (Role::Unless, &r.unless)] {
                for t in list {
                    let Some(term) = Term::parse(t) else { continue };
                    let id = automaton.insert(&term.chars) as usize;
                    if uses.len() <= id {
                        uses.resize_with(id + 1, Vec::new);
                    }
                    let ascii_left = term.chars.first().is_some_and(|c| c.is_ascii_alphabetic());
                    let ascii_right = term.chars.last().is_some_and(|c| c.is_ascii_alphabetic());
                    uses[id].push(Use { rule: ri as u32, role, term, ascii_left, ascii_right });
                }
            }
        }
        automaton.build();
        debug_assert_eq!(automaton.patterns(), uses.len());
        let fold_list = |list: &[String]| -> Vec<Vec<char>> {
            list.iter().filter_map(|s| Term::parse(s)).map(|t| t.chars).collect()
        };
        self.after_not = self.rules.iter().map(|r| fold_list(&r.after_not)).collect();
        self.generic = self.rules.iter().map(|r| fold_list(&r.generic_before)).collect();
        self.overrides = self
            .rules
            .iter()
            .map(|r| {
                (0..self.rules.len() as u32)
                    .filter(|&j| {
                        let o = &self.rules[j as usize];
                        r.overrides.iter().any(|x| *x == o.id || *x == o.category) && o.category != r.category
                    })
                    .collect()
            })
            .collect();
        self.automaton = automaton;
        self.uses = uses;
    }
}

/// The terms of a built-in dictionary: `universities.full` is the array `full` of
/// `rules/universities.toml`.
pub fn dict_terms(name: &str) -> Result<Vec<String>, String> {
    let (file, key) = name.split_once('.').ok_or_else(|| format!("terms_from {name:?} must be <dictionary>.<list>"))?;
    let src = DICTS
        .iter()
        .find(|(n, _)| *n == file)
        .map(|(_, s)| *s)
        .ok_or_else(|| format!("no built-in dictionary {file:?}"))?;
    let doc = toml::parse(src).map_err(|e| format!("dictionary {file}: {e}"))?;
    let list = doc.get(key).ok_or_else(|| format!("dictionary {file} has no list {key:?}"))?;
    list.as_array()
        .ok_or_else(|| format!("dictionary {file}: {key} is not an array"))?
        .iter()
        .map(|v| v.as_str().map(str::to_owned).ok_or_else(|| format!("dictionary {file}: {key} holds a non-string")))
        .collect()
}

fn schema(s: &str) -> RuleError {
    RuleError::Schema(s.to_string())
}

fn check_keys(v: &Value, at: &str, allowed: &[&str]) -> Result<(), RuleError> {
    match v {
        Value::Table(kv) => {
            for (k, _) in kv {
                if !allowed.contains(&k.as_str()) {
                    return Err(schema(&format!("{at}: unknown key {k:?} (known: {})", allowed.join(", "))));
                }
            }
            Ok(())
        }
        _ => Err(schema(&format!("{at}: expected a table"))),
    }
}

fn int(v: &Value, key: &str, at: &str) -> Result<i64, RuleError> {
    v.get(key).and_then(Value::as_int).ok_or_else(|| schema(&format!("{at}: {key} must be an integer")))
}

fn req_str(v: &Value, key: &str, at: &str) -> Result<String, RuleError> {
    match v.get(key) {
        Some(Value::Str(s)) if !s.trim().is_empty() => Ok(s.clone()),
        _ => Err(schema(&format!("{at}: {key} must be a non-empty string"))),
    }
}

fn opt_str(v: &Value, key: &str, at: &str) -> Result<String, RuleError> {
    match v.get(key) {
        None => Ok(String::new()),
        Some(Value::Str(s)) => Ok(s.clone()),
        Some(_) => Err(schema(&format!("{at}: {key} must be a string"))),
    }
}

fn strs(v: &Value, key: &str, at: &str) -> Result<Vec<String>, RuleError> {
    match v.get(key) {
        None => Ok(Vec::new()),
        Some(Value::Array(a)) => a
            .iter()
            .map(|x| x.as_str().map(str::to_owned).ok_or_else(|| schema(&format!("{at}: {key} must hold strings"))))
            .collect(),
        Some(_) => Err(schema(&format!("{at}: {key} must be an array of strings"))),
    }
}

fn levels(v: &Value, at: &str) -> Result<Vec<Level>, RuleError> {
    let names = strs(v, "levels", at)?;
    if names.is_empty() {
        return Err(schema(&format!("{at}: levels must list elementary, middle and/or high")));
    }
    names
        .iter()
        .map(|n| match n.as_str() {
            "elementary" => Ok(Level::Elementary),
            "middle" => Ok(Level::Middle),
            "high" => Ok(Level::High),
            _ => Err(schema(&format!("{at}: unknown level {n:?} (elementary, middle, high)"))),
        })
        .collect()
}

/// The levels of a limit or rule: its own `levels`, else the file's.
fn levels_of(v: &Value, at: &str, file: &[Level]) -> Result<Vec<Level>, RuleError> {
    if v.get("levels").is_none() {
        return Ok(file.to_vec());
    }
    let own = levels(v, at)?;
    if let Some(l) = own.iter().find(|l| !file.contains(l)) {
        return Err(schema(&format!("{at}: level {l} is not one of the file's levels")));
    }
    Ok(own)
}
