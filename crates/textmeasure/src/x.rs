//! X (Twitter) weighted length: twitter-text 3.1.0 `parseTweet`, step for step.
//!
//! X counts a post in weighted characters, at most 280: code points up to
//! U+10FF (Latin, Greek, Cyrillic, Hebrew, Arabic, Indic scripts, ...) and a few
//! punctuation ranges weigh 1, everything else (Hangul, CJK, kana, emoji
//! components) weighs 2, every URL weighs 23 however long it is, and an emoji
//! sequence twemoji knows weighs 2 as a whole. The text is NFC-normalized first.
//!
//! The rules are not reimplemented from a description: the regular expressions
//! are the exact sources twitter-text 3.1.0 and twemoji-parser 11.0.2 build at
//! run time ([`x_tables`](self) is generated from the pinned npm packages) and
//! run in a JavaScript regular expression engine
//! ([`globdiff::jsre`](globdiff::jsre)), so URL recognition follows the
//! library's TLD list, preceding-character rules and backtracking. The weighting
//! loop is a line-by-line port of `parseTweet`, edge cases included.

use alloc::vec;
use alloc::vec::Vec;

use globdiff::jsre::{Error as ReError, Flags, Regex};

#[rustfmt::skip]
#[path = "x_tables.rs"]
mod tables;

pub use tables::{TWEMOJI_PARSER_VERSION, TWITTER_TEXT_VERSION, VERSION2, VERSION3};

// `parseTweet` checks each token's last code unit with `invalidChars`; the
// loop below compares with the three code units of that class directly.
const _: () = assert!(matches!(tables::INVALID_CHARS.0.as_bytes(), b"[\\uFFFE\\uFEFF\\uFFFF]"));

/// A twitter-text weighting configuration (`configs.version2`, `configs.version3`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config {
    /// Configuration version.
    pub version: u8,
    /// The limit, in weighted characters (280).
    pub max_weighted_tweet_length: u32,
    /// Weights are in 1/`scale` characters (100).
    pub scale: u32,
    /// Weight of a code unit outside `ranges` (200: two characters).
    pub default_weight: u32,
    /// Weighted length of every URL (23).
    pub transformed_url_length: u32,
    /// Count an emoji sequence as `default_weight` once (version 3).
    pub emoji_parsing_enabled: bool,
    /// `(start, end, weight)`, inclusive code unit ranges.
    pub ranges: &'static [(u32, u32, u32)],
}

/// What X does with a text, as twitter-text `parseTweet` reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// Weighted length (`weightedLength`).
    pub weighted_length: u64,
    /// X accepts the text: not empty, at most 280, no U+FFFE, U+FEFF, U+FFFF (`valid`).
    pub valid: bool,
    /// `floor(weighted_length / 280 * 1000)` (`permillage`).
    pub permillage: u64,
    /// `validRangeEnd`: the last UTF-16 index that fits (inclusive), exactly as
    /// twitter-text reports it. To cut a text to fit, use [`Counter::fit`].
    pub valid_range_end: i64,
    /// `displayRangeEnd`: UTF-16 length of the input minus one (0 if empty).
    pub display_range_end: usize,
    /// URLs counted as 23, as `(start, length)` in UTF-16 units of the
    /// NFC-normalized text.
    pub urls: Vec<(usize, usize)>,
    /// Emoji sequences counted as 2 (version 3).
    pub emoji: usize,
    /// NFC normalization changed the text.
    pub normalized: bool,
    /// The first U+FFFE, U+FEFF or U+FFFF that made the text invalid.
    pub invalid_char: Option<char>,
}

/// Why a text could not be weighed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// A regular expression search took more than the engine's step budget
    /// (very long runs of domain characters; twitter-text would keep going).
    Budget,
    /// punycode overflowed on a domain label, where twitter-text throws a
    /// `RangeError` instead of returning a length.
    PunycodeOverflow,
}

impl From<ReError> for Error {
    fn from(_: ReError) -> Error {
        Error::Budget
    }
}

/// The compiled twitter-text expressions. Build one and reuse it: compiling
/// takes about 3 ms, weighing a 280-character post 0.03 to 0.12 ms.
#[derive(Clone, Debug)]
pub struct Counter {
    config: Config,
    url: Regex,
    ascii_domain: Regex,
    tco: Regex,
    preceding: Regex,
    emoji: Regex,
}

fn compile((source, flags): (&str, &str)) -> Regex {
    // The sources are generated from the pinned library and covered by tests.
    match Flags::parse(flags).and_then(|f| Regex::new(source, f)) {
        Ok(r) => r,
        Err(e) => panic!("twitter-text expression does not compile: {e:?}"),
    }
}

/// UTF-16 code units of `s` widened to `u32`, the units the engine reads.
fn units(s: &[u16]) -> Vec<u32> {
    s.iter().map(|&u| u as u32).collect()
}

fn span(caps: &[usize], g: usize) -> Option<(usize, usize)> {
    let (a, b) = (caps[2 * g], caps[2 * g + 1]);
    (a != usize::MAX && b != usize::MAX).then_some((a, b))
}

/// `haystack.indexOf(needle, from)` on UTF-16 code units.
fn index_of(haystack: &[u16], needle: &[u16], from: usize) -> Option<usize> {
    if needle.is_empty() {
        return Some(from.min(haystack.len()));
    }
    (from..haystack.len().saturating_sub(needle.len() - 1)).find(|&i| haystack[i..i + needle.len()] == *needle)
}

/// A [`Counter`] for [`VERSION3`] compiled on first use and kept for the
/// process (`std` feature).
#[cfg(feature = "std")]
pub fn shared() -> &'static Counter {
    static DEFAULT: std::sync::OnceLock<Counter> = std::sync::OnceLock::new();
    DEFAULT.get_or_init(Counter::default)
}

/// Run `f` with a [`Counter`] for [`VERSION3`]: [`shared`] with the `std`
/// feature, compiled for the call without it.
pub(crate) fn with_default<R>(f: impl FnOnce(&Counter) -> R) -> R {
    #[cfg(feature = "std")]
    {
        f(shared())
    }
    #[cfg(not(feature = "std"))]
    {
        f(&Counter::default())
    }
}

impl Default for Counter {
    fn default() -> Counter {
        Counter::new(VERSION3)
    }
}

impl Counter {
    /// Compile the expressions for `config` ([`VERSION3`] is what X uses).
    pub fn new(config: Config) -> Counter {
        Counter {
            config,
            url: compile(tables::EXTRACT_URL),
            ascii_domain: compile(tables::VALID_ASCII_DOMAIN),
            tco: compile(tables::VALID_TCO_URL),
            preceding: compile(tables::INVALID_URL_WITHOUT_PROTOCOL_PRECEDING_CHARS),
            emoji: compile(tables::EMOJI),
        }
    }

    /// The configuration in use.
    pub fn config(&self) -> Config {
        self.config
    }

    /// `twttr.txt.parseTweet(text)`.
    ///
    /// ```
    /// use textmeasure::x::Counter;
    /// let x = Counter::default();
    /// let p = x.parse("Hi http://test.co").unwrap();
    /// assert_eq!((p.weighted_length, p.valid), (26, true)); // 3 + 23 for the URL
    /// assert_eq!(x.parse("안녕하세요 👋🏽").unwrap().weighted_length, 13); // 5 x 2 + 1 + 2
    /// ```
    pub fn parse(&self, text: &str) -> Result<Parsed, Error> {
        let original_len = text.encode_utf16().count();
        let normalized = hanenc::normalize::nfc(text);
        let t: Vec<u16> = normalized.encode_utf16().collect();
        let u = units(&t);
        let c = self.config;
        // Entities by start index; a later entity with the same start wins.
        let mut url_at: Vec<usize> = vec![0; t.len()];
        let mut urls = Vec::new();
        for (start, len) in self.extract_urls(&t, &u)? {
            if start < t.len() {
                url_at[start] = len;
            }
            urls.push((start, len));
        }
        let mut emoji_at: Vec<usize> = vec![0; t.len()];
        if c.emoji_parsing_enabled {
            let mut last = 0;
            while let Some(caps) = self.emoji.exec_units(&u, last)? {
                let (a, b) = (caps[0], caps[1]);
                emoji_at[a] = b - a;
                last = if b > a { b } else { b + 1 };
            }
        }
        let mut weighted: u64 = 0;
        let mut valid_display: usize = 0;
        let mut valid = true;
        let mut invalid_char = None;
        let mut emoji = 0;
        let max = c.max_weighted_tweet_length as u64 * c.scale as u64;
        let mut i = 0;
        while i < t.len() {
            if url_at[i] > 0 {
                weighted += c.transformed_url_length as u64 * c.scale as u64;
                i += url_at[i] - 1;
            } else if c.emoji_parsing_enabled && emoji_at[i] > 0 {
                weighted += c.default_weight as u64;
                emoji += 1;
                i += emoji_at[i] - 1;
            } else {
                if i + 1 < t.len() && (0xD800..=0xDBFF).contains(&t[i]) && (0xDC00..=0xDFFF).contains(&t[i + 1]) {
                    i += 1;
                }
                let cu = t[i] as u32;
                let w = c.ranges.iter().find(|r| r.0 <= cu && cu <= r.1).map_or(c.default_weight, |r| r.2);
                weighted += w as u64;
            }
            if valid && matches!(t[i], 0xFFFE | 0xFEFF | 0xFFFF) {
                valid = false;
                invalid_char = char::from_u32(t[i] as u32);
            }
            if valid && weighted <= max {
                valid_display = i;
            }
            i += 1;
        }
        // All weights here are multiples of the scale, so the division is exact.
        let weighted_length = weighted / c.scale as u64;
        let limit = c.max_weighted_tweet_length as u64;
        let valid = valid && weighted_length > 0 && weighted_length <= limit;
        let permillage = (weighted_length as f64 / limit as f64 * 1000.0) as u64;
        let offset = original_len as i64 - t.len() as i64;
        Ok(Parsed {
            weighted_length,
            valid,
            permillage,
            valid_range_end: valid_display as i64 + offset,
            display_range_end: original_len.saturating_sub(1),
            urls,
            emoji,
            normalized: normalized != text,
            invalid_char,
        })
    }

    /// Weighted length only.
    pub fn weighted_length(&self, text: &str) -> Result<u64, Error> {
        self.parse(text).map(|p| p.weighted_length)
    }

    /// The longest prefix of `text`, ending on a grapheme cluster boundary and
    /// not inside a URL X finds in the whole text, whose own weighted length
    /// is at most `limit`: [`fit`](crate::fit) with [`Unit::X`](crate::Unit::X)
    /// on this counter. A URL is kept whole or left out, never cut into a
    /// broken link. It stops before U+FFFE, U+FEFF and U+FFFF, which X refuses.
    ///
    /// The weight of a prefix does not always grow with it: a URL weighs 23
    /// once it is complete, so `https://example.com` weighs less than
    /// `https://example.co` plus one more character would suggest, and
    /// cutting inside an emoji sequence twemoji reads as one can weigh more
    /// than the whole sequence. The search is exact under these rules:
    ///
    /// - after an ASCII whitespace character (a cluster of its own), nothing
    ///   carries over: no URL or emoji contains one, both expressions accept a
    ///   start right after it as at the start of a text, and NFC does not
    ///   compose across it. So the weight of a prefix is the weight up to the
    ///   last such space plus the weight of the rest on its own, and weights
    ///   at those spaces only grow. A binary search over them finds the run
    ///   (a "word" in the wide sense) the cut falls in.
    /// - inside that run, a longer prefix can weigh less only by completing a
    ///   URL (at most 4,096 units; a run without `.` holds none) or an emoji
    ///   sequence. A binary search finds where the weight first passes the
    ///   limit, then every boundary up to 4,104 UTF-16 units further (64 in a
    ///   run without `.`) is weighed, and the search repeats from any better
    ///   cut found there. Boundaries inside a URL of the whole text are skipped
    ///   (no URL contains a space, so the first step never meets one).
    ///
    /// ```
    /// use textmeasure::x::Counter;
    /// let x = Counter::default();
    /// let s = "see https://example.com/a/very/long/path ok";
    /// let f = x.fit(s, 27); // the whole text weighs 30
    /// assert_eq!((&s[..f.end], f.length), ("see https://example.com/a/very/long/path", 27));
    /// // 4 + 23 does not fit in 26: the URL goes, not "https://example.c" (17).
    /// assert_eq!(&s[..x.fit(s, 26).end], "see ");
    /// ```
    pub fn fit(&self, text: &str, limit: usize) -> crate::Fit {
        let mut out = crate::Fit { end: 0, length: 0, complete: false, stopped_at_control: false, stopped_at: None };
        let weigh = |p: &str| self.parse(p).ok().map(|r| r.weighted_length as usize);
        let stop =
            text.char_indices().find(|&(_, c)| matches!(c, '\u{FFFE}' | '\u{FEFF}' | '\u{FFFF}')).map(|(i, _)| i);
        let text = &text[..stop.unwrap_or(text.len())];
        out.stopped_at = stop;
        let whole = match self.parse(text) {
            Ok(p) if p.weighted_length as usize <= limit => {
                out.end = text.len();
                out.length = p.weighted_length as usize;
                out.complete = stop.is_none();
                return out;
            }
            Ok(p) => p,
            // Out of steps: nothing is known to fit.
            Err(_) => return out,
        };
        let bounds = crate::grapheme_boundaries(text);
        let last = bounds.len() - 1; // the whole text, which does not fit
        let cluster = |k: usize| &text[bounds[k - 1]..bounds[k]];
        // Where each boundary falls in the NFC text the URL offsets refer to.
        // NFC composes only within a grapheme cluster, so it can go cluster by
        // cluster.
        let mut at = Vec::with_capacity(bounds.len());
        at.push(0);
        for k in 1..=last {
            let c = cluster(k);
            let n = if whole.normalized {
                hanenc::normalize::nfc(c).encode_utf16().count()
            } else {
                c.encode_utf16().count()
            };
            at.push(at[k - 1] + n);
        }
        let inside_url = |k: usize| whole.urls.iter().any(|&(s, l)| s < at[k] && at[k] < s + l);
        let spaces: Vec<usize> = core::iter::once(0)
            .chain(
                (1..=last)
                    .filter(|&k| matches!(cluster(k).as_bytes(), [b'\t' | b'\n' | b'\x0B' | b'\x0C' | b'\r' | b' '])),
            )
            .collect();
        // spaces[lo] fits (the empty prefix weighs 0); spaces[hi] does not.
        let (mut lo, mut hi) = (0, spaces.len());
        let mut base = 0;
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            match weigh(&text[..bounds[spaces[mid]]]) {
                Some(w) if w <= limit => {
                    lo = mid;
                    base = w;
                }
                _ => hi = mid,
            }
        }
        let a = spaces[lo];
        let b = spaces.get(hi).copied().unwrap_or(last);
        let run = &text[bounds[a]..bounds[b]];
        let weigh_run =
            |k: usize| self.parse(&run[..bounds[k] - bounds[a]]).ok().map(|r| base + r.weighted_length as usize);
        let fits = |k: usize| !inside_url(k) && weigh_run(k).is_some_and(|w| w <= limit);
        let window = if run.contains('.') { MAX_URL_LENGTH + 8 } else { 64 };
        let mut best = a;
        loop {
            let (mut l, mut h) = (best, b);
            while h - l > 1 {
                let m = (l + h) / 2;
                if fits(m) { l = m } else { h = m }
            }
            best = l;
            let mut units = 0;
            let mut improved = false;
            for k in l + 1..b {
                units += cluster(k).encode_utf16().count();
                if units > window {
                    break;
                }
                if fits(k) {
                    best = k;
                    improved = true;
                }
            }
            if !improved {
                break;
            }
        }
        out.end = bounds[best];
        out.length = if best == a { base } else { weigh_run(best).unwrap_or(0) };
        out
    }

    /// `extractUrlsWithIndices(text)` with `extractUrlsWithoutProtocol: true`:
    /// `(start, length of the url string)` in UTF-16 units of `t`.
    fn extract_urls(&self, t: &[u16], u: &[u32]) -> Result<Vec<(usize, usize)>, Error> {
        let mut out = Vec::new();
        if t.is_empty() || !t.contains(&(b'.' as u16)) {
            return Ok(out);
        }
        let mut last_index = 0;
        while let Some(caps) = self.url.exec_units(u, last_index)? {
            // A match always holds a domain, so it is never empty.
            last_index = caps[1];
            let before = span(&caps, 2).map_or(&t[0..0], |(a, b)| &t[a..b]);
            let Some((url_start, url_end)) = span(&caps, 3) else { continue };
            let protocol = span(&caps, 4);
            let Some((dom_start, dom_end)) = span(&caps, 5) else { continue };
            let domain = &t[dom_start..dom_end];
            let path = span(&caps, 7).filter(|(a, b)| b > a);
            let end_position = last_index;
            let url_len = url_end - url_start;
            let start_position = end_position - url_len;
            let protocol_len = protocol.map_or(8, |(a, b)| b - a); // 'https://'
            if !is_valid_url(url_len, protocol_len, domain, &self.ascii_domain)? {
                continue;
            }
            match protocol {
                None => {
                    if self.preceding.exec_units(&units(before), 0)?.is_some() {
                        continue;
                    }
                    let du = units(domain);
                    let mut last: Option<(usize, usize)> = None; // (start in t, url length)
                    let mut ascii_end = 0;
                    let mut from = 0;
                    while let Some(m) = self.ascii_domain.exec_units(&du, from)? {
                        let (a, b) = (m[0], m[1]);
                        from = if b > a { b } else { b + 1 };
                        let found = &domain[a..b];
                        let ascii_start = index_of(domain, found, ascii_end).unwrap_or(usize::MAX);
                        // indexOf finds the match itself at the latest, so this never fails.
                        if ascii_start == usize::MAX {
                            continue;
                        }
                        ascii_end = ascii_start + found.len();
                        let e = (start_position + ascii_start, found.len());
                        out.push(e);
                        last = Some(e);
                    }
                    let Some(_) = last else { continue };
                    if path.is_some() {
                        // lastUrl.url = url.replace(domain, lastUrl.url): the url starts
                        // with the domain when there is no protocol.
                        let (s, len) = out.pop().unwrap_or((0, 0));
                        out.push((s, url_len - domain.len() + len));
                    }
                }
                Some(_) => {
                    let url = &t[url_start..url_end];
                    match self.tco.exec_units(&units(url), 0)? {
                        Some(m) => {
                            let slug = span(&m, 1).map_or(0, |(a, b)| b - a);
                            if slug > 40 {
                                continue;
                            }
                            out.push((start_position, m[1] - m[0]));
                        }
                        None => out.push((start_position, url_len)),
                    }
                }
            }
        }
        Ok(out)
    }
}

const MAX_URL_LENGTH: usize = 4096;

/// `isValidUrl(url, protocol || 'https://', domain)` with twitter-text's
/// `idna.toAscii` and Node's built-in punycode 2.1.0.
fn is_valid_url(url_len: usize, protocol_len: usize, domain: &[u16], ascii_domain: &Regex) -> Result<bool, Error> {
    const XN: [u16; 4] = [b'x' as u16, b'n' as u16, b'-' as u16, b'-' as u16];
    if domain.len() >= 4 && domain[..4] == XN && ascii_domain.exec_units(&units(domain), 0)?.is_none() {
        return Ok(false);
    }
    for label in domain.split(|&c| c == b'.' as u16) {
        let n = punycode_to_ascii_len(label)?;
        if !(1..=63).contains(&n) {
            return Ok(false);
        }
    }
    // toAscii returns the labels joined again (the domain itself), so the
    // length test uses the url as it is.
    Ok(!domain.is_empty() && protocol_len + url_len <= MAX_URL_LENGTH)
}

/// `punycode.toASCII(label).length`: split at `.`, U+3002, U+FF0E, U+FF61
/// (and keep anything before an `@`), `xn--` + RFC 3492 for a part with a
/// character outside U+0020..U+007E.
fn punycode_to_ascii_len(label: &[u16]) -> Result<usize, Error> {
    let at = label.iter().position(|&c| c == b'@' as u16);
    let (prefix, rest) = match at {
        // split('@') keeps parts[1] only, up to the next '@'.
        Some(p) => {
            let tail = &label[p + 1..];
            let end = tail.iter().position(|&c| c == b'@' as u16).unwrap_or(tail.len());
            (p + 1, &tail[..end])
        }
        None => (0, label),
    };
    let mut total = prefix;
    let parts: Vec<&[u16]> = rest.split(|&c| matches!(c, 0x2E | 0x3002 | 0xFF0E | 0xFF61)).collect();
    for (k, part) in parts.iter().enumerate() {
        if k > 0 {
            total += 1;
        }
        total +=
            if part.iter().any(|&c| !(0x20..=0x7E).contains(&c)) { 4 + punycode_encode_len(part)? } else { part.len() };
    }
    Ok(total)
}

/// Length of RFC 3492 `encode` of a UTF-16 string (lone surrogates are code
/// points of their own, as in punycode's `ucs2decode`).
fn punycode_encode_len(s: &[u16]) -> Result<usize, Error> {
    const BASE: u64 = 36;
    const T_MIN: u64 = 1;
    const T_MAX: u64 = 26;
    const MAX_INT: u64 = 0x7FFF_FFFF;
    let mut input: Vec<u64> = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        let c = s[i] as u64;
        if (0xD800..=0xDBFF).contains(&c) && i + 1 < s.len() && (0xDC00..=0xDFFF).contains(&(s[i + 1] as u64)) {
            input.push(0x10000 + ((c - 0xD800) << 10) + (s[i + 1] as u64 - 0xDC00));
            i += 2;
        } else {
            input.push(c);
            i += 1;
        }
    }
    let adapt = |mut delta: u64, num_points: u64, first: bool| -> u64 {
        let mut k = 0;
        delta = if first { delta / 700 } else { delta / 2 };
        delta += delta / num_points;
        while delta > ((BASE - T_MIN) * T_MAX) / 2 {
            delta /= BASE - T_MIN;
            k += BASE;
        }
        k + (BASE - T_MIN + 1) * delta / (delta + 38)
    };
    let mut out = input.iter().filter(|&&c| c < 0x80).count();
    let basic = out as u64;
    let mut handled = basic;
    if basic > 0 {
        out += 1;
    }
    let (mut n, mut delta, mut bias) = (128u64, 0u64, 72u64);
    let len = input.len() as u64;
    while handled < len {
        let m = input.iter().copied().filter(|&c| c >= n).min().unwrap_or(MAX_INT);
        let plus_one = handled + 1;
        if m - n > (MAX_INT - delta) / plus_one {
            return Err(Error::PunycodeOverflow);
        }
        delta += (m - n) * plus_one;
        n = m;
        for &c in &input {
            if c < n {
                delta += 1;
                if delta > MAX_INT {
                    return Err(Error::PunycodeOverflow);
                }
            }
            if c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        T_MIN
                    } else if k >= bias + T_MAX {
                        T_MAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    out += 1;
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                out += 1;
                bias = adapt(delta, plus_one, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enc(s: &str) -> usize {
        punycode_encode_len(&s.encode_utf16().collect::<Vec<_>>()).unwrap()
    }

    #[test]
    fn punycode_lengths() {
        // RFC 3492 7.1 samples and common labels.
        assert_eq!(enc("bücher"), "bcher-kva".len());
        assert_eq!(enc("한국"), "3e0b707e".len());
        assert_eq!(enc("😀"), "e28h".len());
        assert_eq!(enc("他们为什么不说中文"), "ihqwcrb4cv8a8dqg056pqjye".len());
    }
}
