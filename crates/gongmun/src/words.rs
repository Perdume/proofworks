//! 맞춤법, 띄어쓰기, 다듬은 말, 극존칭, 외국 글자 (2025 편람 36~44쪽,
//! 경기도교육청 안내 4·15·16·18쪽). The fixed lists live in `data/words.tsv`.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::text::{
    digits_at, is_hangul, is_hspace, is_syllable, jong, next_char, particle_start, prev_char,
};
use crate::{Ctx, Level, src};

const DATA: &str = include_str!("data/words.tsv");

struct Entry {
    rule: &'static str,
    wrong: String,
    right: &'static str,
    left: bool,
    right_b: bool,
    source: &'static str,
}

fn load() -> Vec<Entry> {
    let mut v = Vec::new();
    for line in DATA.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&'static str> = line.split('\t').collect();
        if f.len() < 5 {
            continue;
        }
        let rule = match f[0] {
            "spelling" => "spelling",
            "spacing" => "spacing",
            "purify" => "purify",
            _ => continue,
        };
        let variants: Vec<String> = if f[1].contains('·') {
            ['·', 'ㆍ', '‧', '・']
                .iter()
                .map(|d| f[1].replace('·', d.encode_utf8(&mut [0; 4])))
                .collect()
        } else {
            alloc::vec![String::from(f[1])]
        };
        for w in variants {
            v.push(Entry {
                rule,
                wrong: w,
                right: f[2],
                left: f[3].contains('L'),
                right_b: f[3].contains('P'),
                source: f[4],
            });
        }
    }
    v
}

/// The word list as (rule, wrong, right, source) rows, for documentation and tests.
pub fn word_list() -> Vec<(&'static str, String, &'static str, &'static str)> {
    load()
        .into_iter()
        .map(|e| (e.rule, e.wrong, e.right, e.source))
        .collect()
}

fn left_boundary(t: &str, i: usize) -> bool {
    match prev_char(t, i) {
        None => true,
        Some(c) => !(is_hangul(c) || c.is_alphanumeric()),
    }
}

fn right_boundary(t: &str, e: usize) -> bool {
    match next_char(t, e) {
        None => true,
        Some(c) if !is_hangul(c) => !c.is_alphanumeric(),
        Some(c) => particle_start(c),
    }
}

pub(crate) fn scan(cx: &mut Ctx) {
    lists(cx);
    dueum(cx);
    yul(cx);
    spacing(cx);
    honorific(cx);
    foreign(cx);
}

fn lists(cx: &mut Ctx) {
    let t = cx.t;
    let entries = load();
    let mut index: BTreeMap<char, Vec<usize>> = BTreeMap::new();
    for (k, e) in entries.iter().enumerate() {
        if let Some(c) = e.wrong.chars().next() {
            index.entry(c).or_default().push(k);
        }
    }
    for v in index.values_mut() {
        v.sort_by_key(|&k| core::cmp::Reverse(entries[k].wrong.len()));
    }
    let mut i = 0;
    while i < t.len() {
        let c = next_char(t, i).unwrap_or(' ');
        let mut advanced = false;
        if let Some(cands) = index.get(&c) {
            for &k in cands {
                let e = &entries[k];
                if !t[i..].starts_with(e.wrong.as_str()) {
                    continue;
                }
                let end = i + e.wrong.len();
                if (e.left && !left_boundary(t, i)) || (e.right_b && !right_boundary(t, end)) {
                    continue;
                }
                let several = e.right.contains('/');
                let (fix, msg) = if several {
                    let opts = e.right.replace('/', "’, ‘");
                    (
                        None,
                        format!(
                            "‘{}’ 대신 ‘{opts}’ 가운데 알맞은 말을 씁니다.",
                            e.wrong.trim_end()
                        ),
                    )
                } else {
                    (
                        Some(String::from(e.right)),
                        match e.rule {
                            "spelling" => format!(
                                "‘{}’는 ‘{}’로 씁니다(어문 규범).",
                                e.wrong.trim_end(),
                                e.right.trim_end()
                            ),
                            "spacing" => format!("띄어쓰기: ‘{}’ → ‘{}’.", e.wrong, e.right),
                            _ => format!(
                                "쉬운 말로 바꿉니다: ‘{}’ → ‘{}’.",
                                e.wrong.trim_end(),
                                e.right.trim_end()
                            ),
                        },
                    )
                };
                let level = if e.rule == "purify" {
                    Level::Advice
                } else {
                    Level::Error
                };
                cx.push_src(i..end, e.rule, level, msg, fix, e.source);
                i = end;
                advanced = true;
                break;
            }
        }
        if !advanced {
            i += c.len_utf8();
        }
    }
}

/// `회계 년도` → `회계 연도`, `년간` → `연간` (두음 법칙).
fn dueum(cx: &mut Ctx) {
    let t = cx.t;
    let mut fs = Vec::new();
    for w in ["년도", "년간"] {
        for (i, _) in t.match_indices(w) {
            if !left_boundary(t, i) {
                continue;
            }
            // `2026 년도`: a number before the space makes it a spacing slip, not 두음
            let mut j = i;
            while let Some(c) = prev_char(t, j) {
                if !is_hspace(c) {
                    break;
                }
                j -= c.len_utf8();
            }
            if prev_char(t, j).is_some_and(|c| c.is_ascii_digit()) {
                continue;
            }
            let fixed = if w == "년도" { "연도" } else { "연간" };
            fs.push((i, i + w.len(), w, fixed));
        }
    }
    for (s, e, w, fixed) in fs {
        cx.push_src(
            s..e,
            "spelling",
            Level::Error,
            format!("단어 첫머리의 ‘{w}’는 두음 법칙에 따라 ‘{fixed}’로 씁니다(숫자 뒤의 ‘2026년도’는 그대로)."),
            Some(String::from(fixed)),
            src::DUEUM,
        );
    }
}

/// `백분률` → `백분율`, `집행율` → `집행률`: after a vowel or ㄴ, 율; otherwise 률.
fn yul(cx: &mut Ctx) {
    let t = cx.t;
    let mut fs = Vec::new();
    for (i, c) in t.char_indices() {
        if c != '율' && c != '률' {
            continue;
        }
        let Some(p) = prev_char(t, i) else { continue };
        if !is_syllable(p) {
            continue;
        }
        let e = i + c.len_utf8();
        if !right_boundary(t, e) {
            continue;
        }
        let f = jong(p);
        let want = if f == 0 || f == 4 { '율' } else { '률' };
        if want != c {
            fs.push((i, e, p, c, want));
        }
    }
    for (s, e, p, c, want) in fs {
        cx.push_src(
            s..e,
            "spelling",
            Level::Error,
            format!("모음이나 ㄴ 받침 뒤에는 ‘율’, 그 밖의 받침 뒤에는 ‘률’을 씁니다: ‘{p}{c}’ → ‘{p}{want}’."),
            Some(String::from(want)),
            src::YUL,
        );
    }
}

const UNITS: [&str; 22] = [
    "원", "명", "개월", "개소", "개", "톤", "달러", "건", "대", "곳", "권", "회", "가구", "세대",
    "그루", "마리", "년", "시간", "분", "부", "장", "채",
];

const RIEUL_ADNOMINAL: [char; 16] = [
    '할', '될', '볼', '갈', '줄', '올', '알', '쓸', '을', '릴', '들', '팔', '살', '풀', '걸', '놀',
];

fn spacing(cx: &mut Ctx) {
    let t = cx.t;
    let b = t.as_bytes();
    let mut fs: Vec<(usize, usize, String, String)> = Vec::new();
    // `문서 입니다` → `문서입니다`
    for w in [" 입니다", " 입니까"] {
        for (i, _) in t.match_indices(w) {
            if prev_char(t, i).is_some_and(is_syllable) {
                fs.push((
                    i,
                    i + 1,
                    String::new(),
                    String::from("‘입니다’는 앞말에 붙여 씁니다: ‘문서입니다’."),
                ));
            }
        }
    }
    // `총300대` → `총 300대`
    for (i, _) in t.match_indices('총') {
        let e = i + '총'.len_utf8();
        if left_boundary(t, i) && b.get(e).is_some_and(u8::is_ascii_digit) {
            fs.push((
                e,
                e,
                String::from(" "),
                String::from("관형사 ‘총’은 뒷말과 띄어 씁니다: ‘총 300대’."),
            ));
        }
    }
    // `제 1조` → `제1조`
    for (i, _) in t.match_indices("제 ") {
        let e = i + "제 ".len();
        let dn = digits_at(b, e);
        if left_boundary(t, i) && dn > 0 {
            let after = e + dn;
            if next_char(t, after).is_some_and(|c| {
                matches!(
                    c,
                    '조' | '항' | '호' | '차' | '회' | '기' | '장' | '절' | '편' | '과'
                )
            }) {
                fs.push((
                    i + "제".len(),
                    e,
                    String::new(),
                    String::from("접두사 ‘제’는 뒤의 숫자에 붙여 씁니다: ‘제1조’."),
                ));
            }
        }
    }
    // `10만톤` → `10만 톤`, `50여명` → `50여 명`
    let mut i = 0;
    while i < b.len() {
        if !b[i].is_ascii_digit() || (i > 0 && b[i - 1].is_ascii_digit()) {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len()
            && (b[j].is_ascii_digit()
                || (b[j] == b',' && b.get(j + 1).is_some_and(u8::is_ascii_digit)))
        {
            j += 1;
        }
        let mut k = j;
        let mut big = false;
        for w in ["만", "억", "조"] {
            if t[k..].starts_with(w) {
                k += w.len();
                big = true;
                break;
            }
        }
        let mut yeo = false;
        if t[k..].starts_with('여') {
            k += '여'.len_utf8();
            yeo = true;
        }
        if (big || yeo) && k > j {
            for u in UNITS {
                if t[k..].starts_with(u) && right_boundary(t, k + u.len()) {
                    let what = &t[i..k];
                    fs.push((
                        k,
                        k,
                        String::from(" "),
                        format!("수 다음의 단위 명사는 띄어 씁니다: ‘{what} {u}’."),
                    ));
                    break;
                }
            }
        }
        i = j.max(i + 1);
    }
    // `일주일 가량` → `일주일가량`, `내일 쯤` → `내일쯤`
    for w in [" 가량", " 쯤"] {
        for (i, _) in t.match_indices(w) {
            let pc = prev_char(t, i);
            if pc.is_some_and(|c| is_syllable(c) || c.is_ascii_digit())
                && right_boundary(t, i + w.len())
            {
                fs.push((
                    i,
                    i + 1,
                    String::new(),
                    format!("접미사 ‘{}’는 앞말에 붙여 씁니다.", &w[1..]),
                ));
            }
        }
    }
    // `할수 있다` → `할 수 있다`, `할 수있다` → `할 수 있다`
    for (i, _) in t.match_indices('수') {
        let e = i + '수'.len_utf8();
        let next_is = |at: usize| t[at..].starts_with('있') || t[at..].starts_with('없');
        let (sp_after, verb_at) = if next_is(e) {
            (false, e)
        } else if b.get(e) == Some(&b' ') && next_is(e + 1) {
            (true, e + 1)
        } else {
            continue;
        };
        let _ = verb_at;
        let pc = prev_char(t, i);
        if pc.is_some_and(|c| RIEUL_ADNOMINAL.contains(&c)) {
            fs.push((
                i,
                i,
                String::from(" "),
                String::from("의존 명사 ‘수’는 띄어 씁니다: ‘할 수 있다’."),
            ));
            if !sp_after {
                fs.push((
                    e,
                    e,
                    String::from(" "),
                    String::from("‘수’ 다음의 ‘있다/없다’는 띄어 씁니다: ‘할 수 있다’."),
                ));
            }
        } else if pc == Some(' ') && !sp_after {
            let p2 = prev_char(t, i - 1);
            if p2.is_some_and(|c| RIEUL_ADNOMINAL.contains(&c)) {
                fs.push((
                    e,
                    e,
                    String::from(" "),
                    String::from("‘수’ 다음의 ‘있다/없다’는 띄어 씁니다: ‘할 수 있다’."),
                ));
            }
        }
    }
    for (s, e, fix, msg) in fs {
        cx.push_src(s..e, "spacing", Level::Error, msg, Some(fix), src::SPACING);
    }
}

const TITLES: [&str; 32] = [
    "교육장",
    "교장",
    "교감",
    "원장",
    "장관",
    "차관",
    "시장",
    "군수",
    "구청장",
    "도지사",
    "지사",
    "처장",
    "청장",
    "국장",
    "과장",
    "부장",
    "실장",
    "팀장",
    "소장",
    "관장",
    "회장",
    "위원장",
    "의장",
    "총장",
    "학장",
    "이사장",
    "대표",
    "사장",
    "단장",
    "본부장",
    "차장",
    "계장",
];

/// `교장선생님`, `교육장님` → `교장`, `교육장` (민원 문서는 예외).
fn honorific(cx: &mut Ctx) {
    if cx.opts.petition {
        return;
    }
    let t = cx.t;
    let mut fs: Vec<(usize, usize, String)> = Vec::new();
    for (i, _) in t.match_indices('님') {
        let before = &t[..i];
        // 교장 선생님 / 교장선생님
        for title in ["교장", "교감"] {
            for sep in ["선생", " 선생"] {
                let pat_len = title.len() + sep.len();
                if before.ends_with(sep) && before[..before.len() - sep.len()].ends_with(title) {
                    let s = i - sep.len();
                    fs.push((s, i + '님'.len_utf8(), format!("{title}선생님")));
                    let _ = pat_len;
                }
            }
        }
        if let Some(title) = TITLES.iter().find(|tl| before.ends_with(**tl)) {
            fs.push((i, i + '님'.len_utf8(), format!("{title}님")));
        }
    }
    fs.sort();
    fs.dedup_by(|a, b| a.0 >= b.0 && a.0 < b.1);
    for (s, e, what) in fs {
        cx.push_src(
            s..e,
            "honorific",
            Level::Error,
            format!(
                "공문서에서는 극존칭을 쓰지 않습니다: ‘{what}’ → ‘{}’(민원 서류는 예외).",
                what.trim_end_matches("선생님").trim_end_matches('님')
            ),
            Some(String::new()),
            src::HONORIFIC,
        );
    }
}

const FOREIGN: [(&str, &str); 8] = [
    ("MOU", "업무 협약"),
    ("R&D", "연구 개발"),
    ("ICT", "정보 통신 기술"),
    ("IoT", "사물 인터넷"),
    ("B2B", "기업 간 거래"),
    ("P2P", "개인 간"),
    ("ODA", "공적 개발 원조"),
    ("AI", "인공 지능"),
];

/// `MOU` → `업무 협약(MOU)`: foreign letters go in brackets after the Korean.
fn foreign(cx: &mut Ctx) {
    let t = cx.t;
    let mut fs: Vec<(usize, usize, &str, &str)> = Vec::new();
    for (abbr, ko) in FOREIGN {
        let defined = t.contains(&*format!("({abbr})"));
        if defined {
            continue;
        }
        for (i, _) in t.match_indices(abbr) {
            let e = i + abbr.len();
            let pc = prev_char(t, i);
            let nc = next_char(t, e);
            if pc.is_some_and(|c| c.is_ascii_alphanumeric() || c == '&' || c == '(' || c == '-')
                || nc.is_some_and(|c| c.is_ascii_alphanumeric() || c == '&' || c == '-')
            {
                continue;
            }
            fs.push((i, e, abbr, ko));
        }
    }
    for (s, e, abbr, ko) in fs {
        let note = if abbr == "AI" {
            " ‘조류 독감’ 뜻이면 ‘조류 독감(AI)’으로 씁니다."
        } else {
            ""
        };
        cx.push_src(
            s..e,
            "foreign",
            Level::Advice,
            format!("외국 글자는 우리말 다음 괄호 안에 씁니다: ‘{ko}({abbr})’.{note}"),
            Some(format!("{ko}({abbr})")),
            src::FOREIGN,
        );
    }
}
