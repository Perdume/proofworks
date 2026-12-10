//! The IDNA2008 label rules shared by UTS #46 and IDNA2008 processing:
//! the Bidi rule (RFC 5893 section 2), CONTEXTJ (RFC 5892 A.1, A.2) and
//! CONTEXTO (RFC 5892 A.3 - A.9).

use crate::props::{BidiClass, JoiningType, Script, bidi_class, ccc, joining_type, script};

const VIRAMA: u8 = 9;

/// Which of the six numbered conditions of RFC 5893 section 2 a label breaks
/// (bit `n - 1` for condition `n`). 0 means the label satisfies the Bidi rule.
pub fn bidi_rule(label: &[char]) -> u8 {
    use BidiClass::*;
    let Some(&first) = label.first() else {
        return 0;
    };
    let mut bad = 0u8;
    let rtl = match bidi_class(first) {
        L => false,
        R | AL => true,
        // Rule 1 broken: the label has no direction, so rules 2-6 (which are
        // stated for RTL and LTR labels) do not apply. This is also how the
        // IdnaTestV2.txt status codes are computed.
        _ => return 1,
    };
    // trailing NSMs are skipped for conditions 3 and 6
    let mut end = label.len();
    while end > 0 && bidi_class(label[end - 1]) == NSM {
        end -= 1;
    }
    if rtl {
        let mut has_en = false;
        let mut has_an = false;
        for &c in label {
            match bidi_class(c) {
                R | AL | ES | CS | ET | ON | BN | NSM => {}
                EN => has_en = true,
                AN => has_an = true,
                _ => bad |= 1 << 1, // B2
            }
        }
        if end == 0 || !matches!(bidi_class(label[end - 1]), R | AL | EN | AN) {
            bad |= 1 << 2; // B3
        }
        if has_en && has_an {
            bad |= 1 << 3; // B4
        }
    } else {
        for &c in label {
            if !matches!(bidi_class(c), L | EN | ES | CS | ET | ON | BN | NSM) {
                bad |= 1 << 4; // B5
            }
        }
        if end == 0 || !matches!(bidi_class(label[end - 1]), L | EN) {
            bad |= 1 << 5; // B6
        }
    }
    bad
}

/// Whether a domain is a "Bidi domain name" (RFC 5893 section 1.4): it has a
/// character with Bidi_Class R, AL or AN.
pub fn is_bidi_char(c: char) -> bool {
    let cp = c as u32;
    // Every R, AL and AN code point of Unicode 18.0.0 lies in these windows
    // (checked exhaustively by tests/tables.rs).
    let maybe = matches!(cp, 0x590..=0x8FF | 0x200F | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF);
    maybe && matches!(bidi_class(c), BidiClass::R | BidiClass::AL | BidiClass::AN)
}

/// RFC 5892 A.1 (ZERO WIDTH NON-JOINER) at `label[i]`.
pub fn zwnj_ok(label: &[char], i: usize) -> bool {
    if i > 0 && ccc(label[i - 1]) == VIRAMA {
        return true;
    }
    // (Joining_Type:{L,D})(Joining_Type:T)*‌(Joining_Type:T)*(Joining_Type:{R,D})
    let mut j = i;
    let mut left = false;
    while j > 0 {
        j -= 1;
        match joining_type(label[j]) {
            JoiningType::Transparent => continue,
            JoiningType::LeftJoining | JoiningType::DualJoining => left = true,
            _ => {}
        }
        break;
    }
    if !left {
        return false;
    }
    for &c in &label[i + 1..] {
        match joining_type(c) {
            JoiningType::Transparent => continue,
            JoiningType::RightJoining | JoiningType::DualJoining => return true,
            _ => return false,
        }
    }
    false
}

/// RFC 5892 A.2 (ZERO WIDTH JOINER) at `label[i]`.
pub fn zwj_ok(label: &[char], i: usize) -> bool {
    i > 0 && ccc(label[i - 1]) == VIRAMA
}

/// RFC 5892 A.3 - A.9 for the CONTEXTO code point `label[i]`. Code points
/// without a rule are not allowed (RFC 5891 section 5.4).
pub fn contexto_ok(label: &[char], i: usize) -> bool {
    let c = label[i];
    match c as u32 {
        // A.3 MIDDLE DOT: between two 'l'
        0x00B7 => i > 0 && label[i - 1] == 'l' && label.get(i + 1) == Some(&'l'),
        // A.4 GREEK LOWER NUMERAL SIGN (KERAIA): followed by Greek
        0x0375 => label
            .get(i + 1)
            .is_some_and(|&n| script(n) == Script::Greek),
        // A.5, A.6 HEBREW PUNCTUATION GERESH / GERSHAYIM: preceded by Hebrew
        0x05F3 | 0x05F4 => i > 0 && script(label[i - 1]) == Script::Hebrew,
        // A.7 KATAKANA MIDDLE DOT: the label has Hiragana, Katakana or Han
        0x30FB => label.iter().any(|&x| {
            x != '\u{30FB}'
                && matches!(script(x), Script::Hiragana | Script::Katakana | Script::Han)
        }),
        // A.8 ARABIC-INDIC DIGITS: no Extended Arabic-Indic digit in the label
        0x0660..=0x0669 => !label.iter().any(|&x| ('\u{6F0}'..='\u{6F9}').contains(&x)),
        // A.9 EXTENDED ARABIC-INDIC DIGITS: no Arabic-Indic digit in the label
        0x06F0..=0x06F9 => !label.iter().any(|&x| ('\u{660}'..='\u{669}').contains(&x)),
        _ => false,
    }
}

/// [`contexto_ok`] for the CONTEXTO code points of one label, one after the
/// other. Rules A.7 - A.9 ask a question about the whole label; it is
/// answered once per label, not once per code point (which was quadratic in
/// the length of a label made of such code points).
#[derive(Default)]
pub(crate) struct Contexto {
    kana_or_han: Option<bool>,
    arabic_indic: Option<bool>,
    extended_arabic_indic: Option<bool>,
}

impl Contexto {
    /// [`contexto_ok`]`(label, i)`; `label` is the same on every call.
    pub(crate) fn ok(&mut self, label: &[char], i: usize) -> bool {
        match label[i] as u32 {
            0x30FB => *self.kana_or_han.get_or_insert_with(|| {
                label.iter().any(|&x| {
                    x != '\u{30FB}'
                        && matches!(script(x), Script::Hiragana | Script::Katakana | Script::Han)
                })
            }),
            0x0660..=0x0669 => !*self
                .extended_arabic_indic
                .get_or_insert_with(|| label.iter().any(|&x| ('\u{6F0}'..='\u{6F9}').contains(&x))),
            0x06F0..=0x06F9 => !*self
                .arabic_indic
                .get_or_insert_with(|| label.iter().any(|&x| ('\u{660}'..='\u{669}').contains(&x))),
            _ => contexto_ok(label, i),
        }
    }
}
