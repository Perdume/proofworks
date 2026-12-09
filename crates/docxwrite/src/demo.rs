//! A sample document with every feature, for opening in Word by hand (the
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

fn link(s: &str, url: &str) -> Inline {
    st(s, |x| x.link = Some(String::from(url)))
}

fn item(inl: Vec<Inline>) -> ListItem {
    ListItem { checked: None, blocks: vec![Block::Paragraph(inl)] }
}

fn list(ordered: bool, start: u32, items: Vec<ListItem>) -> Block {
    Block::List(List { ordered, start, items })
}

/// Nine levels of nesting, alternating numbered and bulleted.
fn deep(level: u32) -> Block {
    let ordered = level % 2 == 1;
    let mut text = String::from("깊이 ");
    text.push(char::from_digit(level, 10).unwrap_or('?'));
    let mut it = ListItem { checked: None, blocks: vec![Block::para(&text)] };
    if level < 9 {
        it.blocks.push(deep(level + 1));
    }
    list(ordered, 1, vec![it, item(vec![t("같은 깊이 둘째 항목")])])
}

/// The sample: an AI answer about a school event, in the shape mdparse gives.
pub fn demo() -> Doc {
    Doc {
        title: String::from("docxwrite 견본 문서"),
        blocks: vec![
            Block::heading(1, "2027학년도 체육대회 운영 계획"),
            Block::Paragraph(vec![
                t("이 문서는 "),
                st("docxwrite", |s| s.code = true),
                t("로 만든 견본입니다. "),
                st("굵게", |s| s.bold = true),
                t(", "),
                st("기울임", |s| s.italic = true),
                t(", "),
                st("밑줄", |s| s.underline = true),
                t(", "),
                st("취소선", |s| s.strike = true),
                t(", "),
                st("굵은 기울임", |s| {
                    s.bold = true;
                    s.italic = true
                }),
                t(", 위첨자 m"),
                st("2", |s| s.superscript = true),
                t(", 아래첨자 H"),
                st("2", |s| s.subscript = true),
                t("O, 특수 문자 <&> \"따옴표\" 'ㅇ' 이모지 ✅🚀."),
            ]),
            Block::Paragraph(vec![
                t("공지 원문은 "),
                link("교육청 누리집", "https://www.example.go.kr/notice?id=1&page=2#top"),
                t("에 있고, 문의는 "),
                link("메일", "mailto:office@example.go.kr"),
                t("로 합니다. 주소가 곧 글자인 링크: "),
                link("https://example.com/a b", "https://example.com/a b"),
                t(", 문서 안 링크: "),
                link("일정표로", "#schedule"),
                t("."),
                Inline::Break,
                t("(줄 바꿈 뒤 둘째 줄)\t탭 뒤 글자"),
            ]),
            Block::heading(2, "개요"),
            list(
                true,
                1,
                vec![
                    item(vec![t("일시: 2027. 5. 14.(금) 09:00~15:00")]),
                    item(vec![t("장소: 본교 운동장(우천 시 체육관)")]),
                    ListItem {
                        checked: None,
                        blocks: vec![
                            Block::para("대상: 전교생 및 교직원"),
                            list(
                                true,
                                1,
                                vec![
                                    item(vec![t("학생 612명")]),
                                    ListItem {
                                        checked: None,
                                        blocks: vec![
                                            Block::para("교직원 48명"),
                                            list(true, 1, vec![item(vec![t("교사 40명")]), item(vec![t("직원 8명")])]),
                                        ],
                                    },
                                ],
                            ),
                            Block::para("항목 안의 둘째 문단은 번호 없이 글자 위치에 맞춥니다."),
                        ],
                    },
                ],
            ),
            Block::heading(2, "준비물"),
            list(
                false,
                1,
                vec![
                    item(vec![t("물병과 모자")]),
                    ListItem {
                        checked: None,
                        blocks: vec![
                            Block::para("반별 응원 도구"),
                            list(false, 1, vec![item(vec![t("현수막")]), item(vec![t("막대 풍선")])]),
                        ],
                    },
                ],
            ),
            Block::heading(3, "할 일"),
            list(
                false,
                1,
                vec![
                    ListItem { checked: Some(true), blocks: vec![Block::para("운동장 사용 신청")] },
                    ListItem { checked: Some(false), blocks: vec![Block::para("구급약 점검")] },
                ],
            ),
            Block::heading(3, "번호가 3부터 시작하는 목록"),
            list(true, 3, vec![item(vec![t("셋째")]), item(vec![t("넷째")])]),
            Block::heading(4, "아홉 단계 중첩"),
            deep(1),
            Block::Heading { level: 2, content: vec![t("일정표 "), st("(안)", |s| s.italic = true)] },
            Block::Table(Table {
                align: vec![Align::Center, Align::Left, Align::Right, Align::None],
                header: Some(vec![vec![t("시간")], vec![t("종목")], vec![t("참가 인원")], vec![t("비고")]]),
                rows: vec![
                    vec![vec![t("09:00")], vec![t("개회식")], vec![t("660명")], vec![t("전체")]],
                    vec![
                        vec![t("10:00")],
                        vec![st("100m 달리기", |s| s.bold = true)],
                        vec![t("120명")],
                        vec![t("학년별"), Inline::Break, t("예선·결선")],
                    ],
                    vec![vec![t("12:00")], vec![t("점심")]],
                ],
                ..Table::default()
            }),
            Block::Table(Table {
                align: vec![],
                header: None,
                rows: vec![vec![vec![t("머리글 없는 표")], vec![link("링크 칸", "https://example.com/표")]]],
                ..Table::default()
            }),
            Block::heading(2, "유의 사항"),
            Block::Quote(vec![
                Block::para("안전이 최우선입니다. 몸이 불편한 학생은 담임 선생님께 미리 알립니다."),
                Block::Quote(vec![Block::para("인용 안의 인용")]),
                list(true, 1, vec![item(vec![t("인용 안 목록")])]),
            ]),
            Block::Code {
                lang: String::from("python"),
                text: String::from(
                    "def 점수(기록):\n\treturn sum(기록) / len(기록)  # 평균 <&>\n\nprint(점수([1, 2]))\n",
                ),
            },
            Block::Rule,
            Block::heading(5, "다섯째 수준 제목"),
            Block::heading(6, "여섯째 수준 제목"),
            Block::PageBreak,
            Block::heading(1, "붙임"),
            Block::para("새 쪽에서 시작합니다."),
            Block::PageBreak,
            Block::Table(Table {
                align: vec![Align::Right],
                header: Some(vec![vec![t("쪽 나눔 뒤 표")]]),
                rows: vec![vec![vec![t("1")]]],
                ..Table::default()
            }),
        ],
    }
}
