//! The small rules, case by case.
use aidoc::form::{address_suffix, capped_levels, item_symbol, strip_number};
use aidoc::{Block, Inline, Input, file_stem, looks_like_html};

/// The first paragraph of a Markdown answer.
fn para(md: &str) -> Vec<Inline> {
    match aidoc::md::read(md).blocks.into_iter().next() {
        Some(Block::Paragraph(p)) => p,
        b => panic!("{b:?}"),
    }
}

#[test]
fn tildes() {
    // a single `~` is a Korean range; `~~` still strikes through
    let p = para("14:00~16:00, 1~3학년, 3월 2일~5일 ~~취소~~");
    assert_eq!(
        aidoc::model::plain(&p),
        "14:00~16:00, 1~3학년, 3월 2일~5일 취소"
    );
    assert!(
        p.iter()
            .any(|i| matches!(i, Inline::Text { text, style } if text == "취소" && style.strike))
    );
    assert!(
        !p.iter().any(
            |i| matches!(i, Inline::Text { text, style } if text.contains('~') && style.strike)
        )
    );
}

#[test]
fn bare_link_end() {
    // the particle after a bare address stays outside the link; Hangul in a path stays in
    let link = |md: &str| -> Vec<(String, Option<String>)> {
        para(md)
            .into_iter()
            .filter_map(|i| match i {
                Inline::Text { text, style } => Some((text, style.link)),
                _ => None,
            })
            .collect()
    };
    let l = link("기상청 누리집(www.weather.go.kr)에서 확인");
    assert!(
        l.iter()
            .any(|(t, u)| t == "www.weather.go.kr"
                && u.as_deref() == Some("http://www.weather.go.kr")),
        "{l:?}"
    );
    assert!(
        l.iter().any(|(t, u)| t.starts_with(")에서") && u.is_none()),
        "{l:?}"
    );
    let l = link("https://ko.wikipedia.org/wiki/대한민국 참고");
    assert!(
        l.iter()
            .any(|(t, u)| t == "https://ko.wikipedia.org/wiki/대한민국" && u.is_some()),
        "{l:?}"
    );
}

fn text(s: &str) -> Vec<Inline> {
    vec![Inline::text(s)]
}

#[test]
fn heading_numbers_dropped() {
    let cases = [
        ("1) 행사 개요", "행사 개요"),
        ("2. 세부 일정", "세부 일정"),
        ("가. 목적", "목적"),
        ("(1) 배경", "배경"),
        ("Ⅱ. 본론", "본론"),
        ("IV. 결론", "결론"),
        ("① 준비", "준비"),
        ("1.5배 확대", "1.5배 확대"),
        ("3.1절 행사", "3.1절 행사"),
        ("2026년 계획", "2026년 계획"),
        ("가나다 순서", "가나다 순서"),
        ("1.", "1."),
    ];
    for (i, o) in cases {
        let mut c = text(i);
        strip_number(&mut c);
        assert_eq!(aidoc::model::plain(&c), o, "{i:?}");
    }
}

#[test]
fn item_symbols() {
    let cases = [
        ("1. 관련", Some((0, 3))),
        ("12. 열둘", Some((0, 4))),
        ("가. 일시", Some((1, 5))),
        ("1) 준비", Some((2, 3))),
        ("가) 세부", Some((3, 5))),
        ("(1) 괄호", Some((4, 4))),
        ("(가) 괄호", Some((5, 6))),
        ("① 원", Some((6, 4))),
        ("㉮원", Some((7, 3))),
        ("1.5배", None),
        ("가.나", None),
        ("2026. 3. 2. 회의", None),
        ("거. 없는 차례", None),
    ];
    for (i, o) in cases {
        assert_eq!(item_symbol(i), o, "{i:?}");
    }
}

#[test]
fn heading_levels() {
    let hs = |ls: &[u8]| -> Vec<Block> { ls.iter().map(|&l| Block::heading(l, "h")).collect() };
    assert_eq!(capped_levels(&hs(&[3, 3, 3, 4, 2])).0, vec![1, 1, 1, 2, 1]);
    assert_eq!(
        capped_levels(&hs(&[1, 2, 3, 2, 3, 1])).0,
        vec![1, 2, 3, 2, 3, 1]
    );
    assert_eq!(capped_levels(&hs(&[2, 4, 6, 4, 3])).0, vec![1, 2, 3, 2, 2]);
    assert_eq!(capped_levels(&hs(&[1, 1])).0, vec![1, 1]);
    // headings that start at `##` are shifted, not fixed; skips are
    assert_eq!(capped_levels(&hs(&[2, 3, 4, 3, 2])).1, 0);
    assert_eq!(capped_levels(&hs(&[2, 4, 6, 4, 3])).1, 3);
}

#[test]
fn link_addresses() {
    assert_eq!(
        address_suffix("누리집", "https://a.kr", false).as_deref(),
        Some(" (https://a.kr)")
    );
    assert_eq!(
        address_suffix("누리집", "https://a.kr", true).as_deref(),
        Some("(https://a.kr)")
    );
    assert_eq!(address_suffix("www.a.kr", "http://www.a.kr", false), None);
    assert_eq!(address_suffix("https://a.kr/", "https://a.kr", false), None);
    assert_eq!(address_suffix("a@b.kr", "mailto:a@b.kr", false), None);
    assert_eq!(
        address_suffix("메일", "mailto:a@b.kr", false).as_deref(),
        Some(" (a@b.kr)")
    );
    assert_eq!(address_suffix("목차", "#part-1", false), None);
}

#[test]
fn input_kind_and_names() {
    assert!(looks_like_html("<meta charset='utf-8'><div>x</div>"));
    assert!(looks_like_html(
        "\u{feff}  <html><body><!--StartFragment--><p>x"
    ));
    assert!(looks_like_html("<p>문단</p>"));
    assert!(!looks_like_html("# 제목\n<p>html 블록</p>"));
    assert!(!looks_like_html("<https://autolink.kr> 로 시작"));
    assert!(!looks_like_html("<<< 화살표"));
    assert_eq!(file_stem("보고서: 1/2 \"초안\"?"), "보고서 12 초안");
    assert_eq!(file_stem("   "), "AI 답변");
    assert_eq!(file_stem("끝…"), "끝");
}

#[test]
fn titles() {
    let t = |md: &str| aidoc::read(md, Input::Markdown).title;
    assert_eq!(
        t("좋아요! 요청하신 **2026학년도 봄 체육대회 운영 계획**을 정리했어요.\n\n### 1) 개요\n"),
        "2026학년도 봄 체육대회 운영 계획"
    );
    // a bold word or sentence in the opening is not a name
    assert_eq!(t("**네**, 정리했어요.\n\n## 1. 일정\n"), "일정");
    assert_eq!(t("**아래 내용을 꼭 확인하세요.**\n\n## 준비물\n"), "준비물");
    // no headings: the first line
    assert_eq!(
        t("요청하신 **회의 결과 정리**입니다.\n\n- 가\n"),
        "요청하신 회의 결과 정리입니다."
    );
    assert_eq!(t("## 제목\n\n본문 **굵은 이름 여기**\n\n### 절\n"), "제목");
}
