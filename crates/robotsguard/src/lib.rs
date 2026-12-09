//! robots.txt answered the way real crawlers answer it.
//!
//! - [`google`]: Google's parser and matcher
//!   ([google/robotstxt](https://github.com/google/robotstxt), the RFC 9309
//!   reference) ported byte for byte: longest match, Allow wins ties, `*` and
//!   `$`, group merging, the typos and missing colons Google accepts.
//! - [`python`]: CPython's `urllib.robotparser` in the five behaviours it has
//!   shipped since 3.12 (first match before 3.13.14, longest match after; each
//!   checked against a pinned interpreter).
//! - [`lint`]: lines that these readers treat differently, in plain words.
//!
//! [`check`] answers one question for one dialect; [`check_all`] answers it
//! for all of them so disagreements show.
//!
//! ```
//! use robotsguard::{check_all, Options};
//! let robots = b"User-agent: *\nDisallow: /private/\nAllow: /*.html\n";
//! let answers = check_all(robots, "Googlebot", "https://example.com/private/a.html", &Options::default());
//! let google = &answers[0];
//! assert_eq!(google.allowed, Some(false)); // Disallow: /private/ is longer
//! let py313 = answers.iter().find(|a| a.dialect.name() == "python3.13.15").unwrap();
//! assert_eq!(py313.allowed, Some(true)); // CPython ranks /*.html by the URL length it matched
//! ```

#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;

pub mod google;
pub mod lint;
#[rustfmt::skip]
mod pytables;
pub mod python;

use alloc::string::String;
use alloc::vec::Vec;

use python::Version;

/// A robots.txt reader whose answers robotsguard reproduces.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Dialect {
    /// google/robotstxt (Googlebot).
    Google,
    /// CPython `urllib.robotparser`, one release line.
    Python(Version),
}

impl Dialect {
    /// Every dialect, Google first, then Python oldest to newest.
    pub const ALL: [Dialect; 6] = [
        Dialect::Google,
        Dialect::Python(Version::Py312),
        Dialect::Python(Version::Py3138),
        Dialect::Python(Version::Py3141),
        Dialect::Python(Version::Py31315),
        Dialect::Python(Version::Py3145),
    ];

    /// Short name used by the CLI and JSON output.
    pub fn name(self) -> &'static str {
        match self {
            Dialect::Google => "google",
            Dialect::Python(Version::Py312) => "python3.12",
            Dialect::Python(Version::Py3138) => "python3.13.8",
            Dialect::Python(Version::Py3141) => "python3.14.1",
            Dialect::Python(Version::Py31315) => "python3.13.15",
            Dialect::Python(Version::Py3145) => "python3.14.5",
        }
    }

    /// Which releases behave like this.
    pub fn covers(self) -> &'static str {
        match self {
            Dialect::Google => "google/robotstxt (Googlebot), the RFC 9309 reference parser",
            Dialect::Python(Version::Py312) => {
                "CPython 3.12.x, 3.13.0-3.13.7, 3.14.0: first matching rule, no wildcards"
            }
            Dialect::Python(Version::Py3138) => "CPython 3.13.8-3.13.13: first matching rule, no wildcards",
            Dialect::Python(Version::Py3141) => "CPython 3.14.1-3.14.4: first matching rule, no wildcards",
            Dialect::Python(Version::Py31315) => "CPython 3.13.14 and later 3.13: longest match, * and $",
            Dialect::Python(Version::Py3145) => "CPython 3.14.5 and later: longest match, * and $",
        }
    }

    /// Look a dialect up by [`Dialect::name`]; `python` alone means the newest
    /// 3.13 behaviour and `python-legacy` the 3.12 one.
    pub fn from_name(s: &str) -> Option<Dialect> {
        match s {
            "python" => return Some(Dialect::Python(Version::Py31315)),
            "python-legacy" => return Some(Dialect::Python(Version::Py312)),
            _ => {}
        }
        Dialect::ALL.into_iter().find(|d| d.name() == s)
    }
}

/// Settings that are not part of a parser's code.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Google dialect: read only the first 500 KiB, as Googlebot does
    /// (`google::GOOGLEBOT_MAX_BYTES`). The library itself reads everything.
    pub googlebot_size_limit: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options { googlebot_size_limit: true }
    }
}

/// What decided an answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// A rule matched and decided (see [`Answer::rule`]).
    Rule,
    /// A group applies to the agent but none of its rules matched.
    NoMatchingRule,
    /// Google: a group names this crawler, so `*` groups are ignored, and no
    /// rule in the named groups matched.
    NamedGroupWithoutMatch,
    /// No group applies to the agent.
    NoGroup,
    /// CPython 3.13.14+: `/robots.txt` itself is always allowed.
    RobotsTxt,
    /// The reader raised an error instead of answering.
    Error(&'static str),
}

/// The rule that decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleRef {
    /// 1-based line in that reader's own line numbering.
    pub line: u32,
    pub allow: bool,
    /// The pattern as the reader compared it (escaped or normalized).
    pub pattern: String,
}

/// One reader's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub dialect: Dialect,
    /// `None` when the reader raised an error.
    pub allowed: Option<bool>,
    pub why: Why,
    pub rule: Option<RuleRef>,
    /// User-agent lines of the group(s) that applied.
    pub group_lines: Vec<u32>,
    /// The URL path the rules were compared with.
    pub compared: String,
    /// Google: the body was longer than 500 KiB and was cut.
    pub truncated: bool,
    /// Python: `crawl_delay()` and `request_rate()` for this agent.
    pub crawl_delay: Option<String>,
    pub request_rate: Option<String>,
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// One dialect's answer to "may `agent` fetch `url`?".
pub fn check(body: &[u8], agent: &str, url: &str, dialect: Dialect, opts: &Options) -> Answer {
    match dialect {
        Dialect::Google => check_google(body, agent, url, opts),
        Dialect::Python(v) => answer_python(&python::parse(body, v), agent, url),
    }
}

/// Every dialect's answer, in [`Dialect::ALL`] order.
pub fn check_all(body: &[u8], agent: &str, url: &str, opts: &Options) -> Vec<Answer> {
    Dialect::ALL.iter().map(|&d| check(body, agent, url, d, opts)).collect()
}

/// Google's answer from already parsed lines (see [`google::parse`]).
pub fn check_google(body: &[u8], agent: &str, url: &str, opts: &Options) -> Answer {
    let truncated = opts.googlebot_size_limit && body.len() > google::GOOGLEBOT_MAX_BYTES;
    let body = if truncated { &body[..google::GOOGLEBOT_MAX_BYTES] } else { body };
    let lines = google::parse(body);
    answer_google(&lines, agent, url, truncated)
}

/// Google's answer for a body parsed once with [`google::parse`].
pub fn answer_google(lines: &[google::Line], agent: &str, url: &str, truncated: bool) -> Answer {
    let v = google::check_lines(lines, &[agent.as_bytes()], url.as_bytes());
    // Which user-agent lines selected the rules: the named ones if any group
    // names the crawler, else the `*` ones.
    let mut named = Vec::new();
    let mut star = Vec::new();
    for l in lines {
        if let Some(d) = &l.directive {
            if d.key == google::Key::UserAgent {
                let val = &d.value;
                if !val.is_empty() && val[0] == b'*' && (val.len() == 1 || matches!(val[1], b' ' | b'\t' | 0x0A..=0x0D))
                {
                    star.push(l.number);
                } else if google::extract_user_agent(val).eq_ignore_ascii_case(agent.as_bytes()) {
                    named.push(l.number);
                }
            }
        }
    }
    let group_lines = if v.ever_seen_specific_agent { named } else { star };
    let (why, rule) = match &v.decided_by {
        Some((allow, m)) => (Why::Rule, Some(RuleRef { line: m.line, allow: *allow, pattern: lossy(&m.pattern) })),
        None if v.ever_seen_specific_agent => (Why::NamedGroupWithoutMatch, None),
        None if !group_lines.is_empty() => (Why::NoMatchingRule, None),
        None => (Why::NoGroup, None),
    };
    Answer {
        dialect: Dialect::Google,
        allowed: Some(v.allowed),
        why,
        rule,
        group_lines,
        compared: lossy(&v.path),
        truncated,
        crawl_delay: None,
        request_rate: None,
    }
}

/// A Python dialect's answer for a body parsed once with [`python::parse`].
pub fn answer_python(p: &python::Parsed, agent: &str, url: &str) -> Answer {
    let v = python::check_parsed(p, agent, url);
    let (why, rule) = match &v.reason {
        python::Reason::Error(e) => (
            Why::Error(match e {
                python::PyError::UnicodeDecodeError => "read() raises UnicodeDecodeError: the file is not UTF-8",
                python::PyError::ReadValueError => "read() raises ValueError while parsing the file",
                python::PyError::UrlValueError => "can_fetch() raises ValueError: urllib.parse rejects the URL",
            }),
            None,
        ),
        python::Reason::RobotsTxt => (Why::RobotsTxt, None),
        python::Reason::NoGroup => (Why::NoGroup, None),
        python::Reason::NoRule => (Why::NoMatchingRule, None),
        python::Reason::Rule(r) => {
            let mut pattern = lossy(&python::pystr::to_bytes(&r.path));
            match &r.pattern {
                python::Pattern::Exact => pattern.push('$'),
                python::Pattern::Wildcard { full: true, .. } => pattern.push('$'),
                _ => {}
            }
            (Why::Rule, Some(RuleRef { line: r.line, allow: r.allow, pattern }))
        }
    };
    let num = |d: &Vec<u8>| lossy(d);
    Answer {
        dialect: Dialect::Python(p.version),
        allowed: v.allowed,
        why,
        rule,
        group_lines: v.group_lines.clone(),
        compared: lossy(&python::pystr::to_bytes(&v.url)),
        truncated: false,
        crawl_delay: v.crawl_delay.as_ref().map(num),
        request_rate: v.request_rate.as_ref().map(|(a, b)| {
            let mut s = num(a);
            s.push('/');
            s.push_str(&num(b));
            s
        }),
    }
}

/// The text of line `n` (1-based) in a dialect's own line numbering, for
/// showing which line decided. Invalid UTF-8 is shown with U+FFFD.
pub fn line_text(body: &[u8], dialect: Dialect, n: u32) -> Option<String> {
    if n == 0 {
        return None;
    }
    match dialect {
        Dialect::Google => {
            // Same splitting as google::parse: CR, LF, CR LF.
            let mut k = 1u32;
            let mut start = 0usize;
            let mut i = 0usize;
            while i <= body.len() {
                let end = i == body.len();
                if end || body[i] == b'\n' || body[i] == b'\r' {
                    if k == n {
                        let s = &body[start..i];
                        let s = s.strip_prefix(b"\xEF\xBB\xBF".as_slice()).unwrap_or(s);
                        return Some(lossy(s));
                    }
                    if end {
                        return None;
                    }
                    if body[i] == b'\r' && body.get(i + 1) == Some(&b'\n') {
                        i += 1;
                    }
                    k += 1;
                    start = i + 1;
                }
                i += 1;
            }
            None
        }
        Dialect::Python(_) => {
            let s = python::pystr::decode_utf8(body, python::pystr::Errors::Replace)?;
            let lines = python::pystr::splitlines(&s);
            lines.get(n as usize - 1).map(|l| lossy(&python::pystr::to_bytes(l)))
        }
    }
}
