//! What is wrong with a base64 string, how each decoder reads it, and how malleable it is.

use crate::codec::{ALL, Alphabet, Codec, DecodeError};
use crate::model::Model;
use alloc::vec::Vec;

/// Something about a string that a strict decoder rejects and some lenient decoder ignores.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Issue {
    /// ASCII whitespace (space, TAB, LF, VT, FF, CR) at this offset.
    Whitespace { offset: usize, byte: u8 },
    /// A byte that is not a symbol of either alphabet, not `=` and not whitespace.
    StrayByte { offset: usize, byte: u8 },
    /// Symbols of both alphabets: `+` or `/` and `-` or `_` (first of each).
    MixedAlphabet { standard: usize, url_safe: usize },
    /// `=` at the very start.
    LeadingPadding,
    /// `=` followed later by a symbol: decoders stop, skip it, or reject.
    PaddingInMiddle { offset: usize },
    /// More `=` at the end than the last quantum needs (offset of the first excess one).
    ExcessPadding { offset: usize },
    /// The symbols end in a partial quantum with no `=` (fine for unpadded codecs).
    Unpadded,
    /// The number of symbols is one more than a multiple of 4.
    ImpossibleLength { symbols: usize },
    /// The last symbol of the data has unused low bits set: a second spelling of the bytes.
    NonZeroUnusedBits { offset: usize },
}

impl Issue {
    /// A stable short code, for scripts.
    pub const fn code(&self) -> &'static str {
        match self {
            Issue::Whitespace { .. } => "whitespace",
            Issue::StrayByte { .. } => "stray-byte",
            Issue::MixedAlphabet { .. } => "mixed-alphabet",
            Issue::LeadingPadding => "leading-padding",
            Issue::PaddingInMiddle { .. } => "padding-in-middle",
            Issue::ExcessPadding { .. } => "excess-padding",
            Issue::Unpadded => "unpadded",
            Issue::ImpossibleLength { .. } => "impossible-length",
            Issue::NonZeroUnusedBits { .. } => "non-zero-unused-bits",
        }
    }
}

impl core::fmt::Display for Issue {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match *self {
            Issue::Whitespace { offset, byte } => write!(f, "whitespace 0x{byte:02x} at offset {offset}"),
            Issue::StrayByte { offset, byte } => write!(f, "non-base64 byte 0x{byte:02x} at offset {offset}"),
            Issue::MixedAlphabet { standard, url_safe } => {
                write!(f, "both alphabets: standard symbol at offset {standard}, URL-safe symbol at offset {url_safe}")
            }
            Issue::LeadingPadding => write!(f, "'=' at the start"),
            Issue::PaddingInMiddle { offset } => write!(f, "'=' at offset {offset} is followed by more data"),
            Issue::ExcessPadding { offset } => write!(f, "excess '=' from offset {offset}"),
            Issue::Unpadded => write!(f, "no '=' padding on the last quantum"),
            Issue::ImpossibleLength { symbols } => {
                write!(f, "{symbols} symbols: one more than a multiple of 4 encodes nothing")
            }
            Issue::NonZeroUnusedBits { offset } => {
                write!(f, "unused bits set in the symbol at offset {offset} (non-canonical, RFC 4648 §3.5)")
            }
        }
    }
}

const fn is_ws(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// The lexical problems of `input`, in offset order (as far as each kind has one).
pub fn issues(input: &[u8]) -> Vec<Issue> {
    let mut out = Vec::new();
    let std = Alphabet::Standard;
    let url = Alphabet::UrlSafe;
    let sym = |b: u8| std.value(b).or_else(|| url.value(b));
    let mut first_std = None;
    let mut first_url = None;
    let mut symbols = 0usize;
    let mut last_sym: Option<(usize, u8)> = None;
    let mut first_pad: Option<usize> = None;
    let mut pad_reported = false;
    if input.first() == Some(&b'=') {
        out.push(Issue::LeadingPadding);
    }
    for (i, &b) in input.iter().enumerate() {
        if b == b'=' {
            first_pad.get_or_insert(i);
            continue;
        }
        if is_ws(b) {
            out.push(Issue::Whitespace { offset: i, byte: b });
            continue;
        }
        match sym(b) {
            None => out.push(Issue::StrayByte { offset: i, byte: b }),
            Some(v) => {
                if let Some(p) = first_pad {
                    if !pad_reported && !(p == 0 && symbols == 0) {
                        out.push(Issue::PaddingInMiddle { offset: p });
                        pad_reported = true;
                    }
                    first_pad = None;
                }
                if matches!(b, b'+' | b'/') {
                    first_std.get_or_insert(i);
                }
                if matches!(b, b'-' | b'_') {
                    first_url.get_or_insert(i);
                }
                symbols += 1;
                last_sym = Some((i, v));
            }
        }
    }
    if let (Some(s), Some(u)) = (first_std, first_url) {
        out.push(Issue::MixedAlphabet { standard: s, url_safe: u });
    }
    if symbols % 4 == 1 {
        out.push(Issue::ImpossibleLength { symbols });
    }
    // Trailing padding: count the '=' after the last symbol.
    let need = match symbols % 4 {
        2 => 2,
        3 => 1,
        _ => 0,
    };
    let trailing: Vec<usize> = match last_sym {
        Some((p, _)) => (p + 1..input.len()).filter(|&i| input[i] == b'=').collect(),
        None => (0..input.len()).filter(|&i| input[i] == b'=').collect(),
    };
    if trailing.len() > need && symbols % 4 != 1 {
        out.push(Issue::ExcessPadding { offset: trailing[need] });
    }
    if need > 0 && trailing.is_empty() {
        out.push(Issue::Unpadded);
    }
    if let Some((p, v)) = last_sym {
        let unused = match symbols % 4 {
            2 => 0x0F,
            3 => 0x03,
            _ => 0,
        };
        if v & unused != 0 {
            out.push(Issue::NonZeroUnusedBits { offset: p });
        }
    }
    out
}

/// One decoder's reading.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub model: Model,
    /// The bytes, or `None` if the call fails.
    pub bytes: Option<Vec<u8>>,
}

/// Everything [`lint`] finds about one string.
#[derive(Clone, Debug)]
pub struct Report {
    /// The strict codecs' verdicts, in [`crate::ALL`] order.
    pub strict: [(Codec, Result<Vec<u8>, DecodeError>); 4],
    /// The lexical issues.
    pub issues: Vec<Issue>,
    /// Every model's reading, in [`Model::ALL`] order.
    pub readings: Vec<Reading>,
}

impl Report {
    /// The distinct results, each with the models that produce it, most common first; ties
    /// in first-model order.
    pub fn groups(&self) -> Vec<(Option<Vec<u8>>, Vec<Model>)> {
        let mut g: Vec<(Option<Vec<u8>>, Vec<Model>)> = Vec::new();
        for r in &self.readings {
            match g.iter_mut().find(|(b, _)| *b == r.bytes) {
                Some((_, ms)) => ms.push(r.model),
                None => g.push((r.bytes.clone(), alloc::vec![r.model])),
            }
        }
        g.sort_by_key(|x| core::cmp::Reverse(x.1.len()));
        g
    }

    /// Whether some strict codec accepts the string.
    pub fn canonical(&self) -> bool {
        self.strict.iter().any(|(_, r)| r.is_ok())
    }

    /// Whether at least two models accept the string with different bytes (a parser
    /// differential).
    pub fn differential(&self) -> bool {
        let mut acc = self.readings.iter().filter_map(|r| r.bytes.as_ref());
        match acc.next() {
            Some(first) => acc.any(|b| b != first),
            None => false,
        }
    }
}

/// Lints `input`: strict verdicts, issues and every model's reading.
pub fn lint(input: &[u8]) -> Report {
    Report {
        strict: ALL.map(|c| (c, c.decode(input))),
        issues: issues(input),
        readings: Model::ALL.iter().map(|&m| Reading { model: m, bytes: m.decode(input) }).collect(),
    }
}

/// How many one-byte edits of a string a decoder still reads as the same bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Malleability {
    /// Replace one byte with another (all 255 alternatives at every offset).
    pub substitutions: usize,
    /// Insert one byte (all 256 values at every offset, ends included).
    pub insertions: usize,
    /// Delete one byte.
    pub deletions: usize,
}

impl Malleability {
    /// All three together.
    pub const fn total(&self) -> usize {
        self.substitutions + self.insertions + self.deletions
    }
}

/// Counts the one-byte edits of `input` that `decode` reads as the same bytes as `input`
/// (which it must accept). 256·n + 255·n + n decodes: keep `input` short.
pub fn malleability(input: &[u8], decode: impl Fn(&[u8]) -> Option<Vec<u8>>) -> Option<Malleability> {
    let target = decode(input)?;
    let mut m = Malleability::default();
    let mut buf: Vec<u8> = Vec::with_capacity(input.len() + 1);
    for i in 0..input.len() {
        buf.clear();
        buf.extend_from_slice(input);
        for b in 0..=255u8 {
            if b == input[i] {
                continue;
            }
            buf[i] = b;
            if decode(&buf).as_deref() == Some(&target[..]) {
                m.substitutions += 1;
            }
        }
        buf.clear();
        buf.extend_from_slice(&input[..i]);
        buf.extend_from_slice(&input[i + 1..]);
        if decode(&buf).as_deref() == Some(&target[..]) {
            m.deletions += 1;
        }
    }
    for i in 0..=input.len() {
        for b in 0..=255u8 {
            buf.clear();
            buf.extend_from_slice(&input[..i]);
            buf.push(b);
            buf.extend_from_slice(&input[i..]);
            if decode(&buf).as_deref() == Some(&target[..]) {
                m.insertions += 1;
            }
        }
    }
    Some(m)
}

/// Rewrites what `model` reads from `input` in canonical form under `codec`: the string every
/// strict decoder agrees on. `None` if the model rejects `input`.
pub fn canonicalize(model: Model, input: &[u8], codec: Codec) -> Option<alloc::string::String> {
    model.decode(input).map(|b| codec.encode(b))
}

/// A probe of one leniency: a string built around the value `fb ff bf 68 69` (canonically
/// `+/+/aGk=`, which uses both special symbols).
#[derive(Clone, Copy, Debug)]
pub struct Probe {
    /// Column title.
    pub title: &'static str,
    /// What the column tests.
    pub what: &'static str,
    /// The string in standard-alphabet, padded form; adapted per model by [`probe_input`].
    pub input: &'static [u8],
}

/// The probes of the leniency matrix.
pub const PROBES: [Probe; 13] = [
    Probe {
        title: "canonical",
        what: "the canonical spelling in the decoder's own alphabet and padding",
        input: b"+/+/aGk=",
    },
    Probe {
        title: "other padding",
        what: "padded if the decoder's form is unpadded, and the reverse",
        input: b"+/+/aGk",
    },
    Probe { title: "unused bits", what: "last symbol with unused bits set (`aGl` for `aGk`)", input: b"+/+/aGl=" },
    Probe { title: "extra `=`", what: "one `=` too many", input: b"+/+/aGk==" },
    Probe { title: "space", what: "a space between quanta", input: b"+/+/ aGk=" },
    Probe { title: "LF", what: "a line feed between quanta", input: b"+/+/\naGk=" },
    Probe { title: "CRLF", what: "CR LF between quanta (MIME line break)", input: b"+/+/\r\naGk=" },
    Probe { title: "final LF", what: "a line feed at the end", input: b"+/+/aGk=\n" },
    Probe { title: "stray byte", what: "a `!` between quanta", input: b"+/+/!aGk=" },
    Probe {
        title: "other alphabet",
        what: "the other alphabet's symbols (`-_` for `+/`, and the reverse)",
        input: b"-_-_aGk=",
    },
    Probe { title: "mixed alphabets", what: "`+/` and `-_` in one string", input: b"+/-_aGk=" },
    Probe { title: "`=` inside", what: "two padded quanta, `aGk=aGk=`", input: b"aGk=aGk=" },
    Probe { title: "5 symbols", what: "an impossible length, `+/+/a`", input: b"+/+/a" },
];

/// The value the probes are built around.
pub const PROBE_VALUE: &[u8] = b"\xfb\xff\xbfhi";

/// Whether the model's own form is the URL-safe alphabet.
pub const fn url_home(m: Model) -> bool {
    matches!(
        m,
        Model::PythonUrlsafe
            | Model::GoUrl
            | Model::GoUrlStrict
            | Model::GoRawUrl
            | Model::GoRawUrlStrict
            | Model::NodeUrl
            | Model::JavaUrl
            | Model::RubyUrlsafe
            | Model::PerlUrl
    )
}

/// Whether the model's own form has no padding.
pub const fn unpadded_home(m: Model) -> bool {
    matches!(m, Model::GoRawStd | Model::GoRawStdStrict | Model::GoRawUrl | Model::GoRawUrlStrict)
}

/// The probe's string for `m`: in its own alphabet (swapping `+/` and `-_` for URL-safe
/// decoders, so "other alphabet" stays the other one), and in its own padding (dropping
/// trailing `=` for unpadded decoders, adding them for "other padding").
pub fn probe_input(m: Model, p: &Probe) -> Vec<u8> {
    let mut s: Vec<u8> = p.input.to_vec();
    if url_home(m) {
        for c in s.iter_mut() {
            *c = match *c {
                b'+' => b'-',
                b'/' => b'_',
                b'-' => b'+',
                b'_' => b'/',
                c => c,
            };
        }
        if p.title == "mixed alphabets" {
            s = b"-_+/aGk=".to_vec();
        }
    }
    if unpadded_home(m) && p.title != "`=` inside" {
        if p.title == "other padding" {
            s.push(b'=');
        } else if p.title == "extra `=`" {
            s.retain(|&c| c != b'=');
            s.push(b'=');
        } else {
            let end = s.iter().rposition(|&c| c != b'=' && c != b'\n').map_or(0, |i| i + 1);
            let tail: Vec<u8> = s[end..].iter().copied().filter(|&c| c != b'=').collect();
            s.truncate(end);
            s.extend(tail);
        }
    }
    s
}

/// One cell: `ok` (read as the probe value), `no` (rejected), or the bytes read instead.
pub fn probe_cell(m: Model, p: &Probe) -> alloc::string::String {
    use alloc::string::ToString;
    let s = probe_input(m, p);
    match m.decode(&s) {
        None => "✗".to_string(),
        Some(b) if b == PROBE_VALUE || (p.title == "`=` inside" && b == b"hihi") => "✓".to_string(),
        Some(b) if p.title == "`=` inside" && b == b"hi" => "stops: `hi`".to_string(),
        Some(b) if b.is_empty() => "reads ``".to_string(),
        Some(b) => {
            let mut t = alloc::string::String::from("reads `");
            for x in b {
                t.push_str(&alloc::format!("{x:02x}"));
            }
            t.push('`');
            t
        }
    }
}

/// The leniency matrix as a Markdown document (LENIENCY.md).
pub fn leniency_markdown() -> alloc::string::String {
    use core::fmt::Write;
    let mut s = alloc::string::String::new();
    let _ = writeln!(s, "# How base64 decoders read non-canonical input\n");
    let _ = writeln!(
        s,
        "Generated by `b64strict matrix` from the decoder models, each of which reproduces its real runtime on the \
         614,181-string oracle corpus (`tests/models.rs`). `tests/doc.rs` keeps this file current.\n"
    );
    let _ = writeln!(
        s,
        "Every probe is built around the 5-byte value `fb ff bf 68 69`, canonically `+/+/aGk=` (URL-safe `-_-_aGk=`, \
         unpadded `+/+/aGk`). Each decoder gets the probe in its own alphabet and padding. ✓ = read as that value, \
         ✗ = rejected, `reads …` = accepted but read as other bytes (hex). For `=` inside, ✓ means it read both \
         quanta (`hihi`).\n"
    );
    let _ = write!(s, "| decoder | call |");
    for p in &PROBES {
        let _ = write!(s, " {} |", p.title);
    }
    let _ = writeln!(s);
    let _ = write!(s, "|---|---|");
    for _ in &PROBES {
        let _ = write!(s, "---|");
    }
    let _ = writeln!(s);
    let _ = write!(s, "| **b64strict** | `STANDARD.decode` |");
    for p in &PROBES {
        let r = crate::STANDARD.decode(p.input);
        let cell = match r {
            Ok(b) if b == PROBE_VALUE => "✓",
            Ok(_) => "?",
            Err(_) => "✗",
        };
        let _ = write!(s, " {cell} |");
    }
    let _ = writeln!(s);
    for m in Model::ALL {
        let _ = write!(s, "| {} | `{}` |", m.name(), m.call());
        for p in &PROBES {
            let _ = write!(s, " {} |", probe_cell(m, p));
        }
        let _ = writeln!(s);
    }
    let _ = writeln!(s, "\nProbes:\n");
    for p in &PROBES {
        let _ = writeln!(s, "- **{}**: {}.", p.title, p.what);
    }
    s
}
