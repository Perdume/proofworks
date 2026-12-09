//! The conformance suite in conformance/: cases.jsonl (every case with the grammar's verdict
//! and each loader's reading) and COMPLIANCE.md (the tables). `cargo run --example
//! conformance` writes both; tests/conformance.rs checks that they are up to date, and
//! `make verify-full` runs the real loaders on every case.

use std::collections::BTreeMap;
use std::fmt::Write;

use super::corpus;
use dotenv_canon::{Dialect, Loaded, Loader, Rule, parse};

pub struct Case {
    pub id: String,
    pub input: String,
    /// For hand-written cases: must the grammar accept it?
    pub accept: Option<bool>,
}

fn case(id: &str, input: &str, accept: bool) -> Case {
    Case { id: id.to_string(), input: input.to_string(), accept: Some(accept) }
}

/// Hand-written cases: every construct of the grammar, and known splits.
fn curated() -> Vec<Case> {
    let accepted: &[(&str, &str)] = &[
        ("empty-file", ""),
        ("comments-and-blank-lines", "# comment\n\n#\n"),
        ("bare", "A=1\n"),
        ("no-final-line-break", "A=1"),
        ("empty-value", "A=\n"),
        ("key-characters", "_a.B_9=x\n"),
        ("key-named-export", "export=1\n"),
        ("export-prefix", "export A=1\n"),
        ("spaces-around-equals", "A = 1\n"),
        ("spaces-before-value", "A=  1\n"),
        ("bare-with-equals", "A=a=b==\n"),
        ("bare-url", "A=https://u:p@h.example:9/p?q=1&r=%20;k~^|+-!*()[]{}<>,\n"),
        ("bare-backtick-inside", "A=a`b\n"),
        ("bare-non-ascii", "A=é中😀\n"),
        ("bare-leading-dot", "A=.x\n"),
        ("single-quoted-spaces", "A='a b  c'\n"),
        ("single-quoted-specials", "A='#$\"`!'\n"),
        ("single-quoted-unclosed-brace", "A='${A'\n"),
        ("single-quoted-dollar-name", "A='$A $'\n"),
        ("single-quoted-backslash", "A='a\\b'\n"),
        ("single-quoted-multi-line", "A='line1\nline2'\n"),
        ("single-quoted-unicode-spaces", "A='a\u{a0}b\u{2028}c\u{3000}'\n"),
        ("single-quoted-tab", "A='a\tb'\n"),
        ("double-quoted", "A=\"a b\"\n"),
        ("double-quoted-newline-escape", "A=\"a\\nb\"\n"),
        ("double-quoted-multi-line", "A=\"a\nb\"\n"),
        ("double-quoted-apostrophe", "A=\"it's\"\n"),
        ("empty-quoted", "A=''\nB=\"\"\n"),
        ("export-empty-quoted", "export A=''\n"),
        ("inline-comment-bare", "A=x # note\n"),
        ("inline-comment-quoted", "A='x y' # note\nB=\"z\" #\n"),
        ("inline-comment-hash-inside-word", "A=x # a#b\n"),
        ("inline-comment-tab", "A=x # a\tb\n"),
        ("comment-line-anything", "#  A=1 # ' \" $ \\ \t\n"),
        ("crlf", "A=1\r\nB='x'\r\n# c\r\n"),
        ("several", "A=1\nB=2\nC=3\n"),
        ("lowercase-dotted-key", "a.b=1\n"),
    ];
    let rejected: &[(&str, &str)] = &[
        ("dotenvy-quote-in-comment-after-two-spaces", "A='x'  # it's\nB=2\n"),
        ("compose-tab-before-comment", "A=x\t# c\n"),
        ("compose-octal-escape", "A=\"\\0t\"\n"),
        ("lone-carriage-return", "A=1\rB=2\n"),
        ("trailing-no-break-space", "A=a\u{a0}\n"),
        ("lowercase-reference", "b=x\nA=$b\n"),
        ("default-reference", "A=${B:-d}\n"),
        ("double-quoted-tab-escape", "A=\"a\\tb\"\n"),
        ("unterminated-single-quote", "A='x\n"),
        ("colon-separator", "A: 1\n"),
        ("leading-digit-key", "1A=x\n"),
        ("non-ascii-key", "É=1\n"),
        ("after-single-quote", "A='a'b\n"),
        ("export-tab", "export\tA=1\n"),
        ("trailing-tab", "A=1\t\n"),
        ("hash-value", "A=#x\n"),
        ("indented-key", "  A=1\n"),
    ];
    let mut out: Vec<Case> =
        Rule::ALL.iter().map(|r| case(&format!("{}-{}", r.code(), r.name()), r.example(), false)).collect();
    out.extend(accepted.iter().map(|(id, t)| case(&format!("ok-{id}"), t, true)));
    out.extend(rejected.iter().map(|(id, t)| case(&format!("split-{id}"), t, false)));
    out
}

fn distinct(loads: &[Loaded; 6]) -> usize {
    let mut v: Vec<(&BTreeMap<String, String>, bool)> = loads.iter().map(|l| (&l.vars, l.error.is_some())).collect();
    v.sort();
    v.dedup();
    v.len()
}

/// Hand-written cases, then for each rule up to four recorded corpus files that it rejects
/// and on which the loaders split, preferring the files with the most different readings.
pub fn cases(loader: &mut Loader) -> Vec<Case> {
    let mut out = curated();
    let mut by_rule: BTreeMap<Rule, Vec<(usize, usize, String, String)>> = BTreeMap::new();
    for fam in corpus::families() {
        for (i, text) in fam.cases.iter().enumerate() {
            if text.len() > 80 {
                continue;
            }
            if let Err(v) = parse(text) {
                let loads = loader.load_all(text);
                let n = distinct(&loads);
                if n > 1 {
                    by_rule.entry(v.rule).or_default().push((n, text.len(), format!("{}-{i}", fam.name), text.clone()));
                }
            }
        }
    }
    for rule in Rule::ALL {
        let Some(list) = by_rule.get_mut(&rule) else { continue };
        // most readings first, then shortest, then corpus order
        list.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
        for (_, _, id, text) in list.iter().take(4) {
            out.push(Case { id: format!("corpus-{}-{id}", rule.code()), input: text.clone(), accept: None });
        }
    }
    out
}

/// A JSON string (control characters, U+2028 and U+2029 escaped).
pub fn json_str(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20
                || ('\u{7f}'..='\u{9f}').contains(&c)
                || c == '\u{2028}'
                || c == '\u{2029}'
                || c == '\u{feff}' =>
            {
                write!(o, "\\u{:04x}", c as u32).unwrap()
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn json_map(m: &BTreeMap<String, String>) -> String {
    let parts: Vec<String> = m.iter().map(|(k, v)| format!("{}:{}", json_str(k), json_str(v))).collect();
    format!("{{{}}}", parts.join(","))
}

/// The readings of a case, grouped: group 0 is the most common reading.
fn groups(loads: &[Loaded; 6]) -> [usize; 6] {
    let key = |l: &Loaded| (l.vars.clone(), l.error.is_some());
    let mut counts: Vec<((BTreeMap<String, String>, bool), usize, usize)> = Vec::new(); // reading, count, first
    for (i, l) in loads.iter().enumerate() {
        match counts.iter_mut().find(|(r, _, _)| *r == key(l)) {
            Some(e) => e.1 += 1,
            None => counts.push((key(l), 1, i)),
        }
    }
    counts.sort_by(|a, b| b.1.cmp(&a.1).then(a.2.cmp(&b.2)));
    core::array::from_fn(|i| counts.iter().position(|(r, _, _)| *r == key(&loads[i])).unwrap())
}

/// cases.jsonl and COMPLIANCE.md.
pub fn render(loader: &mut Loader) -> (String, String) {
    let cases = cases(loader);
    let mut jsonl = String::new();
    let mut accepted_rows = 0usize;
    let mut exact = [0usize; 6];
    let mut alone = [0usize; 6];
    let mut fails = [0usize; 6];
    let mut rejected_rows = 0usize;
    let mut matrix = String::new();
    for c in &cases {
        let loads = loader.load_all(&c.input);
        let verdict = match parse(&c.input) {
            Ok(doc) => {
                accepted_rows += 1;
                let m = doc.to_map();
                for (i, l) in loads.iter().enumerate() {
                    if l.error.is_none() && l.vars == m {
                        exact[i] += 1;
                    }
                }
                format!("{{\"accept\":true,\"vars\":{}}}", json_map(&m))
            }
            Err(v) => {
                rejected_rows += 1;
                let g = groups(&loads);
                for i in 0..6 {
                    if (0..6).filter(|&j| g[j] == g[i]).count() == 1 {
                        alone[i] += 1;
                    }
                    if loads[i].error.is_some() {
                        fails[i] += 1;
                    }
                }
                let cells: Vec<String> = (0..6)
                    .map(|i| {
                        let letter = (b'A' + g[i] as u8) as char;
                        if loads[i].error.is_some() { format!("{letter}!") } else { letter.to_string() }
                    })
                    .collect();
                writeln!(matrix, "| `{}` | {} | {} |", c.id, v.rule.code(), cells.join(" | ")).unwrap();
                format!(
                    "{{\"accept\":false,\"rule\":\"{}\",\"line\":{},\"column\":{}}}",
                    v.rule.code(),
                    v.line,
                    v.column
                )
            }
        };
        let readings: Vec<String> = Dialect::ALL
            .iter()
            .zip(&loads)
            .map(|(d, l)| match l.error {
                None => format!("\"{}\":{{\"vars\":{}}}", d.id(), json_map(&l.vars)),
                Some(e) => format!("\"{}\":{{\"vars\":{},\"error\":{}}}", d.id(), json_map(&l.vars), json_str(e)),
            })
            .collect();
        writeln!(
            jsonl,
            "{{\"id\":{},\"input\":{},\"canonical\":{},\"loaders\":{{{}}}}}",
            json_str(&c.id),
            json_str(&c.input),
            verdict,
            readings.join(",")
        )
        .unwrap();
    }

    let mut md = String::new();
    let names: Vec<&str> = Dialect::ALL.iter().map(|d| d.id()).collect();
    writeln!(md, "# dotenv-canon conformance: compliance tables\n").unwrap();
    writeln!(
        md,
        "Generated by `cargo run --example conformance` from [cases.jsonl](cases.jsonl) ({} cases: {accepted_rows} files the \
         portable grammar accepts, {rejected_rows} it rejects). The readings come from the crate's models of the six \
         loaders; `make verify-full` re-runs the real loaders on every case and requires the same results.\n",
        cases.len()
    )
    .unwrap();
    writeln!(md, "Loaders: {}.\n", Dialect::ALL.iter().map(|d| d.version()).collect::<Vec<_>>().join(", ")).unwrap();
    writeln!(md, "## Accepted files: every loader reads exactly the specified variables\n").unwrap();
    writeln!(md, "| | {} |", names.join(" | ")).unwrap();
    writeln!(md, "|---|{}", "---|".repeat(6)).unwrap();
    let cells: Vec<String> = exact.iter().map(|n| format!("{n}/{accepted_rows}")).collect();
    writeln!(md, "| exact reading | {} |\n", cells.join(" | ")).unwrap();
    writeln!(md, "## Rejected files: who reads them how\n").unwrap();
    writeln!(
        md,
        "Each row is one case. Loaders with the same letter read the file the same way (same variables, and both \
         failing or both not); `A` is the most common reading, `!` marks a reported error. The rule column is the \
         first rule the strict parser reports.\n"
    )
    .unwrap();
    writeln!(md, "| of {rejected_rows} rejected cases | {} |", names.join(" | ")).unwrap();
    writeln!(md, "|---|{}", "---|".repeat(6)).unwrap();
    let cells: Vec<String> = alone.iter().map(|n| n.to_string()).collect();
    writeln!(md, "| reads it unlike all five others | {} |", cells.join(" | ")).unwrap();
    let cells: Vec<String> = fails.iter().map(|n| n.to_string()).collect();
    writeln!(md, "| reports an error | {} |\n", cells.join(" | ")).unwrap();
    writeln!(md, "| case | rule | {} |", names.join(" | ")).unwrap();
    writeln!(md, "|---|---|{}", "---|".repeat(6)).unwrap();
    md.push_str(&matrix);
    (jsonl, md)
}
