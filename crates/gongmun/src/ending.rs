//! `붙임`과 `끝.` 표시 (시행규칙 제4조제4항·제5항, 2025 편람 59~62쪽).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Ctx;
use crate::items::{line_marker, marker_text};
use crate::text::{is_hangul, is_hspace, next_char, prev_char, skip_hspace};

/// Lines `first..=last` hold the 붙임 list.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AttachBlock {
    pub first: usize,
    pub last: usize,
}

fn attach_word(s: &str) -> Option<&'static str> {
    if s.starts_with("붙임") {
        Some("붙임")
    } else if s.starts_with("첨부") {
        Some("첨부")
    } else {
        None
    }
}

/// Finds the 붙임 lists: a line starting with `붙임` (or `첨부`) followed by an
/// attachment, and the indented lines right below it.
pub(crate) fn attach_blocks(cx: &Ctx) -> Vec<AttachBlock> {
    let t = cx.t;
    let mut v = Vec::new();
    let mut li = 0;
    while li < cx.lines.len() {
        let line = cx.lines[li];
        let cs = line.content_start(t);
        let rest = &t[cs..line.end];
        let Some(w) = attach_word(rest) else {
            li += 1;
            continue;
        };
        let after = cs + w.len();
        // `붙임` must be followed by a separator, not more of a word (`첨부하여`)
        let nc = next_char(&t[..line.end], after);
        let sep_ok = match nc {
            None => false,
            Some(c) => is_hspace(c) || c == ':' || c == '：' || c.is_ascii_digit(),
        };
        if !sep_ok {
            li += 1;
            continue;
        }
        let mut last = li;
        while last + 1 < cx.lines.len() {
            let nl = cx.lines[last + 1];
            if nl.is_blank(t) || nl.content_start(t) == nl.start {
                break;
            }
            last += 1;
        }
        v.push(AttachBlock { first: li, last });
        li = last + 1;
    }
    v
}

struct EndMark {
    line: usize,
    ws_start: usize,
    mark_start: usize,
    mark_end: usize,
    period: bool,
}

fn end_mark(cx: &Ctx, li: usize) -> Option<EndMark> {
    let t = cx.t;
    let line = cx.lines[li];
    let ce = line.content_end(t);
    let s = &t[line.start..ce];
    let (mark_start, period) = if s.ends_with("끝.") {
        (ce - "끝.".len(), true)
    } else if s.ends_with('끝') {
        (ce - '끝'.len_utf8(), false)
    } else {
        return None;
    };
    let mut ws_start = mark_start;
    while let Some(c) = prev_char(t, ws_start) {
        if ws_start <= line.start || !is_hspace(c) {
            break;
        }
        ws_start -= c.len_utf8();
    }
    let prev = if ws_start > line.start {
        prev_char(t, ws_start)
    } else {
        None
    };
    let ws = &t[ws_start..mark_start];
    match prev {
        None => {}
        // `…1부  끝.`: after a word only a clearly spaced `끝.` is the mark
        Some(c) if is_hangul(c) && !(period && (ws == "  " || ws == "\u{3000}")) => return None,
        Some(c) if !period && c != '.' => return None,
        Some(_) => {}
    }
    Some(EndMark {
        line: li,
        ws_start,
        mark_start,
        mark_end: ce,
        period,
    })
}

pub(crate) fn scan(cx: &mut Ctx, blocks: &[AttachBlock]) {
    attach(cx, blocks);
    end(cx, blocks);
}

fn end(cx: &mut Ctx, blocks: &[AttachBlock]) {
    let t = cx.t;
    let marks: Vec<EndMark> = (0..cx.lines.len())
        .filter_map(|li| end_mark(cx, li))
        .collect();
    let last_line = (0..cx.lines.len())
        .rev()
        .find(|&li| !cx.lines[li].is_blank(t));
    let Some(last_line) = last_line else { return };
    // format of each mark
    for m in &marks {
        let ws = &t[m.ws_start..m.mark_start];
        let alone = m.ws_start == cx.lines[m.line].start;
        let ws_ok = ws == "  " || ws == "\u{3000}";
        if !ws_ok || !m.period {
            let msg = if alone {
                "본문이 오른쪽 끝에서 끝나거나 표로 끝나면 다음 줄 왼쪽에서 한 글자(2타) 띄우고 ‘끝.’을 씁니다."
            } else {
                "본문(또는 붙임)의 마지막 글자에서 한 글자(2타) 띄우고 ‘끝.’을 씁니다: ‘…주시기 바랍니다.  끝.’"
            };
            cx.push(
                m.ws_start..m.mark_end,
                "end",
                String::from(msg),
                Some(String::from("  끝.")),
            );
        }
    }
    let attach_after = |li: usize| blocks.iter().find(|b| b.first > li);
    let tail_text = cx.lines[last_line].text(t).trim();
    let table_end = tail_text == "이하 빈칸";
    match marks.len() {
        0 => {
            if cx.opts.require_end && !table_end {
                let at = cx.lines[last_line].content_end(t);
                cx.push(
                    at..at,
                    "end-missing",
                    String::from("문서 끝에는 한 글자(2타) 띄우고 ‘끝.’을 표시합니다(표가 중간에서 끝나면 ‘이하 빈칸’)."),
                    Some(String::from("  끝.")),
                );
            }
        }
        _ => {
            let keep = marks.len() - 1;
            for (k, m) in marks.iter().enumerate() {
                if k == keep {
                    // a 붙임 list after the only mark: the mark goes after 붙임
                    if let Some(b) = attach_after(m.line) {
                        let at = cx.lines[b.last].content_end(t);
                        let ends_with_mark = end_mark(cx, b.last).is_some();
                        if !ends_with_mark {
                            let remove_end = if m.ws_start == cx.lines[m.line].start {
                                // a line holding only the mark: drop the line break before it too
                                m.mark_end
                            } else {
                                m.mark_end
                            };
                            cx.push(
                                m.ws_start..remove_end,
                                "end-extra",
                                String::from("붙임이 있으면 ‘끝.’은 본문이 아니라 붙임 표시문 다음에 씁니다."),
                                Some(String::new()),
                            );
                            cx.push(
                                at..at,
                                "end-extra",
                                String::from(
                                    "붙임 표시문 다음에 한 글자(2타) 띄우고 ‘끝.’을 씁니다.",
                                ),
                                Some(String::from("  끝.")),
                            );
                        }
                    }
                    continue;
                }
                cx.push(
                    m.ws_start..m.mark_end,
                    "end-extra",
                    String::from("‘끝.’은 문서 마지막(붙임이 있으면 붙임 다음)에 한 번만 씁니다."),
                    Some(String::new()),
                );
            }
        }
    }
}

fn attach(cx: &mut Ctx, blocks: &[AttachBlock]) {
    let t = cx.t;
    let mut fs: Vec<(usize, usize, &'static str, String, Option<String>)> = Vec::new();
    for b in blocks {
        let line = cx.lines[b.first];
        let cs = line.content_start(t);
        if cs > line.start {
            fs.push((
                line.start,
                cs,
                "attach",
                String::from("‘붙임’ 앞은 띄우지 않고 왼쪽 기본선에서 씁니다."),
                Some(String::new()),
            ));
        }
        let w = attach_word(&t[cs..line.end]).unwrap_or("붙임");
        if w == "첨부" {
            fs.push((
                cs,
                cs + w.len(),
                "attach",
                String::from("첨부물은 ‘붙임’으로 표시합니다."),
                Some(String::from("붙임")),
            ));
        }
        // separator after 붙임: exactly two spaces (or one ideographic space)
        let after = cs + w.len();
        let mut k = after;
        while let Some(c) = next_char(&t[..line.end], k) {
            if is_hspace(c) || c == ':' || c == '：' {
                k += c.len_utf8();
            } else {
                break;
            }
        }
        let sep = &t[after..k];
        if k < line.end && sep != "  " && sep != "\u{3000}" {
            fs.push((
                after,
                k,
                "attach",
                String::from("‘붙임’ 다음은 한 글자(2타) 띄우고 첨부물 이름과 수량을 씁니다: ‘붙임  계획서 1부.’"),
                Some(String::from("  ")),
            ));
        }
        // numbering: one attachment has no number; several are numbered
        let first_content = k;
        let count = b.last - b.first + 1;
        let numbered: Vec<Option<(usize, crate::items::Marker)>> = (b.first..=b.last)
            .map(|li| {
                if li == b.first {
                    crate::items::parse_marker(&t[..cx.lines[li].end], first_content)
                        .filter(|m| m.level == 1)
                        .map(|m| (first_content, m))
                } else {
                    line_marker(cx, li).filter(|(_, m)| m.level == 1)
                }
            })
            .collect();
        if count == 1 {
            if let Some((s, m)) = numbered[0] {
                let e = skip_hspace(&t[..line.end], s + m.len);
                fs.push((
                    s,
                    e,
                    "attach-number",
                    String::from("붙임이 하나이면 번호를 붙이지 않습니다."),
                    Some(String::new()),
                ));
            }
        } else if numbered.iter().all(Option::is_none) {
            for (k2, li) in (b.first..=b.last).enumerate() {
                let at = if li == b.first {
                    first_content
                } else {
                    cx.lines[li].content_start(t)
                };
                fs.push((
                    at,
                    at,
                    "attach-number",
                    String::from("붙임이 둘 이상이면 1., 2. … 번호를 붙입니다."),
                    Some(format!("{}. ", k2 + 1)),
                ));
            }
        } else {
            for (k2, item) in numbered.iter().enumerate() {
                if let Some((s, m)) = item {
                    if m.index != k2 {
                        if let Some(x) = marker_text(1, k2) {
                            fs.push((
                                *s,
                                s + m.len,
                                "attach-number",
                                format!("붙임 번호는 차례대로 매깁니다: ‘{x}’."),
                                Some(x),
                            ));
                        }
                    }
                }
            }
        }
        // each attachment ends with its count and a period: `1부.`
        for li in b.first..=b.last {
            let l = cx.lines[li];
            let mut ce = l.content_end(t);
            if let Some(m) = end_mark(cx, li) {
                ce = crate::text::back_hspace(t, m.ws_start);
            }
            let s = &t[l.start..ce];
            if s.ends_with('부')
                && prev_char(s, s.len() - '부'.len_utf8()).is_some_and(|c| c.is_ascii_digit())
            {
                fs.push((
                    ce,
                    ce,
                    "attach",
                    String::from("첨부물 수량 뒤에는 마침표를 찍습니다: ‘1부.’"),
                    Some(String::from(".")),
                ));
            }
        }
    }
    for (s, e, id, msg, fix) in fs {
        cx.push(s..e, id, msg, fix);
    }
}
