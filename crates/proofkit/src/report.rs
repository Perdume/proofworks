//! The one result shape every check produces: a verdict, the findings behind
//! it, and (where the engine models real parsers) who reads the input how.

use crate::json::{self, Json};

/// The outcome of checking one input.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    /// Every reader accepts the input and reads the same thing.
    Consistent,
    /// Readers disagree: they read different values, or some accept what
    /// others reject.
    Divergent,
    /// Every reader rejects the input.
    Rejected,
    /// Readers may well accept the input, and the engine behind the check
    /// does not take it in: nothing was compared, so nothing is claimed.
    NotChecked,
}

impl Verdict {
    /// Lowercase name used in JSON.
    pub fn as_str(self) -> &'static str {
        match self {
            Verdict::Consistent => "consistent",
            Verdict::Divergent => "divergent",
            Verdict::Rejected => "rejected",
            Verdict::NotChecked => "not-checked",
        }
    }

    /// The word shown first on the human-readable line.
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Consistent => "OK",
            Verdict::Divergent => "DIVERGENT",
            Verdict::Rejected => "REJECTED",
            Verdict::NotChecked => "NOT CHECKED",
        }
    }
}

/// How much a finding matters.
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Severity {
    /// Worth knowing; rarely exploitable by itself.
    Low,
    /// Some readers accept what others reject (fail-open / fail-closed gaps).
    Medium,
    /// Readers silently accept the input with different meanings.
    High,
}

impl Severity {
    /// Lowercase name used in output.
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Low => "low",
            Severity::Medium => "medium",
            Severity::High => "high",
        }
    }
}

/// One reason behind a verdict.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Finding {
    /// Stable rule id, `<kind>/<name>`; `proofkit explain <rule>` describes it.
    pub rule: String,
    /// How much it matters.
    pub severity: Severity,
    /// One sentence, specific to this input.
    pub message: String,
    /// 1-based line, for findings inside a file.
    pub line: Option<usize>,
}

/// How one real-world reader (a browser, a language's standard library, a
/// tool) reads the input.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Reading {
    /// The reader, e.g. `python urllib`.
    pub reader: String,
    /// What it reads, or `rejects`.
    pub result: String,
}

/// A report lists at most this many findings of one rule and severity; the
/// rest are counted ([`Report::omitted`]). A value seldom has two findings of
/// one rule. A value built to have a hundred thousand of them (base64 with
/// that many stray bytes) still gets a report of a size someone can read,
/// in time that grows with the value and not with its square.
pub const PER_RULE: usize = 10;

/// Everything known about one checked input.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Report {
    /// The check that ran, e.g. `url`.
    pub kind: String,
    /// The input, as text (lossy when it is not UTF-8).
    pub input: String,
    /// The outcome.
    pub verdict: Verdict,
    /// One sentence about the outcome.
    pub summary: String,
    /// The reasons, most severe first; at most [`PER_RULE`] of one rule and
    /// severity.
    pub findings: Vec<Finding>,
    /// The findings beyond that: the rule, the severity, how many.
    pub omitted: Vec<(String, Severity, usize)>,
    /// Who reads what, when the engine models individual readers.
    pub readings: Vec<Reading>,
    /// A spelling every reader agrees on, when the engine can produce one.
    pub canonical: Option<String>,
}

impl Report {
    /// A report with a verdict and summary and nothing else yet.
    pub fn new(kind: &str, input: &str, verdict: Verdict, summary: impl Into<String>) -> Report {
        Report {
            kind: kind.to_string(),
            input: input.to_string(),
            verdict,
            summary: summary.into(),
            findings: Vec::new(),
            omitted: Vec::new(),
            readings: Vec::new(),
            canonical: None,
        }
    }

    /// No disagreement and nothing to report.
    pub fn is_clean(&self) -> bool {
        self.verdict == Verdict::Consistent && self.findings.is_empty()
    }

    /// The severity of the worst finding.
    pub fn worst(&self) -> Option<Severity> {
        self.findings.iter().map(|f| f.severity).max()
    }

    /// Whether the report fails a run at this threshold: a rejected input
    /// always does, and so does one that was not checked (what was not
    /// compared cannot pass at any level); readers that disagree do unless
    /// only `high` counts, and otherwise a finding at or above `fail_on` does.
    pub fn fails(&self, fail_on: Severity) -> bool {
        matches!(self.verdict, Verdict::Rejected | Verdict::NotChecked) || self.worst().is_some_and(|worst| worst >= fail_on) || (self.verdict == Verdict::Divergent && fail_on <= Severity::Medium)
    }

    /// Add a finding and keep the list ordered most-severe first (stable).
    /// Beyond [`PER_RULE`] findings of its rule and severity it is counted,
    /// not listed.
    pub fn push(&mut self, finding: Finding) {
        let same = |rule: &str, severity: Severity| rule == finding.rule && severity == finding.severity;
        if self.findings.iter().filter(|f| same(&f.rule, f.severity)).count() >= PER_RULE {
            match self.omitted.iter_mut().find(|(rule, severity, _)| same(rule, *severity)) {
                Some((_, _, count)) => *count += 1,
                None => self.omitted.push((finding.rule, finding.severity, 1)),
            }
            return;
        }
        // After everything at least as severe: the order of a stable sort.
        let at = self.findings.partition_point(|f| f.severity >= finding.severity);
        self.findings.insert(at, finding);
    }

    /// The machine-readable form.
    pub fn to_json(&self) -> Json {
        let findings = self
            .findings
            .iter()
            .map(|f| {
                let mut pairs = vec![
                    ("rule", json::s(f.rule.as_str())),
                    ("severity", json::s(f.severity.as_str())),
                    ("message", json::s(f.message.as_str())),
                ];
                if let Some(line) = f.line {
                    pairs.push(("line", json::n(line)));
                }
                if let Some(rule) = crate::rules::find(&f.rule) {
                    pairs.push(("detail", json::s(rule.detail)));
                }
                json::obj(pairs)
            })
            .collect();
        let readings = self
            .readings
            .iter()
            .map(|r| json::obj(vec![("reader", json::s(r.reader.as_str())), ("result", json::s(r.result.as_str()))]))
            .collect();
        let mut pairs = vec![
            ("kind", json::s(self.kind.as_str())),
            ("input", json::s(self.input.as_str())),
            ("verdict", json::s(self.verdict.as_str())),
            ("summary", json::s(self.summary.as_str())),
            ("findings", json::arr(findings)),
        ];
        // Only when something is left out, as in a file's report.
        if !self.omitted.is_empty() {
            let omitted = self.omitted.iter().map(|(rule, severity, count)| json::obj(vec![("rule", json::s(rule.as_str())), ("severity", json::s(severity.as_str())), ("count", json::n(*count))]));
            pairs.push(("omitted", json::arr(omitted.collect())));
        }
        pairs.push(("readings", json::arr(readings)));
        pairs.push(("canonical", json::opt(&self.canonical)));
        json::obj(pairs)
    }

    /// The human-readable form. `color` adds ANSI colour to the verdict.
    pub fn render(&self, color: bool) -> String {
        let mut out = String::new();
        let label = self.verdict.label();
        let painted = if color {
            let code = match self.verdict {
                Verdict::Consistent => "32",
                Verdict::Divergent => "31",
                Verdict::Rejected => "33",
                Verdict::NotChecked => "35",
            };
            format!("\x1b[1;{code}m{label}\x1b[0m")
        } else {
            label.to_string()
        };
        out.push_str(&format!("{painted}  {}  {}\n", self.kind, visible(&self.input, 96)));
        out.push_str(&format!("{}\n", visible(&self.summary, 600)));

        if !self.readings.is_empty() {
            out.push_str("\n  who reads what\n");
            if self.readings.len() <= 6 {
                let width = self.readings.iter().map(|r| r.reader.chars().count()).max().unwrap_or(0);
                for r in &self.readings {
                    let pad = width - r.reader.chars().count();
                    out.push_str(&format!("    {}{}   {}\n", r.reader, " ".repeat(pad), visible(&r.result, 400)));
                }
            } else {
                // Many readers: one block per distinct result, largest first.
                let mut groups: Vec<(&str, Vec<&str>)> = Vec::new();
                for r in &self.readings {
                    match groups.iter_mut().find(|(result, _)| *result == r.result) {
                        Some((_, readers)) => readers.push(&r.reader),
                        None => groups.push((&r.result, vec![&r.reader])),
                    }
                }
                // Rejections last: who accepts the input, and as what, is the news.
                groups.sort_by_key(|(result, readers)| (result.starts_with("rejects"), core::cmp::Reverse(readers.len())));
                for (result, readers) in groups {
                    out.push_str(&format!("    {}  ({} of {})\n", visible(result, 400), readers.len(), self.readings.len()));
                    out.push_str(&wrap(&readers.join(", "), 8, WIDTH));
                }
            }
        }

        if !self.findings.is_empty() {
            let notes_only = self.verdict == Verdict::Consistent && self.findings.iter().all(|f| f.severity == Severity::Low);
            out.push_str(if notes_only { "\n  notes\n" } else { "\n  findings\n" });
            for f in &self.findings {
                let place = match f.line {
                    Some(line) => format!("line {line}: "),
                    None => String::new(),
                };
                out.push_str(&format!("    {:<6}  {}\n", f.severity.as_str(), f.rule));
                out.push_str(&wrap(&format!("{place}{}", visible(&f.message, 600)), 12, WIDTH));
            }
            for (rule, severity, count) in &self.omitted {
                out.push_str(&format!("    {:<6}  {rule}\n", severity.as_str()));
                out.push_str(&wrap(&format!("{} more {} of this rule", crate::scan::thousands(*count), if *count == 1 { "finding" } else { "findings" }), 12, WIDTH));
            }
        }

        if let Some(canonical) = &self.canonical {
            if *canonical != self.input {
                // The spelling of no bytes at all is nothing: say so.
                let shown = if canonical.is_empty() { "(empty)".to_string() } else { visible(canonical, 200) };
                out.push_str(&format!("\n  canonical form\n    {shown}\n"));
            }
        }
        if let Some(first) = self.findings.first() {
            if let Some(rule) = crate::rules::find(&first.rule) {
                out.push_str(&format!("\n  what it means  ({})\n", rule.id));
                out.push_str(&wrap(rule.detail, 4, WIDTH));
            }
            if self.findings.iter().any(|f| f.rule != first.rule) {
                out.push_str("\n  more: proofkit explain <rule>\n");
            }
        }
        out
    }
}

/// Column at which human-readable output wraps.
pub const WIDTH: usize = 88;

/// `text` wrapped at word boundaries to `width` columns, every line indented
/// by `indent` spaces and ending in a newline.
pub fn wrap(text: &str, indent: usize, width: usize) -> String {
    let mut out = String::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        if !line.is_empty() && indent + line.chars().count() + 1 + word.chars().count() > width {
            out.push_str(&format!("{}{line}\n", " ".repeat(indent)));
            line.clear();
        }
        if !line.is_empty() {
            line.push(' ');
        }
        line.push_str(word);
    }
    if !line.is_empty() {
        out.push_str(&format!("{}{line}\n", " ".repeat(indent)));
    }
    out
}

/// `text` made safe to print: control characters and invisible or
/// direction-changing code points are shown as escapes, and long input is cut.
/// A checker's input is often hostile, so it never reaches the terminal raw.
pub fn visible(text: &str, max_chars: usize) -> String {
    let mut out = String::new();
    for (count, c) in text.chars().enumerate() {
        if count == max_chars {
            out.push('…');
            break;
        }
        match c {
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() || matches!(c, '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}') => {
                out.push_str(&format!("\\u{{{:x}}}", c as u32));
            }
            c => out.push(c),
        }
    }
    out
}

/// Bytes as a reader would describe them: quoted text when they are printable
/// ASCII, hex otherwise.
pub fn show_bytes(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "(empty)".to_string();
    }
    if bytes.iter().all(|b| (0x20..0x7f).contains(b)) {
        let text: String = bytes.iter().map(|&b| b as char).collect();
        return format!("\"{}\"", visible(&text, 60));
    }
    let mut hex = String::from("hex ");
    for (i, b) in bytes.iter().enumerate() {
        if i == 32 {
            hex.push('…');
            break;
        }
        hex.push_str(&format!("{b:02x}"));
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hostile_input_is_escaped() {
        assert_eq!(visible("a\x1b[31mb\u{202e}c\n", 99), "a\\u{1b}[31mb\\u{202e}c\\n");
        assert_eq!(visible("abcdef", 3), "abc…");
    }

    #[test]
    fn bytes_are_shown_as_text_or_hex() {
        assert_eq!(show_bytes(b"hi"), "\"hi\"");
        assert_eq!(show_bytes(&[0, 255]), "hex 00ff");
        assert_eq!(show_bytes(b""), "(empty)");
    }

    #[test]
    fn wrap_breaks_at_words_and_indents() {
        assert_eq!(wrap("aa bb cc dd", 2, 7), "  aa bb\n  cc dd\n");
        assert_eq!(wrap("", 2, 7), "");
        assert_eq!(wrap("averyverylongword x", 0, 5), "averyverylongword\nx\n");
    }

    #[test]
    fn many_readers_are_grouped_by_what_they_read() {
        let mut r = Report::new("k", "in", Verdict::Divergent, "s");
        for i in 0..8 {
            r.readings.push(Reading { reader: format!("r{i}"), result: if i < 5 { "\"a\"" } else { "rejects" }.to_string() });
        }
        let text = r.render(false);
        assert!(text.contains("    \"a\"  (5 of 8)\n        r0, r1, r2, r3, r4\n"), "{text}");
        assert!(text.contains("    rejects  (3 of 8)\n        r5, r6, r7\n"), "{text}");
    }

    #[test]
    fn low_findings_on_a_consistent_verdict_are_notes() {
        let mut r = Report::new("k", "in", Verdict::Consistent, "s");
        r.push(Finding { rule: "k/x".into(), severity: Severity::Low, message: "m".into(), line: None });
        assert!(r.render(false).contains("\n  notes\n"));
        r.verdict = Verdict::Divergent;
        assert!(r.render(false).contains("\n  findings\n"));
    }

    #[test]
    fn what_was_not_checked_fails_at_every_level() {
        let mut r = Report::new("k", "in", Verdict::NotChecked, "s");
        r.push(Finding { rule: "k/not-checked".into(), severity: Severity::Medium, message: "m".into(), line: None });
        for level in [Severity::Low, Severity::Medium, Severity::High] {
            assert!(r.fails(level), "{level:?}");
        }
        assert!(!r.is_clean());
        assert!(r.render(false).starts_with("NOT CHECKED  k  in\n"));
        assert!(r.render(true).starts_with("\x1b[1;35mNOT CHECKED\x1b[0m"));
        assert_eq!(json::as_str(json::get(&r.to_json(), "verdict").unwrap()), Some("not-checked"));
    }

    #[test]
    fn findings_sort_most_severe_first() {
        let mut r = Report::new("x", "in", Verdict::Divergent, "s");
        for (rule, severity) in [("x/low", Severity::Low), ("x/high", Severity::High), ("x/medium", Severity::Medium)] {
            r.push(Finding { rule: rule.into(), severity, message: String::new(), line: None });
        }
        let order: Vec<&str> = r.findings.iter().map(|f| f.rule.as_str()).collect();
        assert_eq!(order, ["x/high", "x/medium", "x/low"]);
    }

    #[test]
    fn the_order_is_that_of_a_stable_sort() {
        // Whatever the order of arrival: most severe first, and among equals
        // the one that came first.
        let severities = [Severity::Low, Severity::High, Severity::Medium];
        let mut state = 0x2545_f491_4f6c_dd1du64;
        for round in 0..200 {
            let mut r = Report::new("x", "in", Verdict::Divergent, "s");
            let mut all = Vec::new();
            for i in 0..(round % 23) {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                // Distinct rules, so that nothing is left out here.
                let f = Finding { rule: format!("x/r{i}"), severity: severities[(state % 3) as usize], message: String::new(), line: None };
                all.push(f.clone());
                r.push(f);
            }
            all.sort_by(|a, b| b.severity.cmp(&a.severity));
            assert_eq!(r.findings, all);
            assert!(r.omitted.is_empty());
        }
    }

    #[test]
    fn findings_of_one_rule_are_listed_up_to_a_limit_and_counted_beyond() {
        let mut r = Report::new("x", "in", Verdict::Divergent, "s");
        let finding = |rule: &str, severity, n: usize| Finding { rule: rule.into(), severity, message: format!("m{n}"), line: None };
        for n in 0..PER_RULE + 2 {
            r.push(finding("x/low", Severity::Low, n));
        }
        r.push(finding("x/high", Severity::High, 0));
        // The same rule at another severity has its own count.
        for n in 0..PER_RULE + 1 {
            r.push(finding("x/low", Severity::Medium, n));
        }
        for n in 0..250_000 {
            r.push(finding("x/low", Severity::Low, PER_RULE + 2 + n));
        }
        assert_eq!(r.findings.len(), 2 * PER_RULE + 1);
        assert_eq!(r.omitted, [("x/low".to_string(), Severity::Low, 250_002), ("x/low".to_string(), Severity::Medium, 1)]);
        // The first of each are the ones listed, in the order they came.
        let listed: Vec<(&str, &str)> = r.findings.iter().map(|f| (f.severity.as_str(), f.message.as_str())).collect();
        assert_eq!(listed[..3], [("high", "m0"), ("medium", "m0"), ("medium", "m1")]);
        assert_eq!(listed[PER_RULE + 1..PER_RULE + 3], [("low", "m0"), ("low", "m1")]);
        assert_eq!(r.worst(), Some(Severity::High));

        let text = r.render(false);
        assert!(text.contains("    low     x/low\n            250,002 more findings of this rule\n"), "{text}");
        assert!(text.contains("    medium  x/low\n            1 more finding of this rule\n"), "{text}");
        let listed = json::to_string(&r.to_json());
        assert!(listed.contains(r#"],"omitted":[{"rule":"x/low","severity":"low","count":250002},{"rule":"x/low","severity":"medium","count":1}],"readings":[]"#), "{listed}");
        // Nothing left out: the member is not there, and the report is as before.
        let mut few = Report::new("x", "in", Verdict::Divergent, "s");
        few.push(finding("x/low", Severity::Low, 0));
        assert_eq!(json::get(&few.to_json(), "omitted"), None);
    }

    #[test]
    fn the_spelling_of_no_bytes_is_shown_in_words() {
        let mut r = Report::new("base64", "!", Verdict::Divergent, "s");
        r.canonical = Some(String::new());
        assert!(r.render(false).contains("\n  canonical form\n    (empty)\n"));
    }
}
