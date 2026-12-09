//! Plain-Korean explanation of a recipe.

use crate::{ColRef, PhoneStyle, Recipe, RowStep, Step, Test};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

#[derive(Clone, Copy, PartialEq)]
enum Final {
    /// ends in a vowel: 를, 가, 로
    Open,
    /// ends in ㄹ: 을, 이, 로
    Rieul,
    /// ends in another consonant: 을, 이, 으로
    Closed,
    /// cannot tell (a symbol): 을(를), 이(가), (으)로
    Unknown,
}

/// How the last spoken sound of `word` ends. A trailing `(…)` and quotes are skipped,
/// digits and Latin letters are read the Korean way (일 ends in ㄹ, 삼 in ㅁ, L 엘 ...).
fn final_of(word: &str) -> Final {
    let mut w = word.trim_matches(['\'', '"', ' ']);
    if w.ends_with(')') {
        if let Some(p) = w.rfind('(') {
            // 빗금(/) is read 빗금; a whole word in brackets, (1), is read 일
            w = if p > 0 { &w[..p] } else { &w[1..w.len() - 1] };
        }
    }
    let w = w.trim_end_matches(['\'', '"', ' ']);
    match w.chars().next_back() {
        Some(c @ '\u{AC00}'..='\u{D7A3}') => match (c as u32 - 0xAC00) % 28 {
            0 => Final::Open,
            8 => Final::Rieul,
            _ => Final::Closed,
        },
        Some('1' | '7' | '8') => Final::Rieul,
        Some('0' | '3' | '6') => Final::Closed,
        Some('2' | '4' | '5' | '9') => Final::Open,
        Some('l' | 'L' | 'r' | 'R') => Final::Rieul,
        Some('m' | 'M' | 'n' | 'N') => Final::Closed,
        Some(c) if c.is_ascii_alphabetic() => Final::Open,
        _ => Final::Unknown,
    }
}

/// `word` followed by the object particle 을/를.
fn eul(word: &str) -> String {
    let j = match final_of(word) {
        Final::Open => "를",
        Final::Rieul | Final::Closed => "을",
        Final::Unknown => "을(를)",
    };
    format!("{word}{j}")
}

/// `word` followed by the subject particle 이/가.
fn ga(word: &str) -> String {
    let j = match final_of(word) {
        Final::Open => "가",
        Final::Rieul | Final::Closed => "이",
        Final::Unknown => "이(가)",
    };
    format!("{word}{j}")
}

/// `word` followed by the particle (으)로.
fn ro(word: &str) -> String {
    let j = match final_of(word) {
        Final::Open | Final::Rieul => "로",
        Final::Closed => "으로",
        Final::Unknown => "(으)로",
    };
    format!("{word}{j}")
}

fn q(s: &str) -> String {
    format!("'{s}'")
}

fn qc(c: &ColRef) -> String {
    match c {
        ColRef::Name(n) => q(n),
        ColRef::Index(i) => format!("{}번째 열", i + 1),
    }
}

fn qcs(cols: &[ColRef]) -> String {
    cols.iter().map(qc).collect::<Vec<_>>().join(", ")
}

/// A separator in words: `" "` → 빈칸, `","` → 쉼표(,), others quoted.
fn sep(s: &str) -> String {
    match s {
        " " => String::from("빈칸"),
        "," => String::from("쉼표(,)"),
        "/" => String::from("빗금(/)"),
        "-" => String::from("하이픈(-)"),
        "|" => String::from("세로줄(|)"),
        ";" => String::from("쌍반점(;)"),
        "\n" => String::from("줄바꿈"),
        "\t" => String::from("탭"),
        "" => String::from("아무것도 없이"),
        _ => q(s),
    }
}

/// What `recipe` does, in plain Korean: one line per row step (`줄 정리:`), then one
/// line per output column (`이름 ← 원본 '수령인' → 전화번호 정리(010-1234-5678 꼴)`).
pub fn explain(recipe: &Recipe) -> String {
    let mut lines = Vec::new();
    for s in &recipe.rows {
        let line = match s {
            RowStep::Filter { col, test, value } => match test {
                Test::Eq => format!("{} 값이 {}인 줄만 남김", qc(col), q(value)),
                Test::Ne => format!("{} 값이 {}인 줄은 뺌", qc(col), q(value)),
                Test::Contains => format!("{}에 {} 들어 있는 줄만 남김", qc(col), ga(&q(value))),
                Test::NotContains => format!("{}에 {} 들어 있는 줄은 뺌", qc(col), ga(&q(value))),
                Test::Empty => format!("{} 빈 줄만 남김", ga(&qc(col))),
                Test::NotEmpty => format!("{} 빈 줄은 뺌", ga(&qc(col))),
            },
            RowStep::Dedupe { cols } => {
                format!("{} 값이 모두 같은 줄은 처음 것만 남김", qcs(cols))
            }
            RowStep::Explode { col, sep: s } => {
                format!("{} 칸을 {} 나눠 여러 줄로 펼침(나머지 칸은 복사)", qc(col), ro(&sep(s)))
            }
            RowStep::Sort { col, desc } => format!(
                "{} 기준 {} 정렬(모두 숫자면 숫자 크기로)",
                qc(col),
                if *desc { "내림차순" } else { "오름차순" }
            ),
        };
        lines.push(format!("줄 정리: {line}"));
    }
    for c in &recipe.columns {
        let mut parts = Vec::new();
        for s in &c.steps {
            parts.push(match s {
                Step::Col(x) => format!("원본 {}", qc(x)),
                Step::Const(v) if v.is_empty() => String::from("빈칸"),
                Step::Const(v) => format!("항상 {}", q(v)),
                Step::Join { cols, sep: s } => format!("{} {} 이어 붙임(빈 값은 건너뜀)", eul(&qcs(cols)), ro(&sep(s))),
                Step::Split { sep: s, n } => format!(
                    "{} 나눈 {}번째 조각",
                    ro(&sep(s)),
                    if *n < 0 { format!("뒤에서 {}", n.unsigned_abs()) } else { format!("{}", n + 1) }
                ),
                Step::Substr { start, len } => match len {
                    Some(l) => format!("{}번째 글자부터 {}글자", start + 1, l),
                    None => format!("{}번째 글자부터 끝까지", start + 1),
                },
                Step::Replace { find, with } if find.is_empty() => String::from("바꿀 글자가 비어 있어 그대로"),
                Step::Replace { find, with } if with.is_empty() => format!("{} 지움", eul(&q(find))),
                Step::Replace { find, with } => format!("{} {} 바꿈", eul(&q(find)), ro(&q(with))),
                Step::Trim => String::from("앞뒤 빈칸 지움"),
                Step::Upper => String::from("영문 대문자로"),
                Step::Lower => String::from("영문 소문자로"),
                Step::Phone(PhoneStyle::Hyphen) => String::from("전화번호 정리(010-1234-5678 꼴)"),
                Step::Phone(PhoneStyle::Digits) => String::from("전화번호 정리(01012345678 꼴, 숫자만)"),
                Step::Zip5 => String::from("우편번호 5자리로(빠진 앞 0 채움)"),
                Step::Date { from, to } if from.is_empty() => format!("날짜를 {} 꼴로", q(to)),
                Step::Date { from, to } => {
                    let f: Vec<String> = from.iter().map(|p| q(p)).collect();
                    format!("{} 꼴 날짜를 {} 꼴로", f.join(" 또는 "), q(to))
                }
                Step::Number => String::from("숫자만 남김(쉼표·원 지움)"),
                Step::IfEmpty(v) => format!("비어 있으면 {}", q(v)),
                Step::Lookup { map, default } => {
                    let shown: Vec<String> = map.iter().take(3).map(|(k, v)| format!("{}→{}", q(k), q(v))).collect();
                    let more = if map.len() > 3 { format!(" 외 {}개", map.len() - 3) } else { String::new() };
                    let rest = match default {
                        Some(d) => format!(", 나머지는 {}", q(d)),
                        None => String::from(", 나머지는 그대로"),
                    };
                    format!("대응표로 바꿈({}{more}{rest})", shown.join(", "))
                }
            });
        }
        if parts.is_empty() {
            parts.push(String::from("빈칸"));
        }
        lines.push(format!("{} ← {}", c.name, parts.join(" → ")));
    }
    lines.join("\n")
}
