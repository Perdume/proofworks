//! Characters a reader cannot see, or that change what they see.

use alloc::string::String;
use alloc::vec::Vec;

use crate::grapheme::GbState;
use crate::props::{Gc, props};
use crate::tables::NAMES;

/// Why [`scan`] reports a character.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// Bidi_Control (U+061C, U+200E, U+200F, U+202A..U+202E, U+2066..U+2069):
    /// reorders the text around it ("Trojan Source").
    Bidi,
    /// A tag character (U+E0001, U+E0020..U+E007F) outside an emoji flag
    /// sequence: invisible ASCII, used to hide instructions in text given to AI
    /// models. [`hidden_tag_text`] decodes them.
    Tag,
    /// A variation selector outside an emoji presentation sequence.
    VariationSelector,
    /// Default_Ignorable_Code_Point or General_Category=Cf: zero width space,
    /// zero width (non-)joiner outside an emoji sequence, word joiner, soft
    /// hyphen, byte order mark, Hangul fillers, ...
    Invisible,
    /// A C0/C1 control character other than tab, line feed and carriage return.
    Control,
    /// A space other than U+0020: no-break space, ideographic space, en/em
    /// spaces, line/paragraph separators, ...
    Space,
    /// Private use (General_Category=Co): no standard glyph.
    PrivateUse,
    /// A noncharacter (U+FDD0..U+FDEF, U+xxFFFE, U+xxFFFF).
    Noncharacter,
    /// Unassigned in Unicode 17.0 (newer text, or garbage).
    Unassigned,
}

impl Kind {
    /// The kind's name on the command line and in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Bidi => "bidi",
            Kind::Tag => "tag",
            Kind::VariationSelector => "variation_selector",
            Kind::Invisible => "invisible",
            Kind::Control => "control",
            Kind::Space => "space",
            Kind::PrivateUse => "private_use",
            Kind::Noncharacter => "noncharacter",
            Kind::Unassigned => "unassigned",
        }
    }
}

/// One reported character.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Finding {
    /// Byte offset in the UTF-8 text.
    pub byte: usize,
    /// Code point index (Python string index).
    pub index: usize,
    /// UTF-16 offset (JavaScript string index).
    pub utf16: usize,
    /// The character.
    pub ch: char,
    /// Why it is reported.
    pub kind: Kind,
}

/// The kind `scan` gives `c` by itself (before emoji-sequence exemptions).
pub fn kind_of(c: char) -> Option<Kind> {
    let u = c as u32;
    let p = props(c);
    if p.bidi_control() {
        return Some(Kind::Bidi);
    }
    if u == 0xE0001 || (0xE0020..=0xE007F).contains(&u) {
        return Some(Kind::Tag);
    }
    if p.variation_selector() {
        return Some(Kind::VariationSelector);
    }
    let gc = p.gc();
    if p.default_ignorable() || gc == Gc::Cf {
        return Some(Kind::Invisible);
    }
    match gc {
        Gc::Cc if !matches!(c, '\t' | '\n' | '\r') => Some(Kind::Control),
        Gc::Zs if c != ' ' => Some(Kind::Space),
        Gc::Zl | Gc::Zp => Some(Kind::Space),
        Gc::Co => Some(Kind::PrivateUse),
        Gc::Cn if p.noncharacter() => Some(Kind::Noncharacter),
        Gc::Cn => Some(Kind::Unassigned),
        _ => None,
    }
}

/// Every character in `s` that a reader cannot see or that changes what they see,
/// in order. Parts of emoji are not reported: a ZWJ joining two emoji (GB11), a
/// VS15/VS16 after a character that has that variation sequence, and the tags of
/// a flag tag sequence (U+1F3F4, 1 to 7 tags `a-z`/`0-9`, U+E007F).
///
/// ```
/// use textmeasure::{scan, Kind};
/// let f = scan("pay\u{200B}pal 👨‍👩‍👧");
/// assert_eq!(f.len(), 1);
/// assert_eq!((f[0].ch, f[0].kind, f[0].index), ('\u{200B}', Kind::Invisible, 3));
/// ```
pub fn scan(s: &str) -> Vec<Finding> {
    let mut out: Vec<Finding> = Vec::new();
    let mut utf16 = 0;
    let mut gb: Option<GbState> = None;
    let mut prev: Option<char> = None;
    // A ZWJ finding that the next code point may exempt (GB11).
    let mut pending_zwj: Option<usize> = None;
    let flag_tags = flag_tag_spans(s);
    for (index, (byte, c)) in s.char_indices().enumerate() {
        let p = props(c);
        let joins = match gb.as_mut() {
            None => {
                gb = Some(GbState::start(p));
                false
            }
            Some(st) => {
                let joins = !st.breaks_before(p);
                st.advance(p);
                joins
            }
        };
        if let Some(i) = pending_zwj.take() {
            if joins && p.ext_pict() {
                out.remove(i);
            }
        }
        if let Some(kind) = kind_of(c) {
            let exempt = match c {
                '\u{FE0E}' | '\u{FE0F}' => prev.is_some_and(|b| props(b).variation_base()),
                _ if kind == Kind::Tag => flag_tags.iter().any(|&(a, b)| a <= byte && byte < b),
                _ => false,
            };
            if !exempt {
                if c == '\u{200D}' {
                    pending_zwj = Some(out.len());
                }
                out.push(Finding { byte, index, utf16, ch: c, kind });
            }
        }
        prev = Some(c);
        utf16 += c.len_utf16();
    }
    out
}

/// Byte ranges of the tags in flag tag sequences: U+1F3F4, 1..=7 of
/// U+E0030..U+E0039 / U+E0061..U+E007A, U+E007F.
fn flag_tag_spans(s: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut it = s.char_indices().peekable();
    while let Some((_, c)) = it.next() {
        if c != '\u{1F3F4}' {
            continue;
        }
        let start = match it.peek() {
            Some(&(i, _)) => i,
            None => break,
        };
        let mut n = 0;
        let mut look = it.clone();
        let mut ok = false;
        let mut end = start;
        while let Some(&(i, t)) = look.peek() {
            let u = t as u32;
            if (0xE0030..=0xE0039).contains(&u) || (0xE0061..=0xE007A).contains(&u) {
                n += 1;
                look.next();
            } else if u == 0xE007F {
                ok = (1..=7).contains(&n);
                end = i + t.len_utf8();
                break;
            } else {
                break;
            }
        }
        if ok {
            spans.push((start, end));
            it = look;
            it.next();
        }
    }
    spans
}

/// The ASCII text hidden in tag characters outside flag sequences (U+E0020..U+E007E
/// map to U+0020..U+007E), or `None` if there is none.
///
/// ```
/// let s = "hi\u{E0069}\u{E0067}\u{E006E}\u{E006F}\u{E0072}\u{E0065}";
/// assert_eq!(textmeasure::hidden_tag_text(s).as_deref(), Some("ignore"));
/// ```
pub fn hidden_tag_text(s: &str) -> Option<String> {
    let mut out = String::new();
    for f in scan(s) {
        let u = f.ch as u32;
        if f.kind == Kind::Tag && (0xE0020..=0xE007E).contains(&u) {
            out.push(char::from_u32(u - 0xE0000).unwrap_or('?'));
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// The Unicode name of a character `scan` can report, or of a printable ASCII
/// character; C0/C1 controls get their abbreviation (NUL, ESC, NEL, ...).
/// `None` for other characters (letters, emoji, ...), which this crate does not
/// carry names for.
///
/// ```
/// assert_eq!(textmeasure::name('\u{200B}').as_deref(), Some("ZERO WIDTH SPACE"));
/// assert_eq!(textmeasure::name('\u{E0041}').as_deref(), Some("TAG LATIN CAPITAL LETTER A"));
/// ```
pub fn name(c: char) -> Option<String> {
    let u = c as u32;
    if (0xE0100..=0xE01EF).contains(&u) {
        return Some(alloc::format!("VARIATION SELECTOR-{}", u - 0xE0100 + 17));
    }
    match u {
        0xE0001 => return Some("LANGUAGE TAG".into()),
        0xE007F => return Some("CANCEL TAG".into()),
        0xE0020..=0xE007E => {
            return lookup(u - 0xE0000).map(|n| alloc::format!("TAG {n}"));
        }
        _ => {}
    }
    lookup(u).map(String::from)
}

fn lookup(u: u32) -> Option<&'static str> {
    NAMES.binary_search_by_key(&u, |&(c, _)| c).ok().map(|i| NAMES[i].1)
}
