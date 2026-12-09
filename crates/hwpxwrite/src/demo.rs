//! A sample document with every feature, for opening in Hangul by hand (the
//! README checklist) and as a fixed test fixture.

use crate::model::{Align, Block, Doc, Inline, List, ListItem, Style, Table};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

fn t(s: &str) -> Inline {
    Inline::text(s)
}

fn st(s: &str, f: impl FnOnce(&mut Style)) -> Inline {
    let mut style = Style::default();
    f(&mut style);
    Inline::styled(s, style)
}

fn item(inl: Vec<Inline>) -> ListItem {
    ListItem { checked: None, blocks: vec![Block::Paragraph(inl)] }
}

/// The sample: an AI answer about a school event, in the shape mdparse gives.
pub fn demo() -> Doc {
    Doc {
        title: String::from("hwpxwrite 견본 문서"),
        blocks: vec![
            Block::heading(1, "2027학년도 체육대회 운영 계획"),
            Block::Paragraph(vec![
                t("이 문서는 "),
                st("hwpxwrite", |s| s.code = true),
                t("로 만든 견본입니다. "),
                st("굵게", |s| s.bold = true),
                t(", "),
                st("기울임", |s| s.italic = true),
                t(", "),
                st("밑줄", |s| s.underline = true),
                t(", "),
                st("취소선", |s| s.strike = true),
                t(", 위첨자 m"),
                st("2", |s| s.superscript = true),
                t(", 아래첨자 H"),
                st("2", |s| s.subscript = true),
                t("O, 특수 문자 <&> \"따옴표\" 'ㅇ' 이모지 ✅🚀."),
            ]),
            Block::Paragraph(vec![
                t("공지 원문은 "),
                st("교육청 누리집", |s| {
                    s.link = Some(String::from("https://www.example.go.kr/notice?id=1&page=2#top"))
                }),
                t("에 있고, 문의는 "),
                st("메일", |s| s.link = Some(String::from("mailto:office@example.go.kr"))),
                t("로 합니다."),
                Inline::Break,
                t("(줄 바꿈 뒤 둘째 줄)\t탭 뒤 글자"),
            ]),
            Block::heading(2, "1. 개요"),
            Block::List(List {
                ordered: true,
                start: 1,
                items: vec![
                    item(vec![t("일시: 2027. 5. 14.(금) 09:00~15:00")]),
                    item(vec![t("장소: 본교 운동장(우천 시 체육관)")]),
                    ListItem {
                        checked: None,
                        blocks: vec![
                            Block::para("대상: 전교생 및 교직원"),
                            Block::List(List {
                                ordered: true,
                                start: 1,
                                items: vec![
                                    item(vec![t("학생 612명")]),
                                    ListItem {
                                        checked: None,
                                        blocks: vec![
                                            Block::para("교직원 48명"),
                                            Block::List(List {
                                                ordered: true,
                                                start: 1,
                                                items: vec![item(vec![t("교사 40명")]), item(vec![t("직원 8명")])],
                                            }),
                                        ],
                                    },
                                ],
                            }),
                            Block::para("(항목 안의 둘째 문단: 번호 없이 들여 씀)"),
                        ],
                    },
                ],
            }),
            Block::heading(2, "2. 준비물"),
            Block::List(List {
                ordered: false,
                start: 1,
                items: vec![
                    item(vec![t("모자와 물")]),
                    ListItem {
                        checked: None,
                        blocks: vec![
                            Block::para("반별 응원 도구"),
                            Block::List(List {
                                ordered: false,
                                start: 1,
                                items: vec![item(vec![t("깃발")]), item(vec![t("북")])],
                            }),
                        ],
                    },
                ],
            }),
            Block::List(List {
                ordered: false,
                start: 1,
                items: vec![
                    ListItem { checked: Some(true), blocks: vec![Block::para("운동장 사용 신청 (완료)")] },
                    ListItem { checked: Some(false), blocks: vec![Block::para("구급차 대기 요청")] },
                ],
            }),
            Block::heading(3, "종목별 일정"),
            Block::Table(Table {
                align: vec![Align::Left, Align::Center, Align::Right],
                header: Some(vec![vec![t("종목")], vec![t("시간")], vec![t("참가 인원")]]),
                rows: vec![
                    vec![vec![t("100m 달리기")], vec![t("09:30")], vec![t("120명")]],
                    vec![vec![st("줄다리기", |s| s.bold = true)], vec![t("11:00")], vec![t("학급별 30명")]],
                    vec![vec![t("이어달리기"), Inline::Break, t("(학년 대항)")], vec![t("14:00")], vec![t("24명")]],
                ],
                ..Table::default()
            }),
            Block::Quote(vec![
                Block::para("안전이 최우선입니다. 몸이 불편한 학생은 담임 선생님께 미리 알려 주세요."),
                Block::Quote(vec![Block::para("인용 안의 인용")]),
            ]),
            Block::heading(3, "점수 계산 (코드 블록)"),
            Block::Code {
                lang: String::from("python"),
                text: String::from(
                    "def total(scores):\n\t# 반별 합계 <점수 & 순위>\n\treturn sum(s for s in scores if s > 0)\n\nprint(total([3, 5, -1]))\n",
                ),
            },
            Block::Rule,
            Block::Paragraph(vec![t("가로줄 다음 문단. 다음 쪽에 붙임이 이어집니다.")]),
            Block::PageBreak,
            Block::heading(1, "붙임"),
            Block::List(List {
                ordered: true,
                start: 3,
                items: vec![item(vec![t("3부터 시작하는 번호 목록")]), item(vec![t("넷째")])],
            }),
            Block::Paragraph(vec![t("끝.")]),
        ],
    }
}
