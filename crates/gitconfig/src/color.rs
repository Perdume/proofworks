//! git's color values (`color.*` settings, `git config --type=color`):
//! a port of `color_parse_mem` from git's `color.c`.
//!
//! A value is whitespace-separated words: `reset`, up to two colors
//! (foreground, then background) and any number of attributes. Colors are
//! `normal`, `default`, the eight ANSI names with an optional `bright`
//! prefix, a number from -1 to 255, or `#rrggbb` (and, from git 2.46,
//! `#rgb`). Attributes are `bold`, `dim`, `italic`, `ul`, `blink`,
//! `reverse` and `strike`, each with an optional `no` or `no-` prefix.
//! Color names and `reset` ignore case; attributes do not.
//!
//! ```
//! use gitconfig::color::{parse, Color, Spec};
//! let c = parse(b"bold red #102030")?;
//! assert_eq!(c.fg, Spec::Ansi(31));
//! assert_eq!(c.bg, Spec::Rgb(0x10, 0x20, 0x30));
//! assert_eq!(c.to_ansi(), b"\x1b[1;31;48;2;16;32;48m");
//! # Ok::<(), gitconfig::color::ColorError>(())
//! ```

use alloc::vec::Vec;

/// One foreground or background color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Spec {
    /// Not given.
    Unspecified,
    /// `normal` or `-1`: no change.
    Normal,
    /// An SGR foreground code: 30-37, 39 (`default`) or 90-97 (`bright*`,
    /// and the numbers 8-15).
    Ansi(u8),
    /// A 256-color palette index, 16-255.
    Palette(u8),
    /// 24-bit color.
    Rgb(u8, u8, u8),
}

impl Spec {
    fn is_empty(self) -> bool {
        matches!(self, Spec::Unspecified | Spec::Normal)
    }
}

/// A parsed color value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Color {
    /// `reset` was given.
    pub reset: bool,
    /// Set SGR attribute codes, as bits (`1 << code`): 1 bold, 2 dim,
    /// 3 italic, 4 ul, 5 blink, 7 reverse, 9 strike, 22-29 their negations.
    pub attrs: u32,
    /// Foreground.
    pub fg: Spec,
    /// Background.
    pub bg: Spec,
}

/// `invalid color value`: a word that is neither `reset`, a color nor an
/// attribute, or a third color.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ColorError;

impl core::fmt::Display for ColorError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("invalid color value")
    }
}

#[cfg(feature = "std")]
impl std::error::Error for ColorError {}

/// git's `isspace` (space, TAB, LF, CR).
fn git_space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// `match_word`: the whole word, ignoring ASCII case.
fn word_is(word: &[u8], name: &[u8]) -> bool {
    word.eq_ignore_ascii_case(name)
}

fn hexval(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// `parse_ansi_color`.
fn ansi(word: &[u8]) -> Option<Spec> {
    const NAMES: [&[u8]; 8] = [
        b"black", b"red", b"green", b"yellow", b"blue", b"magenta", b"cyan", b"white",
    ];
    if word_is(word, b"default") {
        return Some(Spec::Ansi(39));
    }
    let (base, name) = match word.get(..6) {
        Some(p) if p.eq_ignore_ascii_case(b"bright") => (90, &word[6..]),
        _ => (30, word),
    };
    NAMES
        .iter()
        .position(|n| word_is(name, n))
        .map(|i| Spec::Ansi(base + i as u8))
}

/// C `strtol(word, &end, 10)` consuming the whole word: leading C
/// whitespace (only `\v` and `\f` can be left inside a word), an optional
/// sign, then digits to the end.
fn whole_number(word: &[u8]) -> Option<i64> {
    let mut i = 0;
    while i < word.len() && matches!(word[i], 0x0b | 0x0c) {
        i += 1;
    }
    let neg = match word.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let digits = &word[i..];
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    // strtol saturates; anything this long is out of range either way.
    let mut v: i64 = 0;
    for &d in digits {
        v = v.saturating_mul(10).saturating_add(i64::from(d - b'0'));
    }
    Some(if neg { -v } else { v })
}

/// `parse_color`.
fn color(word: &[u8], short_hex: bool) -> Option<Spec> {
    if word_is(word, b"normal") {
        return Some(Spec::Normal);
    }
    let width = match word.len() {
        7 => Some(2),
        4 if short_hex => Some(1),
        _ => None,
    };
    if let (Some(w), Some(b'#')) = (width, word.first()) {
        let comp = |k: usize| {
            let s = &word[1 + k * w..1 + (k + 1) * w];
            Some(hexval(s[0])? << 4 | hexval(s[w - 1])?)
        };
        if let (Some(r), Some(g), Some(b)) = (comp(0), comp(1), comp(2)) {
            return Some(Spec::Rgb(r, g, b));
        }
    }
    if let Some(s) = ansi(word) {
        return Some(s);
    }
    match whole_number(word)? {
        -1 => Some(Spec::Normal),
        v @ 0..=7 => Some(Spec::Ansi(30 + v as u8)),
        v @ 8..=15 => Some(Spec::Ansi(90 + v as u8 - 8)),
        v @ 16..=255 => Some(Spec::Palette(v as u8)),
        _ => None,
    }
}

/// `parse_attr`: the SGR code, case-sensitive, `no`/`no-` negates.
fn attr(word: &[u8]) -> Option<u32> {
    let (neg, name) = match word.strip_prefix(b"no") {
        Some(rest) => (true, rest.strip_prefix(b"-").unwrap_or(rest)),
        None => (false, word),
    };
    let (on, off) = match name {
        b"bold" => (1, 22),
        b"dim" => (2, 22),
        b"italic" => (3, 23),
        b"ul" => (4, 24),
        b"blink" => (5, 25),
        b"reverse" => (7, 27),
        b"strike" => (9, 29),
        _ => return None,
    };
    Some(if neg { off } else { on })
}

fn parse_impl(value: &[u8], short_hex: bool) -> Result<Color, ColorError> {
    let mut c = Color {
        reset: false,
        attrs: 0,
        fg: Spec::Unspecified,
        bg: Spec::Unspecified,
    };
    for word in value.split(|&b| git_space(b)).filter(|w| !w.is_empty()) {
        if word_is(word, b"reset") {
            c.reset = true;
        } else if let Some(s) = color(word, short_hex) {
            if c.fg == Spec::Unspecified {
                c.fg = s;
            } else if c.bg == Spec::Unspecified {
                c.bg = s;
            } else {
                return Err(ColorError);
            }
        } else if let Some(a) = attr(word) {
            c.attrs |= 1 << a;
        } else {
            return Err(ColorError);
        }
    }
    Ok(c)
}

/// Parse a color value as git 2.46 and later do. A value that is empty or
/// all whitespace is valid and does nothing. Parsing stops at a NUL, as git
/// sees the value as a C string.
pub fn parse(value: &[u8]) -> Result<Color, ColorError> {
    parse_impl(cut_nul(value), true)
}

/// Parse a color value as git up to 2.45 does: `#rgb` is not a color.
pub fn parse_before_2_46(value: &[u8]) -> Result<Color, ColorError> {
    parse_impl(cut_nul(value), false)
}

fn cut_nul(v: &[u8]) -> &[u8] {
    v.iter().position(|&c| c == 0).map_or(v, |n| &v[..n])
}

fn push_num(out: &mut Vec<u8>, mut n: u32) {
    let mut buf = [0u8; 10];
    let mut i = buf.len();
    loop {
        i -= 1;
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    out.extend_from_slice(&buf[i..]);
}

fn push_spec(out: &mut Vec<u8>, s: Spec, background: bool) {
    let off = if background { 10 } else { 0 };
    match s {
        Spec::Unspecified | Spec::Normal => {}
        Spec::Ansi(v) => push_num(out, u32::from(v) + off),
        Spec::Palette(v) => {
            push_num(out, 38 + off);
            out.extend_from_slice(b";5;");
            push_num(out, u32::from(v));
        }
        Spec::Rgb(r, g, b) => {
            push_num(out, 38 + off);
            out.extend_from_slice(b";2;");
            push_num(out, u32::from(r));
            out.push(b';');
            push_num(out, u32::from(g));
            out.push(b';');
            push_num(out, u32::from(b));
        }
    }
}

impl Color {
    /// The escape sequence git prints for it (`git config --type=color`),
    /// without a line end; empty when the value sets nothing. `reset` adds
    /// no code of its own: `ESC [ m` already resets.
    pub fn to_ansi(&self) -> Vec<u8> {
        let mut out = Vec::new();
        if !(self.reset || self.attrs != 0 || !self.fg.is_empty() || !self.bg.is_empty()) {
            return out;
        }
        out.extend_from_slice(b"\x1b[");
        let mut sep = usize::from(self.reset);
        for code in 0..32 {
            if self.attrs & (1 << code) == 0 {
                continue;
            }
            if sep > 0 {
                out.push(b';');
            }
            sep += 1;
            push_num(&mut out, code);
        }
        for (s, bg) in [(self.fg, false), (self.bg, true)] {
            if s.is_empty() {
                continue;
            }
            if sep > 0 {
                out.push(b';');
            }
            sep += 1;
            push_spec(&mut out, s, bg);
        }
        out.push(b'm');
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ansi_of(v: &str) -> Option<Vec<u8>> {
        parse(v.as_bytes()).ok().map(|c| c.to_ansi())
    }

    #[test]
    fn words() {
        assert_eq!(ansi_of("bold red"), Some(b"\x1b[1;31m".to_vec()));
        assert_eq!(ansi_of("reset"), Some(b"\x1b[m".to_vec()));
        assert_eq!(ansi_of("reset bold"), Some(b"\x1b[;1m".to_vec()));
        assert_eq!(ansi_of(""), Some(Vec::new()));
        assert_eq!(ansi_of("normal"), Some(Vec::new()));
        assert_eq!(ansi_of("normal red"), Some(b"\x1b[41m".to_vec()));
        assert_eq!(ansi_of("BrightRed"), Some(b"\x1b[91m".to_vec()));
        assert_eq!(ansi_of("brightdefault"), None);
        assert_eq!(ansi_of("Bold"), None);
        assert_eq!(ansi_of("no-bold nobold"), Some(b"\x1b[22m".to_vec()));
        assert_eq!(ansi_of("no"), None);
        assert_eq!(ansi_of("12 200"), Some(b"\x1b[94;48;5;200m".to_vec()));
        assert_eq!(ansi_of("-1 +7"), Some(b"\x1b[47m".to_vec()));
        assert_eq!(ansi_of("-2"), None);
        assert_eq!(ansi_of("256"), None);
        assert_eq!(ansi_of("\x0b5"), Some(b"\x1b[35m".to_vec()));
        assert_eq!(ansi_of("red blue green"), None);
        assert_eq!(ansi_of("#ff0000"), Some(b"\x1b[38;2;255;0;0m".to_vec()));
        assert_eq!(ansi_of("#f00"), Some(b"\x1b[38;2;255;0;0m".to_vec()));
        assert_eq!(parse_before_2_46(b"#f00"), Err(ColorError));
        assert_eq!(ansi_of("#gg0000"), None);
        assert_eq!(ansi_of("strike ul ul"), Some(b"\x1b[4;9m".to_vec()));
    }
}
