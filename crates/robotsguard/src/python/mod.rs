//! CPython `urllib.robotparser`, modelled per release line.
//!
//! `RobotFileParser.read()` + `can_fetch()` + `crawl_delay()` +
//! `request_rate()` + `site_maps()`, for the five behaviours CPython has
//! shipped since 3.12 (each checked against a pinned interpreter, see the
//! README):
//!
//! | model | CPython | matching | notable |
//! |---|---|---|---|
//! | `Py312` | 3.12.x, 3.13.0–3.13.7, 3.14.0 | first rule whose path is a prefix | strict UTF-8 (`read()` raises on other bytes); values and URL `unquote`d then `quote`d; a blank line ends a group; only the first `*` group counts |
//! | `Py3138` | 3.13.8–3.13.13 | first prefix rule | surrogateescape; `%xx` normalised both sides |
//! | `Py3141` | 3.14.1–3.14.4 | first prefix rule | as 3.13.8, and an empty `?` or `#` in the URL is kept |
//! | `Py31315` | 3.13.14+ (3.13.15+ exactly) | longest match, `*` and `$`, Allow wins ties | groups for one agent merge; `/robots.txt` always allowed |
//! | `Py3145` | 3.14.5+ | as 3.13.15 | empty `?`/`#` kept; superscript digits in Crawl-delay still crash `read()` |
//!
//! None of them handles `*` or `$` before 3.13.14: those versions quote `*`
//! to `%2A` and `$` to `%24`, so wildcard rules only match URLs that contain
//! those escapes literally.

pub mod pystr;
pub mod url;

use alloc::vec::Vec;

use pystr::{Errors, PyStr};
use url::UrlFlavor;

/// A CPython release line with its own `urllib.robotparser` behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Version {
    /// 3.12.x (and 3.13.0–3.13.7, 3.14.0, which ship the same robotparser.py).
    Py312,
    /// 3.13.8–3.13.13.
    Py3138,
    /// 3.13.15 and later 3.13 releases (3.13.14 differs only in Crawl-delay
    /// and Request-rate values made of non-decimal digits, which crash it).
    Py31315,
    /// 3.14.1–3.14.4.
    Py3141,
    /// 3.14.5 and later.
    Py3145,
}

impl Version {
    pub const ALL: [Version; 5] = [Version::Py312, Version::Py3138, Version::Py31315, Version::Py3141, Version::Py3145];

    fn first_match(self) -> bool {
        matches!(self, Version::Py312 | Version::Py3138 | Version::Py3141)
    }
    fn keep_empty(self) -> bool {
        matches!(self, Version::Py3141 | Version::Py3145)
    }
    fn url_flavor(self) -> UrlFlavor {
        UrlFlavor { ipvfuture_upper: self == Version::Py31315 }
    }
    fn decimal_only(self) -> bool {
        self == Version::Py31315
    }
}

/// Why `read()` or `can_fetch()` raised.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PyError {
    /// `read()`: the body is not UTF-8 (3.12 line only).
    UnicodeDecodeError,
    /// `read()`: a rule path or a Crawl-delay/Request-rate value made the
    /// parser raise ValueError.
    ReadValueError,
    /// `can_fetch()`: `urlsplit`/`urlparse` rejected the URL.
    UrlValueError,
}

/// How a rule's path is compared.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pattern {
    /// `url.startswith(path)` (all versions without `*`).
    Prefix,
    /// `url == path` (3.13.14+, path ended in `$`).
    Exact,
    /// 3.13.14+: `path.split('*')` matched as a regex, `full` if it ended in `$`.
    Wildcard { parts: Vec<PyStr>, full: bool },
}

/// One Allow/Disallow line as the parser stored it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    /// 1-based line number in `str.splitlines()` numbering.
    pub line: u32,
    /// After the empty-Disallow rule (`Disallow:` alone allows).
    pub allow: bool,
    /// The stored path (quoted or normalized, without a final `$`).
    pub path: PyStr,
    pub pattern: Pattern,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Entry {
    pub useragents: Vec<PyStr>,
    /// Lines of the user-agent lines (parallel to `useragents` until a merge).
    pub agent_lines: Vec<u32>,
    pub rules: Vec<Rule>,
    pub delay: Option<Vec<u8>>,
    pub rate: Option<(Vec<u8>, Vec<u8>)>,
}

/// A body after `read()`.
#[derive(Clone, Debug)]
pub struct Parsed {
    pub version: Version,
    pub error: Option<PyError>,
    /// First-match versions: `self.entries` (no `*` entries) and `default_entry`.
    pub entries: Vec<Entry>,
    pub default_entry: Option<Entry>,
    /// Longest-match versions: `self.groups`, in insertion order.
    pub groups: Vec<(PyStr, Entry)>,
    pub sitemaps: Vec<PyStr>,
}

/// Which part of the file answered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// `read()` or `can_fetch()` raised.
    Error(PyError),
    /// 3.13.14+: `/robots.txt` itself is always allowed.
    RobotsTxt,
    /// No group applies to the agent: allowed.
    NoGroup,
    /// A group applies but none of its rules matched: allowed.
    NoRule,
    /// This rule decided.
    Rule(Rule),
}

/// `can_fetch()` and friends for one agent and URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    /// `None` when Python raised.
    pub allowed: Option<bool>,
    pub reason: Reason,
    /// The URL string the rules were compared with.
    pub url: PyStr,
    /// The user-agent lines of the group that applied.
    pub group_lines: Vec<u32>,
    pub crawl_delay: Option<Vec<u8>>,
    pub request_rate: Option<(Vec<u8>, Vec<u8>)>,
}

const WS_COLON: u32 = b':' as u32;

/// `RobotFileParser.read()` with the body as the HTTP response.
pub fn parse(body: &[u8], version: Version) -> Parsed {
    let mut p = Parsed {
        version,
        error: None,
        entries: Vec::new(),
        default_entry: None,
        groups: Vec::new(),
        sitemaps: Vec::new(),
    };
    let errors = if version == Version::Py312 { Errors::Strict } else { Errors::SurrogateEscape };
    let Some(text) = pystr::decode_utf8(body, errors) else {
        p.error = Some(PyError::UnicodeDecodeError);
        return p;
    };
    if let Err(e) = parse_lines(&mut p, &pystr::splitlines(&text)) {
        p.error = Some(e);
    }
    p
}

fn parse_lines(p: &mut Parsed, lines: &[PyStr]) -> Result<(), PyError> {
    let v = p.version;
    let mut state = 0u8;
    let mut entry = Entry::default();
    for (idx, raw) in lines.iter().enumerate() {
        let lineno = idx as u32 + 1;
        if v.first_match() && raw.is_empty() {
            if state == 1 {
                entry = Entry::default();
                state = 0;
            } else if state == 2 {
                add_entry(p, core::mem::take(&mut entry));
                state = 0;
            }
        }
        let mut line: &[u32] = raw;
        if let Some(i) = pystr::find_char(line, '#') {
            line = &line[..i];
        }
        let line = pystr::strip(line);
        if line.is_empty() {
            continue;
        }
        let Some(colon) = line.iter().position(|&c| c == WS_COLON) else { continue };
        let key = pystr::strip(&line[..colon]);
        let mut value: PyStr = pystr::strip(&line[colon + 1..]).to_vec();
        if v == Version::Py312 {
            value = url::unquote(&value, Errors::Replace);
        }
        if pystr::lower_eq_ascii(key, "user-agent") {
            if state == 2 {
                add_entry(p, core::mem::take(&mut entry));
            }
            entry.useragents.push(value);
            entry.agent_lines.push(lineno);
            state = 1;
        } else if pystr::lower_eq_ascii(key, "disallow") || pystr::lower_eq_ascii(key, "allow") {
            if state != 0 {
                let allow = pystr::lower_eq_ascii(key, "allow");
                if v.first_match() {
                    entry.rules.push(rule_line(v, &value, allow, lineno)?);
                } else if let Ok(r) = rule_line(v, &value, allow, lineno) {
                    entry.rules.push(r);
                }
                state = 2;
            }
        } else if pystr::lower_eq_ascii(key, "crawl-delay") {
            if state != 0 {
                if pystr::is_all_digits(pystr::strip(&value), v.decimal_only()) {
                    entry.delay = Some(pystr::int_of_digits(&value).ok_or(PyError::ReadValueError)?);
                }
                state = 2;
            }
        } else if pystr::lower_eq_ascii(key, "request-rate") {
            if state != 0 {
                let numbers: Vec<&[u32]> = value.split(|&c| c == b'/' as u32).collect();
                if numbers.len() == 2
                    && pystr::is_all_digits(pystr::strip(numbers[0]), v.decimal_only())
                    && pystr::is_all_digits(pystr::strip(numbers[1]), v.decimal_only())
                {
                    let a = pystr::int_of_digits(numbers[0]).ok_or(PyError::ReadValueError)?;
                    let b = pystr::int_of_digits(numbers[1]).ok_or(PyError::ReadValueError)?;
                    entry.rate = Some((a, b));
                }
                state = 2;
            }
        } else if pystr::lower_eq_ascii(key, "sitemap") {
            p.sitemaps.push(value);
        }
    }
    let add = if v.first_match() { state == 2 } else { state != 0 };
    if add {
        add_entry(p, entry);
    }
    Ok(())
}

fn add_entry(p: &mut Parsed, entry: Entry) {
    if p.version.first_match() {
        if entry.useragents.iter().any(|a| a.as_slice() == [b'*' as u32]) {
            if p.default_entry.is_none() {
                p.default_entry = Some(entry);
            }
        } else {
            p.entries.push(entry);
        }
        return;
    }
    for agent in entry.useragents.clone() {
        let key = pystr::lower(&agent);
        match p.groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, e)) => *e = merge_entries(e, &entry),
            None => p.groups.push((key, entry.clone())),
        }
    }
}

/// `merge_entries(e1, e2)`.
fn merge_entries(e1: &Entry, e2: &Entry) -> Entry {
    let mut useragents = Vec::new();
    let mut agent_lines = Vec::new();
    for (k, a) in e1.useragents.iter().enumerate() {
        if e2.useragents.contains(a) {
            useragents.push(a.clone());
            agent_lines.push(e1.agent_lines.get(k).copied().unwrap_or(0));
        }
    }
    let mut rules = e1.rules.clone();
    rules.extend(e2.rules.iter().cloned());
    Entry {
        useragents,
        agent_lines,
        rules,
        delay: if e2.delay.is_none() { e1.delay.clone() } else { e2.delay.clone() },
        rate: if e2.rate.is_none() { e1.rate.clone() } else { e2.rate.clone() },
    }
}

/// `RuleLine(path, allowance)`; Err is the ValueError it raises.
fn rule_line(v: Version, value: &[u32], allow: bool, line: u32) -> Result<Rule, PyError> {
    let allow = allow || value.is_empty();
    match v {
        Version::Py312 => {
            let (sp, params) = url::urlparse(value, v.url_flavor()).map_err(|_| PyError::ReadValueError)?;
            let path =
                url::quote(&url::urlunparse(&sp, &params), b"/", Errors::Strict).ok_or(PyError::ReadValueError)?;
            Ok(Rule { line, allow, path, pattern: Pattern::Prefix })
        }
        Version::Py3138 | Version::Py3141 => {
            Ok(Rule { line, allow, path: url::normalize_path(value), pattern: Pattern::Prefix })
        }
        Version::Py31315 | Version::Py3145 => {
            // re.sub(r'[*]{2,}', '*', path); re.sub(r'[$][$*]+', '$', path)
            let mut a = PyStr::with_capacity(value.len());
            for &c in value {
                if c == b'*' as u32 && a.last() == Some(&(b'*' as u32)) {
                    continue;
                }
                a.push(c);
            }
            let mut b = PyStr::with_capacity(a.len());
            let mut i = 0;
            while i < a.len() {
                b.push(a[i]);
                if a[i] == b'$' as u32 {
                    while i + 1 < a.len() && (a[i + 1] == b'$' as u32 || a[i + 1] == b'*' as u32) {
                        i += 1;
                    }
                }
                i += 1;
            }
            let norm = url::normalize_pattern(&b);
            let full = norm.last() == Some(&(b'$' as u32));
            // path.rstrip('$')
            let mut end = norm.len();
            while end > 0 && norm[end - 1] == b'$' as u32 {
                end -= 1;
            }
            let path: PyStr = norm[..end].to_vec();
            if path.contains(&(b'$' as u32)) {
                return Err(PyError::ReadValueError);
            }
            let pattern = if path.contains(&(b'*' as u32)) {
                Pattern::Wildcard { parts: path.split(|&c| c == b'*' as u32).map(|p| p.to_vec()).collect(), full }
            } else if full {
                Pattern::Exact
            } else {
                Pattern::Prefix
            };
            Ok(Rule { line, allow, path, pattern })
        }
    }
}

fn starts_with(s: &[u32], p: &[u32]) -> bool {
    s.len() >= p.len() && &s[..p.len()] == p
}

/// `RuleLine.applies_to(filename)` for 3.13.14+: 0 when it does not apply,
/// otherwise the matched length plus one.
fn applies_longest(r: &Rule, url: &[u32]) -> usize {
    match &r.pattern {
        Pattern::Prefix => {
            if starts_with(url, &r.path) {
                r.path.len() + 1
            } else {
                0
            }
        }
        Pattern::Exact => {
            if url == r.path.as_slice() {
                r.path.len() + 1
            } else {
                0
            }
        }
        Pattern::Wildcard { parts, full } => {
            // p0 (?>.*?p1) ... (?>.*?p[n-2]) .*p[n-1], anchored at 0.
            let n = parts.len();
            if !starts_with(url, &parts[0]) {
                return 0;
            }
            let mut pos = parts[0].len();
            for p in &parts[1..n - 1] {
                match pystr::find(&url[pos..], p) {
                    Some(k) => pos += k + p.len(),
                    None => return 0,
                }
            }
            let last = &parts[n - 1];
            if *full {
                if url.len() >= pos + last.len() && url.ends_with(last) { url.len() + 1 } else { 0 }
            } else {
                // greedy .* : the rightmost occurrence at or after pos.
                if url.len() < pos + last.len() {
                    return 0;
                }
                let mut j = url.len() - last.len();
                loop {
                    if &url[j..j + last.len()] == last.as_slice() {
                        return j + last.len() + 1;
                    }
                    if j == pos {
                        return 0;
                    }
                    j -= 1;
                }
            }
        }
    }
}

/// `Entry.applies_to(useragent)` (all versions; the `*` short cut only exists
/// before 3.13.14, and later `*` is skipped).
fn applies_to(e: &Entry, ua: &[u32], v: Version) -> bool {
    let name: &[u32] = match pystr::find_char(ua, '/') {
        Some(i) => &ua[..i],
        None => ua,
    };
    let name = pystr::lower(name);
    for a in &e.useragents {
        if a.as_slice() == [b'*' as u32] {
            if v.first_match() {
                return true;
            }
            continue;
        }
        if pystr::contains(&name, &pystr::lower(a)) {
            return true;
        }
    }
    false
}

/// The entry `can_fetch` consults, and where it came from.
fn find_entry<'a>(p: &'a Parsed, ua: &[u32]) -> Option<&'a Entry> {
    if p.version.first_match() {
        return p.entries.iter().find(|e| applies_to(e, ua, p.version)).or(p.default_entry.as_ref());
    }
    let key = pystr::lower(ua);
    if let Some((_, e)) = p.groups.iter().find(|(k, _)| *k == key) {
        return Some(e);
    }
    if let Some((_, e)) = p.groups.iter().find(|(_, e)| applies_to(e, ua, p.version)) {
        return Some(e);
    }
    p.groups.iter().find(|(k, _)| k.as_slice() == [b'*' as u32]).map(|(_, e)| e)
}

/// The URL string `can_fetch` compares with the rules.
pub fn normalize_url(url: &str, v: Version) -> Result<PyStr, PyError> {
    let u = pystr::from_str(url);
    let mut out = if v == Version::Py312 {
        let unq = url::unquote(&u, Errors::Replace);
        let (sp, params) = url::urlparse(&unq, v.url_flavor()).map_err(|_| PyError::UrlValueError)?;
        let bare =
            url::Split { scheme: PyStr::new(), netloc: None, path: sp.path, query: sp.query, fragment: sp.fragment };
        url::quote(&url::urlunparse(&bare, &params), b"/", Errors::Strict).ok_or(PyError::UrlValueError)?
    } else {
        let sp = url::urlsplit(&u, v.url_flavor()).map_err(|_| PyError::UrlValueError)?;
        let joined = url::urlunsplit(&[], &[], &sp.path, sp.query.as_deref(), sp.fragment.as_deref(), v.keep_empty());
        url::normalize_path(&joined)
    };
    if out.is_empty() {
        out.push(b'/' as u32);
    }
    Ok(out)
}

/// `can_fetch(agent, url)`, `crawl_delay(agent)` and `request_rate(agent)`.
pub fn check_parsed(p: &Parsed, agent: &str, url: &str) -> Verdict {
    let mut verdict = Verdict {
        allowed: None,
        reason: Reason::NoGroup,
        url: PyStr::new(),
        group_lines: Vec::new(),
        crawl_delay: None,
        request_rate: None,
    };
    if let Some(e) = p.error {
        verdict.reason = Reason::Error(e);
        return verdict;
    }
    let v = p.version;
    let ua = pystr::from_str(agent);
    let u = match normalize_url(url, v) {
        Ok(u) => u,
        Err(e) => {
            verdict.reason = Reason::Error(e);
            return verdict;
        }
    };
    let entry = find_entry(p, &ua);
    if let Some(e) = entry {
        verdict.crawl_delay = e.delay.clone();
        verdict.request_rate = e.rate.clone();
        verdict.group_lines = e.agent_lines.clone();
    }
    verdict.url = u.clone();
    if !v.first_match() && u == pystr::ascii("/robots.txt") {
        verdict.allowed = Some(true);
        verdict.reason = Reason::RobotsTxt;
        return verdict;
    }
    let Some(e) = entry else {
        verdict.allowed = Some(true);
        return verdict;
    };
    let decided = if v.first_match() {
        // `self.path == "*"` can never hold: quote() turns `*` into `%2A`.
        e.rules.iter().find(|r| starts_with(&u, &r.path))
    } else {
        let mut best = 0usize;
        let mut pick: Option<&Rule> = None;
        for r in &e.rules {
            let m = applies_longest(r, &u);
            if m == 0 {
                continue;
            }
            if m > best {
                best = m;
                pick = Some(r);
            } else if m == best && pick.is_some_and(|x| !x.allow) && r.allow {
                pick = Some(r);
            }
        }
        pick
    };
    match decided {
        Some(r) => {
            verdict.allowed = Some(r.allow);
            verdict.reason = Reason::Rule(r.clone());
        }
        None => {
            verdict.allowed = Some(true);
            verdict.reason = Reason::NoRule;
        }
    }
    verdict
}

/// Parse and check in one step.
pub fn check(body: &[u8], version: Version, agent: &str, url: &str) -> Verdict {
    check_parsed(&parse(body, version), agent, url)
}
