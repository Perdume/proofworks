//! Particles that change with the last sound of the word (es-hangul `josa`).

use alloc::string::String;
use core::fmt;
use core::str::FromStr;

use crate::consts::ALPHABET_TO_KOREAN;
use crate::error::{Error, ErrorKind};
use crate::jamo::{BatchimKind, disassemble_complete_character, has_batchim};

/// es-hangul's fourteen particle pairs; the first form follows a final consonant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Josa {
    /// `이/가`
    IGa,
    /// `을/를`
    EulReul,
    /// `은/는`
    EunNeun,
    /// `으로/로` (`로` after `ㄹ`, too)
    EuroRo,
    /// `와/과` (`와` after a vowel)
    WaGwa,
    /// `이나/나`
    INaNa,
    /// `이란/란`
    IranRan,
    /// `아/야`
    AYa,
    /// `이랑/랑`
    IrangRang,
    /// `이에요/예요`
    IeyoYeyo,
    /// `으로서/로서` (`로서` after `ㄹ`, too)
    EuroseoRoseo,
    /// `으로써/로써` (`로써` after `ㄹ`, too)
    EurosseoRosseo,
    /// `으로부터/로부터` (`로부터` after `ㄹ`, too)
    EurobuteoRobuteo,
    /// `이라/라`
    IraRa,
}

impl Josa {
    /// Every pair, in es-hangul's order.
    pub const ALL: [Josa; 14] = [
        Josa::IGa,
        Josa::EulReul,
        Josa::EunNeun,
        Josa::EuroRo,
        Josa::WaGwa,
        Josa::INaNa,
        Josa::IranRan,
        Josa::AYa,
        Josa::IrangRang,
        Josa::IeyoYeyo,
        Josa::EuroseoRoseo,
        Josa::EurosseoRosseo,
        Josa::EurobuteoRobuteo,
        Josa::IraRa,
    ];

    /// The pair as es-hangul spells it (`"이/가"`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Josa::IGa => "이/가",
            Josa::EulReul => "을/를",
            Josa::EunNeun => "은/는",
            Josa::EuroRo => "으로/로",
            Josa::WaGwa => "와/과",
            Josa::INaNa => "이나/나",
            Josa::IranRan => "이란/란",
            Josa::AYa => "아/야",
            Josa::IrangRang => "이랑/랑",
            Josa::IeyoYeyo => "이에요/예요",
            Josa::EuroseoRoseo => "으로서/로서",
            Josa::EurosseoRosseo => "으로써/로써",
            Josa::EurobuteoRobuteo => "으로부터/로부터",
            Josa::IraRa => "이라/라",
        }
    }

    /// (form after a final consonant, form after a vowel), as es-hangul splits the pair.
    pub fn forms(self) -> (&'static str, &'static str) {
        self.as_str().split_once('/').unwrap_or((self.as_str(), ""))
    }

    fn is_ro(self) -> bool {
        matches!(self, Josa::EuroRo | Josa::EuroseoRoseo | Josa::EurosseoRosseo | Josa::EurobuteoRobuteo)
    }
}

impl fmt::Display for Josa {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Josa {
    type Err = Error;

    /// `"이/가"` and the like; also either form alone (`"가"`, `"으로"`).
    fn from_str(s: &str) -> Result<Self, Error> {
        Josa::ALL.iter().copied().find(|j| j.as_str() == s || j.forms().0 == s || j.forms().1 == s).ok_or_else(|| {
            let mut m = String::from("unknown josa: ");
            m.push_str(s);
            Error::new(ErrorKind::UnknownJosa, m)
        })
    }
}

/// `josa.pick`: the form of `josa` that follows `word`.
///
/// ```
/// use hangulkit::{josa_pick, Josa};
/// assert_eq!(josa_pick("사과", Josa::IGa), "가");
/// assert_eq!(josa_pick("지름길", Josa::EuroRo), "로");
/// assert_eq!(josa_pick("", Josa::EulReul), "을");
/// ```
pub fn josa_pick(word: &str, josa: Josa) -> &'static str {
    let (after_consonant, after_vowel) = josa.forms();
    if word.is_empty() {
        return after_consonant;
    }
    let has = has_batchim(word, BatchimKind::Any);
    let mut consonant = has;
    let ends_in_l = has
        && word.chars().next_back().is_some_and(|c| {
            let mut b = [0u8; 4];
            disassemble_complete_character(c.encode_utf8(&mut b)).is_some_and(|s| s.jongseong == "ㄹ")
        });
    if josa == Josa::WaGwa || (has && ends_in_l && josa.is_ro()) {
        consonant = !consonant;
    }
    if consonant { after_consonant } else { after_vowel }
}

/// `josa`: `word` followed by the right form of `josa`.
///
/// Words of capital letters only are read by the name of their last letter (`URL` → `엘` →
/// `URL로`); other non-Hangul endings (digits, lower case) count as vowels, as in es-hangul.
/// An empty word stays empty.
///
/// ```
/// use hangulkit::{josa, Josa};
/// assert_eq!(josa("칫솔", Josa::IGa), "칫솔이");
/// assert_eq!(josa("때밀이", Josa::IeyoYeyo), "때밀이예요");
/// assert_eq!(josa("URL", Josa::EuroRo), "URL로");
/// ```
pub fn josa(word: &str, josa: Josa) -> String {
    if word.is_empty() {
        return String::new();
    }
    let mut out = String::from(word);
    if word.bytes().all(|b| b.is_ascii_uppercase()) {
        let last = word.as_bytes()[word.len() - 1];
        out.push_str(josa_pick(ALPHABET_TO_KOREAN[(last - b'A') as usize], josa));
    } else {
        out.push_str(josa_pick(word, josa));
    }
    out
}
