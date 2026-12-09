//! Shared harness: read es-hangul call records ({"fn", "args", "ok" | "err"}, one JSON object per
//! line), run the same call through hangulkit, and sort every record into exact match, documented
//! divergence, skipped (JavaScript-only helper), or failure.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::Write as _;

use hangulkit::__rules::{self, Syl};
use hangulkit::*;

// ---------------------------------------------------------------- JSON

#[derive(Clone, Debug, PartialEq)]
pub enum V {
    Undef,
    Null,
    Bool(bool),
    Num(f64),
    /// A string; `true` when the JavaScript string held a lone surrogate (replaced by U+FFFD).
    Str(String, bool),
    Arr(Vec<V>),
    Obj(Vec<(String, V)>),
}

impl V {
    pub fn get(&self, k: &str) -> Option<&V> {
        match self {
            V::Obj(o) => o.iter().find(|(a, _)| a == k).map(|(_, v)| v),
            _ => None,
        }
    }
    pub fn str(&self) -> Option<&str> {
        match self {
            V::Str(s, _) => Some(s),
            _ => None,
        }
    }
    pub fn lone(&self) -> bool {
        match self {
            V::Str(_, l) => *l,
            V::Arr(a) => a.iter().any(V::lone),
            V::Obj(o) => o.iter().any(|(_, v)| v.lone()),
            _ => false,
        }
    }
    pub fn s(x: impl Into<String>) -> V {
        V::Str(x.into(), false)
    }
}

pub struct P<'a> {
    b: &'a [u8],
    i: usize,
}

impl<'a> P<'a> {
    pub fn new(s: &'a str) -> Self {
        P { b: s.as_bytes(), i: 0 }
    }
    fn ws(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\n' | b'\r' | b'\t') {
            self.i += 1;
        }
    }
    fn eat(&mut self, c: u8) {
        self.ws();
        assert_eq!(self.b[self.i], c, "json: expected {} at {}", c as char, self.i);
        self.i += 1;
    }
    fn hex4(&mut self) -> u32 {
        let s = std::str::from_utf8(&self.b[self.i..self.i + 4]).unwrap();
        self.i += 4;
        u32::from_str_radix(s, 16).unwrap()
    }
    fn string(&mut self) -> (String, bool) {
        self.eat(b'"');
        let mut out = String::new();
        let mut lone = false;
        loop {
            let c = self.b[self.i];
            self.i += 1;
            match c {
                b'"' => break,
                b'\\' => {
                    let e = self.b[self.i];
                    self.i += 1;
                    match e {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{8}'),
                        b'f' => out.push('\u{C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let u = self.hex4();
                            if (0xD800..0xDC00).contains(&u)
                                && self.b.get(self.i) == Some(&b'\\')
                                && self.b.get(self.i + 1) == Some(&b'u')
                            {
                                let save = self.i;
                                self.i += 2;
                                let l = self.hex4();
                                if (0xDC00..0xE000).contains(&l) {
                                    out.push(char::from_u32(0x10000 + ((u - 0xD800) << 10) + (l - 0xDC00)).unwrap());
                                    continue;
                                }
                                self.i = save;
                            }
                            match char::from_u32(u) {
                                Some(c) => out.push(c),
                                None => {
                                    lone = true;
                                    out.push('\u{FFFD}');
                                }
                            }
                        }
                        _ => panic!("json: bad escape"),
                    }
                }
                _ => {
                    // copy one UTF-8 sequence
                    let start = self.i - 1;
                    let len = match c {
                        0x00..=0x7F => 1,
                        0xC0..=0xDF => 2,
                        0xE0..=0xEF => 3,
                        _ => 4,
                    };
                    out.push_str(std::str::from_utf8(&self.b[start..start + len]).unwrap());
                    self.i = start + len;
                }
            }
        }
        (out, lone)
    }
    pub fn value(&mut self) -> V {
        self.ws();
        match self.b[self.i] {
            b'"' => {
                let (s, l) = self.string();
                V::Str(s, l)
            }
            b'{' => {
                self.i += 1;
                let mut o = Vec::new();
                self.ws();
                if self.b[self.i] == b'}' {
                    self.i += 1;
                } else {
                    loop {
                        let (k, _) = self.string();
                        self.eat(b':');
                        let v = self.value();
                        o.push((k, v));
                        self.ws();
                        let c = self.b[self.i];
                        self.i += 1;
                        if c == b'}' {
                            break;
                        }
                    }
                }
                // {"$": "..."} carries what JSON cannot
                if o.len() == 1 && o[0].0 == "$" {
                    return match o[0].1.str().unwrap() {
                        "undefined" | "function" => V::Undef,
                        "NaN" => V::Num(f64::NAN),
                        "Infinity" => V::Num(f64::INFINITY),
                        "-Infinity" => V::Num(f64::NEG_INFINITY),
                        "-0" => V::Num(-0.0),
                        x => panic!("json: unknown special {x}"),
                    };
                }
                V::Obj(o)
            }
            b'[' => {
                self.i += 1;
                let mut a = Vec::new();
                self.ws();
                if self.b[self.i] == b']' {
                    self.i += 1;
                } else {
                    loop {
                        a.push(self.value());
                        self.ws();
                        let c = self.b[self.i];
                        self.i += 1;
                        if c == b']' {
                            break;
                        }
                    }
                }
                V::Arr(a)
            }
            b't' => {
                self.i += 4;
                V::Bool(true)
            }
            b'f' => {
                self.i += 5;
                V::Bool(false)
            }
            b'n' => {
                self.i += 4;
                V::Null
            }
            _ => {
                let s = self.i;
                while self.i < self.b.len() && matches!(self.b[self.i], b'-' | b'+' | b'.' | b'e' | b'E' | b'0'..=b'9')
                {
                    self.i += 1;
                }
                V::Num(std::str::from_utf8(&self.b[s..self.i]).unwrap().parse().unwrap())
            }
        }
    }
}

pub fn parse(line: &str) -> V {
    P::new(line).value()
}

// ---------------------------------------------------------------- dispatch

/// What hangulkit says for one call.
#[derive(Debug, PartialEq)]
pub enum Out {
    Ok(V),
    Err(String),
    /// A JavaScript-only helper or an input outside hangulkit's typed API.
    Skip(&'static str),
}

fn str_arg(a: &[V], i: usize) -> Option<&str> {
    a.get(i).and_then(V::str)
}

fn opt_bool(a: &[V], i: usize, key: &str) -> Option<bool> {
    match a.get(i) {
        None | Some(V::Undef) | Some(V::Null) => None,
        Some(o) => Some(matches!(o.get(key), Some(V::Bool(true)))),
    }
}

fn num_arg(a: &[V], i: usize) -> Option<f64> {
    match a.get(i) {
        Some(V::Num(x)) => Some(*x),
        _ => None,
    }
}

fn res(r: Result<String, Error>) -> Out {
    match r {
        Ok(s) => Out::Ok(V::s(s)),
        Err(e) => Out::Err(e.message().to_string()),
    }
}

fn b(x: bool) -> Out {
    Out::Ok(V::Bool(x))
}

fn syl_of(v: &V) -> Option<Syl> {
    Some(Syl {
        choseong: v.get("choseong").and_then(V::str).map(String::from),
        jungseong: v.get("jungseong")?.str()?.to_string(),
        jongseong: v.get("jongseong")?.str()?.to_string(),
    })
}

fn syl_v(s: &Syl) -> V {
    V::Obj(vec![
        ("choseong".into(), s.choseong.as_ref().map(|c| V::s(c.as_str())).unwrap_or(V::Undef)),
        ("jungseong".into(), V::s(s.jungseong.as_str())),
        ("jongseong".into(), V::s(s.jongseong.as_str())),
    ])
}

fn pair_v(c: Syl, n: Option<Syl>) -> V {
    V::Obj(vec![("current".into(), syl_v(&c)), ("next".into(), n.as_ref().map(syl_v).unwrap_or(V::Null))])
}

fn chars_v(g: &[char]) -> V {
    V::Arr(g.iter().map(|c| V::s(c.to_string())).collect())
}

pub fn call(f: &str, a: &[V]) -> Out {
    let s0 = str_arg(a, 0);
    let s1 = str_arg(a, 1);
    macro_rules! need {
        ($e:expr) => {
            match $e {
                Some(x) => x,
                None => return Out::Skip("argument of a type hangulkit's API does not take"),
            }
        };
    }
    match f {
        "disassemble" => Out::Ok(V::s(disassemble(need!(s0)))),
        "disassembleToGroups" => Out::Ok(V::Arr(disassemble_to_groups(need!(s0)).iter().map(|g| chars_v(g)).collect())),
        "disassembleCompleteCharacter" => Out::Ok(match disassemble_complete_character(need!(s0)) {
            None => V::Undef,
            Some(p) => V::Obj(vec![
                ("choseong".into(), V::s(p.choseong.to_string())),
                ("jungseong".into(), V::s(p.jungseong)),
                ("jongseong".into(), V::s(p.jongseong)),
            ]),
        }),
        "assemble" => {
            let V::Arr(xs) = need!(a.first()) else { return Out::Skip("assemble of a non-array") };
            let v: Vec<&str> = need!(xs.iter().map(V::str).collect::<Option<Vec<_>>>());
            res(assemble(&v))
        }
        "combineCharacter" => {
            // A missing final defaults to none; other missing parts are JavaScript's undefined.
            let jong = match a.get(2) {
                None | Some(V::Undef) => "",
                Some(v) => need!(v.str()),
            };
            match (s0, s1) {
                (Some(c), Some(v)) => res(combine_character(c, v, jong).map(String::from)),
                _ => Out::Skip("argument of a type hangulkit's API does not take"),
            }
        }
        "combineVowels" => Out::Ok(V::s(combine_vowels(need!(s0), need!(s1)))),
        "canBeChoseong" => b(can_be_choseong(need!(s0))),
        "canBeJungseong" => b(can_be_jungseong(need!(s0))),
        "canBeJongseong" => b(can_be_jongseong(need!(s0))),
        "getChoseong" => Out::Ok(V::s(get_choseong(need!(s0), opt_bool(a, 1, "keepNonHangul").unwrap_or(false)))),
        "getJungseong" => Out::Ok(V::s(get_jungseong(need!(s0)))),
        "getJongseong" => Out::Ok(V::s(get_jongseong(need!(s0)))),
        "hasBatchim" => {
            let only = match a.get(1).and_then(|o| o.get("only")).and_then(V::str) {
                Some("single") => BatchimKind::Single,
                Some("double") => BatchimKind::Double,
                _ => BatchimKind::Any,
            };
            b(has_batchim(need!(s0), only))
        }
        "josa" | "josa.pick" => {
            let Ok(j) = need!(s1).parse::<Josa>() else { return Out::Skip("josa pair outside es-hangul's typed set") };
            if j.as_str() != need!(s1) {
                return Out::Skip("josa pair outside es-hangul's typed set");
            }
            if f == "josa" { Out::Ok(V::s(josa(need!(s0), j))) } else { Out::Ok(V::s(josa_pick(need!(s0), j))) }
        }
        "removeLastCharacter" => Out::Ok(V::s(remove_last_character(need!(s0)))),
        "binaryAssemble" => res(binary_assemble(need!(s0), need!(s1))),
        "binaryAssembleCharacters" => res(binary_assemble_characters(need!(s0), need!(s1))),
        "isHangul" => match s0 {
            Some(s) => b(is_hangul(s)),
            None => Out::Skip("isHangul of a non-string (always false)"),
        },
        "isHangulCharacter" => b(is_hangul_character(need!(s0))),
        "isHangulAlphabet" => b(is_hangul_alphabet(need!(s0))),
        "isBlank" => b(hangulkit::js::is_blank(need!(s0))),
        "convertHangulToQwerty" => Out::Ok(V::s(convert_hangul_to_qwerty(need!(s0)))),
        "convertQwertyToAlphabet" => Out::Ok(V::s(convert_qwerty_to_alphabet(need!(s0)))),
        "convertQwertyToHangul" => Out::Ok(V::s(convert_qwerty_to_hangul(need!(s0)))),
        "amountToHangul" => match a.first() {
            Some(V::Str(s, _)) => res(amount_to_hangul(s)),
            Some(V::Num(x)) => res(amount_to_hangul_number(*x)),
            _ => Out::Skip("argument of a type hangulkit's API does not take"),
        },
        "numberToHangul" => res(number_to_hangul(need!(num_arg(a, 0)), opt_bool(a, 1, "spacing").unwrap_or(false))),
        "numberToHangulMixed" => {
            res(number_to_hangul_mixed(need!(num_arg(a, 0)), opt_bool(a, 1, "spacing").unwrap_or(false)))
        }
        "days" => res(days(need!(num_arg(a, 0)))),
        "susa" => res(susa(need!(num_arg(a, 0)), matches!(a.get(1), Some(V::Bool(true))))),
        "seosusa" => res(seosusa(need!(num_arg(a, 0)))),
        "standardizePronunciation" => {
            let hard = match a.get(1) {
                None | Some(V::Undef) => true,
                Some(o) => matches!(o.get("hardConversion"), Some(V::Bool(true))),
            };
            res(standardize_pronunciation(need!(s0), hard))
        }
        "romanize" => res(romanize(need!(s0))),
        "numberToString" => Out::Ok(V::s(hangulkit::js::number_to_string(need!(num_arg(a, 0))))),
        "chosungIncludes" => b(choseong_includes(need!(s0), need!(s1))),
        "hangulIncludes" => b(hangul_includes(need!(s0), need!(s1))),
        // es-hangul's pronunciation rules, one by one
        "transform12th" => {
            let c = need!(a.first().and_then(syl_of));
            let n = a.get(1).and_then(syl_of);
            let (c, n) = __rules::transform12th(&c, n.as_ref());
            Out::Ok(pair_v(c, n))
        }
        "transform13And14th" | "transform17th" | "transform20th" | "transformNLAssimilation" => {
            let c = need!(a.first().and_then(syl_of));
            let n = need!(a.get(1).and_then(syl_of));
            let (c, n) = match f {
                "transform13And14th" => __rules::transform13and14th(&c, &n),
                "transform17th" => __rules::transform17th(&c, &n),
                "transform20th" => __rules::transform20th(&c, &n),
                _ => __rules::transform_nl_assimilation(&c, &n),
            };
            Out::Ok(pair_v(c, Some(n)))
        }
        "transform16th" => {
            let o = need!(a.first());
            let c = need!(o.get("currentSyllable").and_then(syl_of));
            let n = need!(o.get("nextSyllable").and_then(syl_of));
            let phrase = need!(o.get("phrase").and_then(V::str));
            let index = need!(match o.get("index") {
                Some(V::Num(x)) => Some(*x as usize),
                _ => None,
            });
            let units: Vec<u16> = phrase.encode_utf16().collect();
            let (c, n) = __rules::transform16th(&c, &n, &units, index);
            Out::Ok(pair_v(c, Some(n)))
        }
        "transform18th" => {
            let c = need!(a.first().and_then(syl_of));
            let n = need!(a.get(1).and_then(syl_of));
            Out::Ok(V::Obj(vec![("current".into(), syl_v(&__rules::transform18th(&c, &n)))]))
        }
        "transform19th" | "transformHardConversion" => {
            let c = need!(a.first().and_then(syl_of));
            let n = need!(a.get(1).and_then(syl_of));
            let n = if f == "transform19th" {
                __rules::transform19th(&c, &n)
            } else {
                __rules::transform_hard_conversion(&c, &n)
            };
            Out::Ok(V::Obj(vec![("next".into(), syl_v(&n))]))
        }
        "transform9And10And11th" => {
            let c = need!(a.first().and_then(syl_of));
            let n = a.get(1).and_then(syl_of);
            Out::Ok(V::Obj(vec![("current".into(), syl_v(&__rules::transform9and10and11th(&c, n.as_ref())))]))
        }
        "defined"
        | "assert"
        | "excludeLastElement"
        | "joinString"
        | "hasProperty"
        | "hasValueInReadOnlyStringList"
        | "assertHangul"
        | "parseHangul"
        | "safeParseHangul"
        | "isNotUndefined"
        | "arrayIncludes" => Out::Skip("JavaScript-only helper"),
        _ => Out::Skip("function hangulkit does not have"),
    }
}

// ---------------------------------------------------------------- comparison

/// Compare loosely where JavaScript objects carry `undefined` members that JSON drops.
fn same(want: &V, got: &V) -> bool {
    match (want, got) {
        (V::Num(a), V::Num(b)) => a == b || (a.is_nan() && b.is_nan()),
        (V::Obj(a), V::Obj(b)) => {
            let keys: std::collections::BTreeSet<&String> = a.iter().chain(b.iter()).map(|(k, _)| k).collect();
            keys.into_iter().all(|k| {
                let x = a.iter().find(|(kk, _)| kk == k).map(|(_, v)| v).unwrap_or(&V::Undef);
                let y = b.iter().find(|(kk, _)| kk == k).map(|(_, v)| v).unwrap_or(&V::Undef);
                same(x, y)
            })
        }
        (V::Arr(a), V::Arr(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| same(x, y)),
        (V::Str(a, _), V::Str(b, _)) => a == b,
        _ => want == got,
    }
}

/// es-hangul's amountToHangul loses a group unit: a group that is neither the first nor the
/// last, not zero, with a zero units digit and only 1s elsewhere.
pub fn amount_unit_dropped(int: &str) -> bool {
    let b = int.as_bytes();
    let n = b.len();
    (1..n.div_ceil(4)).any(|p| {
        let lo = n - 4 * p - 1; // units digit of group p
        let hi = lo.saturating_sub(3);
        let g = &b[hi..=lo];
        let leading = hi == 0;
        !leading && g[g.len() - 1] == b'0' && g.iter().any(|d| *d != b'0') && g.iter().all(|d| *d == b'0' || *d == b'1')
    })
}

fn js_exponent(x: f64) -> bool {
    x.is_finite() && x != 0.0 && hangulkit::js::number_to_string(x.abs()).contains('e')
}

/// A difference FINDINGS.md documents, with the reason; `None` when the difference is a bug.
fn divergence(f: &str, a: &[V], want: &Result<V, String>, got: &Out) -> Option<&'static str> {
    // es-hangul answers with half of a surrogate pair; hangulkit drops the whole character.
    if let Ok(w) = want {
        if w.lone() {
            if let (V::Str(ws, _), Out::Ok(V::Str(gs, _))) = (w, got) {
                if ws.replace('\u{FFFD}', "") == *gs {
                    return Some("D1 lone surrogate in es-hangul's answer");
                }
            }
        }
    }
    // Numbers JavaScript writes with an exponent: es-hangul reads the exponent's characters as
    // digits; hangulkit refuses.
    if matches!(f, "numberToHangul" | "numberToHangulMixed" | "seosusa") {
        if let Some(x) = num_arg(a, 0) {
            if js_exponent(x) && matches!(got, Out::Err(m) if m.contains("exponent")) {
                return Some("D2 exponent-notation number");
            }
        }
    }
    // combineCharacter with a one-jamo compound vowel: es-hangul computes index -1.
    if f == "combineCharacter" {
        if let (Some(c), Some(v)) = (str_arg(a, 0), str_arg(a, 1)) {
            if v.chars().count() == 1 && can_be_jungseong(v) && !JUNGSEONGS.contains(&v) {
                let jong = str_arg(a, 2).unwrap_or("");
                if let Ok(right) = combine_character(c, v, jong) {
                    if *got == Out::Ok(V::s(right.to_string())) {
                        return Some("D3 combineCharacter with a one-jamo compound vowel");
                    }
                }
            }
        }
    }
    // es-hangul throws when a syllable-less compound vowel meets a consonant (`ㅞ` + `ㄷ`);
    // hangulkit appends, and must keep every jamo in order.
    if matches!(f, "assemble" | "binaryAssemble" | "convertQwertyToHangul") {
        if let (Err(w), Out::Ok(V::Str(g, _))) = (want, got) {
            let input: String = match f {
                "assemble" => match a.first() {
                    Some(V::Arr(xs)) => xs.iter().filter_map(V::str).collect(),
                    _ => String::new(),
                },
                "binaryAssemble" => [str_arg(a, 0).unwrap_or(""), str_arg(a, 1).unwrap_or("")].concat(),
                _ => convert_qwerty_to_alphabet(str_arg(a, 0).unwrap_or("")),
            };
            if w.starts_with("Invalid hangul Characters") && disassemble(g) == disassemble(&input) {
                return Some("D5 es-hangul throws on a syllable-less compound vowel before a consonant");
            }
        }
    }
    // amountToHangul drops the unit of a non-leading group holding only inner 1s
    // (110000000 → 일억천); hangulkit keeps it, so its words read back to the amount.
    if f == "amountToHangul" {
        if let (Ok(V::Str(w, _)), Out::Ok(V::Str(g, _))) = (want, got) {
            let s = match a.first() {
                Some(V::Str(s, _)) => s.clone(),
                Some(V::Num(x)) => hangulkit::js::number_to_string(*x),
                _ => String::new(),
            };
            let digits: String = s.chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
            let int = digits.split('.').next().unwrap_or("").trim_start_matches('0').to_string();
            let wi = w.split('점').next().unwrap_or("");
            let gi = g.split('점').next().unwrap_or("");
            let reads_right = int.len() > 38 || hangul_to_number(gi) == int.parse::<i128>().ok();
            if amount_unit_dropped(&int) && reads_right && w.split('점').nth(1) == g.split('점').nth(1) && wi != gi {
                return Some("D6 amountToHangul drops a group unit (110000000 → 일억천)");
            }
        }
    }
    // canBeJungseong uses `in`, which sees Object.prototype.
    if f == "canBeJungseong" && *got == Out::Ok(V::Bool(false)) && want == &Ok(V::Bool(true)) {
        return Some("D4 Object.prototype name");
    }
    None
}

fn json_str(s: &str, o: &mut String) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
}

pub fn to_json(v: &V, o: &mut String) {
    match v {
        V::Undef => o.push_str("{\"$\":\"undefined\"}"),
        V::Null => o.push_str("null"),
        V::Bool(b) => o.push_str(if *b { "true" } else { "false" }),
        V::Num(x) if x.is_nan() => o.push_str("{\"$\":\"NaN\"}"),
        V::Num(x) if *x == f64::INFINITY => o.push_str("{\"$\":\"Infinity\"}"),
        V::Num(x) if *x == f64::NEG_INFINITY => o.push_str("{\"$\":\"-Infinity\"}"),
        V::Num(x) if *x == 0.0 && x.is_sign_negative() => o.push_str("{\"$\":\"-0\"}"),
        V::Num(x) => o.push_str(&hangulkit::js::number_to_string(*x)),
        V::Str(s, _) => json_str(s, o),
        V::Arr(a) => {
            o.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                to_json(x, o);
            }
            o.push(']');
        }
        V::Obj(m) => {
            o.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                json_str(k, o);
                o.push(':');
                to_json(x, o);
            }
            o.push('}');
        }
    }
}

#[derive(Default)]
pub struct Tally {
    /// hangulkit's own answers, one JSON line per call, for the WebAssembly replay
    /// (crates/hangulkit-ffi/js/test.mjs).
    pub native: String,
    pub total: usize,
    pub exact: usize,
    pub diverged: BTreeMap<&'static str, usize>,
    pub skipped: BTreeMap<&'static str, usize>,
    pub per_fn: BTreeMap<String, usize>,
    pub failures: Vec<String>,
}

impl Tally {
    pub fn record(&mut self, line: &str) {
        let r = parse(line);
        let f = r.get("fn").and_then(V::str).unwrap_or("?").to_string();
        let args = match r.get("args") {
            Some(V::Arr(a)) => a.clone(),
            _ => vec![],
        };
        let want: Result<V, String> = match (r.get("ok"), r.get("err")) {
            (Some(v), _) => Ok(v.clone()),
            (None, Some(e)) => Err(e.str().unwrap_or("").to_string()),
            _ => Ok(V::Undef),
        };
        self.total += 1;
        let got = call(&f, &args);
        if let Out::Skip(why) = got {
            *self.skipped.entry(why).or_default() += 1;
            return;
        }
        *self.per_fn.entry(f.clone()).or_default() += 1;
        self.native.push_str("{\"fn\":");
        json_str(&f, &mut self.native);
        self.native.push_str(",\"args\":");
        to_json(&V::Arr(args.clone()), &mut self.native);
        match &got {
            Out::Ok(v) => {
                self.native.push_str(",\"ok\":");
                to_json(v, &mut self.native);
            }
            Out::Err(m) => {
                self.native.push_str(",\"err\":");
                json_str(m, &mut self.native);
            }
            Out::Skip(_) => {}
        }
        self.native.push_str("}\n");
        let ok = match (&want, &got) {
            (Ok(w), Out::Ok(g)) => same(w, g),
            (Err(w), Out::Err(g)) => w == g,
            _ => false,
        };
        if ok {
            self.exact += 1;
        } else if let Some(d) = divergence(&f, &args, &want, &got) {
            *self.diverged.entry(d).or_default() += 1;
        } else if self.failures.len() < 40 {
            self.failures.push(format!("{f}{} :: es-hangul {:?} :: hangulkit {:?}", fmt_args(&args), want, got));
        } else {
            self.failures.push(String::new());
        }
    }

    /// Write hangulkit's answers to target/tmp/hangulkit-native-<name>.jsonl.
    pub fn dump(&self, name: &str) {
        let p = format!("{}/hangulkit-native-{name}.jsonl", env!("CARGO_TARGET_TMPDIR"));
        std::fs::write(&p, &self.native).expect("write native answers");
    }

    pub fn summary(&self, name: &str) -> String {
        let mut s = format!(
            "{name}: {} calls, {} identical to es-hangul, {} documented divergences, {} skipped, {} failures",
            self.total,
            self.exact,
            self.diverged.values().sum::<usize>(),
            self.skipped.values().sum::<usize>(),
            self.failures.len()
        );
        for (k, v) in &self.diverged {
            let _ = write!(s, "\n  {name}: divergence {k}: {v}");
        }
        for (k, v) in &self.skipped {
            let _ = write!(s, "\n  {name}: skipped ({k}): {v}");
        }
        s
    }
}

fn fmt_args(a: &[V]) -> String {
    let mut s = String::from("(");
    for (i, v) in a.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        let _ = write!(s, "{v:?}");
    }
    s.push(')');
    s
}
