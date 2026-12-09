//! Text length: how long a text is in every unit that code, platforms and
//! databases count, whether it fits a limit there, and where to cut it.
//!
//! - `text_measure`: UTF-8 bytes, UTF-16 code units, code points, grapheme
//!   clusters, terminal cells and line breaks; for each target (one of those
//!   units, an X post, an SMS, CP949 / EUC-KR bytes, a database column type)
//!   the length, whether it fits the limit and what the platform does when it
//!   does not (the database's error, the character it refuses, the trailing
//!   blanks it drops), the longest start of the text that fits, cut between
//!   grapheme clusters and given as an index in every language's string
//!   units, and the invisible, bidi and control characters in the text.
//!
//! Engine: `textmeasure`, checked against GraphemeBreakTest and
//! `Intl.Segmenter` (Unicode 17.0), Python `wcwidth`, twitter-text 3.1.0,
//! two SMS calculators, CPython's `cp949` / `euc_kr` codecs, Chromium form
//! submission and 6,592 inserts into MySQL, PostgreSQL, SQL Server and
//! Oracle; this tool's own tests replay those recordings through the tool.

use crate::val::{arr, b, get, get_bool, get_str, get_usize, n, null, obj, opt_s, plural, s};
use mcpserve::{Json, Tool, ToolResult};
use textmeasure::column::{self, Column, ColumnUnit, Outcome};
use textmeasure::legacy::{self, Legacy};
use textmeasure::sms::Encoding;
use textmeasure::{Fit, Kind, Measure, Options, Unit};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![text_measure()]
}

/// Longest text accepted, in code points (the input schema's `maxLength`).
pub const MAX_TEXT: usize = 100_000;
/// Most targets in one call.
pub const MAX_TARGETS: usize = 24;
/// Largest limit accepted.
pub const MAX_LIMIT: usize = 1_000_000_000;
/// Characters listed per list (hidden, refused, not in GSM); the rest are counted.
pub const MAX_LISTED: usize = 20;
/// Grapheme clusters shown on each side of a cut.
pub const CONTEXT: usize = 10;
/// An `sms` limit this large is a character count given where a number of
/// messages belongs.
pub const SMS_LIMIT_SUSPICIOUS: usize = 50;

/// Names that do not say which unit counts. Each is refused with the units
/// it could mean, so that the caller names the one the checking code uses.
const AMBIGUOUS: &[(&[&str], &str)] = &[
    (
        &["chars", "char", "characters", "character", "length", "len", "letters", "count", "size"],
        "\"characters\" is counted differently by every language and platform: utf16 (JavaScript .length, HTML maxlength, Java, C#), code_points (Python len, MySQL CHAR_LENGTH, PostgreSQL char_length) or graphemes (what a reader counts, Swift String.count). Name the unit of the code or system that enforces the limit",
    ),
    (
        &["varchar", "db", "database", "sql", "column", "nvarchar_or_varchar"],
        "a column's length unit depends on the database and type: mysql_utf8mb4, mysql_utf8mb3, postgres, sqlserver_nvarchar, sqlserver_varchar_utf8, oracle_byte, oracle_char, oracle_nvarchar2",
    ),
    (
        &["sqlserver", "mssql", "sql_server"],
        "SQL Server counts nvarchar(n) in UTF-16 units (sqlserver_nvarchar) and varchar(n) with a _UTF8 collation in bytes (sqlserver_varchar_utf8)",
    ),
    (
        &["euc", "korean", "hangul", "ks_x_1001", "ksc5601"],
        "Korean legacy encodings: cp949 (CP949 / Windows-949, what browsers send for pages labelled EUC-KR) or euc_kr (strict KS X 1001, 2,350 Hangul syllables)",
    ),
];

/// Platforms and systems that are not modelled, and what to do instead of
/// passing a covered name for them.
const NOT_COVERED: &[(&[&str], &str)] = &[
    (
        &["kr_sms", "lms", "mms", "kakao", "kakaotalk", "alimtalk"],
        "Korean SMS / LMS / KakaoTalk message limits are set by the sending service, which states them in bytes or characters of its own counting; the sms target is GSM 03.38 / 3GPP segmentation. If the service counts EUC-KR or CP949 bytes, use cp949 (or euc_kr) with its limit",
    ),
    (
        &["mariadb"],
        "MariaDB was not checked; mysql_utf8mb4 is MySQL 8.4's behaviour",
    ),
    (
        &["sqlite"],
        "SQLite does not enforce VARCHAR(n) lengths at all (the declared length is ignored)",
    ),
    (
        &["mastodon", "threads", "bluesky", "bsky", "linkedin", "facebook", "instagram", "youtube", "tiktok", "discord", "slack", "telegram", "line"],
        "this platform's counting is not modelled; if you know which unit it counts (graphemes, code_points, utf16, utf8), pass that unit with the platform's limit",
    ),
    (
        &["excel", "xlsx", "sheets"],
        "spreadsheet cell limits are not modelled; if you know the unit (Excel counts UTF-16 units in a cell), pass it with the limit",
    ),
];

/// Extra names for units, beyond `Unit::from_name`.
fn alias(name: &str) -> Option<Unit> {
    Some(match name {
        "html_maxlength" | "maxlength" | "javascript" | "java" | "csharp" | "c#" | "dotnet" | "kotlin" | "typescript" | "ts" | "utf_16" => Unit::Utf16,
        "rust" | "go" | "golang" | "content_length" | "utf_8" => Unit::Utf8,
        "rust_chars" | "unicode_scalars" | "scalars" | "char_length" | "code_point" => Unit::CodePoints,
        "swift" | "intl_segmenter" | "segmenter" | "extended_grapheme_clusters" | "user_perceived" => Unit::Graphemes,
        "wcwidth" | "terminal" | "terminal_width" | "display_width" => Unit::Width,
        "tweet" | "x_twitter" | "twitter_text" => Unit::X,
        "gsm" | "sms_segments" | "text_message" => Unit::Sms,
        "mysql_utf8mb4_varchar" => Unit::Column(Column::MysqlUtf8mb4),
        "postgres_varchar" | "postgresql_varchar" => Unit::Column(Column::Postgres),
        "oracle_varchar2_byte" | "varchar2_byte" | "varchar2_n_byte" => Unit::Column(Column::OracleByte),
        "oracle_varchar2_char" | "varchar2_char" | "varchar2_n_char" => Unit::Column(Column::OracleChar),
        _ => return None,
    })
}

const TARGET_LIST: &str = "units utf8, utf16, code_points, graphemes, width; platforms x (X / Twitter weighted length), sms (number of messages), cp949, euc_kr; database columns mysql_utf8mb4, mysql_utf8mb3, postgres, sqlserver_nvarchar, sqlserver_varchar_utf8, oracle_byte, oracle_char, oracle_nvarchar2";

/// A target name, as the caller wrote it, to a unit.
fn parse_target(name: &str) -> Result<Unit, String> {
    let l = name.trim().to_ascii_lowercase().replace(['-', ' ', '.', '(', ')'], "_");
    let l = l.trim_matches('_');
    if let Some((_, why)) = AMBIGUOUS.iter().find(|(names, _)| names.contains(&l)) {
        return Err(format!("target {name:?} is ambiguous: {why}."));
    }
    if let Some(u) = alias(l).or_else(|| Unit::from_name(l)) {
        return Ok(u);
    }
    let hint = NOT_COVERED.iter().find(|(names, _)| names.contains(&l)).map(|(_, why)| format!(" {why}."));
    Err(format!("target {name:?} is not covered.{} Targets: {TARGET_LIST}.", hint.unwrap_or_default()))
}

// ---------------------------------------------------------------------------
// schemas
// ---------------------------------------------------------------------------

fn input_schema() -> String {
    let target_name = obj(vec![
        ("type", s("string")),
        ("minLength", n(1)),
        ("description", s(format!("A unit, platform or column type: {TARGET_LIST}."))),
    ]);
    let limit = |what: &str| {
        obj(vec![("type", s("integer")), ("minimum", n(0)), ("maximum", n(MAX_LIMIT)), ("description", s(what))])
    };
    let schema = obj(vec![
        ("type", s("object")),
        (
            "properties",
            obj(vec![
                (
                    "text",
                    obj(vec![
                        ("type", s("string")),
                        ("maxLength", n(MAX_TEXT)),
                        ("description", s("The text exactly as the program will receive it: escapes decoded, line breaks as they are sent (a browser form sends CRLF).")),
                    ]),
                ),
                (
                    "targets",
                    obj(vec![
                        ("type", s("array")),
                        ("maxItems", n(MAX_TARGETS)),
                        (
                            "items",
                            obj(vec![(
                                "anyOf",
                                arr(vec![
                                    target_name.clone(),
                                    obj(vec![
                                        ("type", s("object")),
                                        (
                                            "properties",
                                            obj(vec![
                                                ("target", target_name),
                                                ("limit", limit("This target's limit, in its unit (see limit).")),
                                            ]),
                                        ),
                                        ("required", arr(vec![s("target")])),
                                        ("additionalProperties", b(false)),
                                    ]),
                                ]),
                            )]),
                        ),
                        (
                            "description",
                            s("Where the text has to fit: a name, or {\"target\": name, \"limit\": n} for a limit of its own. Default: every platform and column type (x, sms, cp949, euc_kr and the eight columns), each with its own limit or none. Name the unit of the code that enforces the limit: HTML maxlength and JavaScript count utf16, Python len counts code_points, a database column counts in its own unit."),
                        ),
                    ]),
                ),
                (
                    "limit",
                    limit("The limit for every target without one of its own: bytes, units, code points, clusters or cells for the units; n of the column declaration (VARCHAR(n), nvarchar(n), VARCHAR2(n BYTE|CHAR)); bytes for cp949 / euc_kr. x has its own limit 280 and sms 1 message unless the target gives another; an sms limit counts messages, not characters."),
                ),
                (
                    "ambiguous_wide",
                    obj(vec![
                        ("type", s("boolean")),
                        ("description", s("Count East Asian Ambiguous characters (①, ★, °, Greek, Cyrillic, box drawing) as 2 terminal cells, as CJK terminals and fonts do. Default false (1 cell).")),
                    ]),
                ),
            ]),
        ),
        ("required", arr(vec![s("text")])),
        ("additionalProperties", b(false)),
    ]);
    mcpserve::json::to_string(&schema)
}

const CHAR_AT: &str = r#"{"type":"object","properties":{"char":{"type":"string"},"code_point":{"type":"string","description":"U+XXXX."},"name":{"type":["string","null"],"description":"Unicode name, for the characters the engine names (controls, invisible, bidi, spaces, ASCII)."},"byte":{"type":"integer","description":"UTF-8 byte offset (Rust, Go)."},"utf16":{"type":"integer","description":"UTF-16 index (JavaScript, Java, C#)."},"index":{"type":"integer","description":"Code point index (Python)."}},"required":["char","code_point","name","byte","utf16","index"],"additionalProperties":false}"#;

fn output_schema() -> String {
    let hidden_item = CHAR_AT.replacen(
        r#""index":{"type":"integer","description":"Code point index (Python)."}},"required":["char","code_point","name","byte","utf16","index"]"#,
        r#""index":{"type":"integer","description":"Code point index (Python)."},"kind":{"type":"string","enum":["bidi","tag","variation_selector","invisible","control","space","private_use","noncharacter","unassigned"]}},"required":["char","code_point","name","byte","utf16","index","kind"]"#,
        1,
    );
    format!(
        r#"{{"type":"object","properties":{{
"unicode":{{"type":"string","description":"The Unicode version of the tables."}},
"ambiguous_wide":{{"type":"boolean"}},
"lengths":{{"type":"object","properties":{{
  "utf8":{{"type":"integer","description":"UTF-8 bytes: Rust str::len, Go len, Python len(s.encode()), MySQL LENGTH, HTTP Content-Length."}},
  "utf16":{{"type":"integer","description":"UTF-16 code units: JavaScript .length, HTML maxlength, Java and C# String.length."}},
  "code_points":{{"type":"integer","description":"Unicode code points: Python len, Rust chars().count(), PostgreSQL char_length, MySQL CHAR_LENGTH."}},
  "graphemes":{{"type":"integer","description":"Extended grapheme clusters (UAX #29): what a reader counts as characters, Swift String.count, Intl.Segmenter."}},
  "width":{{"type":["integer","null"],"description":"Terminal cells (wcwidth); null when the text has C0/C1 control characters."}},
  "width_ignoring_controls":{{"type":"integer"}},
  "line_breaks":{{"type":"integer","description":"LF, CR and CRLF, each counted once; a browser form submits each as CRLF."}}
}},"required":["utf8","utf16","code_points","graphemes","width","width_ignoring_controls","line_breaks"],"additionalProperties":false}},
"targets":{{"type":"array","items":{{"type":"object","properties":{{
  "target":{{"type":"string","description":"The target's canonical name."}},
  "counts":{{"type":"string","description":"What length and limit count."}},
  "length":{{"type":["integer","null"],"description":"The text's length in the target's unit; null when the target cannot represent or measure the text."}},
  "limit":{{"type":["integer","null"],"description":"The limit applied (x defaults to 280, sms to 1 message); null when none was given."}},
  "fits":{{"type":["boolean","null"],"description":"The platform accepts the text within the limit (a column that drops trailing blanks or stores NULL accepts it); null when there is no limit to check."}},
  "outcome":{{"type":"string","enum":["measured","fits","over","trimmed","stored_as_null","refused","unmeasurable"],"description":"measured: no limit; trimmed: the column stores the text without its excess trailing blanks, no error; stored_as_null: Oracle stores '' as NULL; refused: the target cannot hold a character of the text; unmeasurable: the unit has no value for this text."}},
  "message":{{"type":"string"}},
  "error":{{"type":["string","null"],"description":"The error the database raises."}},
  "refused":{{"type":"array","items":{char_at},"description":"Distinct characters the target cannot hold, first occurrence each."}},
  "cut":{{"anyOf":[{{"type":"null"}},{{"type":"object","properties":{{
    "byte":{{"type":"integer","description":"Keep the first this many UTF-8 bytes: Rust &s[..byte], Go s[:byte]."}},
    "utf16":{{"type":"integer","description":"Keep this many UTF-16 units: JavaScript s.slice(0, utf16), Java s.substring(0, utf16)."}},
    "index":{{"type":"integer","description":"Keep this many code points: Python s[:index]."}},
    "graphemes":{{"type":"integer","description":"Grapheme clusters kept."}},
    "length":{{"type":"integer","description":"Length of the kept text in the target's unit."}},
    "dropped_graphemes":{{"type":"integer"}},
    "stopped_before":{{"anyOf":[{{"type":"null"}},{char_at}],"description":"The cut stopped before a character the target cannot hold or count."}},
    "before":{{"type":"string","description":"The last grapheme clusters kept."}},
    "after":{{"type":"string","description":"The first grapheme clusters cut off."}}
  }},"required":["byte","utf16","index","graphemes","length","dropped_graphemes","stopped_before","before","after"],"additionalProperties":false}}],"description":"The longest start of the text that fits, ending between grapheme clusters (never inside an emoji, an accented letter, a Hangul syllable or a conjunct; for x never inside a URL); null when the text fits or no limit was given."}},
  "x":{{"type":"object","properties":{{"urls":{{"type":"integer","description":"URLs, each weighing 23."}},"emoji":{{"type":"integer","description":"Emoji sequences, each weighing 2."}},"normalized":{{"type":"boolean","description":"NFC normalization (applied by X first) changed the text."}}}},"required":["urls","emoji","normalized"],"additionalProperties":false}},
  "sms":{{"type":"object","properties":{{"encoding":{{"type":"string","enum":["GSM-7","UCS-2"]}},"units":{{"type":"integer","description":"Septets (GSM-7; extension characters count 2) or UTF-16 units (UCS-2)."}},"per_message":{{"type":"integer","description":"160 or 70 for one message, 153 or 67 each when split."}},"remaining":{{"type":"integer","description":"Units left in the last message."}},"non_gsm":{{"type":"array","items":{char_at},"description":"Distinct characters outside GSM 03.38 that force UCS-2."}}}},"required":["encoding","units","per_message","remaining","non_gsm"],"additionalProperties":false}},
  "stored":{{"type":"object","properties":{{"byte":{{"type":"integer"}},"utf16":{{"type":"integer"}},"index":{{"type":"integer"}}}},"required":["byte","utf16","index"],"additionalProperties":false,"description":"trimmed: the start of the text the column keeps, as a byte, UTF-16 and code point length."}},
  "form_bytes":{{"type":"integer","description":"cp949: bytes a form on a page labelled EUC-KR submits (each character CP949 lacks as &#N;, each line break as CRLF)."}},
  "textarea":{{"type":"object","properties":{{"length":{{"type":"integer","description":"What <textarea maxlength> counts: UTF-16 units with each line break as 1."}},"submitted":{{"type":"integer","description":"UTF-16 units the form submits: each line break as CRLF."}}}},"required":["length","submitted"],"additionalProperties":false}}
}},"required":["target","counts","length","limit","fits","outcome","message","error","refused","cut"],"additionalProperties":false}}}},
"hidden":{{"type":"array","items":{hidden_item},"description":"Characters a reader cannot see or that change what they see (at most {max_listed}): bidi controls, tag characters, invisible and control characters, unusual spaces, private use, noncharacters, unassigned."}},
"hidden_total":{{"type":"integer"}},
"hidden_tag_text":{{"type":["string","null"],"description":"ASCII hidden in tag characters (U+E0020..U+E007E), decoded."}}
}},"required":["unicode","ambiguous_wide","lengths","targets","hidden","hidden_total","hidden_tag_text"],"additionalProperties":false}}"#,
        char_at = CHAR_AT,
        hidden_item = hidden_item,
        max_listed = MAX_LISTED,
    )
}

fn text_measure() -> Tool {
    Tool::new(
        "text_measure",
        "How long a text is in each unit, and whether it fits a limit",
        "Count a text exactly, in the unit that matters, and check it against a limit: UTF-8 bytes, UTF-16 units (JavaScript .length, HTML maxlength), code points (Python len), grapheme clusters (what a reader sees), terminal cells, and platforms: X weighted length (URLs 23, emoji and Hangul 2), SMS messages (GSM-7 160/153 or UCS-2 70/67), CP949/EUC-KR bytes, and what an INSERT into MySQL, PostgreSQL, SQL Server or Oracle VARCHAR(n)/nvarchar(n)/VARCHAR2(n BYTE|CHAR) does (error, refused character, trailing blanks dropped). Call it instead of counting whenever you write or check a length limit (maxlength, .length, len, VARCHAR(n), a tweet, an SMS, a title or byte limit), truncate text, size a column, or are asked how many characters or bytes something is: models cannot count characters, an emoji is 1 grapheme, 2 UTF-16 units and 4 bytes, one curly quote makes an SMS UCS-2. When the text is over, it returns where to cut, between grapheme clusters, as a byte, JavaScript and Python index. It also lists invisible and bidi characters. Unicode 17.0; checked against Intl.Segmenter, Python wcwidth, twitter-text 3.1.0, SMS calculators, CPython codecs and the four databases.",
        &input_schema(),
        run,
    )
    .output_schema(&output_schema())
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

fn u_plus(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

/// `U+200B ZERO WIDTH SPACE`, or `U+1F600 😀` for characters without a name.
fn char_label(c: char) -> String {
    match textmeasure::name(c) {
        Some(name) => format!("{} {name}", u_plus(c)),
        None if c.is_control() => u_plus(c),
        None => format!("{} {c}", u_plus(c)),
    }
}

fn char_at(text: &str, byte: usize, c: char) -> Json {
    let before = &text[..byte];
    obj(vec![
        ("char", s(c.to_string())),
        ("code_point", s(u_plus(c))),
        ("name", opt_s(textmeasure::name(c))),
        ("byte", n(byte)),
        ("utf16", n(before.encode_utf16().count())),
        ("index", n(before.chars().count())),
    ])
}

/// Distinct characters of a `(byte, char)` list, first occurrence each.
fn distinct(chars: &[(usize, char)]) -> Vec<(usize, char)> {
    let mut seen: Vec<char> = Vec::new();
    let mut out = Vec::new();
    for &(i, c) in chars {
        if !seen.contains(&c) {
            seen.push(c);
            out.push((i, c));
        }
    }
    out
}

/// `U+1F600 😀 and U+B620 똠`, `U+1F600 😀, U+B620 똠 and 3 more`.
fn few(chars: &[(usize, char)]) -> String {
    let shown: Vec<String> = chars.iter().take(2).map(|&(_, c)| char_label(c)).collect();
    if chars.len() > 2 {
        return format!("{} and {} more", shown.join(", "), chars.len() - 2);
    }
    join_and(&shown)
}

/// `a`, `a and b`, `a, b and c`.
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}

/// The text quoted, with the characters `scan` reports (other than spaces)
/// and line breaks, tabs and controls written as escapes. Long texts are
/// shortened to their first grapheme clusters.
pub fn shown(text: &str, max_graphemes: usize) -> String {
    let hidden: Vec<usize> = textmeasure::scan(text).iter().filter(|f| f.kind != Kind::Space).map(|f| f.byte).collect();
    let bounds = textmeasure::grapheme_boundaries(text);
    let total = bounds.len() - 1;
    let end = if total > max_graphemes { bounds[max_graphemes] } else { text.len() };
    let mut o = String::from("\"");
    for (i, c) in text[..end].char_indices() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c.is_control() || hidden.binary_search(&i).is_ok() => o.push_str(&format!("\\u{{{:X}}}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    if end < text.len() {
        o.push_str(&format!("... ({} grapheme clusters)", total));
    }
    o
}

fn fmt_num(v: usize) -> String {
    let d = v.to_string();
    let mut out = String::new();
    for (i, ch) in d.chars().enumerate() {
        if i > 0 && (d.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn column_unit_name(u: ColumnUnit) -> &'static str {
    match u {
        ColumnUnit::CodePoints => "characters (code points)",
        ColumnUnit::Utf16 => "UTF-16 code units",
        ColumnUnit::Utf8 => "UTF-8 bytes",
    }
}

fn column_unit_short(u: ColumnUnit, v: usize) -> String {
    match u {
        ColumnUnit::CodePoints => plural(v, "character", "characters"),
        ColumnUnit::Utf16 => plural(v, "UTF-16 unit", "UTF-16 units"),
        ColumnUnit::Utf8 => plural(v, "byte", "bytes"),
    }
}

/// What a unit counts.
fn counts(unit: Unit) -> &'static str {
    match unit {
        Unit::Utf8 => "UTF-8 bytes",
        Unit::Utf16 => "UTF-16 code units",
        Unit::CodePoints => "code points",
        Unit::Graphemes => "grapheme clusters",
        Unit::Width => "terminal cells",
        Unit::X => "X weighted length",
        Unit::Sms => "SMS messages",
        Unit::Cp949 => "CP949 bytes",
        Unit::EucKr => "EUC-KR bytes",
        Unit::Column(c) => column_unit_name(c.unit()),
        _ => "units",
    }
}

/// A length in a base unit, with who counts that way (the summary's first
/// sentence; the output schema lists every counter).
fn base_phrase(unit: Unit, v: usize) -> String {
    match unit {
        Unit::Utf8 => format!("{} (Rust/Go len)", plural(v, "UTF-8 byte", "UTF-8 bytes")),
        Unit::Utf16 => format!("{} (JavaScript .length, HTML maxlength)", plural(v, "UTF-16 unit", "UTF-16 units")),
        Unit::CodePoints => format!("{} (Python len)", plural(v, "code point", "code points")),
        Unit::Graphemes => format!("{} (what a reader sees)", plural(v, "grapheme cluster", "grapheme clusters")),
        Unit::Width => plural(v, "terminal cell", "terminal cells"),
        _ => v.to_string(),
    }
}

/// A length in a base unit: `18 UTF-16 units`.
fn plain(unit: Unit, v: usize) -> String {
    match unit {
        Unit::Utf8 => plural(v, "UTF-8 byte", "UTF-8 bytes"),
        Unit::Utf16 => plural(v, "UTF-16 unit", "UTF-16 units"),
        Unit::CodePoints => plural(v, "code point", "code points"),
        Unit::Graphemes => plural(v, "grapheme cluster", "grapheme clusters"),
        _ => plural(v, "terminal cell", "terminal cells"),
    }
}

// ---------------------------------------------------------------------------
// one target
// ---------------------------------------------------------------------------

/// The result for one target before it becomes JSON.
struct Eval {
    unit: Unit,
    length: Option<usize>,
    limit: Option<usize>,
    outcome: &'static str,
    message: String,
    error: Option<&'static str>,
    refused: Vec<(usize, char)>,
    cut: Option<Fit>,
    extra: Vec<(&'static str, Json)>,
}

impl Eval {
    fn new(unit: Unit, limit: Option<usize>) -> Eval {
        Eval {
            unit,
            length: None,
            limit,
            outcome: "measured",
            message: String::new(),
            error: None,
            refused: Vec::new(),
            cut: None,
            extra: Vec::new(),
        }
    }

    fn fits(&self) -> Option<bool> {
        match self.outcome {
            "measured" => None,
            "fits" | "trimmed" | "stored_as_null" => Some(true),
            "unmeasurable" => self.limit.map(|_| false),
            _ => Some(false),
        }
    }

    /// Compare a length with the limit: `fits` or `over`, the message tail.
    fn check(&mut self, v: usize, what: &str) {
        self.length = Some(v);
        match self.limit {
            None => self.outcome = "measured",
            Some(l) if v <= l => {
                self.outcome = "fits";
                self.message.push_str(&format!("; fits {l} ({} left)", l - v));
            }
            Some(l) => {
                self.outcome = "over";
                self.message.push_str(&format!("; over {l}{what} by {}", v - l));
            }
        }
    }
}

fn evaluate(text: &str, m: &Measure, unit: Unit, limit: Option<usize>, opts: &Options) -> Eval {
    let mut e = Eval::new(unit, limit);
    match unit {
        Unit::X => x_target(text, &mut e),
        Unit::Sms => sms_target(text, &mut e),
        Unit::Cp949 | Unit::EucKr => legacy_target(text, &mut e),
        Unit::Column(col) => column_target(text, col, &mut e),
        _ => base_target(text, m, &mut e),
    }
    let cut_needed = e.limit.is_some() && !text.is_empty() && matches!(e.outcome, "over" | "refused" | "unmeasurable");
    // An X text that cannot be weighed has no prefix to search either.
    let weighable = !(unit == Unit::X && e.outcome == "unmeasurable");
    if cut_needed && weighable {
        e.cut = Some(textmeasure::fit(text, unit, e.limit.unwrap_or(0), opts));
    }
    e
}

fn base_target(text: &str, m: &Measure, e: &mut Eval) {
    match m.get(e.unit) {
        Some(v) => {
            e.message = plain(e.unit, v);
            e.check(v, "");
        }
        None => {
            // Width with C0/C1 controls.
            e.outcome = "unmeasurable";
            e.refused = distinct(&text.char_indices().filter(|&(_, c)| c != '\0' && is_c0_c1(c)).collect::<Vec<_>>());
            e.message = format!(
                "no terminal width: {} {} no width ({} without them)",
                few(&e.refused),
                if e.refused.len() == 1 { "is a control character with" } else { "are control characters with" },
                plural(m.width_ignoring_controls, "cell", "cells")
            );
        }
    }
    if e.unit == Unit::Utf16 && m.line_breaks > 0 {
        let crlf = text.matches("\r\n").count();
        let field = m.utf16 - crlf;
        let submitted = field + m.line_breaks;
        e.extra.push(("textarea", obj(vec![("length", n(field)), ("submitted", n(submitted))])));
        e.message.push_str(&format!(
            "; a <textarea maxlength> counts {field} (each line break as 1) and the form submits {submitted} (each line break as CRLF)"
        ));
        if let Some(l) = e.limit {
            if field <= l && submitted > l {
                e.message.push_str(&format!(": the browser accepts it, a server checking {l} UTF-16 units rejects it"));
            }
        }
    }
}

fn is_c0_c1(c: char) -> bool {
    let u = c as u32;
    u < 0x20 || (0x7F..0xA0).contains(&u)
}

fn x_target(text: &str, e: &mut Eval) {
    let limit = e.limit.unwrap_or(280);
    e.limit = Some(limit);
    match textmeasure::x::shared().parse(text) {
        Err(err) => {
            e.outcome = "unmeasurable";
            e.message = match err {
                textmeasure::x::Error::Budget => "cannot be weighed: the URL search ran out of steps (a very long run of domain characters)".to_string(),
                textmeasure::x::Error::PunycodeOverflow => {
                    "cannot be weighed: a domain label overflows punycode, where twitter-text throws".to_string()
                }
                #[allow(unreachable_patterns)]
                _ => "cannot be weighed".to_string(),
            };
        }
        Ok(p) => {
            let w = p.weighted_length as usize;
            let mut parts = Vec::new();
            if !p.urls.is_empty() {
                parts.push(format!("{} at 23", plural(p.urls.len(), "URL", "URLs")));
            }
            if p.emoji > 0 {
                parts.push(format!("{} at 2", plural(p.emoji, "emoji", "emoji")));
            }
            e.message = format!("{w} weighted");
            if !parts.is_empty() {
                e.message.push_str(&format!(" ({})", parts.join(", ")));
            }
            e.extra.push((
                "x",
                obj(vec![("urls", n(p.urls.len())), ("emoji", n(p.emoji)), ("normalized", b(p.normalized))]),
            ));
            if let Some(ch) = p.invalid_char {
                e.length = Some(w);
                e.outcome = "refused";
                let byte = text.char_indices().find(|&(_, c)| c == ch).map_or(0, |(i, _)| i);
                e.refused = vec![(byte, ch)];
                e.message.push_str(&format!("; X refuses a post that holds {}", char_label(ch)));
            } else if text.is_empty() {
                e.length = Some(0);
                e.outcome = "refused";
                e.message.push_str("; X refuses an empty post");
            } else {
                e.check(w, "");
            }
        }
    }
}

fn sms_target(text: &str, e: &mut Eval) {
    let limit = e.limit.unwrap_or(1);
    e.limit = Some(limit);
    let m = textmeasure::sms::sms(text);
    let unit = if m.encoding == Encoding::Gsm7 { "septets" } else { "UTF-16 units" };
    let msgs = if m.segments == 1 {
        format!("1 message of up to {}", m.per_segment)
    } else {
        format!("{} messages of up to {} each", m.segments, m.per_segment)
    };
    e.message = format!("{} {} {unit}: {msgs}", m.encoding.name(), m.units);
    if !m.non_gsm.is_empty() {
        e.message.push_str(&format!(
            "; UCS-2 because {} {} not in GSM-7 (GSM-7 fits 160 per message, 153 when split)",
            few(&m.non_gsm),
            if m.non_gsm.len() == 1 { "is" } else { "are" }
        ));
    }
    let non_gsm = m.non_gsm.iter().take(MAX_LISTED).map(|&(i, c)| char_at(text, i, c)).collect();
    e.extra.push((
        "sms",
        obj(vec![
            ("encoding", s(m.encoding.name())),
            ("units", n(m.units)),
            ("per_message", n(m.per_segment)),
            ("remaining", n(m.remaining)),
            ("non_gsm", arr(non_gsm)),
        ]),
    ));
    e.length = Some(m.segments);
    if m.segments <= limit {
        e.outcome = "fits";
        e.message.push_str(&format!("; fits the limit of {}", plural(limit, "message", "messages")));
    } else {
        e.outcome = "over";
        e.message.push_str(&format!("; over the limit of {} by {}", plural(limit, "message", "messages"), m.segments - limit));
    }
}

fn legacy_target(text: &str, e: &mut Eval) {
    let (enc, name) = if e.unit == Unit::Cp949 { (Legacy::Cp949, "CP949") } else { (Legacy::EucKr, "EUC-KR (KS X 1001)") };
    let missing = distinct(&legacy::unrepresentable(text, enc));
    if enc == Legacy::Cp949 {
        e.extra.push(("form_bytes", n(legacy::form_bytes(text))));
    }
    match legacy::bytes(text, enc) {
        Some(v) => {
            e.message = plural(v, "byte", "bytes");
            e.check(v, " bytes");
        }
        None => {
            e.outcome = "refused";
            e.message = format!("{name} lacks {}", few(&missing));
            if enc == Legacy::Cp949 {
                e.message.push_str(&format!(
                    "; a form on a page labelled EUC-KR submits {} bytes, each missing character as &#N;",
                    legacy::form_bytes(text)
                ));
            } else {
                let in_cp949: Vec<(usize, char)> =
                    missing.iter().copied().filter(|&(_, c)| legacy::char_bytes(c, Legacy::Cp949).is_some()).collect();
                if !in_cp949.is_empty() {
                    let also = if in_cp949.len() == missing.len() { "" } else { " some of them:" };
                    e.message.push_str(&format!("; CP949 has{also} {}", few(&in_cp949)));
                }
            }
            e.refused = missing;
        }
    }
}

fn column_target(text: &str, col: Column, e: &mut Eval) {
    let unit = col.unit();
    let length = column::column_length(text, col);
    e.length = Some(length);
    let n_decl = e.limit.unwrap_or(length);
    let decl = col.declaration(e.limit.unwrap_or(length.max(1)));
    let ins = column::insert(text, col, n_decl);
    // Characters the column cannot hold at all, wherever they are.
    e.refused = distinct(
        &text
            .char_indices()
            .filter(|&(_, c)| match col {
                Column::MysqlUtf8mb3 => (c as u32) > 0xFFFF,
                Column::Postgres => c == '\0',
                _ => false,
            })
            .collect::<Vec<_>>(),
    );
    let len_text = column_unit_short(unit, length);
    e.error = ins.error(col);
    match ins.outcome {
        Outcome::Stored => {
            if let Some(l) = e.limit {
                e.outcome = "fits";
                e.message = format!("{len_text}: fits {decl} ({} left)", l - length);
            } else {
                e.message = format!("{len_text}: fits {decl} or longer");
                // Limits of the declaration itself (MAX_STRING_SIZE = STANDARD).
                if matches!(col, Column::OracleByte) && text.len() > column::ORACLE_MAX_BYTES {
                    e.outcome = "over";
                    e.error = Some(col.too_long_error());
                    e.message = format!("{len_text}: over Oracle's {} bytes for VARCHAR2 (MAX_STRING_SIZE = STANDARD)", fmt_num(column::ORACLE_MAX_BYTES));
                } else if col == Column::OracleNvarchar2 && length > column::ORACLE_MAX_BYTES / 2 {
                    e.outcome = "over";
                    e.error = Some(col.too_long_error());
                    e.message = format!("{len_text}: over Oracle's {} units for NVARCHAR2 (MAX_STRING_SIZE = STANDARD)", fmt_num(column::ORACLE_MAX_BYTES / 2));
                }
            }
        }
        Outcome::Trimmed { kept } => {
            e.outcome = "trimmed";
            let stored = &text[..kept];
            e.extra.push((
                "stored",
                obj(vec![("byte", n(kept)), ("utf16", n(stored.encode_utf16().count())), ("index", n(stored.chars().count()))]),
            ));
            let dropped = text[kept..].chars().count();
            let what = if text[kept..].bytes().all(|c| c == b' ') { "space" } else { "blank" };
            let note = if matches!(col, Column::MysqlUtf8mb4 | Column::MysqlUtf8mb3) { " (MySQL: Note 1265)" } else { "" };
            e.message = format!(
                "{len_text}: {decl} stores it without its last {dropped} trailing {what}{}, with no error{note}",
                if dropped == 1 { "" } else { "s" }
            );
        }
        Outcome::Null => {
            e.outcome = "stored_as_null";
            e.message = format!("{decl} stores the empty string as NULL");
        }
        Outcome::TooLong => {
            e.outcome = "over";
            let err = ins.error(col).unwrap_or("");
            if length > n_decl {
                e.message = format!("{len_text} is over {n_decl} by {}: {decl} fails with {err}", length - n_decl);
            } else {
                e.message = format!(
                    "{} bytes is over Oracle's {} bytes: {decl} fails with {err}",
                    fmt_num(text.len()),
                    fmt_num(column::ORACLE_MAX_BYTES)
                );
            }
            if col == Column::MysqlUtf8mb3 && !e.refused.is_empty() {
                e.message.push_str(&format!("; it also cannot store {}", few(&e.refused)));
            }
        }
        Outcome::Unstorable { ch, byte } => {
            e.outcome = "refused";
            e.message = format!("{decl} cannot store {}: fails with {}", char_label(ch), ins.error(col).unwrap_or(""));
            if col == Column::MysqlUtf8mb3 {
                e.message.push_str("; utf8mb4 stores it");
            }
            // The character that failed first, then the others.
            e.refused.retain(|&(_, c)| c != ch);
            e.refused.insert(0, (byte, ch));
        }
    }
}

fn eval_json(text: &str, e: &Eval) -> Json {
    let mut pairs = vec![
        ("target", s(e.unit.name())),
        ("counts", s(counts(e.unit))),
        ("length", e.length.map_or(null(), n)),
        ("limit", e.limit.map_or(null(), n)),
        ("fits", e.fits().map_or(null(), b)),
        ("outcome", s(e.outcome)),
        ("message", s(e.message.clone())),
        ("error", opt_s(e.error)),
        ("refused", arr(e.refused.iter().take(MAX_LISTED).map(|&(i, c)| char_at(text, i, c)).collect())),
        ("cut", e.cut.as_ref().map_or(null(), |f| cut_json(text, f))),
    ];
    pairs.extend(e.extra.iter().map(|(k, v)| (*k, v.clone())));
    obj(pairs)
}

fn cut_json(text: &str, f: &Fit) -> Json {
    let kept = &text[..f.end];
    let rest = &text[f.end..];
    let kb = textmeasure::grapheme_boundaries(kept);
    let before_start = kb[kb.len().saturating_sub(CONTEXT + 1)];
    let rb = textmeasure::grapheme_boundaries(rest);
    let after_end = rb[rb.len().min(CONTEXT + 1) - 1];
    obj(vec![
        ("byte", n(f.end)),
        ("utf16", n(kept.encode_utf16().count())),
        ("index", n(kept.chars().count())),
        ("graphemes", n(kb.len() - 1)),
        ("length", n(f.length)),
        ("dropped_graphemes", n(rb.len() - 1)),
        (
            "stopped_before",
            f.stopped_at.and_then(|i| text[i..].chars().next().map(|c| char_at(text, i, c))).unwrap_or(Json::Null),
        ),
        ("before", s(&kept[before_start..])),
        ("after", s(&rest[..after_end])),
    ])
}

/// `cut at JavaScript index 9, Python index 6, byte 22, keeping ..."A가"`.
fn cut_phrase(text: &str, f: &Fit) -> String {
    let kept = &text[..f.end];
    if f.end == 0 {
        return match f.stopped_at.and_then(|i| text[i..].chars().next()) {
            Some(c) => format!("nothing fits before {}", char_label(c)),
            None => "nothing fits: the first grapheme cluster is already over".to_string(),
        };
    }
    let kb = textmeasure::grapheme_boundaries(kept);
    let tail = &kept[kb[kb.len().saturating_sub(9)]..];
    let mut t = format!(
        "cut at JavaScript index {}, Python index {}, byte {} (keeps {}, ends {})",
        kept.encode_utf16().count(),
        kept.chars().count(),
        f.end,
        plural(kb.len() - 1, "grapheme cluster", "grapheme clusters"),
        shown(tail, 8)
    );
    if let Some(c) = f.stopped_at.and_then(|i| text[i..].chars().next()) {
        t.push_str(&format!(", before {}", char_label(c)));
    }
    t
}

// ---------------------------------------------------------------------------
// text_measure
// ---------------------------------------------------------------------------

fn run(args: &Json) -> ToolResult {
    match text_measure_run(args) {
        Ok(r) => r,
        Err(e) => ToolResult::error(e),
    }
}

/// The targets of a call with their limits, in the order given.
fn targets_of(args: &Json) -> Result<(Vec<(Unit, Option<usize>)>, bool), String> {
    let global = get_usize(args, "limit");
    let given = match get(args, "targets") {
        Some(Json::Array(items)) => Some(items),
        _ => None,
    };
    let Some(items) = given else {
        if global.is_some() {
            return Err(format!(
                "limit needs targets: name the unit the limit counts in, e.g. {{\"targets\": [\"utf16\"], \"limit\": 100}} for HTML maxlength or JavaScript .length, [\"code_points\"] for Python len, [\"mysql_utf8mb4\"] for MySQL VARCHAR(n). Targets: {TARGET_LIST}."
            ));
        }
        return Ok((Unit::PLATFORMS.iter().map(|&u| (u, None)).collect(), false));
    };
    if items.is_empty() && global.is_some() {
        return Err("limit needs at least one target".to_string());
    }
    let mut out = Vec::new();
    for item in items {
        let (name, own) = match item {
            Json::String(t) => (t.as_str(), None),
            other => (get_str(other, "target").unwrap_or(""), get_usize(other, "limit")),
        };
        let unit = parse_target(name)?;
        let limit = own.or(match unit {
            Unit::X | Unit::Sms => None,
            _ => global,
        });
        if unit == Unit::Sms {
            if let Some(l) = limit.filter(|&l| l >= SMS_LIMIT_SUSPICIOUS) {
                return Err(format!(
                    "the sms limit is a number of messages, and {l} messages is not a character limit: give limit 1 for one message (160 GSM-7 septets or 70 UCS-2 units, which the tool applies), or check characters with a unit target such as utf16"
                ));
            }
        }
        out.push((unit, limit));
    }
    Ok((out, true))
}

fn text_measure_run(args: &Json) -> Result<ToolResult, String> {
    let text = get_str(args, "text").unwrap_or("");
    let opts = Options { ambiguous_wide: get_bool(args, "ambiguous_wide").unwrap_or(false) };
    let (targets, explicit) = targets_of(args)?;

    let m = textmeasure::measure(text, &opts);
    let evals: Vec<Eval> = targets.iter().map(|&(u, l)| evaluate(text, &m, u, l, &opts)).collect();

    let found = textmeasure::scan(text);
    let tag_text = textmeasure::hidden_tag_text(text);
    let hidden_json = found
        .iter()
        .take(MAX_LISTED)
        .map(|f| {
            let mut pairs = match char_at(text, f.byte, f.ch) {
                Json::Object(p) => p,
                _ => Vec::new(),
            };
            pairs.push(("kind".to_string(), s(f.kind.name())));
            Json::Object(pairs)
        })
        .collect();

    // The summary: every length, the hidden characters, then the targets.
    let mut summary = format!(
        "{} is {}, {}, {}, {}",
        shown(text, 40),
        base_phrase(Unit::Utf8, m.utf8),
        base_phrase(Unit::Utf16, m.utf16),
        base_phrase(Unit::CodePoints, m.code_points),
        base_phrase(Unit::Graphemes, m.graphemes),
    );
    match m.width {
        Some(w) => summary.push_str(&format!(" and {}", plural(w, "terminal cell", "terminal cells"))),
        None => summary.push_str(&format!(
            "; it has control characters, so no terminal width ({} without them)",
            plural(m.width_ignoring_controls, "cell", "cells")
        )),
    }
    if m.line_breaks > 0 {
        summary.push_str(&format!(", with {}", plural(m.line_breaks, "line break", "line breaks")));
    }
    summary.push('.');
    if !found.is_empty() {
        let listed: Vec<String> = found
            .iter()
            .take(3)
            .map(|f| format!("{} ({}) at Python index {}, JavaScript index {}", char_label(f.ch), f.kind.name(), f.index, f.utf16))
            .collect();
        let more = if found.len() > 3 { format!(" and {} more", found.len() - 3) } else { String::new() };
        summary.push_str(&format!(
            " It holds {}: {}{more}.",
            plural(found.len(), "hidden or unusual character", "hidden or unusual characters"),
            listed.join("; ")
        ));
    }
    if let Some(t) = &tag_text {
        summary.push_str(&format!(" Text hidden in tag characters: {t:?}."));
    }
    if explicit {
        for e in &evals {
            summary.push_str(&format!(" {}: {}", e.unit.name(), e.message));
            if let Some(f) = &e.cut {
                summary.push_str(&format!("; {}", cut_phrase(text, f)));
            }
            summary.push('.');
        }
    } else {
        summary.push_str(&platform_summary(&evals));
    }

    let structured = obj(vec![
        ("unicode", s(format!("{}.{}.{}", textmeasure::UNICODE_VERSION.0, textmeasure::UNICODE_VERSION.1, textmeasure::UNICODE_VERSION.2))),
        ("ambiguous_wide", b(opts.ambiguous_wide)),
        (
            "lengths",
            obj(vec![
                ("utf8", n(m.utf8)),
                ("utf16", n(m.utf16)),
                ("code_points", n(m.code_points)),
                ("graphemes", n(m.graphemes)),
                ("width", m.width.map_or(null(), n)),
                ("width_ignoring_controls", n(m.width_ignoring_controls)),
                ("line_breaks", n(m.line_breaks)),
            ]),
        ),
        ("targets", arr(evals.iter().map(|e| eval_json(text, e)).collect())),
        ("hidden", arr(hidden_json)),
        ("hidden_total", n(found.len())),
        ("hidden_tag_text", opt_s(tag_text)),
    ]);
    Ok(ToolResult::ok(summary, structured))
}

/// The summary of the default targets (every platform and column, no
/// limits but X's and SMS's own): X and SMS, the Korean encodings, then the
/// columns grouped by what they count, with the ones that cannot store the
/// text named.
fn platform_summary(evals: &[Eval]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut groups: Vec<(ColumnUnit, usize, Vec<&'static str>)> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    for e in evals {
        match e.unit {
            Unit::X => parts.push(format!("X {}", e.message)),
            Unit::Sms => parts.push(format!("SMS {}", e.message)),
            Unit::Cp949 => parts.push(match e.length {
                Some(v) => format!("CP949 {}", plural(v, "byte", "bytes")),
                None => e.message.clone(),
            }),
            Unit::EucKr => parts.push(match e.length {
                Some(v) => format!("EUC-KR {}", plural(v, "byte", "bytes")),
                None => e.message.clone(),
            }),
            Unit::Column(c) => {
                if matches!(e.outcome, "refused" | "over" | "stored_as_null") {
                    problems.push(format!("{}: {}", c.name(), e.message));
                } else {
                    let v = e.length.unwrap_or(0);
                    match groups.iter_mut().find(|(u, len, _)| *u == c.unit() && *len == v) {
                        Some(g) => g.2.push(c.name()),
                        None => groups.push((c.unit(), v, vec![c.name()])),
                    }
                }
            }
            _ => {}
        }
    }
    let cols: Vec<String> =
        groups.iter().map(|(u, v, names)| format!("{} for {}", column_unit_short(*u, *v), names.join(", "))).collect();
    if !cols.is_empty() {
        parts.push(format!("Columns count {}", join_and(&cols)));
    }
    parts.extend(problems);
    let mut t = String::new();
    for p in parts {
        t.push_str(&format!(" {p}."));
    }
    t.push_str(" Give targets and a limit to check one, and get where to cut.");
    t
}
