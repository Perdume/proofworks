//! Date format strings: what a pattern such as `yyyy-MM-dd'T'HH:mm:ss.SSSXXX`
//! or `%Y-%m-%dT%H:%M:%S%z` prints in a given library.
//!
//! - `date_format`: the library's exact output at trap instants (or the
//!   caller's), the meaning of each token, the traps (week-based year, day
//!   of year, minutes as month, SimpleDateFormat milliseconds, Python's
//!   `%s`, a pattern written for the other family), what the other
//!   libraries of the same family print for the same pattern, and verified
//!   translations to other libraries.
//!
//! Engine: `datefmt`, whose renderers replay 331,488 recorded outputs of
//! java.time, SimpleDateFormat, ICU4J, date-fns, glibc, CPython, Ruby and PHP
//! byte for byte; this tool's own test replays the same recordings through
//! the tool.

use crate::val::{arr, b, get_array, get_bool, get_str, n, null, obj, opt_s, plural, s};
use datefmt::{Dialect, Family, Instant, Locale, Moment, NumField, PatternError, Severity, Spec, Token, TokenKind, WeekRule, Zone, ZoneStyle};
use mcpserve::{Json, Tool, ToolResult};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![date_format()]
}

/// Most instants in one call.
pub const MAX_INSTANTS: usize = 100;
/// Longest pattern accepted.
pub const MAX_PATTERN: usize = 500;
/// Instants named in the summary sentence.
const SUMMARY_INSTANTS: usize = 4;

/// The instants rendered when the caller gives none, as local wall-clock
/// times in the requested zone (UTC by default), and why each one is there.
pub const DEFAULT_INSTANTS: [(&str, &str); 4] = [
    (
        "2025-12-29T13:05:09.123456789",
        "the last Monday of 2025 is already in week 1 of 2026, so the week-based year is 2026; 13:05 is 1 PM; every fraction digit set",
    ),
    (
        "2027-01-01T00:00:00",
        "New Year 2027 at midnight is in ISO week 53 of 2026; the 24-hour clock shows 00, the 12-hour clock 12 AM",
    ),
    ("2024-02-29T12:00:00", "a leap day at noon: 12 PM, and 0 on a 0-11 clock"),
    ("2025-07-04T09:08:07.5", "single-digit month, day, hour, minute and second; half a second"),
];

/// Dialect names an agent may try that the engine does not cover yet, and
/// what to know about them instead of substituting a covered dialect.
const NOT_COVERED: &[(&[&str], &str)] = &[
    (
        &["moment", "momentjs", "moment.js", "dayjs", "day.js"],
        "moment and Day.js have their own letters (YYYY is the calendar year and DD the day of the month there, unlike date-fns and Java), so date-fns or java is not a stand-in",
    ),
    (&["luxon"], "Luxon's toFormat tokens are its own (kkkk is the ISO week year there), so date-fns or java is not a stand-in"),
    (
        &["go", "golang", "time.format"],
        "Go layouts are written with the reference time Mon Jan 2 15:04:05 MST 2006 (2006-01-02), not with letters or % conversions",
    ),
    (
        &["php-date", "php date", "date()", "datetime", "datetime::format", "carbon"],
        "PHP date() and DateTime::format letters (Y-m-d H:i:s) are not strftime; the dialect php here is PHP strftime()",
    ),
    (
        &[".net", "dotnet", "csharp", "c#", "vb.net", "powershell"],
        ".NET custom format strings resemble the java letters but differ (dd, fff, tt, K, zzz)",
    ),
    (
        &["sql", "postgres", "postgresql", "to_char", "oracle", "mysql", "mariadb", "date_format", "sqlite"],
        "SQL date templates differ per database (PostgreSQL and Oracle to_char: YYYY-MM-DD HH24:MI:SS; MySQL DATE_FORMAT: %Y-%m-%d %H:%i:%s, where %i is the minute)",
    ),
    (&["chrono", "rust", "jiff", "time-rs"], "Rust chrono and jiff strftime extend C's (%.3f, %:z) and differ from it"),
    (
        &["javascript", "js", "intl", "node", "typescript"],
        "JavaScript has no built-in pattern strings; name the library that formats (date-fns, moment, dayjs, luxon)",
    ),
];

/// The dialects this tool serves: the LDML and strftime families. datefmt
/// also reads moment, Day.js, Go, PHP date(), PostgreSQL, MySQL and .NET
/// patterns; until this tool takes them up they are answered with
/// [`NOT_COVERED`].
fn covered(d: Dialect) -> bool {
    matches!(d.family(), Family::Ldml | Family::Strftime)
}

fn dialect_list() -> String {
    Dialect::ALL.iter().filter(|d| covered(**d)).map(|d| format!("{} ({})", d.name(), d.reference())).collect::<Vec<_>>().join(", ")
}

const ALIASES: &str = "aliases: kotlin -> java; sdf, simpledateformat -> java-sdf; swift, objc, android, tr35, ldml -> icu; datefns -> date-fns; glibc, strftime, posix -> c; py -> python; rb -> ruby";

fn parse_dialect(name: &str, role: &str) -> Result<Dialect, String> {
    if let Some(d) = Dialect::parse(name).filter(|d| covered(*d)) {
        return Ok(d);
    }
    let l = name.trim().to_ascii_lowercase();
    let hint = NOT_COVERED.iter().find(|(names, _)| names.contains(&l.as_str())).map(|(_, why)| format!(" {why}."));
    Err(format!(
        "{role} {name:?} is not covered.{} Covered dialects: {} ({ALIASES}).",
        hint.unwrap_or_default(),
        dialect_list()
    ))
}

fn family_name(f: Family) -> &'static str {
    f.name()
}

fn family_title(f: Family) -> &'static str {
    match f {
        Family::Ldml => "LDML",
        f => f.name(),
    }
}

// ---------------------------------------------------------------------------
// schemas
// ---------------------------------------------------------------------------

fn input_schema() -> String {
    let dialects = format!(
        "The library that reads the pattern: {}. Also {ALIASES}. moment, Day.js, Luxon, Go layouts, PHP date(), .NET and SQL templates are not covered: do not pass one of the covered names for them.",
        dialect_list()
    );
    let schema = obj(vec![
        ("type", s("object")),
        (
            "properties",
            obj(vec![
                (
                    "pattern",
                    obj(vec![
                        ("type", s("string")),
                        ("minLength", n(1)),
                        ("maxLength", n(MAX_PATTERN)),
                        ("description", s("The format string exactly as it appears in the code, e.g. yyyy-MM-dd'T'HH:mm:ss.SSSXXX or %Y-%m-%dT%H:%M:%S%z.")),
                    ]),
                ),
                ("dialect", obj(vec![("type", s("string")), ("minLength", n(1)), ("description", s(dialects))])),
                (
                    "instants",
                    obj(vec![
                        ("type", s("array")),
                        ("items", obj(vec![("type", s("string")), ("minLength", n(1))])),
                        ("minItems", n(1)),
                        ("maxItems", n(MAX_INSTANTS)),
                        (
                            "description",
                            s("Instants to render: RFC 3339 with an offset (2025-12-29T13:05:09.123Z, 2025-12-29T22:05:09+09:00), a date-time without an offset (read as wall-clock time in timezone), @SECONDS since the epoch, or now. Default: four trap instants as wall-clock times in timezone: 2025-12-29T13:05:09.123456789 (week-based year 2026), 2027-01-01T00:00:00 (ISO week 53 of 2026, midnight), 2024-02-29T12:00:00 (leap day, noon), 2025-07-04T09:08:07.5 (single-digit fields)."),
                        ),
                    ]),
                ),
                (
                    "timezone",
                    obj(vec![
                        ("type", s("string")),
                        ("minLength", n(1)),
                        ("description", s("IANA time zone (Asia/Seoul, America/New_York), UTC, or a fixed offset such as +09:00. Default UTC.")),
                    ]),
                ),
                (
                    "locale",
                    obj(vec![
                        ("type", s("string")),
                        ("minLength", n(1)),
                        ("description", s("en (default: java Locale.ENGLISH, ICU en, date-fns enUS; weeks start on Sunday), en-US, or en-GB (ISO weeks, Sept). The strftime dialects always use the C locale.")),
                    ]),
                ),
                (
                    "translate_to",
                    obj(vec![
                        ("type", s("array")),
                        ("items", obj(vec![("type", s("string")), ("minLength", n(1))])),
                        ("maxItems", n(Dialect::ALL.iter().filter(|d| covered(**d)).count())),
                        ("description", s("Dialects to rewrite the pattern for. Each translation is rendered in both libraries at 110 sample instants (year ends, DST, half-hour offsets) and marked verified only when every output matches; tokens without an equivalent are listed.")),
                    ]),
                ),
                (
                    "compare",
                    obj(vec![
                        ("type", s("boolean")),
                        ("description", s("Also render the same pattern in the other libraries of its family (default true): the same letters mean different things in java, java-sdf, icu and date-fns, and %s differs between C and Python.")),
                    ]),
                ),
            ]),
        ),
        ("required", arr(vec![s("pattern"), s("dialect")])),
        ("additionalProperties", b(false)),
    ]);
    mcpserve::json::to_string(&schema)
}

const OUTPUT_SCHEMA: &str = r#"{"type":"object","properties":{
"dialect":{"type":"string","description":"The dialect's canonical name."},
"library":{"type":"string","description":"The library and version the dialect's behaviour was recorded from."},
"family":{"type":"string","enum":["ldml","strftime"]},
"pattern":{"type":"string"},
"timezone":{"type":"string"},
"locale":{"type":"string"},
"accepted":{"type":"boolean","description":"false when the library rejects the pattern (it throws); error says where."},
"error":{"anyOf":[{"type":"null"},{"type":"object","properties":{"at":{"type":"integer","description":"Byte offset in the pattern."},"message":{"type":"string"}},"required":["at","message"],"additionalProperties":false}]},
"tokens":{"type":"array","items":{"type":"object","properties":{"start":{"type":"integer"},"end":{"type":"integer"},"text":{"type":"string"},"kind":{"type":"string","enum":["literal","field","composite","quirk","pad","optional"]},"meaning":{"type":"string"}},"required":["start","end","text","kind","meaning"],"additionalProperties":false}},
"renders":{"type":"array","items":{"type":"object","properties":{"at":{"type":"string","description":"The instant, RFC 3339 in UTC."},"local":{"type":"string","description":"The same instant as wall-clock time in the zone, with its offset."},"note":{"type":"string","description":"Why a default instant is a trap, then the weekday, day of year and week numbers."},"output":{"type":["string","null"]},"error":{"type":["string","null"]}},"required":["at","local","note","output","error"],"additionalProperties":false}},
"findings":{"type":"array","items":{"type":"object","properties":{"rule":{"type":"string"},"severity":{"type":"string","enum":["low","medium","high"]},"message":{"type":"string"},"start":{"type":"integer"},"end":{"type":"integer"},"text":{"type":"string"}},"required":["rule","severity","message","start","end","text"],"additionalProperties":false}},
"other_dialects":{"type":"array","items":{"type":"object","properties":{"dialect":{"type":"string"},"library":{"type":"string"},"accepted":{"type":"boolean"},"error":{"type":["string","null"]},"same":{"type":"boolean","description":"Accepts or rejects the pattern as the dialect does, and prints the same text at every instant."},"differences":{"type":"array","items":{"type":"object","properties":{"at":{"type":"string"},"output":{"type":["string","null"]},"error":{"type":["string","null"]}},"required":["at","output","error"],"additionalProperties":false}}},"required":["dialect","library","accepted","error","same","differences"],"additionalProperties":false}},
"translations":{"type":"array","items":{"type":"object","properties":{"to":{"type":"string"},"library":{"type":"string"},"pattern":{"type":["string","null"],"description":"The pattern for the target library; tokens without an equivalent are copied as quoted literals."},"verified":{"type":"boolean","description":"Both libraries print the same text at all 110 sample instants."},"untranslatable":{"type":"array","items":{"type":"object","properties":{"start":{"type":"integer"},"end":{"type":"integer"},"text":{"type":"string"},"reason":{"type":"string"}},"required":["start","end","text","reason"],"additionalProperties":false}},"mismatch":{"type":["string","null"],"description":"Where an unverified translation prints differently."},"error":{"type":["string","null"]}},"required":["to","library","pattern","verified","untranslatable","mismatch","error"],"additionalProperties":false}}
},"required":["dialect","library","family","pattern","timezone","locale","accepted","error","tokens","renders","findings","other_dialects","translations"],"additionalProperties":false}"#;

fn date_format() -> Tool {
    Tool::new(
        "date_format",
        "What a date format pattern prints, and its traps",
        "Render a date/time format pattern exactly as a given library does, explain each token, flag the traps and translate it to other libraries. Call it whenever you write, review or convert a format string such as yyyy-MM-dd'T'HH:mm:ss.SSSXXX (Java DateTimeFormatter, SimpleDateFormat, ICU / Swift / Android, date-fns) or %Y-%m-%dT%H:%M:%S%z (C strftime, Python, Ruby, PHP strftime), instead of predicting the output: YYYY is the week-based year (2026 on 2025-12-29), DD is the day of the year, mm is the minute, SimpleDateFormat SSSSSS pads milliseconds, date-fns rejects YYYY, Python's %s ignores the zone, and a strftime pattern given to an LDML library prints garbage. Without instants it renders four trap instants (the last week of December, ISO week 53 at midnight, a leap day at noon, single-digit fields). Outputs match the real libraries byte for byte (Java 21, ICU4J 78.3, date-fns 4.4.0, glibc 2.39, CPython 3.13, Ruby 3.3, PHP 8.3).",
        &input_schema(),
        run,
    )
    .output_schema(OUTPUT_SCHEMA)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// instants
// ---------------------------------------------------------------------------

/// How a wall-clock time maps to an instant in a zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallClock {
    /// Exactly one instant has this wall-clock time.
    Unique,
    /// The time occurs twice (a DST fold); the earlier instant was taken.
    Fold,
    /// The time does not exist (a DST gap); it was moved later by the gap.
    Gap,
}

/// The instant whose wall-clock time in `zone` is `local` (an instant read
/// as if the zone were UTC). In a fold the earlier instant is taken and in
/// a gap the offset before the gap is used, which moves the time later by
/// the gap's length: what java.time `ZonedDateTime.of` and Python
/// `datetime(..., tzinfo=ZoneInfo(...))` (fold=0) do.
pub fn from_wall_clock(local: Instant, zone: &Zone) -> (Instant, WallClock) {
    let before = zone.state_at(local.secs.saturating_sub(86_400)).offset as i64;
    let after = zone.state_at(local.secs.saturating_add(86_400)).offset as i64;
    let mut valid: Vec<i64> = Vec::new();
    for off in [before, after, zone.state_at(local.secs).offset as i64] {
        if zone.state_at(local.secs - off).offset as i64 == off && !valid.contains(&off) {
            valid.push(off);
        }
    }
    match valid.iter().max() {
        // The larger offset gives the earlier instant.
        Some(off) => (Instant::new(local.secs - off, local.nanos), if valid.len() > 1 { WallClock::Fold } else { WallClock::Unique }),
        None => (Instant::new(local.secs - before, local.nanos), WallClock::Gap),
    }
}

/// An instant argument, and how its wall-clock time mapped when it had no offset.
fn parse_instant(text: &str, zone: &Zone) -> Result<(Instant, Option<WallClock>), String> {
    let t = text.trim();
    if t == "now" {
        let d = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
        return Ok((Instant::new(d.as_secs() as i64, d.subsec_nanos()), None));
    }
    if let Some(num) = t.strip_prefix('@') {
        let (secs, frac) = num.split_once('.').unwrap_or((num, ""));
        let digits = |x: &str| !x.is_empty() && x.bytes().all(|c| c.is_ascii_digit());
        let body = secs.strip_prefix('-').unwrap_or(secs);
        if digits(body) && (frac.is_empty() || (frac.len() <= 9 && digits(frac))) {
            if let Ok(secs) = secs.parse::<i64>() {
                let nanos = if frac.is_empty() { 0 } else { format!("{frac:0<9}").parse::<u32>().unwrap_or(0) };
                return Ok((Instant::new(secs, nanos), None));
            }
        }
        return Err(format!("instant {text:?}: @ needs whole seconds since the epoch, e.g. @1767013509 or @1767013509.5"));
    }
    if let Some(i) = Instant::parse_rfc3339(t) {
        return Ok((i, None));
    }
    if let Some(local) = Instant::parse_rfc3339(&format!("{t}Z")) {
        let (i, kind) = from_wall_clock(local, zone);
        return Ok((i, Some(kind)));
    }
    Err(format!(
        "instant {text:?} is not RFC 3339: write 2025-12-29T13:05:09.123Z, 2025-12-29T22:05:09+09:00, 2025-12-29T13:05:09 (wall-clock time in timezone), @SECONDS or now"
    ))
}

const WEEKDAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

fn offset_text(off: i32) -> String {
    let sign = if off < 0 { '-' } else { '+' };
    let a = off.unsigned_abs();
    let mut t = format!("{sign}{:02}:{:02}", a / 3600, a / 60 % 60);
    if a % 60 != 0 {
        t.push_str(&format!(":{:02}", a % 60));
    }
    t
}

/// RFC 3339 wall-clock time with the zone's offset (seconds of an LMT
/// offset appended as `:SS`).
fn local_text(m: &Moment) -> String {
    let mut t = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", m.year, m.month, m.day, m.hour, m.minute, m.second);
    if m.nanos != 0 {
        let mut f = format!("{:09}", m.nanos);
        while f.ends_with('0') {
            f.pop();
        }
        t.push('.');
        t.push_str(&f);
    }
    if m.zone_id == "UTC" {
        t.push('Z');
    } else {
        t.push_str(&offset_text(m.offset));
    }
    t
}

/// Weekday, day of year and week numbers of the moment: what explains the
/// week-year and day-of-year traps.
fn calendar_facts(m: &Moment, locale: Locale) -> String {
    let (iy, iw) = m.week_date(WeekRule::ISO);
    let mut t = format!("{}, day {} of {}, ISO week {iy}-W{iw:02}", WEEKDAYS[(m.wday - 1) as usize], m.yday, m.year);
    if locale.week_rule() != WeekRule::ISO {
        let (uy, uw) = m.week_date(locale.week_rule());
        t.push_str(&format!(", {} week {uw} of {uy} (weeks start on Sunday)", locale.tag()));
    }
    if m.zone_id != "UTC" && !m.abbr.is_empty() {
        t.push_str(&format!(", {} {}", m.abbr, offset_text(m.offset)));
    }
    t
}

// ---------------------------------------------------------------------------
// tokens and findings
// ---------------------------------------------------------------------------

fn meaning(t: &Token) -> (&'static str, String) {
    match &t.kind {
        TokenKind::Literal(text) => ("literal", format!("literal {text:?}")),
        TokenKind::Field(spec) => ("field", spec.describe()),
        TokenKind::Composite(parts) => {
            // Adjacent literals merged and quoted: `month name + " " + day`.
            let mut list: Vec<String> = Vec::new();
            let mut lit = String::new();
            for p in parts {
                match p {
                    Spec::Literal(x) => lit.push_str(x),
                    p => {
                        if !lit.is_empty() {
                            list.push(format!("{:?}", std::mem::take(&mut lit)));
                        }
                        list.push(p.describe());
                    }
                }
            }
            if !lit.is_empty() {
                list.push(format!("{lit:?}"));
            }
            ("composite", list.join(" + "))
        }
        TokenKind::Quirk { text, note } => ("quirk", format!("prints {text:?}: {note}")),
        TokenKind::PadNext(w) => ("pad", format!("pads the next field with spaces to {w} characters")),
        TokenKind::Optional => ("optional", String::from("optional section bracket (always printed when formatting)")),
    }
}

/// A finding before it becomes JSON.
struct Found {
    rule: &'static str,
    severity: Severity,
    message: String,
    start: usize,
    end: usize,
}

/// The instant the engine's lint messages use for examples.
fn example_instant() -> Instant {
    Instant::new(1767013509, 123456789) // 2025-12-29T13:05:09.123456789Z
}

/// A pattern written for the other family: a strftime library prints an
/// LDML pattern unchanged, and an LDML library reads `%Y` as a literal `%`
/// followed by the week-based year. The engine's lint judges a pattern
/// inside its own dialect; this is the cross-family check an agent needs
/// when it picked the wrong dialect or the wrong syntax.
fn family_findings(d: Dialect, pattern: &str, toks: &[Token], locale: Locale) -> Vec<Found> {
    let mut out = Vec::new();
    let example = |p: &str| datefmt::render(d, p, example_instant(), &Zone::utc(), locale).ok();
    let suggest = |from: Dialect| -> Option<String> {
        let tr = datefmt::translate(from, d, pattern, locale).ok()?;
        (tr.verified && tr.pattern != pattern).then_some(tr.pattern)
    };
    match d.family() {
        Family::Strftime => {
            let converts = toks.iter().any(|t| !matches!(t.kind, TokenKind::Literal(_)));
            if !converts && pattern.bytes().any(|c| c.is_ascii_alphabetic()) {
                let mut message = format!("the pattern has no % conversions, so {d} prints it unchanged");
                if let Some(e) = example(pattern) {
                    message.push_str(&format!(" ({e:?} on every date)"));
                }
                // High when the text is an LDML pattern that means something
                // (yyyy-MM-dd); text such as PHP date() letters, medium.
                let severity = if let Some(fix) = suggest(Dialect::Java) {
                    message.push_str(&format!("; it is an LDML pattern (java, date-fns): in {d} write {fix}"));
                    Severity::High
                } else {
                    message.push_str("; strftime fields are written %Y, %m, %d, %H, %M, %S");
                    Severity::Medium
                };
                out.push(Found { rule: "no-conversions", severity, message, start: 0, end: pattern.len() });
            }
        }
        Family::Ldml => {
            let pct: Vec<&Token> = toks
                .iter()
                .filter(|t| matches!(t.kind, TokenKind::Field(_) | TokenKind::Quirk { .. }) && t.start > 0 && pattern.as_bytes()[t.start - 1] == b'%')
                .collect();
            if let Some(first) = pct.first() {
                let mut message = format!(
                    "% is literal text in {d}, not a conversion: {} reads as '%' then the field {}",
                    &pattern[first.start - 1..first.end],
                    first.text
                );
                if let Some(e) = example(pattern) {
                    message.push_str(&format!(", so the pattern prints {e:?} on 2025-12-29"));
                }
                if let Some(fix) = suggest(Dialect::Glibc) {
                    message.push_str(&format!("; it is a strftime pattern: in {d} write {fix}"));
                } else {
                    message.push_str("; it is a strftime pattern: pick the strftime dialect of the language (c, python, ruby, php)");
                }
                let end = pct.last().map_or(first.end, |t| t.end);
                out.push(Found { rule: "strftime-syntax", severity: Severity::High, message, start: first.start - 1, end });
            }
        }
        // Not served by this tool (parse_dialect refuses them).
        _ => {}
    }
    out
}

/// The years in which zone names and Python/PHP `%s` were checked against
/// the libraries in named zones (the oracle sweep: 2024-2037).
pub const ZONE_DATA_YEARS: (i64, i64) = (2024, 2037);

/// A token whose output depends on per-zone history the engine follows
/// only for current rules: CLDR zone names (`z`, `zzzz`, `v`, `vvvv`,
/// `VVVV`...; java and ICU pick a name by the zone's rules at the time) and
/// Python/PHP `%s` (the daylight-saving flag of the wall clock).
pub fn history_sensitive(kind: &TokenKind) -> bool {
    let spec = |s: &Spec| match s {
        Spec::Zone(style, _) => !matches!(style, ZoneStyle::Abbreviation | ZoneStyle::Id),
        Spec::Num { field: NumField::EpochSecondsWall, .. } => true,
        _ => false,
    };
    match kind {
        TokenKind::Field(s) => spec(s),
        TokenKind::Composite(parts) => parts.iter().any(spec),
        _ => false,
    }
}

/// The zone had another offset or abbreviation at some point since 1900
/// (sampled mid-January and mid-July of every year to 2037): its names and
/// daylight-saving flags have a history.
pub fn zone_has_history(zone: &Zone) -> bool {
    const YEAR: i64 = 31_556_952; // mean Gregorian year
    let base = -2_207_779_200i64; // 1900-01-15T00:00:00Z
    let first = zone.state_at(base);
    (0..2 * 138).any(|k| {
        let t = base + (k / 2) * YEAR + (k % 2) * (YEAR / 2);
        let st = zone.state_at(t);
        st.offset != first.offset || st.abbr != first.abbr
    })
}

/// An ICU generic zone name token (`v`, `vvvv`).
pub fn icu_generic(kind: &TokenKind) -> bool {
    let spec = |s: &Spec| matches!(s, Spec::Zone(ZoneStyle::GenericShort | ZoneStyle::GenericLong, _));
    match kind {
        TokenKind::Field(s) => spec(s),
        TokenKind::Composite(parts) => parts.iter().any(spec),
        _ => false,
    }
}

/// The instant is in the first pass of a repeated hour (its wall-clock time
/// comes again after the clocks go back). ICU then prints generic names in
/// the partial-location form ("AKT (Anchorage)", "EET (Greece)"): it reads
/// that wall time in the metazone's reference zone as the later, standard
/// time, which differs from the zone's daylight time.
pub fn first_pass_of_repeated_hour(at: Instant, zone: &Zone) -> bool {
    let off = zone.state_at(at.secs).offset;
    let wall = at.secs + off as i64;
    [zone.state_at(at.secs - 86_400).offset, zone.state_at(at.secs + 86_400).offset]
        .into_iter()
        .any(|o| o < off && zone.state_at(wall - o as i64).offset == o)
}

/// Whether an instant's local year in a zone with history lies outside the
/// checked years, for a pattern whose tokens include `history_sensitive`
/// ones: then the tool reports `zone-history` and the output may differ
/// from a library whose tz or CLDR data follows the zone's past.
pub fn outside_zone_data(m: &Moment) -> bool {
    m.year < ZONE_DATA_YEARS.0 || m.year > ZONE_DATA_YEARS.1
}

fn finding_json(f: &Found, pattern: &str) -> Json {
    obj(vec![
        ("rule", s(f.rule)),
        ("severity", s(f.severity.name())),
        ("message", s(f.message.clone())),
        ("start", n(f.start)),
        ("end", n(f.end)),
        ("text", s(pattern.get(f.start..f.end).unwrap_or(""))),
    ])
}

// ---------------------------------------------------------------------------
// date_format
// ---------------------------------------------------------------------------

struct Rendered {
    at: Instant,
    local: String,
    note: String,
    out: Result<String, String>,
}

fn render_all(d: Dialect, pattern: &str, at: &[(Instant, String)], zone: &Zone, locale: Locale) -> Vec<Result<String, String>> {
    at.iter().map(|(t, _)| datefmt::render(d, pattern, *t, zone, locale).map_err(|e| e.to_string())).collect()
}

fn pattern_error_json(e: &PatternError) -> Json {
    obj(vec![("at", n(e.at)), ("message", s(e.message.clone()))])
}

fn quote_out(r: &Result<String, String>) -> String {
    match r {
        Ok(x) => format!("{x:?}"),
        Err(e) => format!("an error ({e})"),
    }
}

fn run(args: &Json) -> ToolResult {
    match date_format_run(args) {
        Ok(r) => r,
        Err(e) => ToolResult::error(e),
    }
}

fn date_format_run(args: &Json) -> Result<ToolResult, String> {
    let pattern = get_str(args, "pattern").unwrap_or("");
    let d = parse_dialect(get_str(args, "dialect").unwrap_or(""), "dialect")?;
    let tz = get_str(args, "timezone").unwrap_or("UTC");
    let zone = Zone::load(tz.trim()).map_err(|e| {
        format!("timezone {tz:?}: {e}; give an IANA name such as Asia/Seoul or America/New_York, UTC, or an offset such as +09:00")
    })?;
    let locale = match get_str(args, "locale") {
        None => Locale::En,
        Some(l) => Locale::parse(l).ok_or_else(|| format!("locale {l:?} is not covered: use en, en-US or en-GB"))?,
    };
    let mut targets = Vec::new();
    for v in get_array(args, "translate_to") {
        if let Json::String(name) = v {
            let t = parse_dialect(name, "translate_to")?;
            if !targets.contains(&t) {
                targets.push(t);
            }
        }
    }
    let compare = get_bool(args, "compare").unwrap_or(true);

    // Instants, each with its note.
    let mut at: Vec<(Instant, String)> = Vec::new();
    let given = get_array(args, "instants");
    if given.is_empty() {
        for (local, why) in DEFAULT_INSTANTS {
            let l = Instant::parse_rfc3339(&format!("{local}Z")).expect("default instants parse");
            at.push((from_wall_clock(l, &zone).0, why.to_string()));
        }
    } else {
        for v in given {
            if let Json::String(text) = v {
                let (i, wall) = parse_instant(text, &zone)?;
                let note = match wall {
                    Some(WallClock::Gap) => format!(
                        "{} does not exist in {} (a DST gap); java.time and Python move it later by the gap, to {}",
                        text.trim(),
                        zone.id(),
                        local_text(&Moment::new(i, &zone))
                    ),
                    Some(WallClock::Fold) => format!(
                        "{} occurs twice in {} (a DST fold); this is the earlier one, as java.time and Python (fold=0) pick",
                        text.trim(),
                        zone.id()
                    ),
                    _ => String::new(),
                };
                at.push((i, note));
            }
        }
    }
    let mut renders: Vec<Rendered> = Vec::new();
    let outs = render_all(d, pattern, &at, &zone, locale);
    for ((t, why), out) in at.iter().zip(outs) {
        let m = Moment::new(*t, &zone);
        let facts = calendar_facts(&m, locale);
        let note = if why.is_empty() { facts } else { format!("{why}; {facts}") };
        renders.push(Rendered { at: *t, local: local_text(&m), note, out });
    }

    // Tokens and the pattern error.
    let toks = datefmt::tokens_in(d, pattern, locale);
    let (accepted, error_json, tokens_json) = match &toks {
        Ok(list) => {
            let items = list
                .iter()
                .map(|t| {
                    let (kind, m) = meaning(t);
                    obj(vec![("start", n(t.start)), ("end", n(t.end)), ("text", s(t.text.clone())), ("kind", s(kind)), ("meaning", s(m))])
                })
                .collect();
            (true, null(), arr(items))
        }
        Err(e) => (false, pattern_error_json(e), arr(Vec::new())),
    };

    // Findings: the engine's lint, then the cross-family check.
    let mut found: Vec<Found> = datefmt::lint_in(d, pattern, locale)
        .into_iter()
        .map(|f| Found { rule: f.rule, severity: f.severity, message: f.message, start: f.start, end: f.end })
        .collect();
    if let Ok(list) = &toks {
        found.extend(family_findings(d, pattern, list, locale));
        if let Some(tok) = list.iter().find(|t| history_sensitive(&t.kind)) {
            let years: Vec<String> = if zone_has_history(&zone) {
                let mut ys: Vec<i64> = at.iter().map(|(i, _)| Moment::new(*i, &zone)).filter(outside_zone_data).map(|m| m.year).collect();
                ys.sort_unstable();
                ys.dedup();
                ys.iter().map(|y| y.to_string()).collect()
            } else {
                Vec::new()
            };
            if !years.is_empty() {
                let what = if matches!(&tok.kind, TokenKind::Field(Spec::Num { .. })) {
                    "the daylight-saving flag Python and PHP give %s"
                } else {
                    "zone names"
                };
                found.push(Found {
                    rule: "zone-history",
                    severity: Severity::Low,
                    message: format!(
                        "{} in {} {}: {what} were checked against {d} for {}-{} only; in earlier or later years a zone whose rules changed (daylight saving dropped or added, a new offset) can print differently in the real library",
                        tok.text,
                        zone.id(),
                        if years.len() == 1 { format!("in {}", years[0]) } else { format!("in {}", join_and(&years)) },
                        ZONE_DATA_YEARS.0,
                        ZONE_DATA_YEARS.1
                    ),
                    start: tok.start,
                    end: tok.end,
                });
            }
        }
    }
    found.sort_by(|a, b| b.severity.cmp(&a.severity).then(a.start.cmp(&b.start)));

    // ICU generic names in the first pass of a repeated hour.
    let icu_reads = |p: &str| datefmt::tokens_in(Dialect::Icu, p, locale).ok().and_then(|ts| ts.into_iter().find(|t| icu_generic(&t.kind)));
    let icu_token = if d == Dialect::Icu || (compare && d.family() == Family::Ldml) { icu_reads(pattern) } else { None };
    if let Some(tok) = icu_token {
        let folds: Vec<String> = renders.iter().filter(|r| first_pass_of_repeated_hour(r.at, &zone)).map(|r| r.local.clone()).collect();
        if !folds.is_empty() {
            let (start, end) = if d == Dialect::Icu { (tok.start, tok.end) } else { (0, 0) };
            found.push(Found {
                rule: "zone-name-fold",
                severity: Severity::Low,
                message: format!(
                    "at {} (the first pass of an hour that repeats when the clocks go back) ICU prints {} in its partial-location form, such as \"AKT (Anchorage)\" or \"EET (Greece)\"; this tool shows the plain generic name there",
                    join_and(&folds),
                    tok.text
                ),
                start,
                end,
            });
        }
    }

    // The same pattern in the other libraries of the family.
    let mut others: Vec<Json> = Vec::new();
    // (instant index, output) -> dialects that print it there first.
    let mut differ: Vec<(usize, Result<String, String>, Vec<&str>)> = Vec::new();
    let mut rejecting: Vec<(&str, String)> = Vec::new();
    let mut accepting: Vec<&str> = Vec::new();
    let mut same_names: Vec<&str> = Vec::new();
    if compare {
        for o in Dialect::ALL.into_iter().filter(|o| *o != d && o.family() == d.family()) {
            let otoks = datefmt::tokens_in(o, pattern, locale);
            let oacc = otoks.is_ok();
            let oerr = otoks.as_ref().err().map(|e| e.to_string());
            let oerr_msg = otoks.as_ref().err().map(|e| e.message.trim_end_matches('.').to_string());
            let oouts = if oacc { render_all(o, pattern, &at, &zone, locale) } else { Vec::new() };
            let mut diffs = Vec::new();
            let mut first_diff: Option<(usize, &Result<String, String>)> = None;
            if oacc {
                for (i, (r, oo)) in renders.iter().zip(&oouts).enumerate() {
                    if !accepted || &r.out != oo {
                        diffs.push(obj(vec![
                            ("at", s(r.at.to_rfc3339())),
                            ("output", opt_s(oo.as_ref().ok().cloned())),
                            ("error", opt_s(oo.as_ref().err().cloned())),
                        ]));
                        if first_diff.is_none() {
                            first_diff = Some((i, oo));
                        }
                    }
                }
            }
            let same = oacc == accepted && diffs.is_empty();
            if same {
                same_names.push(o.name());
            } else if !oacc {
                rejecting.push((o.name(), oerr_msg.unwrap_or_default()));
            } else if !accepted {
                accepting.push(o.name());
            } else if let Some((i, oo)) = first_diff {
                match differ.iter_mut().find(|g| g.0 == i && &g.1 == oo) {
                    Some(g) => g.2.push(o.name()),
                    None => differ.push((i, oo.clone(), vec![o.name()])),
                }
            }
            others.push(obj(vec![
                ("dialect", s(o.name())),
                ("library", s(o.reference())),
                ("accepted", b(oacc)),
                ("error", opt_s(oerr)),
                ("same", b(same)),
                ("differences", arr(diffs)),
            ]));
        }
    }

    // Translations.
    let mut translations: Vec<Json> = Vec::new();
    let mut tr_lines: Vec<String> = Vec::new();
    for t in &targets {
        match datefmt::translate(d, *t, pattern, locale) {
            Ok(tr) => {
                let mismatch = if tr.untranslatable.is_empty() && !tr.verified {
                    datefmt::check_translation(d, pattern, *t, &tr.pattern, locale)
                } else {
                    None
                };
                if tr.verified {
                    tr_lines.push(format!("for {t} write {} (verified at 110 sample instants)", tr.pattern));
                } else if let Some(u) = tr.untranslatable.first() {
                    tr_lines.push(format!(
                        "{t} has no exact translation: {}{}",
                        u.reason,
                        if tr.untranslatable.len() > 1 { format!(" (and {})", plural(tr.untranslatable.len() - 1, "more token", "more tokens")) } else { String::new() }
                    ));
                } else {
                    tr_lines.push(format!("{t}: {} is the closest, but it prints differently at {}", tr.pattern, mismatch.as_deref().unwrap_or("a sample instant")));
                }
                let un = tr
                    .untranslatable
                    .iter()
                    .map(|u| obj(vec![("start", n(u.start)), ("end", n(u.end)), ("text", s(u.text.clone())), ("reason", s(u.reason.clone()))]))
                    .collect();
                translations.push(obj(vec![
                    ("to", s(t.name())),
                    ("library", s(t.reference())),
                    ("pattern", s(tr.pattern)),
                    ("verified", b(tr.verified)),
                    ("untranslatable", arr(un)),
                    ("mismatch", opt_s(mismatch)),
                    ("error", null()),
                ]));
            }
            Err(e) => translations.push(obj(vec![
                ("to", s(t.name())),
                ("library", s(t.reference())),
                ("pattern", null()),
                ("verified", b(false)),
                ("untranslatable", arr(Vec::new())),
                ("mismatch", null()),
                ("error", s(e.to_string())),
            ])),
        }
    }

    // The summary: what it prints, the traps, where other libraries differ,
    // the translations.
    let mut summary = String::new();
    match &toks {
        Err(e) => summary.push_str(&format!("{d} rejects {pattern:?}: {}.", e.message.trim_end_matches('.'))),
        Ok(_) => {
            let first = &renders[0].out;
            if renders.len() > 1 && renders.iter().all(|r| &r.out == first) {
                summary.push_str(&format!("{d} prints {pattern:?} as {} at all {} instants", quote_out(first), renders.len()));
            } else {
                let shown: Vec<String> = renders.iter().take(SUMMARY_INSTANTS).map(|r| format!("{} at {}", quote_out(&r.out), r.local)).collect();
                summary.push_str(&format!("{d} prints {pattern:?} as {}", join_and(&shown)));
                if renders.len() > SUMMARY_INSTANTS {
                    summary.push_str(&format!(" and {} more", plural(renders.len() - SUMMARY_INSTANTS, "instant", "instants")));
                }
            }
            summary.push('.');
        }
    }
    let serious: Vec<&Found> = found.iter().filter(|f| f.severity >= Severity::Medium && f.rule != "rejected").collect();
    for f in &serious {
        let level = if f.severity == Severity::High { "High" } else { "Medium" };
        summary.push_str(&format!(" {level}: {}.", f.message.trim_end_matches('.')));
    }
    let low = found.iter().filter(|f| f.severity == Severity::Low).count();
    if serious.is_empty() && accepted {
        summary.push_str(if low == 0 { " No traps found." } else { " No high or medium traps." });
    }
    if low > 0 {
        summary.push_str(&format!(" {} in findings.", plural(low, "low-severity note", "low-severity notes")));
    }
    if compare {
        let fam = family_title(d.family());
        let mut parts: Vec<String> = Vec::new();
        for (i, out, names) in &differ {
            let r = &renders[*i];
            parts.push(format!("{} {} {} at {} (not {})", join_and(&own(names)), verb(names.len(), "prints", "print"), quote_out(out), r.local, quote_out(&r.out)));
        }
        for (name, why) in &rejecting {
            parts.push(format!("{name} rejects it ({why})"));
        }
        if !accepting.is_empty() {
            parts.push(format!("{} {} it", join_and(&own(&accepting)), verb(accepting.len(), "accepts", "accept")));
        }
        if !same_names.is_empty() {
            let what = if accepted { verb(same_names.len(), "prints the same", "print the same") } else { verb(same_names.len(), "rejects it too", "reject it too") };
            parts.push(format!("{} {what}", join_and(&own(&same_names))));
        }
        if !parts.is_empty() {
            summary.push_str(&format!(" Other {fam} libraries: {}.", parts.join("; ")));
        }
    }
    for l in &tr_lines {
        summary.push_str(&format!(" Translation: {l}."));
    }

    let renders_json = renders
        .iter()
        .map(|r| {
            obj(vec![
                ("at", s(r.at.to_rfc3339())),
                ("local", s(r.local.clone())),
                ("note", s(r.note.clone())),
                ("output", opt_s(r.out.as_ref().ok().cloned())),
                ("error", opt_s(r.out.as_ref().err().cloned())),
            ])
        })
        .collect();
    let structured = obj(vec![
        ("dialect", s(d.name())),
        ("library", s(d.reference())),
        ("family", s(family_name(d.family()))),
        ("pattern", s(pattern)),
        ("timezone", s(zone.id())),
        ("locale", s(locale.tag())),
        ("accepted", b(accepted)),
        ("error", error_json),
        ("tokens", tokens_json),
        ("renders", arr(renders_json)),
        ("findings", arr(found.iter().map(|f| finding_json(f, pattern)).collect())),
        ("other_dialects", arr(others)),
        ("translations", arr(translations)),
    ]);
    Ok(ToolResult::ok(summary, structured))
}

fn own(names: &[&str]) -> Vec<String> {
    names.iter().map(|x| x.to_string()).collect()
}

/// The verb for one subject or several.
fn verb(count: usize, one: &'static str, many: &'static str) -> &'static str {
    if count == 1 { one } else { many }
}

/// `a`, `a and b`, `a, b and c`.
fn join_and(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {last}", init.join(", ")),
    }
}
