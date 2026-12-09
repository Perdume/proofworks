//! Zero-dependency Hangul toolkit with the behaviour of toss/es-hangul 2.4.0, for Rust, C and
//! WebAssembly.
//!
//! - Jamo: [`disassemble`], [`assemble`], [`combine_character`], [`remove_last_character`],
//!   [`get_choseong`] (search by initials), [`has_batchim`], ...
//! - Particles: [`josa`] (`사과` + `이/가` → `사과가`, `URL` + `으로/로` → `URL로`)
//! - Numbers: [`number_to_hangul`], [`amount_to_hangul`], [`number_to_hangul_mixed`], [`days`],
//!   [`susa`], [`seosusa`], [`hangul_to_number`], and [`gongmun_words`]/[`gongmun_amount`] for
//!   the official-document amount form `금113,560원(금일십일만삼천오백육십원)`
//! - Pronunciation: [`standardize_pronunciation`] (표준 발음법), [`romanize`] (국어의 로마자 표기법)
//! - Keyboard: [`convert_qwerty_to_hangul`] (`dkssud` → `안녕`), [`convert_hangul_to_qwerty`]
//! - Search: [`choseong_includes`] (`ㄱㅅ` finds `검색`), [`hangul_includes`]
//!
//! Every function is checked against es-hangul itself: its own test suite's calls and a seeded
//! random corpus, both recorded from the published npm package (`research/hangulkit/`). Where
//! es-hangul's answer is an artifact of JavaScript (half a surrogate pair, the text `undefined`,
//! `Object.prototype` names), hangulkit answers sensibly instead; FINDINGS.md lists each case.
//!
//! ```
//! use hangulkit::*;
//! assert_eq!(disassemble("값"), "ㄱㅏㅂㅅ");
//! assert_eq!(assemble(&["ㄱ", "ㅏ", "ㅂ", "ㅅ"]).unwrap(), "값");
//! assert_eq!(get_choseong("띄어 쓰기", false), "ㄸㅇ ㅆㄱ");
//! assert_eq!(josa("칫솔", Josa::EulReul), "칫솔을");
//! assert_eq!(number_to_hangul(12345, true).unwrap(), "일만 이천삼백사십오");
//! assert_eq!(gongmun_amount(113560).unwrap(), "금113,560원(금일십일만삼천오백육십원)");
//! assert_eq!(romanize("백마").unwrap(), "baengma");
//! assert_eq!(convert_qwerty_to_hangul("dkssud"), "안녕");
//! assert!(choseong_includes("프론트엔드", "ㅍㄹㅌ"));
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod consts;
mod error;
mod jamo;
mod josa;
pub mod js;
mod keyboard;
pub mod nfd;
mod number;
mod pronunciation;
mod search;
mod tables;

pub use crate::consts::{
    CHOSEONGS, HANGUL_CARDINAL, HANGUL_DIGITS, HANGUL_NUMBERS, JONGSEONG_JAMO, JONGSEONGS, JUNGSEONG_JAMO, JUNGSEONGS,
};
pub use crate::error::{Error, ErrorKind};
pub use crate::jamo::{
    BatchimKind, Syllable, assemble, assemble_str, binary_assemble, binary_assemble_characters, can_be_choseong,
    can_be_jongseong, can_be_jungseong, combine_character, combine_vowels, disassemble, disassemble_complete_character,
    disassemble_to_groups, get_choseong, get_jongseong, get_jungseong, has_batchim, is_hangul, is_hangul_alphabet,
    is_hangul_character, is_jamo, is_syllable, remove_last_character,
};
pub use crate::josa::{Josa, josa, josa_pick};
pub use crate::keyboard::{
    convert_hangul_to_qwerty, convert_qwerty_to_alphabet, convert_qwerty_to_hangul, jamo_to_qwerty_key,
    qwerty_key_to_jamo,
};
pub use crate::number::{
    GONGMUN_MAX, amount_to_hangul, amount_to_hangul_number, days, gongmun_amount, gongmun_words, group_thousands,
    hangul_to_number, number_to_hangul, number_to_hangul_mixed, seosusa, susa,
};
pub use crate::pronunciation::{romanize, standardize_pronunciation};
pub use crate::search::{choseong_includes, hangul_includes};

/// es-hangul's internal pronunciation rules, one function per rule, for the fixture harness.
#[doc(hidden)]
pub mod __rules {
    pub use crate::pronunciation::{
        Syl, transform_hard_conversion, transform_nl_assimilation, transform9and10and11th, transform12th,
        transform13and14th, transform16th, transform17th, transform18th, transform19th, transform20th,
    };
}

/// The es-hangul release whose behaviour hangulkit reproduces.
pub const ES_HANGUL_VERSION: &str = "2.4.0";

/// The Rust examples in README.md run as doctests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
