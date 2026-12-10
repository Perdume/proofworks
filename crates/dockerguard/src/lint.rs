//! Scanner-safety lint: places where a Dockerfile means one thing to
//! `docker build` (buildkit) and something else to the parsers that IaC
//! scanners and linters use, plus the effective-user check those scanners are
//! supposed to make, computed on buildkit's own reading of the file.
//!
//! Every finding is derived from [`crate::parse`], so "what buildkit does" is
//! never a guess; "what other parsers do" is the documented behaviour of
//! heredoc-unaware, ASCII-only, line-oriented parsers (see the crate README
//! for the measured cases: Checkov 3.4.14 / `dockerfile-parse`,
//! `docker-file-parser`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gostr;
use crate::model::{self, User};
use crate::parser::{self, Arg, Dockerfile, Node, ParseError, resolve_command};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

/// A lint rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    pub code: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
}

pub const RULES: &[Rule] = &[
    Rule {
        code: "DG001",
        name: "parse-error",
        summary: "buildkit rejects the file; `docker build` fails before running anything",
    },
    Rule {
        code: "DG101",
        name: "heredoc-phantom-instruction",
        summary: "a heredoc body line reads as a Dockerfile instruction to parsers without heredoc support; \
                  buildkit runs it as shell text (a `USER` hidden this way passes Checkov's root-user check)",
    },
    Rule {
        code: "DG102",
        name: "heredoc-fragile",
        summary: "a heredoc form beyond the plain `RUN <<EOF`, which tools with hard-coded heredoc handling \
                  tend to miss: custom or quoted delimiter, `<<-`, several heredocs on one line, COPY/ADD/ONBUILD heredocs",
    },
    Rule {
        code: "DG103",
        name: "homoglyph-instruction",
        summary: "a non-ASCII instruction keyword that buildkit still resolves to an instruction (it lowercases with \
                  Go's Unicode tables); tools that compare keywords byte-wise read the line differently",
    },
    Rule {
        code: "DG104",
        name: "unknown-instruction",
        summary: "buildkit parses the line but `docker build` stops at it with `unknown instruction`",
    },
    Rule {
        code: "DG105",
        name: "heredoc-not-recognized",
        summary: "`<<WORD` looks like a heredoc and a later line closes it, but buildkit does not open a heredoc there; \
                  shell-aware tools hide the lines in between, buildkit runs them as instructions",
    },
    Rule {
        code: "DG106",
        name: "escape-directive",
        summary: "`# escape=`` changes line continuation; parsers that ignore the directive join lines differently",
    },
    Rule {
        code: "DG107",
        name: "late-directive",
        summary: "a parser-directive comment after the directive block: buildkit ignores it, some tools honour it",
    },
    Rule {
        code: "DG108",
        name: "continuation-gap",
        summary: "an empty line inside a continued instruction: buildkit skips it with a warning (it is slated to \
                  become an error), line-oriented tools end the instruction there",
    },
    Rule {
        code: "DG109",
        name: "unicode-space",
        summary: "non-ASCII whitespace in an instruction: buildkit splits words on it in some places and not in others",
    },
    Rule {
        code: "DG110",
        name: "flag-not-ascii",
        summary: "a builder flag with non-ASCII bytes: buildkit re-encodes each byte as a Latin-1 character \
                  (`--chown=\u{e9}` becomes `--chown=\u{c3}\u{a9}`) and splits at bytes 0x85/0xA0",
    },
    Rule {
        code: "DG111",
        name: "heredoc-terminator-cr",
        summary: "a heredoc closed by a terminator line with a trailing CR: buildkit strips it, exact-match tools \
                  never close the heredoc",
    },
    Rule {
        code: "DG112",
        name: "heredoc-terminator-tab",
        summary: "a `<<-` heredoc closed by a tab-indented terminator: tools without `<<-` support never close it",
    },
    Rule {
        code: "DG201",
        name: "runs-as-root",
        summary: "the image `docker build` produces runs as root: no USER in the final stage chain, or USER root/0",
    },
    Rule {
        code: "DG202",
        name: "user-dynamic",
        summary: "the final USER depends on a build argument or variable; its value is decided at build time",
    },
];

pub fn rule(code: &str) -> Option<&'static Rule> {
    RULES.iter().find(|r| r.code == code || r.name == code)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub rule: &'static Rule,
    pub severity: Severity,
    /// 1-based physical line.
    pub line: usize,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct Report {
    pub parsed: Result<Dockerfile, ParseError>,
    pub findings: Vec<Finding>,
}

impl Report {
    pub fn max_severity(&self) -> Option<Severity> {
        self.findings.iter().map(|f| f.severity).max()
    }
}

fn r(code: &str) -> &'static Rule {
    rule(code).expect("known rule")
}

fn lossy(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// A keyword with every non-ASCII character spelled out (`ENTRYPO<U+0130>NT`).
fn show_keyword(b: &[u8]) -> String {
    let mut s = String::new();
    for c in String::from_utf8_lossy(b).chars() {
        if c.is_ascii() && !c.is_ascii_control() {
            s.push(c);
        } else {
            s.push_str(&format!("<U+{:04X}>", c as u32));
        }
    }
    s
}

/// Physical lines exactly as buildkit's scanner splits them (line ending kept).
fn physical_lines(src: &[u8]) -> Vec<&[u8]> {
    src.split_inclusive(|&b| b == b'\n').collect()
}

fn strip_eol(l: &[u8]) -> &[u8] {
    let mut e = l.len();
    while e > 0 && matches!(l[e - 1], b'\r' | b'\n') {
        e -= 1;
    }
    &l[..e]
}

/// What an ASCII, heredoc-unaware, line-oriented parser takes as the
/// instruction keyword of a line (case-insensitive), if any.
fn naive_keyword(line: &[u8]) -> Option<&'static str> {
    let t = strip_eol(line);
    let t = {
        let s = t
            .iter()
            .position(|&b| !matches!(b, b' ' | b'\t'))
            .unwrap_or(t.len());
        &t[s..]
    };
    let end = t
        .iter()
        .position(|&b| matches!(b, b' ' | b'\t'))
        .unwrap_or(t.len());
    let w = &t[..end];
    if w.is_empty() || !gostr_is_ascii(w) {
        return None;
    }
    parser::COMMANDS
        .iter()
        .copied()
        .find(|c| w.eq_ignore_ascii_case(c.as_bytes()))
}

fn gostr_is_ascii(s: &[u8]) -> bool {
    s.iter().all(|&b| b < 0x80)
}

/// Line where the instruction's own text (before any heredoc body) ends.
fn text_end_line(n: &Node) -> usize {
    let used: usize = n
        .heredocs
        .iter()
        .map(|h| h.content.iter().filter(|&&b| b == b'\n').count() + 1)
        .sum();
    n.end_line.saturating_sub(used)
}

fn heredoc_target(n: &Node) -> &Node {
    if resolve_command(&n.value) == Some("onbuild") {
        if let Some(Arg::Sub(c)) = n.args.first() {
            return c;
        }
    }
    n
}

/// Directive-block length: how many leading physical lines buildkit takes as
/// parser directives.
fn directive_block(lines: &[&[u8]]) -> usize {
    let mut k = 0;
    for (i, l) in lines.iter().enumerate() {
        let mut l: &[u8] = l;
        if i == 0 {
            l = l.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(l);
        }
        if directive_key(l).is_none() {
            break;
        }
        k += 1;
    }
    k
}

/// `Some(key)` when the line is a `# key=value` parser directive with a key
/// buildkit knows.
fn directive_key(l: &[u8]) -> Option<&'static str> {
    let t = gostr::trim_left_space(strip_eol(l));
    let t = t.strip_prefix(b"#")?;
    let t = gostr::trim_left_space(t);
    let end = t
        .iter()
        .position(|b| !b.is_ascii_alphanumeric())
        .unwrap_or(t.len());
    if end == 0 || !t[0].is_ascii_alphabetic() {
        return None;
    }
    let key = t[..end].to_ascii_lowercase();
    let rest = &t[end..];
    let rest = &rest[rest
        .iter()
        .position(|b| !matches!(b, b'\t' | b'\x0c' | b'\r' | b' '))
        .unwrap_or(rest.len())..];
    let rest = rest.strip_prefix(b"=")?;
    if rest.is_empty() {
        return None;
    }
    ["syntax", "escape", "check"]
        .into_iter()
        .find(|k| k.as_bytes() == &key[..])
}

/// Directive keys whose late copies buildkit ignores entirely (`# check=` is
/// still read per stage by buildkit's linter, so it is not reported).
fn late_directive_key(l: &[u8]) -> Option<&'static str> {
    directive_key(l).filter(|&k| k != "check")
}

/// `<<WORD` occurrences that a shell (or a regex modelled on one) reads as a
/// heredoc opener: returns the terminator word, quotes removed.
fn shell_heredoc_words(line: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 1 < line.len() {
        if line[i] == b'<'
            && line[i + 1] == b'<'
            && line.get(i + 2) != Some(&b'<')
            && (i == 0 || line[i - 1] != b'<')
        {
            let mut j = i + 2;
            if line.get(j) == Some(&b'-') {
                j += 1;
            }
            while j < line.len() && matches!(line[j], b' ' | b'\t') {
                j += 1;
            }
            let mut w = Vec::new();
            while j < line.len() {
                let c = line[j];
                if c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c == b'.' {
                    w.push(c);
                } else if !matches!(c, b'"' | b'\'' | b'\\') {
                    break;
                }
                j += 1;
            }
            if !w.is_empty() {
                out.push(w);
            }
            i = j.max(i + 2);
        } else {
            i += 1;
        }
    }
    out
}

/// Lints a Dockerfile.
pub fn lint(src: &[u8]) -> Report {
    let parsed = parser::parse(src);
    let mut f: Vec<Finding> = Vec::new();
    let lines = physical_lines(src);
    let df = match &parsed {
        Ok(df) => df,
        Err(e) => {
            f.push(Finding {
                rule: r("DG001"),
                severity: Severity::Error,
                line: e.start_line.max(1),
                message: format!("buildkit: {}", lossy(&e.message)),
            });
            return Report {
                parsed,
                findings: f,
            };
        }
    };

    // Lines that belong to heredoc bodies (and their terminators).
    let mut in_heredoc = alloc::vec![false; lines.len() + 2];
    for n in &df.children {
        let te = text_end_line(n);
        let end = n.end_line.min(lines.len());
        if te < end {
            in_heredoc[te + 1..=end].fill(true);
        }
    }

    // Physical lines by content (EOL stripped), for DG105's "a later line closes it".
    let mut by_content: alloc::collections::BTreeMap<&[u8], Vec<usize>> =
        alloc::collections::BTreeMap::new();
    for (i, l) in lines.iter().enumerate() {
        by_content.entry(strip_eol(l)).or_default().push(i + 1);
    }

    let mut phantom_user_lines: Vec<usize> = Vec::new();
    for (idx, n) in df.children.iter().enumerate() {
        let cmd = resolve_command(&n.value);
        // DG103 / DG104
        match cmd {
            Some(c) if !gostr_is_ascii(&n.value) => f.push(Finding {
                rule: r("DG103"),
                severity: Severity::Error,
                line: n.start_line,
                message: format!(
                    "`{}` is not ASCII, yet buildkit executes it as {}",
                    show_keyword(&n.value),
                    c.to_ascii_uppercase()
                ),
            }),
            None => f.push(Finding {
                rule: r("DG104"),
                severity: Severity::Error,
                line: n.start_line,
                message: format!(
                    "`{}` is not an instruction; `docker build` fails here",
                    show_keyword(&n.value)
                ),
            }),
            _ => {}
        }
        if let Some(Arg::Sub(c)) = n.args.first() {
            if resolve_command(&c.value).is_some() && !gostr_is_ascii(&c.value) {
                f.push(Finding {
                    rule: r("DG103"),
                    severity: Severity::Error,
                    line: n.start_line,
                    message: format!(
                        "ONBUILD trigger keyword `{}` is not ASCII, yet buildkit runs it as {}",
                        show_keyword(&c.value),
                        resolve_command(&c.value).unwrap_or("").to_ascii_uppercase()
                    ),
                });
            }
        }

        // Heredoc rules
        let target = heredoc_target(n);
        let starts = model::heredoc_body_lines(n);
        let tcmd = resolve_command(&target.value).unwrap_or("");
        for (k, h) in n.heredocs.iter().enumerate() {
            let first = starts[k];
            let body: Vec<&[u8]> = h.content.split_inclusive(|&b| b == b'\n').collect();
            for (off, bl) in body.iter().enumerate() {
                if let Some(kw) = naive_keyword(bl) {
                    let sev = match kw {
                        "user" => Severity::Error,
                        "from" | "healthcheck" => Severity::Warning,
                        _ => Severity::Info,
                    };
                    let line = first + off;
                    if kw == "user" {
                        phantom_user_lines.push(line);
                    }
                    f.push(Finding {
                        rule: r("DG101"),
                        severity: sev,
                        line,
                        message: format!(
                            "`{}` is heredoc text of the {} at line {} (shell, not an instruction); parsers without \
                             heredoc support read it as {}",
                            lossy(strip_eol(bl)).trim(),
                            tcmd.to_ascii_uppercase(),
                            n.start_line,
                            kw.to_ascii_uppercase()
                        ),
                    });
                }
            }
            let mut why: Vec<&str> = Vec::new();
            if h.name != b"EOF" {
                why.push("delimiter is not EOF");
            }
            if h.chomp {
                why.push("<<- form");
            }
            if !h.expand {
                why.push("quoted delimiter");
            }
            if n.heredocs.len() > 1 {
                why.push("several heredocs on one line");
            }
            if tcmd != "run" {
                why.push("not a RUN heredoc");
            }
            if !core::ptr::eq(target, n) {
                why.push("inside ONBUILD");
            }
            if !why.is_empty() && !h.content.is_empty() {
                f.push(Finding {
                    rule: r("DG102"),
                    severity: Severity::Info,
                    line: n.start_line,
                    message: format!(
                        "heredoc `{}` ({}) is outside what hard-coded heredoc preprocessors handle",
                        lossy(&h.name),
                        why.join(", ")
                    ),
                });
            }
            // terminator line
            let term = first + body.len();
            if let Some(tl) = lines.get(term.wrapping_sub(1)) {
                let no_nl = tl.strip_suffix(b"\n").unwrap_or(tl);
                if no_nl.ends_with(b"\r") {
                    f.push(Finding {
                        rule: r("DG111"),
                        severity: Severity::Info,
                        line: term,
                        message: format!(
                            "heredoc `{}` closes only after buildkit strips the CR",
                            lossy(&h.name)
                        ),
                    });
                }
                if h.chomp && tl.first() == Some(&b'\t') {
                    f.push(Finding {
                        rule: r("DG112"),
                        severity: Severity::Info,
                        line: term,
                        message: format!(
                            "heredoc `{}` is closed by a tab-indented terminator",
                            lossy(&h.name)
                        ),
                    });
                }
            }
        }

        // DG105: looks like a heredoc, buildkit disagrees, and a later line closes it.
        let te = text_end_line(n);
        let mut words = shell_heredoc_words(&n.original);
        words.sort();
        words.dedup();
        // The heredocs buildkit opened, sorted: comparing every word with
        // every heredoc took the square of the line on one long line of
        // `<<E1 <<E2 ...` (40,000 heredocs, 740 KB, took 2.7 s).
        let mut opened: Vec<&[u8]> = n.heredocs.iter().map(|h| &h.name[..]).collect();
        opened.sort_unstable();
        for w in words {
            if opened.binary_search(&&w[..]).is_ok() {
                continue;
            }
            let close = by_content.get(&w[..]).and_then(|v| {
                let i = v.partition_point(|&l| l <= te);
                v.get(i).copied()
            });
            if let Some(close) = close {
                f.push(Finding {
                    rule: r("DG105"),
                    severity: Severity::Warning,
                    line: n.start_line,
                    message: format!(
                        "`<<{}` is not a heredoc to buildkit; lines {}-{} are instructions to buildkit but heredoc text \
                         to shell-style parsers",
                        lossy(&w),
                        te + 1,
                        close
                    ),
                });
            }
        }

        // DG109 / DG110
        let orig_runes = gostr::runes(&n.original);
        if orig_runes.iter().any(|&c| c >= 0x80 && gostr::is_space(c))
            || n.original.iter().any(|&b| b == 0x85 || b == 0xA0)
        {
            f.push(Finding {
                rule: r("DG109"),
                severity: Severity::Warning,
                line: n.start_line,
                message: String::from("non-ASCII whitespace in the instruction"),
            });
        }
        for fl in &n.flags {
            if !gostr_is_ascii(fl) {
                f.push(Finding {
                    rule: r("DG110"),
                    severity: Severity::Warning,
                    line: n.start_line,
                    message: format!("buildkit reads this flag as `{}`", lossy(fl)),
                });
            }
        }
        let _ = idx;
    }

    // DG108 (empty continuation lines, buildkit's own warning)
    for w in &df.warnings {
        f.push(Finding {
            rule: r("DG108"),
            severity: Severity::Info,
            line: w.line,
            message: String::from("empty line inside a continued instruction"),
        });
    }

    // DG106 / DG107
    let block = directive_block(&lines);
    if df.escape_token == b'`' {
        let continued = df.children.iter().any(|n| text_end_line(n) > n.start_line);
        f.push(Finding {
            rule: r("DG106"),
            severity: if continued {
                Severity::Warning
            } else {
                Severity::Info
            },
            line: 1,
            message: String::from(if continued {
                "escape directive is ` and instructions continue across lines with it"
            } else {
                "escape directive is `"
            }),
        });
    }
    for (i, l) in lines.iter().enumerate().skip(block) {
        if in_heredoc.get(i + 1).copied().unwrap_or(false) {
            continue;
        }
        if let Some(k) = late_directive_key(l) {
            f.push(Finding {
                rule: r("DG107"),
                severity: Severity::Warning,
                line: i + 1,
                message: format!(
                    "`# {k}=` here is a plain comment to buildkit (directives must come first)"
                ),
            });
        }
    }

    // DG201 / DG202
    if let Some(u) = model::final_user(df) {
        if u.is_dynamic() {
            if let User::Set {
                raw: value, index, ..
            } = &u
            {
                f.push(Finding {
                    rule: r("DG202"),
                    severity: Severity::Info,
                    line: df.children[*index].start_line,
                    message: format!("final USER is `{}`", lossy(value)),
                });
            }
        } else if u.is_root() {
            let (line, what) = match &u {
                User::Unset => (
                    df.children
                        .iter()
                        .rev()
                        .find(|n| resolve_command(&n.value) == Some("from"))
                        .map_or(1, |n| n.start_line),
                    String::from("no USER instruction in the final stage"),
                ),
                User::Set { value, raw, index } => {
                    let n = &df.children[*index];
                    let via = if resolve_command(&n.value) == Some("onbuild") {
                        " (an ONBUILD trigger of the parent stage)"
                    } else {
                        ""
                    };
                    let alias = if value != b"root"
                        && value != b"0"
                        && !value.starts_with(b"root:")
                        && !value.starts_with(b"0:")
                    {
                        " - uid 0 spelled so that checks comparing with `root`/`0` miss it"
                    } else {
                        ""
                    };
                    (
                        n.start_line,
                        format!("final USER is `{}`{via}{alias}", lossy(raw)),
                    )
                }
            };
            let mut msg = format!("the image runs as root: {what}");
            if !phantom_user_lines.is_empty() {
                let ls: Vec<String> = phantom_user_lines.iter().map(|l| format!("{l}")).collect();
                msg.push_str(&format!(
                    " (the USER text on line {} is inside a heredoc and does not count)",
                    ls.join(", ")
                ));
            }
            f.push(Finding {
                rule: r("DG201"),
                severity: Severity::Error,
                line,
                message: msg,
            });
        }
    }

    f.sort_by(|a, b| a.line.cmp(&b.line).then(b.severity.cmp(&a.severity)));
    Report {
        parsed,
        findings: f,
    }
}
