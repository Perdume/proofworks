//! Unicode 18.0.0 character properties used by IDNA processing.

use crate::lookup::{in_set, range_value};
use crate::tables::ucd;

/// Bidi_Class, in the order the generated table uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(clippy::upper_case_acronyms, missing_docs)]
pub enum BidiClass {
    L,
    R,
    AL,
    AN,
    EN,
    ES,
    CS,
    ET,
    ON,
    BN,
    NSM,
    B,
    S,
    WS,
    LRE,
    LRO,
    RLE,
    RLO,
    PDF,
    LRI,
    RLI,
    FSI,
    PDI,
}

const BIDI: [BidiClass; 23] = [
    BidiClass::L,
    BidiClass::R,
    BidiClass::AL,
    BidiClass::AN,
    BidiClass::EN,
    BidiClass::ES,
    BidiClass::CS,
    BidiClass::ET,
    BidiClass::ON,
    BidiClass::BN,
    BidiClass::NSM,
    BidiClass::B,
    BidiClass::S,
    BidiClass::WS,
    BidiClass::LRE,
    BidiClass::LRO,
    BidiClass::RLE,
    BidiClass::RLO,
    BidiClass::PDF,
    BidiClass::LRI,
    BidiClass::RLI,
    BidiClass::FSI,
    BidiClass::PDI,
];

/// Bidi_Class of `c`.
#[inline]
pub fn bidi_class(c: char) -> BidiClass {
    let cp = c as u32;
    if cp < 0x80 {
        // Fast path, values from DerivedBidiClass.txt.
        return match c {
            'a'..='z' | 'A'..='Z' => BidiClass::L,
            '0'..='9' => BidiClass::EN,
            '-' | '+' => BidiClass::ES,
            '.' | ',' | ':' | '/' => BidiClass::CS,
            '#' | '$' | '%' => BidiClass::ET,
            _ => BIDI[range_value(&ucd::BIDI_STARTS, &ucd::BIDI_VALUES, cp) as usize],
        };
    }
    BIDI[range_value(&ucd::BIDI_STARTS, &ucd::BIDI_VALUES, cp) as usize]
}

/// Joining_Type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum JoiningType {
    NonJoining,
    JoinCausing,
    DualJoining,
    LeftJoining,
    RightJoining,
    Transparent,
}

/// Joining_Type of `c`.
#[inline]
pub fn joining_type(c: char) -> JoiningType {
    match range_value(&ucd::JT_STARTS, &ucd::JT_VALUES, c as u32) {
        1 => JoiningType::JoinCausing,
        2 => JoiningType::DualJoining,
        3 => JoiningType::LeftJoining,
        4 => JoiningType::RightJoining,
        5 => JoiningType::Transparent,
        _ => JoiningType::NonJoining,
    }
}

/// Canonical_Combining_Class of `c`.
#[inline]
pub fn ccc(c: char) -> u8 {
    let cp = c as u32;
    if cp < 0x300 {
        return 0;
    }
    range_value(&ucd::CCC_STARTS, &ucd::CCC_VALUES, cp)
}

/// General_Category=Mark (Mn, Mc or Me).
#[inline]
pub fn is_mark(c: char) -> bool {
    let cp = c as u32;
    cp >= 0x300 && in_set(&ucd::MARK, cp)
}

/// The scripts that RFC 5892's CONTEXTO rules mention.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Script {
    Other,
    Greek,
    Hebrew,
    Hiragana,
    Katakana,
    Han,
}

/// Script of `c`, restricted to the values the CONTEXTO rules test.
#[inline]
pub fn script(c: char) -> Script {
    match range_value(&ucd::SCRIPT_STARTS, &ucd::SCRIPT_VALUES, c as u32) {
        1 => Script::Greek,
        2 => Script::Hebrew,
        3 => Script::Hiragana,
        4 => Script::Katakana,
        5 => Script::Han,
        _ => Script::Other,
    }
}
