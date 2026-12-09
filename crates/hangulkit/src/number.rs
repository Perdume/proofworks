//! Numbers in Korean words (es-hangul `number/`), the official-document amount spelling, and
//! Korean number words back to numbers.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::consts::*;
use crate::error::{Error, ErrorKind};
use crate::js::{is_integer, number_to_string, trunc};

fn unsupported(x: f64) -> Error {
    Error::new(
        ErrorKind::Unsupported,
        format!("{} is written with an exponent in JavaScript; es-hangul does not read it", number_to_string(x)),
    )
}

// ---------------------------------------------------------------- amountToHangul

/// `amountToHangul`: an amount as written on a cheque or receipt (`113560` →
/// `일십일만삼천오백육십`).
///
/// Everything but ASCII digits and `.` is ignored (`"1,234원"` reads as `1234`); digits after a
/// second `.` are dropped; at most 80 integer digits. es-hangul writes `일` before the leading
/// digit and before each group unit, but not before a later `십`/`백`/`천` in the same group
/// (`1100` → `일천백`); for the spelling with every `일`, see [`gongmun_words`].
///
/// One deliberate difference: es-hangul drops the unit of a group whose only digits are such
/// unwritten 1s, which changes the amount (`110000000` → `일억천`, i.e. 100,001,000);
/// hangulkit writes `일억천만`.
pub fn amount_to_hangul(amount: &str) -> Result<String, Error> {
    let cleaned: String = amount.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    let mut parts = cleaned.split('.');
    let raw_int = parts.next().unwrap_or("");
    let raw_dec = parts.next();
    let int = if raw_int != "0" { raw_int.trim_start_matches('0') } else { raw_int };
    if int.len() > HANGUL_DIGITS_MAX {
        return Err(Error::new(ErrorKind::OutOfRange, format!("convert range exceeded : {amount}")));
    }
    let dec = raw_dec.map(|d| d.trim_end_matches('0'));
    let mut out = String::new();
    if int == "0" || (int.is_empty() && raw_dec.is_some_and(|d| !d.is_empty())) {
        out.push_str(HANGUL_NUMBERS_FOR_DECIMAL[0]);
    } else if !int.is_empty() {
        let b = int.as_bytes();
        let n = b.len();
        let mut pronounce_unit = true;
        // A faithful port of es-hangul's loop: `i` indexes the digits and gives the place.
        #[allow(clippy::needless_range_loop)]
        for i in 0..n - 1 {
            let place = n - i - 1;
            let d = (b[i] - b'0') as usize;
            if b[i] > b'1' || place % 4 == 0 || i == 0 {
                let h = HANGUL_NUMBERS[d];
                if !h.is_empty() {
                    out.push_str(h);
                    pronounce_unit = true;
                }
            }
            // es-hangul sets this only when it writes a digit, so a group whose only digits are
            // 1s it leaves unwritten (`1000`, `0100`, `0010`) loses its unit and the amount
            // changes: 110000000 comes out `일억천` (100,001,000). hangulkit keeps the unit.
            if b[i] != b'0' {
                pronounce_unit = true;
            }
            if pronounce_unit && place % 4 == 0 {
                out.push_str(HANGUL_DIGITS[place / 4]);
                pronounce_unit = false;
            }
            if b[i] != b'0' {
                out.push_str(HANGUL_CARDINAL[place % 4]);
            }
        }
        out.push_str(HANGUL_NUMBERS[(b[n - 1] - b'0') as usize]);
    }
    if let Some(d) = dec.filter(|d| !d.is_empty()) {
        out.push('점');
        for b in d.bytes() {
            out.push_str(HANGUL_NUMBERS_FOR_DECIMAL[(b - b'0') as usize]);
        }
    }
    Ok(out)
}

/// [`amount_to_hangul`] of a number, spelled first as JavaScript's `String(amount)` would
/// (so `1e21` reads as the digits `1`, `2`, `1`, as in es-hangul).
pub fn amount_to_hangul_number(amount: f64) -> Result<String, Error> {
    amount_to_hangul(&number_to_string(amount))
}

// ---------------------------------------------------------------- 공문서 금액 (gongmun)

/// Largest amount [`gongmun_words`] spells: 10^20 - 1 (`구천구백구십구경...구`).
pub const GONGMUN_MAX: u128 = 99_999_999_999_999_999_999;

/// The amount in words for Korean official documents: every non-zero digit with its numeral,
/// `일` included, so nothing can be slipped in front (`1100` → `일천일백`, `113560` →
/// `일십일만삼천오백육십`); `0` → `영`; `None` above [`GONGMUN_MAX`].
///
/// 행정업무의 운영 및 혁신에 관한 규정 시행규칙 제2조 제2항: amounts are written in Arabic
/// digits followed by the words in parentheses, e.g. `금113,560원(금일십일만삼천오백육십원)`;
/// [`gongmun_amount`] builds that whole form.
pub fn gongmun_words(n: u128) -> Option<String> {
    if n > GONGMUN_MAX {
        return None;
    }
    if n == 0 {
        return Some(String::from("영"));
    }
    let mut groups = [0u16; 5];
    let mut m = n;
    for g in groups.iter_mut() {
        *g = (m % 10_000) as u16;
        m /= 10_000;
    }
    let mut out = String::new();
    for p in (0..groups.len()).rev() {
        let g = groups[p];
        if g == 0 {
            continue;
        }
        let digits = [g / 1000, g / 100 % 10, g / 10 % 10, g % 10];
        for (i, d) in digits.iter().enumerate() {
            if *d != 0 {
                out.push_str(HANGUL_NUMBERS[*d as usize]);
                out.push_str(HANGUL_CARDINAL[3 - i]);
            }
        }
        out.push_str(HANGUL_DIGITS[p]);
    }
    Some(out)
}

/// `금113,560원(금일십일만삼천오백육십원)`: the official-document form of an amount in won.
pub fn gongmun_amount(n: u128) -> Option<String> {
    let words = gongmun_words(n)?;
    Some(format!("금{}원(금{}원)", group_thousands(n), words))
}

/// `1234567` → `1,234,567`.
pub fn group_thousands(n: u128) -> String {
    let s = format!("{n}");
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    out
}

// ---------------------------------------------------------------- numberToHangul

fn split_number(abs: f64) -> Result<(String, Option<String>), Error> {
    let s = number_to_string(abs);
    if s.contains('e') {
        return Err(unsupported(abs));
    }
    Ok(match s.split_once('.') {
        Some((i, d)) => (String::from(i), Some(String::from(d))),
        None => (s, None),
    })
}

/// Four digits or fewer, es-hangul style: `일` dropped before `천`, `백`, `십` (`1111` → `천백십일`).
fn up_to_thousand(chunk: &str) -> String {
    let v: u32 = chunk.parse().unwrap_or(0);
    let s = format!("{v}");
    let len = s.len();
    let mut out = String::new();
    for (i, b) in s.bytes().enumerate() {
        if b != b'0' {
            out.push_str(HANGUL_NUMBERS[(b - b'0') as usize]);
            out.push_str(HANGUL_CARDINAL[len - 1 - i]);
        }
    }
    out.replacen("일천", "천", 1).replacen("일백", "백", 1).replacen("일십", "십", 1)
}

/// Integer part of `toString()` in groups of four from the right, highest first, with its place.
fn chunks(int: &str) -> Vec<(&str, usize)> {
    let mut v = Vec::new();
    let mut end = int.len();
    let mut place = 0;
    while end > 0 {
        let start = end.saturating_sub(4);
        v.push((&int[start..end], place));
        end = start;
        place += 1;
    }
    v.reverse();
    v
}

/// `numberToHangul`: a number in Sino-Korean words (`12345` → `일만이천삼백사십오`,
/// `-1.5` → `마이너스일점오`); `spacing` puts a space after each group unit
/// (`일만 이천삼백사십오`).
///
/// Errors: `NaN`; and numbers JavaScript writes with an exponent (`>= 1e21`, `< 1e-6`), where
/// es-hangul returns text with `undefined` in it.
pub fn number_to_hangul(input: impl Into<f64>, spacing: bool) -> Result<String, Error> {
    let input = input.into();
    if input.is_nan() {
        return Err(Error::new(ErrorKind::InvalidNumber, "유효한 숫자를 입력해주세요."));
    }
    if input == f64::INFINITY {
        return Ok(String::from("무한대"));
    }
    if input == f64::NEG_INFINITY {
        return Ok(String::from(if spacing { "마이너스 무한대" } else { "마이너스무한대" }));
    }
    if input == 0.0 {
        return Ok(String::from("영"));
    }
    let negative = input < 0.0;
    let (int, dec) = split_number(input.abs())?;
    let mut parts: Vec<String> = Vec::new();
    for (chunk, place) in chunks(&int) {
        let k = up_to_thousand(chunk);
        if !k.is_empty() {
            parts.push(k + HANGUL_DIGITS[place]);
        }
    }
    let mut result = parts.join(if spacing { " " } else { "" });
    if int == "0" {
        result = String::from("영");
    }
    if let Some(d) = dec.filter(|d| !d.is_empty()) {
        result.push_str(if spacing { "점 " } else { "점" });
        for b in d.bytes() {
            result.push_str(HANGUL_NUMBERS_FOR_DECIMAL[(b - b'0') as usize]);
        }
    }
    if negative {
        result.insert_str(0, if spacing { "마이너스 " } else { "마이너스" });
    }
    Ok(result)
}

/// `numberToHangulMixed`: digits with Korean group units (`12345678` → `1,234만5,678`).
///
/// es-hangul formats each group with `toLocaleString()`, which depends on the runtime's locale;
/// hangulkit uses the `en-US`/`ko-KR` form (comma every three digits).
pub fn number_to_hangul_mixed(input: impl Into<f64>, spacing: bool) -> Result<String, Error> {
    let input = input.into();
    if input.is_nan() {
        return Err(Error::new(ErrorKind::InvalidNumber, "유효한 숫자를 입력해주세요."));
    }
    if input == f64::INFINITY {
        return Ok(String::from("무한대"));
    }
    if input == f64::NEG_INFINITY {
        return Ok(String::from("-무한대"));
    }
    if input == 0.0 {
        return Ok(String::from("0"));
    }
    let negative = input < 0.0;
    let (int, dec) = split_number(input.abs())?;
    let mut parts: Vec<String> = Vec::new();
    for (chunk, place) in chunks(&int) {
        let v: u128 = chunk.parse().unwrap_or(0);
        if v > 0 {
            parts.push(group_thousands(v) + HANGUL_DIGITS[place]);
        }
    }
    let mut result = if int == "0" { String::from("0") } else { parts.join(if spacing { " " } else { "" }) };
    if let Some(d) = dec.filter(|d| !d.is_empty()) {
        result.push('.');
        result.push_str(&d);
    }
    if negative {
        result.insert(0, '-');
    }
    Ok(result)
}

// ---------------------------------------------------------------- days, susa, seosusa

fn small_integer(num: f64, max: f64, message: &str) -> Result<u32, Error> {
    if !is_integer(num) || num <= 0.0 || num > max {
        return Err(Error::new(ErrorKind::OutOfRange, message));
    }
    Ok(num as u32)
}

/// `days`: a count of days in native Korean (`1` → `하루`, `10` → `열흘`, `21` → `스무하루`);
/// 1..=30 only.
pub fn days(num: impl Into<f64>) -> Result<String, Error> {
    const DAYS: [&str; 10] = ["", "하루", "이틀", "사흘", "나흘", "닷새", "엿새", "이레", "여드레", "아흐레"];
    let n = small_integer(num.into(), 30.0, "지원하지 않는 숫자입니다.")?;
    let (tens, ones) = (n / 10 * 10, n % 10);
    if ones == 0 {
        return Ok(String::from(match tens {
            10 => "열흘",
            20 => "스무날",
            _ => "서른날",
        }));
    }
    let tens_word = match tens {
        10 => "열",
        20 => "스무",
        _ => "",
    };
    Ok([tens_word, DAYS[ones as usize]].concat())
}

const SUSA_ONES: [&str; 10] = ["", "하나", "둘", "셋", "넷", "다섯", "여섯", "일곱", "여덟", "아홉"];
const SUSA_TENS: [&str; 11] = ["", "열", "스물", "서른", "마흔", "쉰", "예순", "일흔", "여든", "아흔", "백"];

/// `susa`: a native Korean cardinal (`1` → `하나`, `21` → `스물하나`, `100` → `백`); with
/// `classifier`, the form before a counter (`한`, `두`, `세`, `네`, `스무`: `스물한 개`); 1..=100 only.
pub fn susa(num: impl Into<f64>, classifier: bool) -> Result<String, Error> {
    const CLASSIFIER: [&str; 5] = ["", "한", "두", "세", "네"];
    let n = small_integer(num.into(), 100.0, "지원하지 않는 숫자입니다.")?;
    let (tens, ones) = ((n / 10) as usize, (n % 10) as usize);
    if classifier {
        if n == 20 {
            return Ok(String::from("스무"));
        }
        let ones_word = if (1..=4).contains(&ones) { CLASSIFIER[ones] } else { SUSA_ONES[ones] };
        return Ok([SUSA_TENS[tens], ones_word].concat());
    }
    Ok([SUSA_TENS[tens], SUSA_ONES[ones]].concat())
}

/// `seosusa`: a native Korean ordinal (`1` → `첫째`, `2` → `둘째`, `21` → `스물한째`); from 100 on,
/// Sino-Korean (`100` → `백째`).
pub fn seosusa(num: impl Into<f64>) -> Result<String, Error> {
    const ONES: [&str; 10] = ["", "한", "두", "셋", "넷", "다섯", "여섯", "일곱", "여덟", "아홉"];
    const MSG: &str = "유효하지 않은 입력입니다. 1이상의 정수만 지원합니다.";
    let num = num.into();
    if num <= 0.0 || !is_integer(num) {
        return Err(Error::new(ErrorKind::InvalidNumber, MSG));
    }
    if num <= 99.0 {
        let n = num as usize;
        let word = match n {
            1 => String::from("첫"),
            2 => String::from("둘"),
            20 => String::from("스무"),
            _ => [SUSA_TENS[n / 10], ONES[n % 10]].concat(),
        };
        return Ok(word + "째");
    }
    match number_to_hangul(trunc(num), false) {
        Ok(w) => Ok(w + "째"),
        Err(e) if e.kind() == ErrorKind::Unsupported => Err(e),
        Err(_) => Err(Error::new(ErrorKind::InvalidNumber, MSG)),
    }
}

// ---------------------------------------------------------------- words back to numbers

fn digit_value(c: char) -> Option<u32> {
    Some(match c {
        '영' | '공' => 0,
        '일' => 1,
        '이' => 2,
        '삼' => 3,
        '사' => 4,
        '오' => 5,
        '육' | '륙' => 6,
        '칠' => 7,
        '팔' => 8,
        '구' => 9,
        _ => return None,
    })
}

fn small_unit(c: char) -> Option<u32> {
    Some(match c {
        '십' => 10,
        '백' => 100,
        '천' => 1000,
        _ => return None,
    })
}

/// Read Korean number words back (`일억이천만` → `120000000`, `만 이천삼백사십오` → `12345`,
/// `1,234만5,678` → `12345678`, `마이너스십` → `-10`).
///
/// Accepts what [`number_to_hangul`], [`number_to_hangul_mixed`], [`amount_to_hangul`] and
/// [`gongmun_words`] write for integers: Sino-Korean digits, `십`/`백`/`천` with or without `일`,
/// group units `만` to `간` (10^36), ASCII digits with commas inside a group, spaces between
/// groups, a leading `금` and a trailing `원`/`정`. `None` for anything else or an `i128` overflow.
pub fn hangul_to_number(text: &str) -> Option<i128> {
    let mut s: &str = text.trim_matches(crate::js::is_space);
    let mut sign = 1i128;
    if let Some(r) = s.strip_prefix("마이너스") {
        sign = -1;
        s = r.trim_start_matches(crate::js::is_space);
    } else if let Some(r) = s.strip_prefix('-') {
        sign = -1;
        s = r;
    }
    s = s.strip_prefix("일금").or_else(|| s.strip_prefix('금')).unwrap_or(s);
    s = s.strip_suffix('정').unwrap_or(s);
    s = s.strip_suffix('원').unwrap_or(s);
    if s.is_empty() {
        return None;
    }
    if s == "영" || s == "0" {
        return Some(0);
    }
    let mut total: i128 = 0;
    let mut group: i128 = 0; // value below the next group unit
    let mut digit: Option<i128> = None; // pending Sino-Korean digit
    let mut arabic: Option<i128> = None; // pending ASCII digits
    let mut last_group_unit: u32 = u32::MAX;
    let mut last_small: u32 = u32::MAX;
    let mut any = false;
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if crate::js::is_space(c) {
            i += 1;
            continue;
        }
        if c.is_ascii_digit() {
            if digit.is_some() || group != 0 {
                return None;
            }
            let mut v: i128 = 0;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == ',') {
                if chars[i] != ',' {
                    v = v.checked_mul(10)?.checked_add(chars[i] as i128 - '0' as i128)?;
                }
                i += 1;
            }
            arabic = Some(v);
            any = true;
            continue;
        }
        if let Some(d) = digit_value(c) {
            if digit.is_some() || arabic.is_some() || d == 0 {
                return None;
            }
            digit = Some(d as i128);
            any = true;
            i += 1;
            continue;
        }
        if let Some(u) = small_unit(c) {
            if arabic.is_some() || u >= last_small {
                return None;
            }
            group += digit.take().unwrap_or(1) * u as i128;
            last_small = u;
            any = true;
            i += 1;
            continue;
        }
        // Group units, longest spelling first.
        let rest: String = chars[i..].iter().collect();
        let (exp, len) = HANGUL_DIGITS
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(_, u)| rest.starts_with(**u))
            .max_by_key(|(_, u)| u.len())
            .map(|(e, u)| (e as u32, u.chars().count()))?;
        if exp >= last_group_unit {
            return None;
        }
        let mut g = group + digit.take().unwrap_or(0) + arabic.take().unwrap_or(0);
        if g == 0 {
            g = 1; // `만` alone is ten thousand
        }
        if g > 9999 {
            return None;
        }
        let scale = 10_000i128.checked_pow(exp)?;
        total = total.checked_add(g.checked_mul(scale)?)?;
        group = 0;
        last_group_unit = exp;
        last_small = u32::MAX;
        any = true;
        i += len;
    }
    if !any {
        return None;
    }
    let tail = group + digit.unwrap_or(0) + arabic.unwrap_or(0);
    if tail > 9999 && last_group_unit != u32::MAX {
        return None;
    }
    total = total.checked_add(tail)?;
    total.checked_mul(sign)
}
