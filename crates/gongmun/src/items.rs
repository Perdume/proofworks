//! 항목 기호 `1.` → `가.` → `1)` → `가)` → `(1)` → `(가)` → `①` → `㉮`
//! (시행규칙 제2조제1항, 2025 편람 51~53쪽).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Ctx;
use crate::ending::AttachBlock;
use crate::text::{digits_at, is_hspace, next_char, num, skip_spaces, syllable};

/// Choseong indices (Unicode order) of ㄱ ㄴ ㄷ ㄹ ㅁ ㅂ ㅅ ㅇ ㅈ ㅊ ㅋ ㅌ ㅍ ㅎ.
const CHO: [u32; 14] = [0, 2, 3, 5, 6, 7, 9, 11, 12, 14, 15, 16, 17, 18];
/// Single vowels in the manual's order: ㅏ ㅓ ㅗ ㅜ ㅡ ㅣ (가…하, 거…허, 고…호, …).
const JUNG: [u32; 6] = [0, 4, 8, 13, 18, 20];

/// The `n`-th Hangul item letter (0 = 가, 13 = 하, 14 = 거, …).
pub fn hangul_item(n: usize) -> Option<char> {
    if n >= CHO.len() * JUNG.len() {
        return None;
    }
    Some(syllable(CHO[n % 14], JUNG[n / 14]))
}

fn hangul_index(c: char) -> Option<usize> {
    (0..CHO.len() * JUNG.len()).find(|&n| hangul_item(n) == Some(c))
}

fn circled_digit(c: char) -> Option<usize> {
    let u = c as u32;
    match u {
        0x2460..=0x2473 => Some((u - 0x2460) as usize),
        0x3251..=0x325F => Some((u - 0x3251 + 20) as usize),
        0x32B1..=0x32BF => Some((u - 0x32B1 + 35) as usize),
        _ => None,
    }
}

fn circled_digit_char(n: usize) -> Option<char> {
    let u = match n {
        0..=19 => 0x2460 + n as u32,
        20..=34 => 0x3251 + (n as u32 - 20),
        35..=49 => 0x32B1 + (n as u32 - 35),
        _ => return None,
    };
    char::from_u32(u)
}

fn circled_hangul(c: char) -> Option<usize> {
    let u = c as u32;
    (0x326E..=0x327B)
        .contains(&u)
        .then(|| (u - 0x326E) as usize)
}

/// An item symbol at the start of a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Marker {
    /// 1 = `1.`, 2 = `가.`, 3 = `1)`, 4 = `가)`, 5 = `(1)`, 6 = `(가)`, 7 = `①`, 8 = `㉮`.
    pub level: u8,
    /// 0-based position in its sequence.
    pub index: usize,
    /// Byte length of the symbol.
    pub len: usize,
}

/// The symbol text for a level and index.
pub fn marker_text(level: u8, index: usize) -> Option<String> {
    Some(match level {
        1 => format!("{}.", index + 1),
        2 => format!("{}.", hangul_item(index)?),
        3 => format!("{})", index + 1),
        4 => format!("{})", hangul_item(index)?),
        5 => format!("({})", index + 1),
        6 => format!("({})", hangul_item(index)?),
        7 => String::from(circled_digit_char(index)?),
        8 => String::from(char::from_u32(
            0x326E + u32::try_from(index).ok().filter(|&n| n < 14)?,
        )?),
        _ => return None,
    })
}

/// Reads an item symbol at `i`.
pub fn parse_marker(t: &str, i: usize) -> Option<Marker> {
    let b = t.as_bytes();
    let c = next_char(t, i)?;
    if let Some(n) = circled_digit(c) {
        return Some(Marker {
            level: 7,
            index: n,
            len: c.len_utf8(),
        });
    }
    if let Some(n) = circled_hangul(c) {
        return Some(Marker {
            level: 8,
            index: n,
            len: c.len_utf8(),
        });
    }
    if c == '(' {
        let j = i + 1;
        let dn = digits_at(b, j);
        if (1..=2).contains(&dn) && b.get(j + dn) == Some(&b')') {
            let v = num(b, j, dn) as usize;
            return (v >= 1).then_some(Marker {
                level: 5,
                index: v - 1,
                len: dn + 2,
            });
        }
        let h = next_char(t, j)?;
        let n = hangul_index(h)?;
        if next_char(t, j + h.len_utf8()) == Some(')') {
            return Some(Marker {
                level: 6,
                index: n,
                len: 2 + h.len_utf8(),
            });
        }
        return None;
    }
    let dn = digits_at(b, i);
    if (1..=2).contains(&dn) {
        let v = num(b, i, dn) as usize;
        if v == 0 {
            return None;
        }
        match b.get(i + dn) {
            Some(b'.') if !b.get(i + dn + 1).is_some_and(u8::is_ascii_digit) => {
                return Some(Marker {
                    level: 1,
                    index: v - 1,
                    len: dn + 1,
                });
            }
            Some(b')') => {
                return Some(Marker {
                    level: 3,
                    index: v - 1,
                    len: dn + 1,
                });
            }
            _ => return None,
        }
    }
    let n = hangul_index(c)?;
    match next_char(t, i + c.len_utf8()) {
        Some('.') => Some(Marker {
            level: 2,
            index: n,
            len: c.len_utf8() + 1,
        }),
        Some(')') => Some(Marker {
            level: 4,
            index: n,
            len: c.len_utf8() + 1,
        }),
        _ => None,
    }
}

/// `12. 9.(수)` or `3. 23.~6. 15.` at a line start is a date, not an item.
fn looks_like_date(t: &str, after: usize) -> bool {
    let b = t.as_bytes();
    let j = skip_spaces(b, after, 2);
    let dn = digits_at(b, j);
    if !(1..=2).contains(&dn) || b.get(j + dn) != Some(&b'.') {
        return false;
    }
    let k = skip_spaces(b, j + dn + 1, 1);
    matches!(next_char(t, k), Some('(' | '~' | '∼'))
}

/// A marker at the start of line `li` (after indentation), with its position.
pub(crate) fn line_marker(cx: &Ctx, li: usize) -> Option<(usize, Marker)> {
    let line = cx.lines[li];
    let s = line.content_start(cx.t);
    if s >= line.end {
        return None;
    }
    let m = parse_marker(&cx.t[..line.end], s)?;
    // `(1),` or `1.,` is not an item symbol
    if next_char(&cx.t[..line.end], s + m.len).is_some_and(|n| {
        matches!(
            n,
            ',' | '.' | ';' | ':' | ')' | ']' | '」' | '』' | '，' | '：' | '、' | '~' | '∼'
        )
    }) {
        return None;
    }
    if m.level == 1 && looks_like_date(&cx.t[..line.end], s + m.len) {
        return None;
    }
    // a lone `가.` that is a word (`가.` is rare in prose, but `다.` ends sentences)
    if (m.level == 2 || m.level == 4) && s + m.len < line.end {
        let n = next_char(cx.t, s + m.len);
        if n.is_some_and(|n| n == '.' || n == ')') {
            return None;
        }
    }
    Some((s, m))
}

struct Level {
    level: u8,
    index: usize,
}

pub(crate) fn scan(cx: &mut Ctx, blocks: &[AttachBlock]) {
    let t = cx.t;
    let mut stack: Vec<Level> = Vec::new();
    let mut push_fs: Vec<(usize, usize, &'static str, String, Option<String>)> = Vec::new();
    for li in 0..cx.lines.len() {
        let in_attach = blocks.iter().any(|b| li >= b.first && li <= b.last);
        let Some((s, m)) = line_marker(cx, li) else {
            continue;
        };
        let end_line = cx.lines[li].end;
        // the space after the symbol
        let after = s + m.len;
        match next_char(&t[..end_line], after) {
            None => {}
            Some(' ') => {
                let mut k = after + 1;
                while t.as_bytes().get(k) == Some(&b' ') && k < end_line {
                    k += 1;
                }
                let rest = t[k..end_line].trim_end();
                if k - after > 1 && k < end_line && rest != "끝." && rest != "끝" {
                    push_fs.push((
                        after,
                        k,
                        "item-space",
                        String::from("항목 기호와 내용 사이는 한 칸(1타) 띄웁니다."),
                        Some(String::from(" ")),
                    ));
                }
            }
            Some(c) if is_hspace(c) => {}
            Some(_) => push_fs.push((
                after,
                after,
                "item-space",
                String::from("항목 기호와 내용 사이는 한 칸(1타) 띄웁니다."),
                Some(String::from(" ")),
            )),
        }
        if in_attach {
            continue; // 붙임 numbering is checked with 붙임
        }
        while stack.last().is_some_and(|top| top.level > m.level) {
            stack.pop();
        }
        let sym = &t[s..s + m.len];
        match stack.last_mut() {
            Some(top) if top.level == m.level => {
                let want = top.index + 1;
                if m.index != want {
                    if let Some(x) = marker_text(m.level, want) {
                        push_fs.push((
                            s,
                            s + m.len,
                            "item-seq",
                            format!("같은 단계의 항목은 차례대로 매깁니다: ‘{sym}’ 대신 ‘{x}’."),
                            Some(x),
                        ));
                    }
                }
                top.index = want;
            }
            Some(top) => {
                let parent = top.level;
                if m.level > parent + 1 {
                    let x = marker_text(parent + 1, 0).unwrap_or_default();
                    push_fs.push((
                        s,
                        s + m.len,
                        "item-order",
                        format!(
                            "항목 기호는 1. → 가. → 1) → 가) → (1) → (가) → ① → ㉮ 순서로 한 단계씩 내려갑니다. 이 자리에는 ‘{x}’ 단계가 와야 합니다."
                        ),
                        None,
                    ));
                }
                seq_first(&mut push_fs, t, s, m, sym);
                stack.push(Level {
                    level: m.level,
                    index: 0,
                });
            }
            None => {
                if m.level != 1 {
                    push_fs.push((
                        s,
                        s + m.len,
                        "item-order",
                        String::from(
                            "첫째 항목은 ‘1.’, ‘2.’, ‘3.’ … 으로 시작합니다(2025 편람 53쪽).",
                        ),
                        None,
                    ));
                }
                seq_first(&mut push_fs, t, s, m, sym);
                stack.push(Level {
                    level: m.level,
                    index: 0,
                });
            }
        }
    }
    for (s, e, id, msg, fix) in push_fs {
        cx.push(s..e, id, msg, fix);
    }
}

fn seq_first(
    out: &mut Vec<(usize, usize, &'static str, String, Option<String>)>,
    _t: &str,
    s: usize,
    m: Marker,
    sym: &str,
) {
    if m.index != 0 {
        if let Some(x) = marker_text(m.level, 0) {
            out.push((
                s,
                s + m.len,
                "item-seq",
                format!("항목은 첫 번호부터 매깁니다: ‘{sym}’ 대신 ‘{x}’."),
                Some(x),
            ));
        }
    }
}
