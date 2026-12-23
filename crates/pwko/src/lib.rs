//! Password strength for Korean users: how many guesses an attacker who knows
//! the usual patterns needs, a score from 0 to 4, and what makes the password
//! easy to guess, in Korean.
//!
//! The estimate is zxcvbn's (Dan Wheeler, USENIX Security 2016), ported from
//! the Python package zxcvbn 4.5.0 match for match: dictionary words with
//! capitals, l33t and reversed spellings, keyboard patterns, repeats,
//! sequences, years and dates are found anywhere in the password, and the
//! cheapest way to cover the password with them (at least one guess per
//! pattern, `l! · Π guesses + 10000^(l-1)` for `l` patterns) is the number of
//! guesses. [`Profile::Zxcvbn`] runs exactly that, with pwko's word lists, and
//! is compared with zxcvbn itself (`tests/oracle.rs`).
//!
//! [`Profile::Korean`] (the default) adds what Korean passwords are made of:
//!
//! - Hangul typed with the keyboard in English mode: `dkssud` is `안녕`,
//!   `tkfkdgo` is `사랑해` (2-beolsik, [`beolsik`]), and English or keyboard
//!   patterns typed in Hangul mode: `ㅂㅈㄷㄱ` is `qwer`;
//! - Korean words in Hangul (`사랑해`), in romanization (`saranghae`) and on
//!   the keyboard; Korean names in Hangul (`김민수`), romanized with the usual
//!   spellings (`kimminsu`, `minsukim`, `leejihoon`, `parkseojun`) and typed in
//!   English mode (`rlaalstn`);
//! - birthdays the Korean way (`950315`, `19950315`, `0315`, `95년3월15일`),
//!   mobile phone numbers (`01012345678`, `010-1234`) and resident
//!   registration numbers, which pwko counts as already known;
//! - the years 2020 to 2029 (zxcvbn's recent years end at 2019);
//! - keyboard walks Korean users favour (`1q2w3e4r`, `qwer1234`, `1qaz2wsx`,
//!   `asdfzxcv`) and Hangul sequences (`가나다라`, `ㄱㄴㄷㄹ`, `일이삼사`);
//! - Hangul text the attacker has not matched counts by its keys (`각` is 3
//!   keys, so 10³ guesses, where zxcvbn counts 10 for any character).
//!
//! No list of leaked passwords is used: only patterns, zxcvbn's own count of
//! English Wikipedia words and its US census name lists (rebuilt with
//! zxcvbn's rules, without its password list), and lists written for pwko:
//! Korean words and names, and 50 words people pick as a password
//! (`password`, `iloveyou`). README.md says where each comes from. A common
//! password that none of these explains is not recognised and can score 3.
//! Only the first [`LIMIT`] characters are scored; characters after them do
//! not change the score.
//!
//! ```
//! let pw = pwko::Pwko::new();
//! let r = pw.check("dkssud1234");
//! assert!(r.score <= 1);
//! assert_eq!(r.sequence[0].word, "안녕");
//! assert_eq!(r.findings(0)[0].rule, "pwko/korean-keyboard");
//!
//! let strong = pw.check("검은 고양이가 2시에 우산을 샀다");
//! assert_eq!(strong.score, 4);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

pub mod beolsik;
mod dict;
mod feedback;
#[rustfmt::skip]
mod graphs;
pub mod json;
mod korean;
mod matching;
mod math;
mod scoring;

use alloc::string::String;
use alloc::vec::Vec;

pub use dict::Dict;
pub use feedback::{Finding, RULES, Severity, crack_time_text};

/// Characters scored: the rest of a longer password is not looked at.
pub const LIMIT: usize = 100;

/// Which patterns are searched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// zxcvbn 4.5.0's matchers and scoring, nothing else, with pwko's English
    /// word and name lists. zxcvbn's own password list is not among them, so a
    /// score can be higher than zxcvbn's. Kept for the comparison with zxcvbn.
    Zxcvbn,
    /// zxcvbn plus the Korean patterns, Korean word and name lists, words
    /// people pick as a password, and keys counted for unmatched Hangul.
    Korean,
}

/// What a match is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Pattern {
    /// Characters no pattern explains (10 guesses each; Hangul by its keys).
    #[default]
    Bruteforce,
    /// A word or name from a list ([`Match::dict`]).
    Dictionary,
    /// A path over neighbouring keys (`qwerty`, `zxcvbn`, `7896`).
    Spatial,
    /// The same text again (`aaa`, `abcabc`).
    Repeat,
    /// Characters at equal steps (`abcd`, `9753`).
    Sequence,
    /// A recent year (`1987`).
    Regex,
    /// A date in any order (`11/11/91`).
    Date,
    /// A Korean-order date: YYMMDD, YYYYMMDD, MMDD, 95년3월15일.
    Birthday,
    /// A Korean phone number, whole or in part.
    Phone,
    /// A resident registration number (주민등록번호).
    Rrn,
    /// A Korean name, in Hangul or romanized.
    Name,
    /// A keyboard walk by columns (`1q2w3e4r`) or rows (`qwer1234`).
    Walk,
    /// A Hangul sequence (`가나다라`, `ㄱㄴㄷ`, `일이삼사`).
    HangulSequence,
}

impl Pattern {
    /// zxcvbn's name for the pattern (`dictionary`, `spatial`, ...), and
    /// pwko's for the Korean ones.
    pub fn name(self) -> &'static str {
        match self {
            Pattern::Bruteforce => "bruteforce",
            Pattern::Dictionary => "dictionary",
            Pattern::Spatial => "spatial",
            Pattern::Repeat => "repeat",
            Pattern::Sequence => "sequence",
            Pattern::Regex => "regex",
            Pattern::Date => "date",
            Pattern::Birthday => "birthday",
            Pattern::Phone => "phone",
            Pattern::Rrn => "rrn",
            Pattern::Name => "korean_name",
            Pattern::Walk => "walk",
            Pattern::HangulSequence => "hangul_sequence",
        }
    }
}

/// How the keys of a match were typed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Typed {
    /// As they are.
    #[default]
    AsIs,
    /// Latin letters that are Hangul typed in English mode (`dkssud` = 안녕).
    HangulOnQwerty,
    /// Hangul that is Latin keys typed in Hangul mode (`ㅂㅈㄷㄱ` = qwer).
    QwertyInHangul,
}

/// One pattern found in the password. Fields that do not apply to the
/// pattern are empty or zero.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Match {
    /// First character (counted in characters, from 0).
    pub i: usize,
    /// Last character, inclusive (zxcvbn's convention).
    pub j: usize,
    /// The characters `i..=j` of the password.
    pub token: String,
    /// What the match is.
    pub pattern: Pattern,
    /// Guesses for this match alone, at least 10 (one character) or 50 (more)
    /// when it is only part of the password.
    pub guesses: f64,
    /// `log10(guesses)`.
    pub guesses_log10: f64,
    /// Typed in the other keyboard mode.
    pub typed: Typed,
    /// Dictionary: the list.
    pub dict: Option<Dict>,
    /// The word as listed (dictionary), the Hangul behind Latin keys or the
    /// keys behind Hangul (typed matches), the Hangul name (names), the
    /// canonical form (walks, birthdays, phone numbers).
    pub word: String,
    /// Dictionary: rank in its list, from 1.
    pub rank: u32,
    /// Dictionary: the word is spelled backwards.
    pub reversed: bool,
    /// Dictionary: l33t substitutions used, (character in the password, letter).
    pub l33t: Vec<(char, char)>,
    /// Dictionary: guesses before variations (the rank); repeat: guesses for
    /// the repeated text.
    pub base_guesses: f64,
    /// Dictionary, names, walks: ways to capitalize the token.
    pub uppercase_variations: f64,
    /// Dictionary: ways to apply the l33t substitutions.
    pub l33t_variations: f64,
    /// Spatial: `qwerty`, `dvorak`, `keypad`, `mac_keypad`; walks: `columns`,
    /// `rows`; sequences: `lower`, `upper`, `digits`, `unicode`; Korean
    /// patterns: their kind (`yymmdd`, `mobile`, `full`, ...).
    pub kind: &'static str,
    /// Spatial: direction changes.
    pub turns: u32,
    /// Spatial: shifted keys.
    pub shifted_count: u32,
    /// Repeat: the repeated text.
    pub base_token: String,
    /// Repeat: the matches that explain the repeated text.
    pub base_matches: Vec<Match>,
    /// Repeat: times repeated.
    pub repeat_count: f64,
    /// Sequence: alphabet size (26 or 10).
    pub sequence_space: u32,
    /// Sequence: going up.
    pub ascending: bool,
    /// Date, birthday: separator between the parts (empty for none).
    pub separator: String,
    /// Date, birthday: year (0 when not given).
    pub year: i32,
    /// Date, birthday: month.
    pub month: u32,
    /// Date, birthday: day.
    pub day: u32,
    /// Korean patterns: guesses from the pattern's own count.
    pub(crate) pre: f64,
}

/// Time to guess the password: seconds in zxcvbn's four attack scenarios.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CrackTimes {
    /// Online, throttled: 100 guesses an hour.
    pub online_throttled: f64,
    /// Online, not throttled: 10 guesses a second.
    pub online: f64,
    /// Offline, slow hash (bcrypt, scrypt, PBKDF2): 10⁴ a second.
    pub offline_slow: f64,
    /// Offline, fast hash: 10¹⁰ a second.
    pub offline_fast: f64,
}

/// The result of [`Pwko::check`].
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    /// Characters in the password.
    pub chars: usize,
    /// Characters scored (at most [`LIMIT`]).
    pub analyzed: usize,
    /// Guesses an attacker needs.
    pub guesses: f64,
    /// `log10(guesses)`.
    pub guesses_log10: f64,
    /// 0 (too guessable) to 4 (very unguessable), zxcvbn's thresholds:
    /// below 10³, 10⁶, 10⁸, 10¹⁰ guesses.
    pub score: u8,
    /// The cheapest cover of the password, left to right.
    pub sequence: Vec<Match>,
    /// Seconds to guess it.
    pub crack_times: CrackTimes,
    /// The main problem, in Korean (empty when the score is 3 or 4).
    pub warning: String,
    /// What to do about it, in Korean.
    pub suggestions: Vec<String>,
}

impl Report {
    /// What makes the password guessable: `pwko/weak` when the score is
    /// below `min_score`, then one finding per pattern of
    /// [`Report::sequence`] (`pwko/korean-keyboard`, `pwko/birthday`,
    /// `pwko/name`, ...), and `pwko/truncated` when part of the password was
    /// not scored.
    pub fn findings(&self, min_score: u8) -> Vec<Finding> {
        feedback::findings(self, min_score)
    }

    /// The report as a JSON object: score, guesses, crack times, warning,
    /// suggestions and the matched sequence (no `input`, `ok` or `findings`).
    pub fn json(&self) -> String {
        json::report(self)
    }
}

/// The estimator: word lists loaded once, then [`Pwko::check`] any number of
/// passwords.
pub struct Pwko {
    dicts: dict::Dicts,
    names: korean::Names,
    profile: Profile,
}

impl Default for Pwko {
    fn default() -> Self {
        Self::new()
    }
}

impl Pwko {
    /// The Korean profile (the default).
    pub fn new() -> Pwko {
        Self::with_profile(Profile::Korean)
    }

    /// zxcvbn 4.5.0 alone, with pwko's English lists.
    pub fn zxcvbn() -> Pwko {
        Self::with_profile(Profile::Zxcvbn)
    }

    /// The estimator for a profile.
    pub fn with_profile(profile: Profile) -> Pwko {
        let korean = profile == Profile::Korean;
        Pwko { dicts: dict::Dicts::new(korean), names: korean::Names::new(), profile }
    }

    /// The profile.
    pub fn profile(&self) -> Profile {
        self.profile
    }

    /// Words in each list this estimator searches, in search order.
    pub fn lists(&self) -> Vec<(Dict, usize)> {
        self.dicts.sizes.clone()
    }

    /// How strong `password` is.
    pub fn check(&self, password: &str) -> Report {
        let chars: Vec<char> = password.chars().take(LIMIT).collect();
        let chars = &chars[..];
        let ctx = matching::Ctx { dicts: &self.dicts, names: &self.names, korean: self.profile == Profile::Korean };
        let matches = matching::omnimatch(&ctx, chars);
        let r = scoring::most_guessable(&ctx, chars, matches);
        let guesses = r.guesses;
        let crack_times = CrackTimes {
            online_throttled: guesses / (100.0 / 3600.0),
            online: guesses / 10.0,
            offline_slow: guesses / 1e4,
            offline_fast: guesses / 1e10,
        };
        let score = scoring::guesses_to_score(guesses);
        let (warning, suggestions) = feedback::feedback(score, &r.sequence);
        Report {
            chars: if chars.len() < LIMIT { chars.len() } else { password.chars().count() },
            analyzed: chars.len(),
            guesses,
            guesses_log10: math::log10(guesses),
            score,
            sequence: r.sequence,
            crack_times,
            warning,
            suggestions,
        }
    }

    /// Every pattern found in `password`, not only the cheapest cover:
    /// sorted by position, with guesses counted as parts of this password.
    pub fn matches(&self, password: &str) -> Vec<Match> {
        let chars: Vec<char> = password.chars().take(LIMIT).collect();
        let chars = &chars[..];
        let ctx = matching::Ctx { dicts: &self.dicts, names: &self.names, korean: self.profile == Profile::Korean };
        let mut m = matching::omnimatch(&ctx, chars);
        for x in &mut m {
            scoring::estimate_guesses(x, chars.len());
        }
        m
    }
}
