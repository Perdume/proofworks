//! Search by initials and by partly typed text (es-hangul 1.x `chosungIncludes`,
//! `hangulIncludes`; 2.x leaves them to the caller as `getChoseong(x).includes(y)`).

use crate::jamo::{can_be_choseong, disassemble, disassemble_to_groups, get_choseong};
use crate::js::is_space;
use alloc::string::String;

/// `isOnlyChoseong` (es-hangul 1.x): every character is one basic initial consonant.
fn is_only_choseong(s: &str) -> bool {
    let groups = disassemble_to_groups(s);
    !groups.is_empty()
        && groups.iter().all(|g| {
            g.len() == 1 && {
                let mut b = [0u8; 4];
                can_be_choseong(g[0].encode_utf8(&mut b))
            }
        })
}

/// `chosungIncludes` (es-hangul 1.5): does `text` contain the initials typed in `query`?
/// Whitespace is ignored on both sides; a query with anything but initial consonants matches
/// nothing (`프론트엔드`, `ㅍㄹㅌ` → true; `검색`, `ㄱㅅ` → true; `검색`, `ㄱ색` → false).
pub fn choseong_includes(text: &str, query: &str) -> bool {
    let q: String = query.chars().filter(|c| !is_space(*c)).collect();
    if !is_only_choseong(&q) {
        return false;
    }
    let initials: String = get_choseong(text, false).chars().filter(|c| !is_space(*c)).collect();
    initials.contains(&q)
}

/// `hangulIncludes` (es-hangul 1.5): does `text` contain `query` jamo by jamo, so that a
/// half-typed last syllable matches (`사과`, `사ㄱ` → true; `사과`, `삽` → false)?
pub fn hangul_includes(text: &str, query: &str) -> bool {
    disassemble(text).contains(&disassemble(query))
}
