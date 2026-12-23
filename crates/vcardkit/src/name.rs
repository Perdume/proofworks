//! Korean full names into family and given names (the vCard `N` value).
use alloc::string::String;
use alloc::vec::Vec;

/// A full name split by [`split_korean_name`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameParts {
    pub family: String,
    pub given: String,
    /// `false` when the name can be read two ways (`선우진`: 선+우진 or
    /// 선우+진) or the family name is not a common one: worth a look, or
    /// family and given names written in their own columns.
    pub sure: bool,
}

/// Two-syllable family names (복성).
pub const COMPOUND_SURNAMES: &[&str] = &[
    "남궁", "황보", "제갈", "사공", "선우", "서문", "독고", "동방", "어금", "망절", "소봉", "장곡", "황목", "강전",
    "사마",
];

/// One-syllable family names, the common ones first (통계청 성씨 조사에
/// 나오는 성의 대부분).
const SURNAMES: &str = "김이박최정강조윤장임한오서신권황안송전홍유고문양손배백허남심노하곽성차주우구민나진지엄채원천방공현함변염여추도소석선설마길연위표명기반왕금옥육인맹제모탁국어은편용예경봉사부가복태목형피두감음빈동온호범좌시승계간견당화창묵류라로리림량렴곡순후팽판돈궉내매야저초단대풍옹상엽운근";

fn is_syllable(c: char) -> bool {
    ('\u{ac00}'..='\u{d7a3}').contains(&c)
}

fn all_syllables(s: &str) -> bool {
    !s.is_empty() && s.chars().all(is_syllable)
}

/// Splits a Korean full name into family and given names: `홍길동` is 홍 +
/// 길동, `남궁민수` is 남궁 + 민수, `김 민수` is 김 + 민수. Returns `None`
/// for names that are not two to five Hangul syllables (a foreign name, a
/// name with a title or a note, old jamo): those are left whole, or to
/// family and given names the caller has.
///
/// Two-syllable family names (남궁, 제갈, 사공, 독고, ...) are taken as
/// such. Where the first syllable is a common family name of its own, the
/// odds decide and the reading is marked not [`sure`](NameParts::sure):
/// three syllables that start with 황보, 서문 or 선우 are read 황 + 보람,
/// 서 + 문희, 선 + 우진 (황, 서 and 선 are far more common than 황보, 서문
/// and 선우, and most given names have two syllables), four are 황보 + 민수;
/// the rare 강전, 장곡, 소봉, 황목 and 어금 are read 강 + 전X and so on.
/// Either way FN keeps the whole name, and phones show 황보람 for both.
///
/// ```
/// use vcardkit::split_korean_name;
/// let p = split_korean_name("홍길동").unwrap();
/// assert_eq!((p.family.as_str(), p.given.as_str(), p.sure), ("홍", "길동", true));
/// let p = split_korean_name("남궁민수").unwrap();
/// assert_eq!((p.family.as_str(), p.given.as_str()), ("남궁", "민수"));
/// let p = split_korean_name("황보람").unwrap();
/// assert_eq!((p.family.as_str(), p.given.as_str(), p.sure), ("황", "보람", false));
/// let p = split_korean_name("황보민수").unwrap();
/// assert_eq!((p.family.as_str(), p.given.as_str(), p.sure), ("황보", "민수", true));
/// assert_eq!(split_korean_name("John Smith"), None);
/// assert_eq!(split_korean_name("김민수 선생님"), None);
/// ```
pub fn split_korean_name(full: &str) -> Option<NameParts> {
    let t = full.trim();
    let mk = |family: &str, given: &str, sure: bool| {
        Some(NameParts { family: String::from(family), given: String::from(given), sure })
    };
    if t.contains(char::is_whitespace) {
        let parts: Vec<&str> = t.split_whitespace().collect();
        return match parts.as_slice() {
            [f, g] if all_syllables(f) && all_syllables(g) && g.chars().count() <= 3 => {
                let n = f.chars().count();
                if n == 1 || (n == 2 && COMPOUND_SURNAMES.contains(f)) { mk(f, g, true) } else { None }
            }
            _ => None,
        };
    }
    if !all_syllables(t) {
        return None;
    }
    let n = t.chars().count();
    if !(2..=5).contains(&n) {
        return None;
    }
    let cut2 = t.char_indices().nth(2).map_or(t.len(), |(i, _)| i);
    let cut1 = t.char_indices().nth(1).map_or(t.len(), |(i, _)| i);
    let first2 = &t[..cut2];
    if n >= 3 && COMPOUND_SURNAMES.contains(&first2) {
        return match first2 {
            "남궁" => mk(first2, &t[cut2..], true),
            "황보" | "선우" | "서문" if n >= 4 => mk(first2, &t[cut2..], true),
            "황보" | "선우" | "서문" | "강전" | "장곡" | "소봉" | "황목" | "어금" => {
                mk(&t[..cut1], &t[cut1..], false)
            }
            _ => mk(first2, &t[cut2..], true),
        };
    }
    let family = &t[..cut1];
    let common = SURNAMES.contains(family);
    mk(family, &t[cut1..], common && n <= 3 && !(n == 2 && COMPOUND_SURNAMES.contains(&t)))
}
