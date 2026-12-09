//! Rename plans: new names for a folder, steps in a safe order, and the exact undo.
//!
//! [`plan`] guarantees, for the files it is given:
//!
//! - every new name passes the target's error rules ([`crate::check`]);
//! - no two new names are the same file on the target ([`crate::key`]), and none is taken by
//!   a name in [`Rules::existing`]; repeats get `_2`, `_3`, ... in a fixed order (unchanged
//!   files keep their names first, then names in natural order);
//! - [`Plan::steps`], run one after another, never move a file onto a name that is in use,
//!   even on a file system that ignores case and Unicode normalization: chains run from their
//!   free end, cycles (`a→b`, `b→a`) go through a temporary name, and case-only renames go
//!   through one too (unless [`Rules::via_temp`] is off);
//! - [`Plan::undo`] is the exact inverse: its steps are the forward steps reversed and
//!   swapped, so running both leaves every name byte for byte as it was.
//!
//! [`simulate`] runs steps on a model file system and reports the first step that would fail;
//! the gate uses it on 100,000 random names.

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cmp::Ordering;

use crate::ko;
use crate::norm;
use crate::os::{self, Code, Issue, Level, Os};
use crate::roster::{self, Kind, Report};
use crate::rules::{self, Case, DateFrom, DateTime, FileIn, Part, Rule, Rules, SortBy};

/// One rename, from a current name to a new one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// Name before the step.
    pub from: String,
    /// Name after the step.
    pub to: String,
    /// Index of the file in the plan input.
    pub file: usize,
    /// The step moves to or from a temporary name.
    pub temp: bool,
    /// Plain Korean reason.
    pub reason: String,
}

/// The outcome for one file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rename {
    /// Name now.
    pub from: String,
    /// Name after the plan.
    pub to: String,
    /// What changed it (rule labels and fixes), empty if nothing.
    pub reasons: Vec<String>,
}

impl Rename {
    /// Whether the name changes.
    pub fn changed(&self) -> bool {
        self.from != self.to
    }
}

/// A rename plan.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The target the new names are valid for.
    pub target: Os,
    /// One entry per input file, in input order.
    pub files: Vec<Rename>,
    /// Renames in the order to run them.
    pub steps: Vec<Step>,
    /// Everything worth telling: fixes, collisions, roster results, warnings.
    pub issues: Vec<Issue>,
    /// Roster matches, when the rules carry a roster.
    pub roster: Option<Report>,
    /// The equivalence the step order is safe under: [`Os::All`] (case and normalization
    /// ignored), the target's own, or [`Os::Linux`] (exact names) when the given names
    /// themselves only differ in case or normalization.
    pub order_key: Os,
}

/// Placeholder names a template understands without a roster, by meaning: every spelling of
/// one placeholder, and what it fills (for the message when a roster column takes a spelling).
const BUILTIN: &[(&[&str], &str)] = &[
    (&["원래이름", "original"], "원래 이름"),
    (&["현재이름", "current"], "앞 규칙까지 바뀐 이름"),
    (&["번호", "순번", "n", "seq"], "파일 순서 번호"),
    (&["날짜", "date"], "파일 날짜"),
    (&["찍은날짜", "taken"], "찍은 날짜"),
    (&["수정날짜", "modified"], "수정한 날짜"),
    (&["확장자", "ext"], "확장자"),
];

fn builtin(name: &str) -> Option<(&'static [&'static str], &'static str)> {
    BUILTIN.iter().find(|(names, _)| names.contains(&name)).copied()
}

/// Built-in placeholder names that a user variable or a roster column defines too; the
/// variable or column fills them (a class list's `번호` is the attendance number, not the
/// file's place in the folder).
fn shadowed(rules: &Rules) -> BTreeSet<&'static str> {
    let mut out = BTreeSet::new();
    for name in BUILTIN.iter().flat_map(|(names, _)| names.iter().copied()) {
        let column =
            || rules.roster.as_ref().is_some_and(|r| r.people.iter().any(|p| p.fields.iter().any(|(k, _)| k == name)));
        if rules.vars.iter().any(|(k, _)| k == name) || column() {
            out.insert(name);
        }
    }
    out
}
const ROSTER_BUILTIN: &[&str] = &["학번", "id", "이름", "name", "별칭", "alias", "성명", "별명", "번호표"];

/// Splits a template into literal text and placeholder names.
fn template_parts(pattern: &str) -> Result<Vec<(bool, String)>, String> {
    let mut out: Vec<(bool, String)> = Vec::new();
    let mut lit = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                lit.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                lit.push('}');
            }
            '{' => {
                let mut name = String::new();
                let mut closed = false;
                for d in chars.by_ref() {
                    if d == '}' {
                        closed = true;
                        break;
                    }
                    name.push(d);
                }
                if !closed {
                    return Err(format!("'{{{name}'의 닫는 괄호가 없어요"));
                }
                if !lit.is_empty() {
                    out.push((false, core::mem::take(&mut lit)));
                }
                out.push((true, name.trim().to_string()));
            }
            '}' => return Err(String::from("여는 괄호 없는 '}'가 있어요 (글자 그대로 쓰려면 '}}')")),
            c => lit.push(c),
        }
    }
    if !lit.is_empty() {
        out.push((false, lit));
    }
    Ok(out)
}

struct Ctx<'a> {
    files: &'a [FileIn],
    names: Vec<String>,
    rules: &'a Rules,
    ranks: Vec<Option<Vec<usize>>>,
    name_rank: Vec<usize>,
    matches: Option<&'a Report>,
    valid: Vec<bool>,
    /// See [`shadowed`].
    own: BTreeSet<&'static str>,
}

fn date_of(meta: &rules::Meta, from: DateFrom) -> Option<DateTime> {
    match from {
        DateFrom::Taken => meta.taken,
        DateFrom::Modified => meta.modified,
        DateFrom::TakenOrModified => meta.taken.or(meta.modified),
    }
}

fn digits(mut n: u64) -> usize {
    let mut d = 1;
    while n >= 10 {
        n /= 10;
        d += 1;
    }
    d
}

/// Order of files for numbering: `rank[file]` is its position.
fn ranks(names: &[String], files: &[FileIn], sort: SortBy, descending: bool) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..names.len()).collect();
    // Names equal after NFC are told apart by their original bytes, so the order does not
    // depend on the order the files came in.
    let by_name = |a: &usize, b: &usize| {
        rules::natural_cmp(&names[*a], &names[*b]).then_with(|| files[*a].name.cmp(&files[*b].name)).then(a.cmp(b))
    };
    let by_date = |d: &dyn Fn(usize) -> Option<DateTime>, a: &usize, b: &usize| -> Ordering {
        match (d(*a), d(*b)) {
            (Some(x), Some(y)) => x.cmp(&y),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => Ordering::Equal,
        }
        .then_with(|| by_name(a, b))
    };
    match sort {
        SortBy::Name => idx.sort_by(by_name),
        SortBy::Input => {}
        SortBy::Taken => idx.sort_by(|a, b| by_date(&|i| files[i].meta.taken, a, b)),
        SortBy::Modified => idx.sort_by(|a, b| by_date(&|i| files[i].meta.modified, a, b)),
    }
    if descending {
        idx.reverse();
    }
    let mut rank = alloc::vec![0; names.len()];
    for (r, &i) in idx.iter().enumerate() {
        rank[i] = r;
    }
    rank
}

fn set_part(stem: &mut String, ext: &mut String, part: Part, f: impl Fn(&str) -> String) {
    match part {
        Part::Stem => *stem = f(stem),
        Part::Ext => {
            let e = f(ext.strip_prefix('.').unwrap_or(ext));
            *ext = if e.is_empty() { String::new() } else { format!(".{e}") };
        }
        Part::Name => {
            let whole = f(&format!("{stem}{ext}"));
            let (s, e) = os::split_ext(&whole);
            *stem = s.to_string();
            *ext = e.to_string();
        }
    }
}

/// Applies rule `r` (index `ri`) to file `f`. Returns an issue when the rule could not run.
fn apply(ctx: &Ctx, ri: usize, f: usize, stem: &mut String, ext: &mut String) -> Option<Issue> {
    let rule = &ctx.rules.rules[ri];
    let file_issue = |code: Code, message: String| {
        let mut i = Issue::new(code, Level::Warning, message);
        i.file = Some(f);
        Some(i)
    };
    match rule {
        Rule::Replace { find, with, wildcard, ignore_case, first_only, part } => {
            set_part(stem, ext, *part, |s| rules::replace(s, find, with, *wildcard, *ignore_case, *first_only));
        }
        Rule::Insert { text, at } => *stem = rules::place(stem, text, *at, ""),
        Rule::Number { start, step, width, at, sep, .. } => {
            let rank = ctx.ranks[ri].as_ref().map_or(0, |r| r[f]) as u64;
            let value = start.saturating_add(step.saturating_mul(rank));
            let last = start.saturating_add(step.saturating_mul(ctx.files.len().saturating_sub(1) as u64));
            let w = if *width == 0 { digits(last) } else { (*width).min(20) };
            *stem = rules::place(stem, &format!("{value:0w$}"), *at, sep);
        }
        Rule::Date { from, format, at, sep } => match date_of(&ctx.files[f].meta, *from) {
            Some(d) => *stem = rules::place(stem, &d.format(format), *at, sep),
            None => return file_issue(Code::NoDate, String::from("날짜 정보가 없어 날짜를 붙이지 못했어요")),
        },
        Rule::ExtCase(c) => {
            *ext = match c {
                Case::Lower => ext.to_ascii_lowercase(),
                Case::Upper => ext.to_ascii_uppercase(),
            }
        }
        Rule::Spaces { to } => *stem = rules::replace_runs(stem, char::is_whitespace, to),
        Rule::Underscores { to } => *stem = rules::replace_runs(stem, |c| c == '_', to),
        Rule::StripCopy => *stem = rules::strip_copy(stem),
        Rule::Trim { collapse } => *stem = rules::trim(stem, *collapse),
        Rule::Template { pattern } => {
            let parts = template_parts(pattern).unwrap_or_default();
            let person = ctx.matches.and_then(|m| m.matches[f].person);
            let roster = ctx.rules.roster.as_ref();
            let mut out = String::new();
            for (is_ph, text) in parts {
                if !is_ph {
                    out.push_str(&text);
                    continue;
                }
                let n = ctx.files.len() as u64;
                let meta = &ctx.files[f].meta;
                let own = ctx.own.contains(text.as_str());
                let v: String = match text.as_str() {
                    "원래이름" | "original" if !own => os::split_ext(&ctx.names[f]).0.to_string(),
                    "현재이름" | "current" if !own => stem.clone(),
                    "번호" | "순번" | "n" | "seq" if !own => {
                        let w = digits(n.max(1));
                        format!("{:0w$}", ctx.name_rank[f] + 1)
                    }
                    "날짜" | "date" | "찍은날짜" | "taken" | "수정날짜" | "modified" if !own => {
                        let from = match text.as_str() {
                            "날짜" | "date" => DateFrom::TakenOrModified,
                            "찍은날짜" | "taken" => DateFrom::Taken,
                            _ => DateFrom::Modified,
                        };
                        match date_of(meta, from) {
                            Some(d) => d.format("YYYY-MM-DD"),
                            None => {
                                return file_issue(Code::NoDate, String::from("날짜 정보가 없어 틀을 채우지 못했어요"));
                            }
                        }
                    }
                    "확장자" | "ext" if !own => ext.strip_prefix('.').unwrap_or("").to_string(),
                    other => {
                        if let Some((_, v)) = ctx.rules.vars.iter().find(|(k, _)| k == other) {
                            v.clone()
                        } else {
                            match (roster, person) {
                                (Some(r), Some(p)) => r.people[p].get(other).unwrap_or("").to_string(),
                                // No sure roster match: the roster issue explains; leave the name.
                                _ => return None,
                            }
                        }
                    }
                };
                out.push_str(&v);
            }
            *stem = out;
        }
        Rule::Map { pairs } => {
            let orig = &ctx.files[f].name;
            let nfc = &ctx.names[f];
            if let Some((_, new)) = pairs.iter().find(|(old, _)| old == orig || norm::nfc(old) == *nfc) {
                let new = if ctx.rules.nfc { norm::nfc(new) } else { new.clone() };
                let (s, e) = os::split_ext(&new);
                if e.is_empty() && !ext.is_empty() {
                    *stem = new.clone();
                } else {
                    *stem = s.to_string();
                    *ext = e.to_string();
                }
            }
        }
    }
    None
}

/// Checks a rule before use; `Err` is the Korean reason it cannot run.
fn validate(rule: &Rule, rules: &Rules) -> Result<(), String> {
    match rule {
        Rule::Replace { find, .. } if find.is_empty() => Err(String::from("찾을 글자가 비어 있어요")),
        Rule::Template { pattern } => {
            let parts = template_parts(pattern)?;
            for (is_ph, name) in parts {
                if !is_ph {
                    continue;
                }
                let known = builtin(&name).is_some()
                    || rules.vars.iter().any(|(k, _)| *k == name)
                    || rules.roster.as_ref().is_some_and(|r| {
                        ROSTER_BUILTIN.contains(&name.as_str())
                            || r.people.iter().any(|p| p.fields.iter().any(|(k, _)| *k == name))
                    });
                if !known {
                    return Err(if ROSTER_BUILTIN.contains(&name.as_str()) {
                        format!("'{{{name}}}'{} 쓰려면 명단이 필요해요", ko::eul(&name))
                    } else {
                        format!(
                            "'{{{name}}}'{} 무엇인지 몰라요 (명단 열 이름이나 직접 정한 값이어야 해요)",
                            ko::i(&name)
                        )
                    });
                }
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Makes a rename plan for `files` on `target`.
pub fn plan(files: &[FileIn], rules: &Rules, target: Os) -> Plan {
    let n = files.len();
    let mut issues: Vec<Issue> = Vec::new();
    let file_issue = |issues: &mut Vec<Issue>, f: usize, code: Code, level: Level, message: String| {
        let mut i = Issue::new(code, level, message);
        i.file = Some(f);
        issues.push(i);
    };

    // Exact duplicates cannot be in one folder; the later ones are left out of the plan.
    let mut skip = alloc::vec![false; n];
    {
        let mut seen: BTreeSet<&str> = BTreeSet::new();
        for (f, file) in files.iter().enumerate() {
            if !seen.insert(&file.name) {
                skip[f] = true;
                file_issue(
                    &mut issues,
                    f,
                    Code::InputDuplicate,
                    Level::Error,
                    format!("'{}'{} 두 번 들어왔어요; 뒤의 것은 계획에서 뺐어요", file.name, ko::i(&file.name)),
                );
            }
        }
    }
    let file_names: BTreeSet<&str> = files.iter().map(|f| f.name.as_str()).collect();
    let mut existing: Vec<String> = Vec::new();
    for e in &rules.existing {
        if !file_names.contains(e.as_str()) && !existing.contains(e) {
            existing.push(e.clone());
        }
    }

    let names: Vec<String> =
        files.iter().map(|f| if rules.nfc { norm::nfc(&f.name) } else { f.name.clone() }).collect();

    // Rules that cannot run are reported once and skipped.
    let mut valid = alloc::vec![true; rules.rules.len()];
    for (ri, r) in rules.rules.iter().enumerate() {
        if let Err(why) = validate(r, rules) {
            valid[ri] = false;
            issues.push(Issue::new(Code::BadRule, Level::Error, format!("{}번째 규칙({}): {why}", ri + 1, r.label())));
        }
    }
    // A built-in placeholder that a roster column or a variable fills instead is said once.
    let own = shadowed(rules);
    let mut told: BTreeSet<String> = BTreeSet::new();
    for (ri, r) in rules.rules.iter().enumerate() {
        let Rule::Template { pattern } = r else { continue };
        if !valid[ri] {
            continue;
        }
        for (is_ph, name) in template_parts(pattern).unwrap_or_default() {
            if !is_ph || !own.contains(name.as_str()) || !told.insert(name.clone()) {
                continue;
            }
            let what = if rules.vars.iter().any(|(k, _)| *k == name) {
                format!("직접 정한 '{name}' 값")
            } else {
                format!("명단의 '{name}' 열 값")
            };
            let mut message = format!("'{{{name}}}'에는 {what}을 넣었어요");
            if let Some((names, meaning)) = builtin(&name) {
                if let Some(alt) = names.iter().find(|a| !own.contains(**a)) {
                    message.push_str(&format!(". {meaning}{} '{{{alt}}}'{} 쓰세요", ko::eun(meaning), ko::ro(alt)));
                }
            }
            issues.push(Issue::new(Code::Shadowed, Level::Info, message));
        }
    }
    let rank_list: Vec<Option<Vec<usize>>> = rules
        .rules
        .iter()
        .map(|r| match r {
            Rule::Number { sort, descending, .. } => Some(ranks(&names, files, *sort, *descending)),
            _ => None,
        })
        .collect();
    let name_rank = ranks(&names, files, SortBy::Name, false);
    let report = rules.roster.as_ref().map(|r| roster::report(files.iter().map(|f| f.name.as_str()), r));
    let ctx =
        Ctx { files, names: names.clone(), rules, ranks: rank_list, name_rank, matches: report.as_ref(), valid, own };

    // 1. Desired names.
    let mut desired: Vec<String> = Vec::with_capacity(n);
    let mut reasons: Vec<Vec<String>> = alloc::vec![Vec::new(); n];
    for f in 0..n {
        if skip[f] {
            desired.push(files[f].name.clone());
            continue;
        }
        if names[f] != files[f].name {
            reasons[f].push(String::from("맥 한글 합치기"));
        }
        let (s, e) = os::split_ext(&names[f]);
        let (mut stem, mut ext) = (s.to_string(), e.to_string());
        let mut no_date = false;
        for ri in 0..rules.rules.len() {
            if !ctx.valid[ri] {
                continue;
            }
            let before = (stem.clone(), ext.clone());
            if let Some(issue) = apply(&ctx, ri, f, &mut stem, &mut ext) {
                if !(issue.code == Code::NoDate && no_date) {
                    no_date |= issue.code == Code::NoDate;
                    issues.push(issue);
                }
            }
            if (stem.as_str(), ext.as_str()) != (before.0.as_str(), before.1.as_str()) {
                let label = rules.rules[ri].label().to_string();
                if !reasons[f].contains(&label) {
                    reasons[f].push(label);
                }
            }
        }
        if stem.is_empty() {
            file_issue(
                &mut issues,
                f,
                Code::EmptyResult,
                Level::Warning,
                String::from("규칙을 적용하니 이름이 비어 원래 이름을 그대로 두었어요"),
            );
            let (s, e) = os::split_ext(&names[f]);
            stem = s.to_string();
            ext = e.to_string();
            reasons[f].retain(|r| r == "맥 한글 합치기");
        }
        let (valid_name, fixes) = os::make_valid(&stem, &ext, target, rules.replacement);
        for fix in fixes {
            file_issue(&mut issues, f, fix.code, Level::Warning, fix.message);
            let label = format!("{} 규칙 맞추기", target.label());
            if !reasons[f].contains(&label) {
                reasons[f].push(label);
            }
        }
        desired.push(valid_name);
    }

    // 2. Collisions on the target. Unchanged files keep their names first, then natural order.
    let tkey = |s: &str| os::key(s, target);
    let mut prio: Vec<usize> = (0..n).filter(|&f| !skip[f]).collect();
    prio.sort_by(|&a, &b| {
        let ua = desired[a] == files[a].name;
        let ub = desired[b] == files[b].name;
        ub.cmp(&ua).then_with(|| rules::natural_cmp(&files[a].name, &files[b].name)).then(a.cmp(&b))
    });
    let mut claimed: BTreeMap<String, Option<usize>> = BTreeMap::new();
    for e in &existing {
        claimed.entry(tkey(e)).or_insert(None);
    }
    let mut losers: Vec<(usize, Option<usize>)> = Vec::new();
    let mut final_names: Vec<String> = desired.clone();
    for &f in &prio {
        let k = tkey(&desired[f]);
        match claimed.get(&k) {
            None => {
                claimed.insert(k, Some(f));
            }
            Some(owner) => losers.push((f, *owner)),
        }
    }
    let mut next_suffix: BTreeMap<String, usize> = BTreeMap::new();
    for (f, owner) in losers {
        let (s, e) = os::split_ext(&desired[f]);
        let base = tkey(&desired[f]);
        let mut j = *next_suffix.get(&base).unwrap_or(&2);
        let name = loop {
            let (cand, _) = os::make_valid(s, &format!("_{j}{e}"), target, rules.replacement);
            j += 1;
            if let alloc::collections::btree_map::Entry::Vacant(slot) = claimed.entry(tkey(&cand)) {
                slot.insert(Some(f));
                break cand;
            }
        };
        next_suffix.insert(base, j);
        let unchanged = desired[f] == files[f].name;
        let (code, msg) = match owner {
            None => (
                Code::ExistingConflict,
                format!("폴더에 이미 있는 파일과 이름이 같아 '{name}'{} 바꿔요", ko::ro(&name)),
            ),
            Some(o) if unchanged && desired[o] == files[o].name => (
                Code::InputCollision,
                format!(
                    "'{}'{} {}에서 같은 이름이라 '{name}'{} 바꿔요",
                    files[o].name,
                    ko::gwa(&files[o].name),
                    target.label(),
                    ko::ro(&name)
                ),
            ),
            Some(o) => (
                Code::DuplicateName,
                format!(
                    "'{}'{} 새 이름이 겹쳐 '{name}'{} 바꿔요",
                    files[o].name,
                    ko::gwa(&files[o].name),
                    ko::ro(&name)
                ),
            ),
        };
        file_issue(&mut issues, f, code, Level::Warning, msg);
        reasons[f].push(String::from("겹침 피하기"));
        final_names[f] = name;
    }

    // 3. Warnings that remain on the final names (hidden files, path length, ...).
    for f in 0..n {
        if skip[f] {
            continue;
        }
        for mut i in os::check_in(&final_names[f], target, rules.dir.as_deref()) {
            debug_assert!(i.level != Level::Error, "{:?} {:?}", final_names[f], i);
            if i.level == Level::Error {
                continue;
            }
            i.file = Some(f);
            issues.push(i);
        }
    }

    // 4. Roster findings.
    if let (Some(rep), Some(r)) = (report.as_ref(), rules.roster.as_ref()) {
        for (f, m) in rep.matches.iter().enumerate() {
            match m.kind {
                Kind::One => {}
                Kind::Check => file_issue(&mut issues, f, Code::RosterCheck, Level::Warning, m.reason.clone()),
                Kind::None => file_issue(&mut issues, f, Code::RosterNone, Level::Warning, m.reason.clone()),
            }
        }
        for (p, fs) in &rep.duplicates {
            for &f in fs {
                let mut i = Issue::new(
                    Code::RosterDuplicate,
                    Level::Warning,
                    format!("{}의 파일이 {}개예요", r.people[*p].name, fs.len()),
                );
                i.file = Some(f);
                i.person = Some(*p);
                issues.push(i);
            }
        }
        for &p in &rep.missing {
            let person = &r.people[p];
            let mut i = Issue::new(
                Code::RosterMissing,
                Level::Info,
                format!("{} {}의 파일이 없어요", person.id, person.name).trim_start().to_string(),
            );
            i.person = Some(p);
            issues.push(i);
        }
    }
    for r in &rules.rules {
        if let Rule::Map { pairs } = r {
            for (old, _) in pairs {
                let nfc_old = norm::nfc(old);
                if !files.iter().zip(&names).any(|(f, nm)| f.name == *old || *nm == nfc_old) {
                    issues.push(Issue::new(Code::MapUnused, Level::Warning, format!("대응표의 '{old}' 파일이 없어요")));
                }
            }
        }
    }

    // 5. Steps.
    let live: Vec<usize> = (0..n).filter(|&f| !skip[f]).collect();
    let order_key = [Os::All, target, Os::Linux]
        .into_iter()
        .find(|&k| {
            let distinct = |list: Vec<&str>| {
                let mut seen = BTreeSet::new();
                list.into_iter().all(|s| seen.insert(os::key(s, k)))
            };
            distinct(live.iter().map(|&f| files[f].name.as_str()).chain(existing.iter().map(String::as_str)).collect())
                && distinct(
                    live.iter().map(|&f| final_names[f].as_str()).chain(existing.iter().map(String::as_str)).collect(),
                )
        })
        .unwrap_or(Os::Linux);
    let steps = order_steps(files, &final_names, &live, &existing, &reasons, &prio, target, order_key, rules);
    let mut cycle_noted = BTreeSet::new();
    for s in &steps {
        if s.temp && cycle_noted.insert(s.file) {
            let code = if os::key(&files[s.file].name, order_key) == os::key(&final_names[s.file], order_key) {
                Code::ViaTemp
            } else {
                Code::Cycle
            };
            file_issue(&mut issues, s.file, code, Level::Info, s.reason.clone());
        }
    }

    let renames = (0..n)
        .map(|f| Rename {
            from: files[f].name.clone(),
            to: final_names[f].clone(),
            reasons: if final_names[f] == files[f].name { Vec::new() } else { reasons[f].clone() },
        })
        .collect();
    issues.sort_by_key(|i| (i.file.unwrap_or(usize::MAX), i.level, i.person.unwrap_or(usize::MAX)));
    Plan { target, files: renames, steps, issues, roster: report, order_key }
}

/// Orders the renames so that no step lands on a name in use under `order_key`.
#[allow(clippy::too_many_arguments)]
fn order_steps(
    files: &[FileIn],
    final_names: &[String],
    live: &[usize],
    existing: &[String],
    reasons: &[Vec<String>],
    prio: &[usize],
    target: Os,
    order_key: Os,
    rules: &Rules,
) -> Vec<Step> {
    let k = |s: &str| os::key(s, order_key);
    let mut cur: Vec<String> = files.iter().map(|f| f.name.clone()).collect();
    // Keys in use now, and every key any name touches under the order key, the target's key
    // and the coarsest key: temporary names avoid all of them.
    let mut holder: BTreeMap<String, usize> = BTreeMap::new();
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let touch = |taken: &mut BTreeSet<String>, s: &str| {
        for o in [order_key, target, Os::All] {
            taken.insert(format!("{}:{}", o.name(), os::key(s, o)));
        }
    };
    const OUTSIDE: usize = usize::MAX;
    for e in existing {
        holder.insert(k(e), OUTSIDE);
        touch(&mut taken, e);
    }
    for &f in live {
        holder.insert(k(&cur[f]), f);
        touch(&mut taken, &cur[f]);
        touch(&mut taken, &final_names[f]);
    }
    let reason_of = |f: usize| -> String {
        if reasons[f].is_empty() { String::from("이름 바꾸기") } else { reasons[f].join(", ") }
    };
    let mut temp_no = 0usize;
    let mut temp_name = |f: usize, taken: &mut BTreeSet<String>| -> String {
        loop {
            temp_no += 1;
            let (s, e) = os::split_ext(&files[f].name);
            let (cand, _) = os::make_valid(&format!("fname-tmp-{temp_no}_{s}"), e, target, rules.replacement);
            let free = [order_key, target, Os::All]
                .iter()
                .all(|&o| !taken.contains(&format!("{}:{}", o.name(), os::key(&cand, o))));
            if free && os::is_valid(&cand, target) {
                touch(taken, &cand);
                return cand;
            }
        }
    };

    let mut steps: Vec<Step> = Vec::new();
    // Changed files in priority order.
    let rank: BTreeMap<usize, usize> = prio.iter().enumerate().map(|(r, &f)| (f, r)).collect();
    let mut pending: BTreeSet<(usize, usize)> = BTreeSet::new(); // (priority, file)
    for &f in live {
        if final_names[f] != cur[f] {
            pending.insert((rank[&f], f));
        }
    }
    // Same-key renames (case or normalization only) first step aside to a temporary name.
    if rules.via_temp {
        for &(_, f) in pending.iter() {
            if k(&cur[f]) == k(&final_names[f]) {
                let tmp = temp_name(f, &mut taken);
                steps.push(Step {
                    from: cur[f].clone(),
                    to: tmp.clone(),
                    file: f,
                    temp: true,
                    reason: String::from("대소문자나 한글 조합만 바뀌어 잠시 임시 이름을 거쳐요"),
                });
                holder.remove(&k(&cur[f]));
                holder.insert(k(&tmp), f);
                cur[f] = tmp;
            }
        }
    }
    let mut waiting: BTreeMap<String, usize> = BTreeMap::new();
    for &(_, f) in &pending {
        waiting.insert(k(&final_names[f]), f);
    }
    let mut ready: BTreeSet<(usize, usize)> = pending
        .iter()
        .copied()
        .filter(|&(_, f)| match holder.get(&k(&final_names[f])) {
            None => true,
            Some(&h) => h == f,
        })
        .collect();
    // Each file moves at most three times; anything more is a bug, not a reason to spin.
    let budget = 3 * live.len() + 8;
    while !pending.is_empty() && steps.len() <= budget {
        let (r, f) = match ready.iter().next().copied() {
            Some(x) => x,
            None => {
                // Only cycles are left: move the first one aside.
                let (r, f) = *pending.iter().next().expect("pending is not empty");
                let tmp = temp_name(f, &mut taken);
                let old = k(&cur[f]);
                steps.push(Step {
                    from: cur[f].clone(),
                    to: tmp.clone(),
                    file: f,
                    temp: true,
                    reason: String::from("이름이 서로 맞물려(a→b, b→a) 잠시 임시 이름을 거쳐요"),
                });
                holder.remove(&old);
                holder.insert(k(&tmp), f);
                cur[f] = tmp;
                if let Some(&w) = waiting.get(&old) {
                    ready.insert((rank[&w], w));
                }
                let _ = r;
                continue;
            }
        };
        ready.remove(&(r, f));
        pending.remove(&(r, f));
        let old = k(&cur[f]);
        let was_temp = cur[f] != files[f].name;
        steps.push(Step {
            from: cur[f].clone(),
            to: final_names[f].clone(),
            file: f,
            temp: was_temp,
            reason: reason_of(f),
        });
        holder.remove(&old);
        holder.insert(k(&final_names[f]), f);
        waiting.remove(&k(&final_names[f]));
        cur[f] = final_names[f].clone();
        if let Some(&w) = waiting.get(&old) {
            if w != f && pending.contains(&(rank[&w], w)) {
                ready.insert((rank[&w], w));
            }
        }
    }
    debug_assert!(pending.is_empty(), "step ordering did not finish");
    steps
}

/// Why a step list cannot run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimError {
    /// Index of the step that fails.
    pub step: usize,
    /// What is wrong.
    pub message: String,
}

/// Runs `steps` on a model folder holding `names` plus `existing`, where two names are the
/// same file when [`crate::key`] for `fs` says so. Returns the folder's names afterwards
/// (`names` order, each file followed through its steps), or the first step that would fail:
/// a source that is not there, or a target name that another file holds. A rename to an
/// equivalent name (`a.JPG` → `a.jpg` where case is ignored) renames the file in place, as
/// NTFS and APFS do.
pub fn simulate(names: &[String], existing: &[String], steps: &[Step], fs: Os) -> Result<Vec<String>, SimError> {
    let k = |s: &str| os::key(s, fs);
    let mut by_key: BTreeMap<String, (String, Option<usize>)> = BTreeMap::new();
    for e in existing {
        by_key.insert(k(e), (e.clone(), None));
    }
    for (i, nm) in names.iter().enumerate() {
        if by_key.insert(k(nm), (nm.clone(), Some(i))).is_some() {
            return Err(SimError { step: 0, message: format!("'{nm}' cannot share a folder with another given name") });
        }
    }
    for (si, s) in steps.iter().enumerate() {
        let from_k = k(&s.from);
        let slot = match by_key.get(&from_k) {
            Some((nm, Some(slot))) if *nm == s.from => *slot,
            _ => return Err(SimError { step: si, message: format!("'{}' is not in the folder", s.from) }),
        };
        let to_k = k(&s.to);
        if to_k != from_k && by_key.contains_key(&to_k) {
            return Err(SimError { step: si, message: format!("'{}' is already taken", s.to) });
        }
        by_key.remove(&from_k);
        by_key.insert(to_k, (s.to.clone(), Some(slot)));
    }
    let mut out = alloc::vec![String::new(); names.len()];
    for (nm, slot) in by_key.into_values() {
        if let Some(i) = slot {
            out[i] = nm;
        }
    }
    Ok(out)
}

impl Plan {
    /// The plan that puts every name back: the steps reversed, each one swapped.
    pub fn undo(&self) -> Plan {
        Plan {
            target: self.target,
            files: self
                .files
                .iter()
                .map(|r| Rename {
                    from: r.to.clone(),
                    to: r.from.clone(),
                    reasons: if r.changed() { alloc::vec![String::from("되돌리기")] } else { Vec::new() },
                })
                .collect(),
            steps: self
                .steps
                .iter()
                .rev()
                .map(|s| Step {
                    from: s.to.clone(),
                    to: s.from.clone(),
                    file: s.file,
                    temp: s.temp,
                    reason: String::from("되돌리기"),
                })
                .collect(),
            issues: Vec::new(),
            roster: None,
            order_key: self.order_key,
        }
    }

    /// Number of files whose name changes.
    pub fn changed(&self) -> usize {
        self.files.iter().filter(|r| r.changed()).count()
    }

    /// Whether any issue is an error.
    pub fn has_errors(&self) -> bool {
        self.issues.iter().any(|i| i.level == Level::Error)
    }

    /// The steps as CSV for Excel (UTF-8 with a byte order mark, CRLF): `순서,지금 이름,바꿀
    /// 이름,이유`. [`Plan::from_csv`] reads it back, so a saved list can be undone later.
    pub fn to_csv(&self) -> String {
        let mut out = String::from("\u{FEFF}순서,지금 이름,바꿀 이름,이유\r\n");
        for (i, s) in self.steps.iter().enumerate() {
            out.push_str(&format!("{},{},{},{}\r\n", i + 1, csv_cell(&s.from), csv_cell(&s.to), csv_cell(&s.reason)));
        }
        out
    }

    /// Reads [`Plan::to_csv`] output (rows in step order; a header row is skipped). The
    /// result has the steps, one [`Rename`] per file followed through them, and no issues.
    pub fn from_csv(text: &str, target: Os) -> Result<Plan, String> {
        let rows = roster::parse_table(text);
        let mut steps: Vec<Step> = Vec::new();
        let mut files: Vec<Rename> = Vec::new();
        let mut at: BTreeMap<String, usize> = BTreeMap::new();
        for (i, r) in rows.iter().enumerate() {
            if r.len() < 3 {
                return Err(format!("{}번째 줄에 칸이 모자라요", i + 1));
            }
            if i == 0 && r[0].trim().parse::<u64>().is_err() {
                continue;
            }
            let (from, to) = (r[1].clone(), r[2].clone());
            let file = match at.remove(&from) {
                Some(f) => f,
                None => {
                    files.push(Rename { from: from.clone(), to: from.clone(), reasons: Vec::new() });
                    files.len() - 1
                }
            };
            let temp = to.starts_with("fname-tmp-") || from.starts_with("fname-tmp-");
            files[file].to = to.clone();
            at.insert(to.clone(), file);
            steps.push(Step { from, to, file, temp, reason: r.get(3).cloned().unwrap_or_default() });
        }
        Ok(Plan { target, files, steps, issues: Vec::new(), roster: None, order_key: Os::Linux })
    }
}

fn csv_cell(s: &str) -> String {
    if s.contains([',', '"', '\n', '\r']) || s.starts_with([' ', '=', '+', '-', '@']) {
        let quoted = s.replace('"', "\"\"");
        format!("\"{quoted}\"")
    } else {
        s.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn names(list: &[&str]) -> Vec<FileIn> {
        list.iter().map(|n| FileIn::new(n)).collect()
    }

    fn run(p: &Plan, input: &[FileIn]) -> Vec<String> {
        let orig: Vec<String> = input.iter().map(|f| f.name.clone()).collect();
        let out = simulate(&orig, &[], &p.steps, p.order_key).unwrap();
        let back = simulate(&out, &[], &p.undo().steps, p.order_key).unwrap();
        assert_eq!(back, orig);
        out
    }

    #[test]
    fn swap_cycle() {
        let files = names(&["a.txt", "b.txt"]);
        let rules = Rules::new(vec![Rule::Map {
            pairs: vec![(String::from("a.txt"), String::from("b.txt")), (String::from("b.txt"), String::from("a.txt"))],
        }]);
        let p = plan(&files, &rules, Os::Windows);
        assert_eq!(p.steps.len(), 3);
        assert_eq!(run(&p, &files), ["b.txt", "a.txt"]);
    }

    #[test]
    fn case_only() {
        let files = names(&["Photo.JPG"]);
        let p = plan(&files, &Rules::new(vec![Rule::ExtCase(Case::Lower)]), Os::Windows);
        assert_eq!(p.steps.len(), 2);
        assert_eq!(run(&p, &files), ["Photo.jpg"]);
    }

    #[test]
    fn duplicates_get_numbers() {
        let files = names(&["보고서 (1).hwp", "보고서.hwp", "보고서 - 복사본.hwp", "보고서_2.hwp"]);
        let p = plan(&files, &Rules::new(vec![Rule::StripCopy]), Os::Windows);
        let out = run(&p, &files);
        assert_eq!(out, ["보고서_3.hwp", "보고서.hwp", "보고서_4.hwp", "보고서_2.hwp"]);
    }

    #[test]
    fn csv_round_trip() {
        let files = names(&["a.txt", "b,c.txt"]);
        let rules = Rules::new(vec![Rule::Insert { text: String::from("x"), at: rules::At::Prefix }]);
        let p = plan(&files, &rules, Os::Linux);
        let q = Plan::from_csv(&p.to_csv(), Os::Linux).unwrap();
        assert_eq!(
            q.steps.iter().map(|s| (&s.from, &s.to)).collect::<Vec<_>>(),
            p.steps.iter().map(|s| (&s.from, &s.to)).collect::<Vec<_>>()
        );
    }
}
