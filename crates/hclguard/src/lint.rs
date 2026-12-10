//! Scanner-safety lint: valid Terraform that other HCL parsers read
//! differently or not at all.
//!
//! IaC security scanners parse `.tf` files with their own HCL parsers. When
//! such a parser rejects a file that Terraform accepts, the scanner usually
//! drops the whole file and reports no findings for it, so one valid line
//! can hide every misconfiguration in that file. Each rule here names a
//! construct whose effect was measured against the parser in question
//! (`research/hclguard/`), and, where a value-preserving rewrite exists,
//! carries an autofix. [`fix`] only applies a rewrite when the canonical
//! syntax tree of the result is identical to the original's.

use crate::canon::enc_body;
use crate::lexer::{Token, TokenType as T, lex};
use crate::num::BigFloat;
use crate::parser::{ParseError, parse};
use alloc::string::String;
use alloc::vec::Vec;

/// Rule identifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// HG000: Terraform itself rejects the file.
    Syntax,
    /// HG001: number literal with an exponent (`1e3`).
    ExponentNumber,
    /// HG002: heredoc with an empty body (`<<EOT` directly followed by `EOT`).
    EmptyHeredoc,
    /// HG003: template strip marker (`${~ x ~}`, `%{~ if ~}`).
    StripMarker,
    /// HG100: nesting beyond hclguard's limits; the file was not checked.
    NestingLimit,
}

impl Rule {
    /// Stable identifier, e.g. `HG001`.
    pub fn id(self) -> &'static str {
        match self {
            Rule::Syntax => "HG000",
            Rule::ExponentNumber => "HG001",
            Rule::EmptyHeredoc => "HG002",
            Rule::StripMarker => "HG003",
            Rule::NestingLimit => "HG100",
        }
    }

    /// Short name.
    pub fn name(self) -> &'static str {
        match self {
            Rule::Syntax => "syntax-error",
            Rule::ExponentNumber => "exponent-number",
            Rule::EmptyHeredoc => "empty-heredoc",
            Rule::StripMarker => "template-strip-marker",
            Rule::NestingLimit => "nesting-limit",
        }
    }

    /// Which parsers are affected, and how.
    pub fn impact(self) -> &'static str {
        match self {
            Rule::Syntax => "Terraform (hashicorp/hcl v2) rejects this file",
            Rule::ExponentNumber => {
                "Checkov's HCL parser (bc-python-hcl2 0.4.5) rejects the whole file, so its checks are skipped"
            }
            Rule::EmptyHeredoc => {
                "Checkov's HCL parser (bc-python-hcl2 0.4.5) rejects the whole file, so its checks are skipped; hcl-rs 0.20 reads the following lines as heredoc text"
            }
            Rule::StripMarker => "python-hcl2 8.x rejects the whole file",
            Rule::NestingLimit => {
                "hclguard stops at 128 nested levels or an expression tree 512 levels tall, so it did not check this file (Terraform has no such limit)"
            }
        }
    }
}

/// A value-preserving rewrite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fix {
    /// Byte range to replace.
    pub start: usize,
    /// End of the byte range.
    pub end: usize,
    /// Replacement bytes.
    pub replacement: Vec<u8>,
}

/// One finding.
#[derive(Clone, Debug)]
pub struct Finding {
    /// The rule.
    pub rule: Rule,
    /// Byte offset of the construct.
    pub start: usize,
    /// End byte offset.
    pub end: usize,
    /// 1-based line.
    pub line: usize,
    /// 1-based column (bytes).
    pub column: usize,
    /// Extra detail (for syntax errors: the hashicorp/hcl diagnostic summary).
    pub detail: &'static str,
    /// Suggested rewrite, if any.
    pub fix: Option<Fix>,
}

/// 1-based line and byte column of `off`.
pub fn line_col(src: &[u8], off: usize) -> (usize, usize) {
    let off = off.min(src.len());
    let line = src[..off].iter().filter(|&&b| b == b'\n').count() + 1;
    let col = off
        - src[..off]
            .iter()
            .rposition(|&b| b == b'\n')
            .map_or(0, |p| p + 1)
        + 1;
    (line, col)
}

/// [`line_col`] of offsets that only grow, each counted on from the one
/// before. `lint` reports its findings in source order; counting every one
/// from the start of the input took the square of the input's length on a
/// file with a finding on every line, or many on one long line.
struct Lines<'a> {
    src: &'a [u8],
    /// Offset counted up to.
    at: usize,
    /// 1-based line of `at`.
    line: usize,
    /// Offset of the first byte of that line.
    line_start: usize,
}

impl<'a> Lines<'a> {
    fn new(src: &'a [u8]) -> Self {
        Lines {
            src,
            at: 0,
            line: 1,
            line_start: 0,
        }
    }

    fn line_col(&mut self, off: usize) -> (usize, usize) {
        let off = off.min(self.src.len());
        if off < self.at {
            return line_col(self.src, off);
        }
        for (i, &b) in self.src[self.at..off].iter().enumerate() {
            if b == b'\n' {
                self.line += 1;
                self.line_start = self.at + i + 1;
            }
        }
        self.at = off;
        (self.line, off - self.line_start + 1)
    }
}

fn finding(
    lines: &mut Lines,
    rule: Rule,
    start: usize,
    end: usize,
    detail: &'static str,
    fix: Option<Fix>,
) -> Finding {
    let (line, column) = lines.line_col(start);
    Finding {
        rule,
        start,
        end,
        line,
        column,
        detail,
        fix,
    }
}

/// Longest decimal rewrite offered for an exponent literal.
const MAX_FIX_DIGITS: usize = 64;

fn exponent_fix(tok: &Token, text: &[u8]) -> Option<Fix> {
    let v = BigFloat::parse(text, 512)?;
    let dec = v.text_f_shortest(4096)?;
    if dec.len() > MAX_FIX_DIGITS {
        return None;
    }
    // The decimal must denote exactly the same 512-bit value.
    let back = BigFloat::parse(&dec, 512)?;
    if back.cmp(&v) != core::cmp::Ordering::Equal {
        return None;
    }
    Some(Fix {
        start: tok.start,
        end: tok.end,
        replacement: dec,
    })
}

/// The finding for a file that does not parse: HG000, or HG100 past the
/// nesting limits.
pub fn parse_finding(src: &[u8], e: &ParseError) -> Finding {
    let rule = if e.is_limit() {
        Rule::NestingLimit
    } else {
        Rule::Syntax
    };
    finding(&mut Lines::new(src), rule, e.span.0, e.span.1, e.summary, None)
}

/// Run all rules. A file Terraform rejects yields a single HG000 finding
/// (HG100 if it is beyond hclguard's nesting limits).
pub fn lint(src: &[u8]) -> Vec<Finding> {
    if let Err(e) = parse(src) {
        return alloc::vec![parse_finding(src, &e)];
    }
    let toks = lex(src);
    let mut out = Vec::new();
    let mut lines = Lines::new(src);
    for (i, t) in toks.iter().enumerate() {
        let text = &src[t.start..t.end];
        match t.ty {
            T::NumberLit if text.iter().any(|&b| b == b'e' || b == b'E') => {
                out.push(finding(
                    &mut lines,
                    Rule::ExponentNumber,
                    t.start,
                    t.end,
                    "",
                    exponent_fix(t, text),
                ));
            }
            T::OHeredoc => {
                if let Some(close) = toks.get(i + 1).filter(|n| n.ty == T::CHeredoc) {
                    let fix = Fix {
                        start: t.start,
                        end: close.end,
                        replacement: b"\"\"".to_vec(),
                    };
                    out.push(finding(
                        &mut lines,
                        Rule::EmptyHeredoc,
                        t.start,
                        close.end,
                        "",
                        Some(fix),
                    ));
                }
            }
            T::TemplateInterp | T::TemplateControl if text.ends_with(b"~") => {
                out.push(finding(&mut lines, Rule::StripMarker, t.start, t.end, "", None));
            }
            T::TemplateSeqEnd if text.starts_with(b"~") => {
                out.push(finding(&mut lines, Rule::StripMarker, t.start, t.end, "", None));
            }
            _ => {}
        }
    }
    out
}

/// Canonical tree of a document that parses (same encoding as the oracle).
fn tree(src: &[u8]) -> Option<String> {
    let body = parse(src).ok()?;
    let mut s = String::new();
    enc_body(&mut s, &body).ok()?;
    Some(s)
}

/// Result of [`fix`].
#[derive(Debug)]
pub struct Fixed {
    /// The rewritten source.
    pub source: Vec<u8>,
    /// Fixes applied.
    pub applied: usize,
    /// Findings that remain (no fix, or the fix did not preserve the tree).
    pub remaining: Vec<Finding>,
}

/// Apply every autofix whose result has a syntax tree identical to the
/// original's (literal values included), one fix at a time.
pub fn fix(src: &[u8]) -> Fixed {
    let findings = lint(src);
    let Some(want) = tree(src) else {
        return Fixed {
            source: src.to_vec(),
            applied: 0,
            remaining: findings,
        };
    };
    let mut cur = src.to_vec();
    let mut applied = 0;
    let mut remaining = Vec::new();
    // Apply from the end so earlier offsets stay valid.
    let mut order: Vec<usize> = (0..findings.len()).collect();
    order.sort_by_key(|&i| core::cmp::Reverse(findings[i].start));
    let mut last_start = usize::MAX;
    for i in order {
        let f = &findings[i];
        let Some(fx) = &f.fix else {
            remaining.push(f.clone());
            continue;
        };
        if fx.end > last_start {
            remaining.push(f.clone());
            continue;
        }
        let mut cand = Vec::with_capacity(cur.len());
        cand.extend_from_slice(&cur[..fx.start]);
        cand.extend_from_slice(&fx.replacement);
        cand.extend_from_slice(&cur[fx.end..]);
        if tree(&cand).as_deref() == Some(want.as_str()) {
            cur = cand;
            applied += 1;
            last_start = fx.start;
        } else {
            remaining.push(f.clone());
        }
    }
    remaining.sort_by_key(|f| f.start);
    Fixed {
        source: cur,
        applied,
        remaining,
    }
}
