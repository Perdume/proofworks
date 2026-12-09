//! `textmeasure`: count text the way each program counts it. Follows the
//! repository's CLI rules (CLI.md, src/cli_std.rs).

use std::io::Write;
use std::process::exit;
use std::time::Instant;

use textmeasure::column::{self, Column, ColumnUnit, Outcome};
use textmeasure::legacy::{self, Legacy};
use textmeasure::sms::{Encoding, sms};
use textmeasure::{Finding, Kind, Options, Unit, compat, fit, graphemes, measure, scan, width};

#[rustfmt::skip]
#[path = "../../cli_std.rs"]
mod cli;
use cli::{NAME, fatal, json_str, usage_error};

const USAGE: &str = "\
textmeasure: count text the way each program counts it (Unicode 17.0)

usage:
  textmeasure [count] [OPTIONS] [TEXT...]
      Length of each TEXT in every unit: UTF-8 bytes (Rust/Go len, MySQL
      LENGTH), UTF-16 code units (JavaScript .length, HTML maxlength, Java,
      C#), code points (Python len, PostgreSQL char_length), grapheme clusters
      (what a reader counts), terminal cells. With --unit U --max N, exit 1 if
      a TEXT is longer than N in U; for a database column, if inserting it
      into a column declared with length N fails.
  textmeasure platforms [OPTIONS] [TEXT...]
      Each TEXT as platforms count it: X (Twitter) weighted length, SMS
      encoding and number of messages, CP949 and EUC-KR bytes and the
      characters they lack, and the length every database column type
      counts (and the characters it cannot store).
  textmeasure graphemes [OPTIONS] [TEXT...]
      Each grapheme cluster of TEXT with its code points, offsets and width.
  textmeasure scan [OPTIONS] [TEXT...]
      Characters a reader cannot see or that change what they see: bidi
      controls, tag characters (and the ASCII they hide), variation selectors,
      zero-width and other invisible characters, controls, unusual spaces,
      private use, noncharacters, unassigned. Emoji parts are not reported.
      Exit 1 if anything is found.
  textmeasure fit --unit U --max N [OPTIONS] [TEXT...]
      The longest start of TEXT at most N long in U, cut between grapheme
      clusters (never inside an emoji, accent or Hangul syllable) and before
      a character U cannot count. Prints the kept text. Exit 1 if TEXT had to
      be cut.

input: each TEXT argument is one text, exactly as given. Without TEXT, -f FILE
(repeatable, '-' for stdin) or standard input is one text, line breaks
included ('echo' adds one; use printf '%s' or an argument), unless --lines
makes every non-blank line a text.

options:
  -f, --file FILE     read a text from FILE ('-' = standard input)
  --lines             one text per line of the files or standard input
  --unit U            utf8, utf16, code_points, graphemes or width
                      (aliases: bytes, js, chars, python, cells);
                      x: X weighted length (--max defaults to 280);
                      sms: messages (--max defaults to 1);
                      cp949, euc_kr: bytes;
                      a database column: mysql_utf8mb4, mysql_utf8mb3,
                      postgres, sqlserver_nvarchar, sqlserver_varchar_utf8,
                      oracle_byte, oracle_char, oracle_nvarchar2
  --max N             the limit for --unit (a column's declared length)
  --ambiguous-wide    East Asian Ambiguous characters (①, ★, °, Greek,
                      Cyrillic, box drawing) take two cells, as in CJK
                      terminals and fonts
  --json              one JSON object per text, one line each
  -h, --help          this help
  -V, --version       version

platform rules: x is twitter-text 3.1.0 parseTweet (NFC first; a URL weighs
23, an emoji sequence 2, Hangul, CJK and kana 2 each, Latin 1). sms is GSM
03.38 (160 septets, 153 per part; the extension characters ^ { } \\ [ ~ ] |
and the euro sign take 2) or UCS-2 once any character is outside it (70, 67
per part), parts split between grapheme clusters. cp949 is what browsers send
for a page labelled EUC-KR; euc_kr is strict KS X 1001, which lacks 8,822
Hangul syllables. Columns: MySQL 8.4 (strict mode) and PostgreSQL 17 count
characters, SQL Server 2022 nvarchar UTF-16 units, Oracle 23ai (AL32UTF8)
bytes or characters (at most 4,000 bytes). MySQL, PostgreSQL and SQL Server
drop excess trailing spaces instead of failing; Oracle stores '' as NULL.
Each rule was checked by inserting into the real server.

exit status: 0 ok, 1 over the limit or not storable (count), something found
(scan) or cut (fit), 2 usage or I/O error

maintainer commands (see crates/textmeasure/Makefile):
  textmeasure conformance GraphemeBreakTest.txt
  textmeasure selftest CORPUS ICU WCWIDTH   compare with recorded oracle output
  textmeasure bench [--quick] [--min-rate MB_PER_S]
";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cmd {
    Count,
    Graphemes,
    Scan,
    Fit,
    Platforms,
}

struct Args {
    cmd: Cmd,
    texts: Vec<String>,
    files: Vec<String>,
    lines: bool,
    unit: Option<Unit>,
    max: Option<usize>,
    opts: Options,
    json: bool,
}

fn parse(argv: Vec<String>) -> Args {
    let mut it = argv.into_iter().peekable();
    let cmd = match it.peek().map(String::as_str) {
        Some("count") => Cmd::Count,
        Some("graphemes") => Cmd::Graphemes,
        Some("scan") => Cmd::Scan,
        Some("fit") => Cmd::Fit,
        Some("platforms") => Cmd::Platforms,
        _ => Cmd::Count,
    };
    if matches!(it.peek().map(String::as_str), Some("count" | "graphemes" | "scan" | "fit" | "platforms")) {
        it.next();
    }
    let mut a = Args {
        cmd,
        texts: Vec::new(),
        files: Vec::new(),
        lines: false,
        unit: None,
        max: None,
        opts: Options::default(),
        json: false,
    };
    while let Some(arg) = it.next() {
        let mut value =
            |name: &str| it.next().unwrap_or_else(|| usage_error(format_args!("option '{name}' needs a value")));
        match arg.as_str() {
            "--" => {
                a.texts.extend(it.by_ref());
                break;
            }
            "-f" | "--file" => a.files.push(value(&arg)),
            "--lines" => a.lines = true,
            "--json" => a.json = true,
            "--ambiguous-wide" => a.opts.ambiguous_wide = true,
            "--unit" => {
                let v = value("--unit");
                a.unit = Some(Unit::from_name(&v).unwrap_or_else(|| {
                    usage_error(format_args!(
                        "unknown unit '{v}' (utf8, utf16, code_points, graphemes, width, x, sms, cp949, euc_kr or a database column; see --help)"
                    ))
                }));
            }
            "--max" => {
                let v = value("--max");
                a.max = Some(
                    v.parse().unwrap_or_else(|_| usage_error(format_args!("--max needs a whole number, not '{v}'"))),
                );
            }
            s if s.starts_with('-') && s.len() > 1 => usage_error(format_args!("unknown option '{s}'")),
            _ => a.texts.push(arg),
        }
    }
    if a.max.is_none() {
        a.max = a.unit.and_then(Unit::default_limit);
    }
    match (a.cmd, a.unit, a.max) {
        (Cmd::Fit, None, _) => usage_error("fit needs --unit U and --max N"),
        (_, Some(u), None) => usage_error(format_args!("--unit {} needs --max N", u.name())),
        (_, None, Some(_)) => usage_error("--max needs --unit U"),
        (Cmd::Graphemes | Cmd::Scan | Cmd::Platforms, Some(_), _) => {
            usage_error("--unit and --max go with count or fit")
        }
        _ => {}
    }
    if !a.texts.is_empty() && !a.files.is_empty() {
        usage_error("give TEXT arguments or -f FILE, not both");
    }
    if a.lines && !a.texts.is_empty() {
        usage_error("--lines splits files or standard input, not TEXT arguments");
    }
    a
}

/// (label for JSON `input`, text)
fn inputs(a: &Args) -> Vec<(String, String)> {
    if !a.texts.is_empty() {
        return a.texts.iter().map(|t| (t.clone(), t.clone())).collect();
    }
    let mut sources: Vec<(String, Vec<u8>)> = Vec::new();
    let files = if a.files.is_empty() { vec!["-".to_string()] } else { a.files.clone() };
    for f in files {
        let bytes = if f == "-" {
            cli::read_stdin(USAGE)
        } else {
            std::fs::read(&f).unwrap_or_else(|e| fatal(format_args!("{f}: {e}")))
        };
        sources.push((f, bytes));
    }
    let mut out = Vec::new();
    for (name, bytes) in sources {
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(e) => {
                let label = if name == "-" { "standard input" } else { &name };
                fatal(format_args!(
                    "{label} is not UTF-8 (first invalid byte at offset {})",
                    e.utf8_error().valid_up_to()
                ))
            }
        };
        if a.lines {
            for line in text.lines() {
                let line = line.strip_suffix('\r').unwrap_or(line);
                if !line.trim().is_empty() {
                    out.push((line.to_string(), line.to_string()));
                }
            }
        } else {
            let label = if a.files.is_empty() { text.clone() } else { name };
            out.push((label, text));
        }
    }
    out
}

/// The text quoted for a terminal, with the characters `scan` reports and
/// controls shown as \u{...} escapes.
fn shown(s: &str) -> String {
    let hidden: Vec<usize> = scan(s).iter().filter(|f| f.kind != Kind::Space).map(|f| f.byte).collect();
    let mut o = String::from("\"");
    for (i, c) in s.char_indices() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if hidden.binary_search(&i).is_ok() => o.push_str(&format!("\\u{{{:X}}}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// `s` padded with spaces to `cells` terminal cells (measured by this crate).
fn pad(s: &str, cells: usize, opts: &Options) -> String {
    let w = textmeasure::width_ignoring_controls(s, opts);
    format!("{s}{}", " ".repeat(cells.saturating_sub(w)))
}

fn u_plus(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

fn finding_message(f: &Finding) -> String {
    let what = match f.kind {
        Kind::Bidi => "bidi control: reorders the text around it",
        Kind::Tag => "tag character: invisible ASCII",
        Kind::VariationSelector => "variation selector outside an emoji",
        Kind::Invisible => "invisible character",
        Kind::Control => "control character",
        Kind::Space => "space other than U+0020",
        Kind::PrivateUse => "private use: no standard glyph",
        Kind::Noncharacter => "noncharacter",
        Kind::Unassigned => "unassigned in Unicode 17.0",
    };
    match textmeasure::name(f.ch) {
        Some(n) => format!("{} {n}: {what}", u_plus(f.ch)),
        None => format!("{}: {what}", u_plus(f.ch)),
    }
}

fn severity(k: Kind) -> &'static str {
    match k {
        Kind::Bidi | Kind::Tag => "high",
        Kind::Invisible | Kind::Control | Kind::VariationSelector => "medium",
        _ => "low",
    }
}

fn finding_json(f: &Finding) -> String {
    format!(
        "{{\"rule\":{},\"severity\":\"{}\",\"message\":{},\"code_point\":\"{}\",\"index\":{},\"utf16\":{},\"byte\":{}}}",
        json_str(&format!("{NAME}/{}", f.kind.name().replace('_', "-"))),
        severity(f.kind),
        json_str(&finding_message(f)),
        u_plus(f.ch),
        f.index,
        f.utf16,
        f.byte
    )
}

fn opt_num(v: Option<usize>) -> String {
    v.map_or("null".to_string(), |n| n.to_string())
}

/// A finding of a limit check: rule (after `textmeasure/`), severity,
/// message, extra JSON fields (each starting with a comma).
struct LimitFinding {
    rule: &'static str,
    severity: &'static str,
    message: String,
    fields: String,
}

/// `count --unit U --max N`.
struct LimitCheck {
    length: Option<usize>,
    ok: bool,
    findings: Vec<LimitFinding>,
    /// The unit's own JSON object (`,"x":{...}`) or empty.
    detail_json: String,
    /// The unit's own line for people, or empty.
    detail: String,
}

fn over_limit(unit: Unit, max: usize, v: usize, what: &str) -> LimitFinding {
    LimitFinding {
        rule: "over-limit",
        severity: "high",
        message: format!("{} {v}{what} is over {max} by {}", unit.name(), v - max),
        fields: format!(",\"unit\":\"{}\",\"max\":{max},\"length\":{v}", unit.name()),
    }
}

fn char_fields(text: &str, byte: usize, c: char) -> String {
    let before = &text[..byte];
    format!(
        ",\"code_point\":\"{}\",\"index\":{},\"utf16\":{},\"byte\":{byte}",
        u_plus(c),
        before.chars().count(),
        before.encode_utf16().count()
    )
}

fn char_label(c: char) -> String {
    match textmeasure::name(c) {
        Some(n) => format!("{} {n}", u_plus(c)),
        None => u_plus(c),
    }
}

fn sms_json(m: &textmeasure::sms::Sms) -> String {
    let non: Vec<String> = m.non_gsm.iter().map(|&(_, c)| format!("\"{}\"", u_plus(c))).collect();
    format!(
        "{{\"encoding\":\"{}\",\"units\":{},\"segments\":{},\"per_segment\":{},\"remaining\":{},\"non_gsm\":[{}]}}",
        m.encoding.name(),
        m.units,
        m.segments,
        m.per_segment,
        m.remaining,
        non.join(",")
    )
}

fn sms_line(m: &textmeasure::sms::Sms) -> String {
    let unit = if m.encoding == Encoding::Gsm7 { "septets" } else { "UTF-16 units" };
    let msgs = if m.segments == 1 {
        format!("1 message of up to {}", m.per_segment)
    } else {
        format!("{} messages of up to {} each", m.segments, m.per_segment)
    };
    let mut line = format!("{} {} {unit}, {msgs}", m.encoding.name(), m.units);
    if !m.non_gsm.is_empty() {
        let shown: Vec<String> = m.non_gsm.iter().take(3).map(|&(_, c)| u_plus(c)).collect();
        let more = if m.non_gsm.len() > 3 { format!(" and {} more", m.non_gsm.len() - 3) } else { String::new() };
        line.push_str(&format!(" (not in GSM: {}{more})", shown.join(" ")));
    }
    line
}

fn x_json(p: &textmeasure::x::Parsed) -> String {
    format!(
        "{{\"weighted_length\":{},\"max\":280,\"valid\":{},\"urls\":{},\"emoji\":{},\"invalid_character\":{}}}",
        p.weighted_length,
        p.valid,
        p.urls.len(),
        p.emoji,
        p.invalid_char.map_or("null".to_string(), |c| format!("\"{}\"", u_plus(c)))
    )
}

fn x_line(p: &textmeasure::x::Parsed) -> String {
    let mut line = format!("{} weighted of 280", p.weighted_length);
    let mut parts = Vec::new();
    if !p.urls.is_empty() {
        parts.push(format!("{} URL{} at 23", p.urls.len(), if p.urls.len() == 1 { "" } else { "s" }));
    }
    if p.emoji > 0 {
        parts.push(format!("{} emoji at 2", p.emoji));
    }
    if !parts.is_empty() {
        line.push_str(&format!(" ({})", parts.join(", ")));
    }
    if let Some(c) = p.invalid_char {
        line.push_str(&format!("; X refuses it: {}", u_plus(c)));
    } else if p.weighted_length > 280 {
        line.push_str("; too long for X");
    }
    line
}

fn x_error(e: textmeasure::x::Error) -> String {
    match e {
        textmeasure::x::Error::Budget => "x cannot be measured: the URL search ran out of steps".to_string(),
        textmeasure::x::Error::PunycodeOverflow => {
            "x cannot be measured: a domain label overflows punycode (twitter-text throws)".to_string()
        }
    }
}

fn check_limit(text: &str, unit: Unit, max: usize, m: &textmeasure::Measure) -> LimitCheck {
    let mut c =
        LimitCheck { length: None, ok: true, findings: Vec::new(), detail_json: String::new(), detail: String::new() };
    let over = |c: &mut LimitCheck, v: usize, what: &str| {
        c.length = Some(v);
        if v > max {
            c.ok = false;
            c.findings.push(over_limit(unit, max, v, what));
        }
    };
    match unit {
        Unit::X => match textmeasure::x::shared().parse(text) {
            Ok(p) => {
                over(&mut c, p.weighted_length as usize, "");
                if let Some(ch) = p.invalid_char {
                    c.ok = false;
                    let byte = text.find(ch).unwrap_or(0);
                    c.findings.push(LimitFinding {
                        rule: "x-invalid-character",
                        severity: "high",
                        message: format!("{}: X refuses a post that holds it", char_label(ch)),
                        fields: char_fields(text, byte, ch),
                    });
                }
                c.detail_json = format!(",\"x\":{}", x_json(&p));
                c.detail = x_line(&p);
            }
            Err(e) => {
                c.ok = false;
                c.findings.push(LimitFinding {
                    rule: "unmeasurable",
                    severity: "high",
                    message: x_error(e),
                    fields: String::new(),
                });
            }
        },
        Unit::Sms => {
            let s = sms(text);
            over(&mut c, s.segments, " messages");
            c.detail_json = format!(",\"sms\":{}", sms_json(&s));
            c.detail = sms_line(&s);
        }
        Unit::Cp949 | Unit::EucKr => {
            let (enc, rule, name) = if unit == Unit::Cp949 {
                (Legacy::Cp949, "not-in-cp949", "CP949")
            } else {
                (Legacy::EucKr, "not-in-euc-kr", "EUC-KR (KS X 1001)")
            };
            let missing = legacy::unrepresentable(text, enc);
            if missing.is_empty() {
                over(&mut c, legacy::bytes(text, enc).unwrap_or(0), " bytes");
            } else {
                c.ok = false;
                for &(byte, ch) in &missing {
                    let hint = if enc == Legacy::EucKr && legacy::char_bytes(ch, Legacy::Cp949).is_some() {
                        "; CP949 has it"
                    } else {
                        ""
                    };
                    c.findings.push(LimitFinding {
                        rule,
                        severity: "high",
                        message: format!("{}: not in {name}{hint}", char_label(ch)),
                        fields: char_fields(text, byte, ch),
                    });
                }
            }
            if enc == Legacy::Cp949 {
                c.detail_json = format!(",\"form_bytes\":{}", legacy::form_bytes(text));
            }
        }
        Unit::Column(col) => {
            let ins = column::insert(text, col, max);
            c.length = Some(ins.length);
            let decl = col.declaration(max);
            match ins.outcome {
                Outcome::Stored => {}
                Outcome::Trimmed { kept } => {
                    let dropped = text[kept..].chars().count();
                    let what = if text[kept..].bytes().all(|b| b == b' ') { "space" } else { "blank" };
                    c.findings.push(LimitFinding {
                        rule: "column-drops-trailing-blanks",
                        severity: "low",
                        message: format!(
                            "{decl} stores it without its last {dropped} trailing {what}{} (no error)",
                            if dropped == 1 { "" } else { "s" }
                        ),
                        fields: format!(",\"kept_byte\":{kept}"),
                    });
                }
                Outcome::Null => c.findings.push(LimitFinding {
                    rule: "column-stores-null",
                    severity: "medium",
                    message: format!("{decl} stores the empty string as NULL"),
                    fields: String::new(),
                }),
                Outcome::TooLong => {
                    c.ok = false;
                    let err = ins.error(col).unwrap_or("");
                    let mut f = if ins.length > max {
                        over_limit(unit, max, ins.length, "")
                    } else {
                        LimitFinding {
                            rule: "over-limit",
                            severity: "high",
                            message: format!(
                                "{} {} bytes is over Oracle's {} bytes",
                                unit.name(),
                                text.len(),
                                column::ORACLE_MAX_BYTES
                            ),
                            fields: format!(",\"unit\":\"{}\",\"max\":{max},\"length\":{}", unit.name(), ins.length),
                        }
                    };
                    f.message.push_str(&format!(": {decl} fails with {err}"));
                    c.findings.push(f);
                }
                Outcome::Unstorable { ch, byte } => {
                    c.ok = false;
                    c.findings.push(LimitFinding {
                        rule: "column-cannot-store",
                        severity: "high",
                        message: format!("{}: {decl} fails with {}", char_label(ch), ins.error(col).unwrap_or("")),
                        fields: char_fields(text, byte, ch),
                    });
                }
            }
        }
        _ => match m.get(unit) {
            Some(v) => over(&mut c, v, ""),
            None => {
                c.ok = false;
                c.findings.push(LimitFinding {
                    rule: "over-limit",
                    severity: "high",
                    message: format!("{} cannot be measured (control characters)", unit.name()),
                    fields: format!(",\"unit\":\"{}\",\"max\":{max},\"length\":null", unit.name()),
                });
            }
        },
    }
    c
}

fn cmd_count(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let m = measure(text, &a.opts);
    let hidden = scan(text);
    let limit = a.unit.zip(a.max);
    let check = limit.map(|(u, max)| check_limit(text, u, max, &m));
    let ok = check.as_ref().is_none_or(|c| c.ok);
    if a.json {
        let mut s = format!(
            "{{\"input\":{},\"ok\":{},\"utf8\":{},\"utf16\":{},\"code_points\":{},\"graphemes\":{},\"width\":{},\"width_ignoring_controls\":{},\"line_breaks\":{},\"hidden\":{}",
            json_str(label),
            ok,
            m.utf8,
            m.utf16,
            m.code_points,
            m.graphemes,
            opt_num(m.width),
            m.width_ignoring_controls,
            m.line_breaks,
            hidden.len()
        );
        if let (Some((u, max)), Some(c)) = (limit, &check) {
            s.push_str(&format!(
                ",\"limit\":{{\"unit\":\"{}\",\"max\":{max},\"length\":{}}}{}",
                u.name(),
                opt_num(c.length),
                c.detail_json
            ));
        }
        s.push_str(",\"findings\":[");
        let findings: Vec<String> = check
            .iter()
            .flat_map(|c| &c.findings)
            .map(|f| {
                format!(
                    "{{\"rule\":\"{NAME}/{}\",\"severity\":\"{}\",\"message\":{}{}}}",
                    f.rule,
                    f.severity,
                    json_str(&f.message),
                    f.fields
                )
            })
            .collect();
        s.push_str(&findings.join(","));
        s.push_str("]}");
        let _ = writeln!(out, "{s}");
    } else {
        let mut lines = vec![
            format!("text         {}", shown(text)),
            format!("utf8         {:<5} bytes (Rust/Go len, MySQL LENGTH, Content-Length)", m.utf8),
            format!("utf16        {:<5} code units (JavaScript .length, HTML maxlength, Java, C#)", m.utf16),
            format!("code_points  {:<5} (Python len, PostgreSQL char_length, MySQL CHAR_LENGTH)", m.code_points),
            format!("graphemes    {:<5} characters as a reader sees them", m.graphemes),
        ];
        lines.push(match m.width {
            Some(w) => format!("width        {w:<5} terminal cells"),
            None => {
                format!("width        -     has control characters; {} cells without them", m.width_ignoring_controls)
            }
        });
        if m.line_breaks > 0 {
            lines.push(format!("line_breaks  {:<5} (a browser form submits each as CRLF)", m.line_breaks));
        }
        if !hidden.is_empty() {
            lines.push(format!(
                "hidden       {:<5} invisible, bidi or control characters (textmeasure scan)",
                hidden.len()
            ));
        }
        if let (Some((u, max)), Some(c)) = (limit, &check) {
            if !c.detail.is_empty() {
                lines.push(format!("{:<12} {}", u.name(), c.detail));
            }
            if c.findings.is_empty() || (c.ok && c.findings.iter().all(|f| f.severity != "high")) {
                lines.push(match c.length {
                    Some(v) if v > max => format!("limit        ok    {} {v} is over {max} but accepted", u.name()),
                    v => format!("limit        ok    {} {} <= {max}", u.name(), opt_num(v)),
                });
            }
            for f in &c.findings {
                let tag = match (f.rule, f.severity) {
                    ("over-limit", _) => "OVER ",
                    (_, "high") => "FAIL ",
                    _ => "note ",
                };
                lines.push(format!("limit        {tag} {}", f.message));
            }
        }
        let _ = writeln!(out, "{}", lines.join("\n"));
    }
    ok
}

fn cmd_graphemes(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let mut items = Vec::new();
    let mut human = Vec::new();
    let (mut byte, mut utf16) = (0usize, 0usize);
    for (i, g) in graphemes(text).enumerate() {
        let cps: Vec<String> = g.chars().map(u_plus).collect();
        let w = width(g, &a.opts);
        if a.json {
            items.push(format!(
                "{{\"text\":{},\"code_points\":[{}],\"byte\":{byte},\"utf16\":{utf16},\"width\":{}}}",
                json_str(g),
                cps.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(","),
                opt_num(w)
            ));
        } else {
            human.push(format!(
                "{:>4}  {} {:<4} {}",
                i + 1,
                pad(&shown(g), 14, &a.opts),
                w.map_or("-".into(), |w| format!("w{w}")),
                cps.join(" ")
            ));
        }
        byte += g.len();
        utf16 += g.encode_utf16().count();
    }
    if a.json {
        let _ = writeln!(
            out,
            "{{\"input\":{},\"ok\":true,\"graphemes\":[{}],\"findings\":[]}}",
            json_str(label),
            items.join(",")
        );
    } else {
        let _ = writeln!(out, "{}", human.join("\n"));
    }
    true
}

fn cmd_scan(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let found = scan(text);
    let hidden = textmeasure::hidden_tag_text(text);
    if a.json {
        let f: Vec<String> = found.iter().map(finding_json).collect();
        let _ = writeln!(
            out,
            "{{\"input\":{},\"ok\":{},\"hidden_tag_text\":{},\"findings\":[{}]}}",
            json_str(label),
            found.is_empty(),
            hidden.as_deref().map_or("null".into(), json_str),
            f.join(",")
        );
    } else if found.is_empty() {
        let _ = writeln!(out, "{}: nothing hidden", shown(label));
    } else {
        for f in &found {
            let _ = writeln!(
                out,
                "{:<18} {} (index {}, utf16 {}, byte {})",
                f.kind.name(),
                finding_message(f),
                f.index,
                f.utf16,
                f.byte
            );
        }
        if let Some(h) = hidden {
            let _ = writeln!(out, "hidden tag text    {}", json_str(&h));
        }
    }
    found.is_empty()
}

fn cmd_fit(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let (unit, max) = (a.unit.unwrap(), a.max.unwrap());
    let f = fit(text, unit, max, &a.opts);
    let kept = &text[..f.end];
    if a.json {
        let _ = writeln!(
            out,
            "{{\"input\":{},\"ok\":{},\"unit\":\"{}\",\"max\":{max},\"kept\":{},\"length\":{},\"end_byte\":{},\"end_utf16\":{},\"end_index\":{},\"dropped_graphemes\":{},\"stopped_at_control\":{},\"stopped_at\":{},\"findings\":[]}}",
            json_str(label),
            f.complete,
            unit.name(),
            json_str(kept),
            f.length,
            f.end,
            kept.encode_utf16().count(),
            kept.chars().count(),
            textmeasure::grapheme_count(&text[f.end..]),
            f.stopped_at_control,
            f.stopped_at.map_or("null".to_string(), |b| {
                let c = text[b..].chars().next().map_or(String::new(), u_plus);
                format!("{{\"byte\":{b},\"code_point\":\"{c}\"}}")
            })
        );
    } else {
        let _ = writeln!(out, "{kept}");
    }
    f.complete
}

/// Distinct characters of a list, in order.
fn distinct(chars: &[(usize, char)]) -> Vec<(usize, char)> {
    let mut seen = Vec::new();
    chars
        .iter()
        .filter(|&&(_, c)| {
            if seen.contains(&c) {
                false
            } else {
                seen.push(c);
                true
            }
        })
        .copied()
        .collect()
}

fn few(chars: &[(usize, char)]) -> String {
    let shown: Vec<String> = chars.iter().take(3).map(|&(_, c)| char_label(c)).collect();
    let more = if chars.len() > 3 { format!(" and {} more", chars.len() - 3) } else { String::new() };
    format!("{}{more}", shown.join(", "))
}

fn column_unit_name(u: ColumnUnit) -> &'static str {
    match u {
        ColumnUnit::CodePoints => "characters",
        ColumnUnit::Utf16 => "UTF-16 units",
        ColumnUnit::Utf8 => "bytes",
    }
}

/// The first character a column cannot store, and whether the text is over
/// Oracle's 4,000 bytes.
fn column_problem(text: &str, col: Column) -> Option<String> {
    let bad = text.char_indices().find(|&(_, c)| match col {
        Column::MysqlUtf8mb3 => (c as u32) > 0xFFFF,
        Column::Postgres => c == '\0',
        _ => false,
    });
    if let Some((_, c)) = bad {
        return Some(format!("cannot store {}", char_label(c)));
    }
    let oracle = matches!(col, Column::OracleByte | Column::OracleChar);
    if oracle && text.len() > column::ORACLE_MAX_BYTES {
        return Some(format!("{} bytes: over Oracle's {}", text.len(), column::ORACLE_MAX_BYTES));
    }
    if col == Column::OracleNvarchar2 && text.encode_utf16().count() > column::ORACLE_MAX_BYTES / 2 {
        return Some(format!("over NVARCHAR2's {} units", column::ORACLE_MAX_BYTES / 2));
    }
    None
}

fn cmd_platforms(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let x = textmeasure::x::shared().parse(text);
    let s = sms(text);
    let cp = distinct(&legacy::unrepresentable(text, Legacy::Cp949));
    let ek = distinct(&legacy::unrepresentable(text, Legacy::EucKr));
    let cps = |v: &[(usize, char)]| v.iter().map(|&(_, c)| format!("\"{}\"", u_plus(c))).collect::<Vec<_>>().join(",");
    if a.json {
        let cols: Vec<String> = Column::ALL
            .iter()
            .map(|&col| {
                let problem = column_problem(text, col);
                format!(
                    "\"{}\":{{\"unit\":\"{}\",\"length\":{},\"storable\":{},\"problem\":{}}}",
                    col.name(),
                    column_unit_name(col.unit()),
                    column::column_length(text, col),
                    problem.is_none(),
                    problem.as_deref().map_or("null".to_string(), json_str)
                )
            })
            .collect();
        let _ = writeln!(
            out,
            "{{\"input\":{},\"ok\":true,\"x\":{},\"sms\":{},\"cp949\":{{\"bytes\":{},\"missing\":[{}],\"form_bytes\":{}}},\"euc_kr\":{{\"bytes\":{},\"missing\":[{}]}},\"columns\":{{{}}},\"findings\":[]}}",
            json_str(label),
            match &x {
                Ok(p) => x_json(p),
                Err(e) => format!("{{\"weighted_length\":null,\"error\":{}}}", json_str(&x_error(*e))),
            },
            sms_json(&s),
            opt_num(legacy::bytes(text, Legacy::Cp949)),
            cps(&cp),
            legacy::form_bytes(text),
            opt_num(legacy::bytes(text, Legacy::EucKr)),
            cps(&ek),
            cols.join(",")
        );
        return true;
    }
    let mut lines = vec![format!("{:<23}{}", "text", shown(text))];
    lines.push(format!("{:<23}{}", "x", x.as_ref().map_or_else(|e| x_error(*e), x_line)));
    lines.push(format!("{:<23}{}", "sms", sms_line(&s)));
    lines.push(format!(
        "{:<23}{}",
        "cp949",
        match legacy::bytes(text, Legacy::Cp949) {
            Some(b) => format!("{b} bytes"),
            None => format!(
                "- lacks {}; a form on an EUC-KR page sends {} bytes (&#N; for those)",
                few(&cp),
                legacy::form_bytes(text)
            ),
        }
    ));
    lines.push(format!(
        "{:<23}{}",
        "euc_kr",
        match legacy::bytes(text, Legacy::EucKr) {
            Some(b) => format!("{b} bytes"),
            None => format!("- lacks {}", few(&ek)),
        }
    ));
    for col in Column::ALL {
        let n = column::column_length(text, col);
        let what = match column_problem(text, col) {
            Some(p) => format!("{n} {}; {p}", column_unit_name(col.unit())),
            None => format!("{n} {}: fits {}", column_unit_name(col.unit()), col.declaration(n.max(1))),
        };
        lines.push(format!("{:<23}{what}", col.name()));
    }
    let _ = writeln!(out, "{}", lines.join("\n"));
    true
}

fn conformance(path: &str) -> i32 {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| fatal(format_args!("{path}: {e}")));
    let (mut n, mut bad) = (0, 0);
    for line in text.lines() {
        let body = line.split('#').next().unwrap_or("").trim();
        if body.is_empty() {
            continue;
        }
        let mut expected: Vec<String> = Vec::new();
        let mut cur = String::new();
        for tok in body.split_whitespace() {
            match tok {
                "÷" => {
                    if !cur.is_empty() {
                        expected.push(std::mem::take(&mut cur));
                    }
                }
                "×" => {}
                h => match u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
                    Some(c) => cur.push(c),
                    None => fatal(format_args!("{path}: bad code point '{h}'")),
                },
            }
        }
        let s = expected.concat();
        let got: Vec<&str> = graphemes(&s).collect();
        n += 1;
        if got != expected {
            bad += 1;
            println!("FAIL {body}");
        }
    }
    println!("conformance: {}/{n} GraphemeBreakTest cases", n - bad);
    if bad == 0 && n > 0 { 0 } else { 1 }
}

fn decode_hex(line: &str) -> Option<String> {
    line.split_whitespace().map(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32)).collect()
}

/// Compares against recorded oracle output (research/textmeasure/oracle/live.sh).
fn selftest(corpus: &str, icu: &str, wcw: &str) -> i32 {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_else(|e| fatal(format_args!("{p}: {e}")));
    let (c, i, w) = (read(corpus), read(icu), read(wcw));
    let (c, i, w): (Vec<&str>, Vec<&str>, Vec<&str>) = (c.lines().collect(), i.lines().collect(), w.lines().collect());
    if c.len() != i.len() || c.len() != w.len() {
        fatal("selftest: the three files have different line counts");
    }
    let narrow = Options::default();
    let wide = Options { ambiguous_wide: true };
    let (mut gbad, mut wbad, mut differ) = (0, 0, 0);
    for k in 0..c.len() {
        let s = decode_hex(c[k]).unwrap_or_else(|| fatal(format_args!("{corpus}:{}: bad line", k + 1)));
        let seg: Vec<String> = graphemes(&s).map(|g| g.chars().count().to_string()).collect();
        if seg.join(" ") != i[k] {
            gbad += 1;
            if gbad <= 10 {
                println!("grapheme {}: ours {} icu {}", c[k], seg.join(" "), i[k]);
            }
        }
        let ours = format!(
            "{} {} {}",
            compat::wcswidth(&s, &narrow),
            compat::wcswidth(&s, &wide),
            compat::wcswidth_ignoring_controls(&s, &narrow)
        );
        if ours != w[k] {
            wbad += 1;
            if wbad <= 10 {
                println!("wcswidth {}: ours {ours} wcwidth {}", c[k], w[k]);
            }
        }
        if width(&s, &narrow).map_or(-1, |v| v as i64) != compat::wcswidth(&s, &narrow) {
            differ += 1;
        }
    }
    println!(
        "selftest: {} strings; graphemes differ from Intl.Segmenter: {gbad}; wcswidth differs from Python wcwidth: {wbad}; width differs from wcswidth (ZWJ, VS15): {differ}",
        c.len()
    );
    if gbad == 0 && wbad == 0 { 0 } else { 1 }
}

fn bench(args: &[String]) -> i32 {
    let quick = args.iter().any(|a| a == "--quick");
    let min_rate: f64 = match args.iter().position(|a| a == "--min-rate") {
        Some(p) => {
            args.get(p + 1).and_then(|v| v.parse().ok()).unwrap_or_else(|| usage_error("--min-rate needs a number"))
        }
        None => 0.0,
    };
    let sample = "Hello, 세계! 👨‍👩‍👧 café नमस्ते 🇰🇷 漢字 ①★ e\u{301} ";
    let text: String = sample.repeat(if quick { 4_000 } else { 40_000 });
    let mb = text.len() as f64 / 1e6;
    let o = Options::default();
    let mut worst = f64::MAX;
    for (name, f) in [
        ("graphemes", &(|s: &str| textmeasure::grapheme_count(s)) as &dyn Fn(&str) -> usize),
        ("width", &|s: &str| width(s, &o).unwrap_or(0)),
        ("measure", &|s: &str| measure(s, &o).graphemes),
        ("scan", &|s: &str| scan(s).len()),
    ] {
        let t = Instant::now();
        let mut reps = 0;
        let mut sink = 0;
        while t.elapsed().as_secs_f64() < if quick { 0.15 } else { 1.0 } {
            sink += f(&text);
            reps += 1;
        }
        let rate = mb * reps as f64 / t.elapsed().as_secs_f64();
        worst = worst.min(rate);
        println!("bench {name:<10} {rate:>8.1} MB/s ({sink} items)");
    }
    if worst < min_rate {
        println!("bench: slowest {worst:.1} MB/s is under the floor {min_rate} MB/s");
        return 1;
    }
    0
}

fn main() {
    cli::std_flags(USAGE);
    let argv: Vec<String> = std::env::args().skip(1).collect();
    match argv.first().map(String::as_str) {
        Some("conformance") => match argv.get(1) {
            Some(p) => exit(conformance(p)),
            None => usage_error("conformance needs GraphemeBreakTest.txt"),
        },
        Some("selftest") => match argv.get(1..4) {
            Some([c, i, w]) => exit(selftest(c, i, w)),
            _ => usage_error("selftest needs CORPUS ICU WCWIDTH"),
        },
        Some("bench") => exit(bench(&argv[1..])),
        _ => {}
    }
    let a = parse(argv);
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let mut all_ok = true;
    let inputs = inputs(&a);
    for (k, (label, text)) in inputs.iter().enumerate() {
        if k > 0 && !a.json && matches!(a.cmd, Cmd::Count | Cmd::Graphemes | Cmd::Platforms) {
            let _ = writeln!(out);
        }
        let ok = match a.cmd {
            Cmd::Count => cmd_count(&a, label, text, &mut out),
            Cmd::Graphemes => cmd_graphemes(&a, label, text, &mut out),
            Cmd::Scan => cmd_scan(&a, label, text, &mut out),
            Cmd::Fit => cmd_fit(&a, label, text, &mut out),
            Cmd::Platforms => cmd_platforms(&a, label, text, &mut out),
        };
        all_ok &= ok;
    }
    if out.flush().is_err() {
        exit(2);
    }
    exit(if all_ok { 0 } else { 1 });
}
