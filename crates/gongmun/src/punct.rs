//! 쌍점, 쉼표, 물결표, 괄호, ‘등’ (2025 편람 42·44쪽, 경기도교육청 안내 12~14쪽).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Ctx;
use crate::items::parse_marker;
use crate::text::{
    back_hspace, is_hangul, is_hspace, is_syllable, jong, next_char, prev_char, skip_hspace,
};

pub(crate) fn scan(cx: &mut Ctx) {
    colon(cx);
    comma(cx);
    range(cx);
    parens(cx);
    deung(cx);
}

fn hspace_run_before(t: &str, i: usize) -> usize {
    back_hspace(t, i)
}

/// `장소:본관`, `장소 : 본관` → `장소: 본관`.
fn colon(cx: &mut Ctx) {
    let t = cx.t;
    let mut fs: Vec<(usize, usize, String)> = Vec::new();
    for (i, c) in t.char_indices() {
        if c != ':' && c != '：' {
            continue;
        }
        let ws0 = hspace_run_before(t, i);
        let Some(pc) = prev_char(t, ws0) else {
            continue;
        };
        if pc == '\n' {
            continue;
        }
        let label = is_hangul(pc)
            || matches!(pc, ')' | ']' | '」' | '』' | '”')
            || pc.is_ascii_alphabetic();
        if !label {
            continue;
        }
        let after = i + c.len_utf8();
        let nc = next_char(t, after);
        if matches!(nc, Some('/' | '\\' | ':')) || prev_char(t, i) == Some(':') {
            continue;
        }
        if pc.is_ascii_alphabetic() && nc.is_some_and(|n| n.is_ascii_alphanumeric()) {
            continue; // e.g. `mailto:x`, `TEL:010`
        }
        let ws1 = skip_hspace(t, after);
        let before = &t[ws0..i];
        let gap = &t[after..ws1];
        let line_end = matches!(next_char(t, ws1), None | Some('\n' | '\r'));
        // `…:  끝.` at the end of a line: the spacing belongs to the end mark
        let rest_line = t[ws1..].split('\n').next().unwrap_or("").trim_end();
        let end_mark = rest_line == "끝." || rest_line == "끝";
        let punct_next = next_char(t, ws1).is_some_and(|n| {
            matches!(
                n,
                ',' | '.' | ';' | ':' | ')' | ']' | '」' | '』' | '，' | '：'
            )
        });
        let ok_after = line_end || gap == " " || gap == "\t" || end_mark || punct_next;
        let ok = c == ':'
            && ok_after
            && (before.is_empty() || (cx.opts.colon_both_sides && before == " " && gap == " "));
        if ok {
            continue;
        }
        let (fix, end) = if ok_after {
            (String::from(":"), after)
        } else {
            (String::from(": "), ws1)
        };
        fs.push((ws0, end, fix));
    }
    for (s, e, fix) in fs {
        let msg = if cx.opts.colon_both_sides {
            String::from(
                "쌍점(:)은 앞말에 붙이고 뒷말과는 한 칸 띄웁니다(양쪽을 한 칸씩 띄우는 것도 허용).",
            )
        } else {
            String::from("쌍점(:)은 앞말에 붙여 쓰고 뒷말과는 한 칸 띄웁니다: ‘장소: 본관’.")
        };
        cx.push(s..e, "colon", msg, Some(fix));
    }
}

fn closing(c: char) -> bool {
    matches!(
        c,
        ')' | ']' | '」' | '』' | '”' | '’' | '"' | '\'' | '}' | '）'
    )
}

/// `교사,학생` → `교사, 학생`; `교사 , 학생` → `교사, 학생`.
fn comma(cx: &mut Ctx) {
    let t = cx.t;
    let mut fs: Vec<(usize, usize, String)> = Vec::new();
    for (i, c) in t.char_indices() {
        if c != ',' && c != '，' {
            continue;
        }
        let pc = prev_char(t, i);
        let after = i + c.len_utf8();
        let nc = next_char(t, after);
        if pc.is_some_and(|p| p.is_ascii_digit()) && nc.is_some_and(|n| n.is_ascii_digit()) {
            continue;
        }
        let ws0 = back_hspace(t, i);
        let lead = prev_char(t, ws0);
        if lead.is_none() || lead == Some('\n') || lead == Some(',') {
            continue;
        }
        let space_after = match nc {
            None => true,
            Some(n) => is_hspace(n) || n == '\n' || n == '\r' || closing(n),
        };
        if ws0 == i && space_after && c == ',' {
            continue;
        }
        let fix = if space_after {
            String::from(",")
        } else {
            String::from(", ")
        };
        fs.push((ws0, after, fix));
    }
    for (s, e, fix) in fs {
        cx.push(
            s..e,
            "comma",
            String::from("쉼표(,)는 앞말에 붙이고 뒤는 한 칸 띄웁니다: ‘교사, 학생, 학부모’."),
            Some(fix),
        );
    }
}

fn tilde(c: char) -> bool {
    matches!(c, '~' | '∼' | '～' | '〜')
}

/// `2026. 12. 9. ~ 12. 11.`, `09:00 ~ 13:30` → no spaces around `~`.
fn range(cx: &mut Ctx) {
    let t = cx.t;
    let mut fs: Vec<(usize, usize)> = Vec::new();
    for (i, c) in t.char_indices() {
        if !tilde(c) {
            continue;
        }
        let l = back_hspace(t, i);
        let r = skip_hspace(t, i + c.len_utf8());
        let left_ok = prev_char(t, l)
            .is_some_and(|p| p.is_ascii_digit() || p == '.' || p == ')' || p == '）');
        let right_ok = next_char(t, r).is_some_and(|n| n.is_ascii_digit() || n == '’' || n == '\'');
        if !left_ok || !right_ok {
            continue;
        }
        if l == i && r == i + c.len_utf8() && c == '~' {
            continue;
        }
        fs.push((l, r));
    }
    for (s, e) in fs {
        cx.push(
            s..e,
            "range",
            String::from("기간이나 시간의 물결표(~)는 앞뒤를 띄우지 않고 붙여 씁니다: ‘4. 23.~6. 15.’, ‘09:00~13:30’."),
            Some(String::from("~")),
        );
    }
}

struct Group {
    open: usize,
    close: usize,
    children: usize,
    depth_below: usize,
}

fn parens(cx: &mut Ctx) {
    let t = cx.t;
    let mut space_fs: Vec<(usize, usize)> = Vec::new();
    let mut nested: Vec<(usize, usize)> = Vec::new();
    let mut josa: Vec<(usize, usize, String, String)> = Vec::new();
    for line in cx.lines.clone() {
        let s = line.text(t);
        let base = line.start;
        let mut stack: Vec<Group> = Vec::new();
        let mut done: Vec<Group> = Vec::new();
        for (k, c) in s.char_indices() {
            let i = base + k;
            match c {
                '(' => {
                    // space before a bracket that follows a word
                    let l = back_hspace(t, i);
                    if l < i && l > line.start {
                        let pc = prev_char(t, l).unwrap_or(' ');
                        let inner_first = next_char(t, i + 1);
                        let marker_like = parse_marker(t, i).is_some_and(|m| {
                            next_char(t, i + m.len).is_none_or(|n| is_hspace(n) || n == '\n')
                        });
                        let amount_paren = pc == '원' && inner_first == Some('금');
                        if (is_syllable(pc) || pc.is_ascii_alphabetic())
                            && !marker_like
                            && !amount_paren
                        {
                            space_fs.push((l, i));
                        }
                    }
                    if let Some(top) = stack.last_mut() {
                        top.children += 1;
                    }
                    stack.push(Group {
                        open: i,
                        close: 0,
                        children: 0,
                        depth_below: 0,
                    });
                }
                ')' => {
                    if let Some(mut g) = stack.pop() {
                        g.close = i;
                        let d = g.depth_below;
                        if let Some(top) = stack.last_mut() {
                            top.depth_below = top.depth_below.max(d + 1);
                        }
                        done.push(g);
                    }
                }
                _ => {}
            }
        }
        for g in &done {
            // outermost group holding exactly one level of brackets
            let is_outer = !done.iter().any(|o| o.open < g.open && o.close > g.close);
            if is_outer && g.children > 0 && g.depth_below == 1 {
                nested.push((g.open, g.close + 1));
            }
            // particle after the bracket
            let Some(x) = prev_char(t, g.open) else {
                continue;
            };
            if !is_syllable(x) {
                continue;
            }
            let after = g.close + 1;
            if let Some((js, je, found, want)) = josa_after(t, after, x) {
                if found != want {
                    josa.push((js, je, String::from(found), String::from(want)));
                }
            }
        }
    }
    for (s, e) in space_fs {
        cx.push(
            s..e,
            "paren-space",
            String::from(
                "낱말 다음의 괄호는 앞 낱말에 붙여 씁니다: ‘교육주체(학생, 학부모, 교직원)’.",
            ),
            Some(String::new()),
        );
    }
    for (s, e) in nested {
        let inner = &t[s + 1..e - 1];
        let fixed = format!("[{inner}]");
        cx.push(
            s..e,
            "paren-nested",
            String::from("괄호 안에 괄호가 있으면 바깥 괄호를 대괄호로 씁니다: ‘초ㆍ중등교육법[교육부(2016. 2. 3., 일부개정)]’."),
            Some(fixed),
        );
    }
    for (s, e, found, want) in josa {
        cx.push(
            s..e,
            "paren-josa",
            format!("괄호 속 말은 빼고 괄호 앞 낱말에 맞춰 조사를 씁니다: ‘{found}’ → ‘{want}’."),
            Some(want),
        );
    }
}

/// A particle right after a closing bracket; returns its span, the particle
/// and the form the word `x` before the bracket needs.
fn josa_after(t: &str, at: usize, x: char) -> Option<(usize, usize, &'static str, &'static str)> {
    let fin = jong(x);
    let rest = &t[at..];
    let pairs: [(&str, &str, &str); 5] = [
        ("으로", "로", "ro"),
        ("은", "는", "eun"),
        ("이", "가", "i"),
        ("을", "를", "eul"),
        ("과", "와", "gwa"),
    ];
    for (a, b, kind) in pairs {
        for cand in [a, b] {
            let cand_end = at + cand.len();
            if !rest.starts_with(cand) {
                continue;
            }
            if kind == "ro" && cand == "로" && rest.starts_with("으로") {
                continue;
            }
            let nx = next_char(t, cand_end);
            let boundary = match nx {
                None => true,
                Some(n) if !is_hangul(n) => true,
                Some(_) => {
                    kind == "ro"
                        && (t[cand_end..].starts_with('서')
                            || t[cand_end..].starts_with('써')
                            || t[cand_end..].starts_with("부터"))
                }
            };
            if !boundary {
                continue;
            }
            let want = if kind == "ro" {
                if fin == 0 || fin == 8 { b } else { a }
            } else if fin != 0 {
                a
            } else {
                b
            };
            return Some((at, cand_end, cand, want));
        }
    }
    None
}

/// `대상: 학생 등` → ‘등’ is for two or more listed words.
fn deung(cx: &mut Ctx) {
    let t = cx.t;
    let mut fs: Vec<(usize, usize)> = Vec::new();
    for (i, _) in t.match_indices(" 등") {
        let d = i + 1;
        let e = d + '등'.len_utf8();
        match next_char(t, e) {
            None => {}
            Some(n) if !is_hangul(n) => {}
            Some('을' | '이' | '의' | '에' | '으' | '과' | '은' | '도' | '만') => {}
            Some(_) => continue,
        }
        let w_end = i;
        let mut w_start = w_end;
        while let Some(c) = prev_char(t, w_start) {
            if is_hspace(c) || c == '\n' || c == ':' || c == '(' {
                break;
            }
            w_start -= c.len_utf8();
        }
        let word = &t[w_start..w_end];
        if word.is_empty() || !word.chars().next().is_some_and(is_syllable) {
            continue;
        }
        if word.contains([',', '·', 'ㆍ', '‧', '/', '・'])
            || word.ends_with(['와', '과', '및'])
            || word == "및"
        {
            continue;
        }
        let ls = cx.lines[crate::text::line_of(&cx.lines, w_start)].start;
        let pre = &t[ls..w_start];
        let pre_t = pre.trim_end_matches(|c: char| is_hspace(c));
        let boundary = pre_t.trim_start_matches(|c: char| is_hspace(c)).is_empty()
            || pre_t.ends_with(':')
            || pre_t.ends_with('(')
            || {
                let cs = pre.len() - pre.trim_start_matches(|c: char| is_hspace(c)).len();
                parse_marker(t, ls + cs).is_some_and(|m| ls + cs + m.len == ls + pre_t.len())
            };
        if boundary {
            fs.push((w_start, e));
        }
    }
    for (s, e) in fs {
        cx.push(
            s..e,
            "deung",
            String::from("‘등’은 두 개 이상 늘어놓은 뒤에만 씁니다: ‘학생, 학부모 등’. 하나뿐이면 ‘등’을 빼거나 더 적습니다."),
            None,
        );
    }
}
