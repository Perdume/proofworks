//! Stand-in for the `neiscount` engine (brief R2-07) until it is merged.
//!
//! Same shape as the R2-07 API contract, so swapping it for the real crate is a
//! change of `use` paths in [`crate::engine`]:
//!
//! - [`count`] → [`Count`] `{ bytes, chars, lines }` under [`ByteRules`];
//! - [`trim_to`]: where to cut a text to fit a byte limit, at a sentence end
//!   when there is one;
//! - [`check`] → [`Finding`] `{ span, rule_id, category, message, source }`
//!   under a [`RuleSet`] of one school year and school level.
//!
//! What it knows comes from the 교육부 「학교생활기록부 기재요령」 (the page is
//! in each [`Area::source`] and [`Category::source`]):
//!
//! - 2024학년도 고등학교판 p.199 (영역별 입력 가능 최대 글자수): "한글 1자는
//!   3Byte, 영문·숫자 1자는 1Byte, 엔터(Enter)는 1Byte". The 2025 중학교판
//!   p.202 says the same, and so does a 2026-07 answer of the 학교생활기록부
//!   종합지원포털 Q&A. Other characters count as their UTF-8 length here
//!   (3 for most symbols, 4 for emoji) until R2-07 measures NEIS itself.
//! - The 기재 금지 사항 lists: 2024 고등학교판 pp.19–20, 2025 중학교판 pp.27–28.
//!
//! Deliberately small: keyword and pattern rules with a few exceptions, enough
//! for the fixtures and ordinary sentences. The real engine adds the yearly
//! data files, the university dictionary, ≥ 20 positive and negative examples
//! per category with recall and false-positive gates, and fuzzing.

use std::ops::Range;

// ------------------------------------------------------------------ bytes

/// How NEIS counts bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ByteRules {
    /// Bytes per line break (a CRLF pair is one line break): 1 per the
    /// 기재요령, 2 in some byte counters.
    pub newline: usize,
}

impl Default for ByteRules {
    fn default() -> Self {
        ByteRules { newline: 1 }
    }
}

/// Where the byte rule comes from.
pub const BYTE_RULE_SOURCE: &str = "2024 기재요령(고) p.199";

/// A text's size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Count {
    /// NEIS bytes.
    pub bytes: usize,
    /// Characters (a CRLF pair is one).
    pub chars: usize,
    /// Lines (0 for an empty text).
    pub lines: usize,
}

/// Bytes of one character other than a line break.
fn char_bytes(c: char) -> usize {
    c.len_utf8()
}

/// Walk the characters with their NEIS bytes: `(byte offset, char, bytes)`.
/// A CR before LF counts 0 (the pair is one line break), a lone CR is a break.
fn walk<'a>(text: &'a str, rules: &'a ByteRules) -> impl Iterator<Item = (usize, char, usize)> + 'a {
    let b = text.as_bytes();
    text.char_indices().map(move |(i, c)| {
        let n = match c {
            '\r' if b.get(i + 1) == Some(&b'\n') => 0,
            '\r' | '\n' => rules.newline,
            c => char_bytes(c),
        };
        (i, c, n)
    })
}

/// Count a text.
pub fn count(text: &str, rules: &ByteRules) -> Count {
    let mut c = Count::default();
    let b = text.as_bytes();
    for (i, ch, n) in walk(text, rules) {
        c.bytes += n;
        if ch == '\r' && b.get(i + 1) == Some(&b'\n') {
            continue;
        }
        c.chars += 1;
        if ch == '\n' || ch == '\r' {
            c.lines += 1;
        }
    }
    if !text.is_empty() {
        c.lines += 1;
    }
    c
}

/// Where to cut a text so that it fits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trim {
    /// Byte offset in the text: keep `text[..cut]`. The text's length when it
    /// already fits.
    pub cut: usize,
    /// The cut is at a sentence end (or the text fits).
    pub sentence: bool,
}

fn sentence_end(c: char) -> bool {
    matches!(c, '.' | '!' | '?' | '。' | '…')
}

/// Where to cut `text` to fit `limit` NEIS bytes: after the last sentence
/// that fits, else at the last space that fits, else at the last character.
pub fn trim_to(text: &str, limit: usize, rules: &ByteRules) -> Trim {
    let mut used = 0;
    let mut hard = text.len();
    for (i, _, n) in walk(text, rules) {
        if used + n > limit {
            hard = i;
            break;
        }
        used += n;
    }
    if hard == text.len() {
        return Trim { cut: text.len(), sentence: true };
    }
    let head = &text[..hard];
    // a sentence end followed by a space or a line break (or the cut itself)
    let mut best_sentence = None;
    let mut best_space = None;
    let mut prev: Option<(usize, char)> = None;
    for (i, c) in head.char_indices() {
        if let Some((pi, pc)) = prev {
            if sentence_end(pc) && c.is_whitespace() {
                best_sentence = Some(pi + pc.len_utf8());
            }
        }
        if c.is_whitespace() {
            best_space = Some(i);
        }
        prev = Some((i, c));
    }
    if let Some((pi, pc)) = prev {
        let next = text[hard..].chars().next();
        if sentence_end(pc) && next.is_none_or(char::is_whitespace) {
            best_sentence = Some(pi + pc.len_utf8());
        }
    }
    match (best_sentence, best_space) {
        (Some(c), _) if c > 0 => Trim { cut: c, sentence: true },
        (_, Some(s)) if s > 0 => Trim { cut: head[..s].trim_end().len().max(1).min(s), sentence: false },
        _ => Trim { cut: hard, sentence: false },
    }
}

// ------------------------------------------------------------------ rule sets

/// School level.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    /// 초등학교.
    Elementary,
    /// 중학교.
    Middle,
    /// 고등학교.
    High,
}

impl Level {
    /// `elementary`, `middle`, `high`.
    pub fn id(self) -> &'static str {
        match self {
            Level::Elementary => "elementary",
            Level::Middle => "middle",
            Level::High => "high",
        }
    }
    /// Parse [`Level::id`] (or the Korean name).
    pub fn from_id(s: &str) -> Option<Level> {
        match s {
            "elementary" | "초등학교" | "초" => Some(Level::Elementary),
            "middle" | "중학교" | "중" => Some(Level::Middle),
            "high" | "고등학교" | "고" => Some(Level::High),
            _ => None,
        }
    }
    /// 초등학교, 중학교, 고등학교.
    pub fn name(self) -> &'static str {
        match self {
            Level::Elementary => "초등학교",
            Level::Middle => "중학교",
            Level::High => "고등학교",
        }
    }
}

/// An area of the record with its length limit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Area {
    /// Stable id: `subject`, `behavior`, `autonomy`, ….
    pub id: &'static str,
    /// Name in the 기재요령.
    pub name: &'static str,
    /// Short name teachers use (세특, 행특, …).
    pub short: &'static str,
    /// Limit in Hangul characters (한글 기준).
    pub chars: usize,
    /// Where the limit is written.
    pub source: &'static str,
}

impl Area {
    /// Limit in NEIS bytes (3 per Hangul character).
    pub fn bytes(&self) -> usize {
        self.chars * 3
    }
}

/// What a finding is about (2024 고등학교판 p.19–20 가~하 and item 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Category {
    /// 공인어학시험 참여·성적.
    LanguageTest,
    /// 교외대회, 교외상(표창장·감사장·공로상).
    OutsideAward,
    /// 교내·외 인증시험.
    CertTest,
    /// 모의고사·전국연합학력평가 성적.
    MockExam,
    /// 논문 투고·학회 발표.
    Paper,
    /// 도서 출간.
    Book,
    /// 지식재산권 출원·등록.
    Patent,
    /// 해외 활동(어학연수·해외 봉사).
    Overseas,
    /// 부모·친인척의 사회경제적 지위 암시.
    ParentStatus,
    /// 장학생·장학금.
    Scholarship,
    /// 특정 대학명·기관명·상호명·강사명.
    ProperName,
    /// 재학 학교를 알 수 있는 내용.
    SchoolName,
    /// 교내대회 참여·수상 (수상경력 외 항목).
    SchoolContest,
    /// 자격증 명칭·취득 (자격증 항목 외).
    Certificate,
}

impl Category {
    /// Every category, in the 기재요령's order.
    pub const ALL: [Category; 14] = [
        Category::LanguageTest,
        Category::OutsideAward,
        Category::CertTest,
        Category::MockExam,
        Category::Paper,
        Category::Book,
        Category::Patent,
        Category::Overseas,
        Category::ParentStatus,
        Category::Scholarship,
        Category::ProperName,
        Category::SchoolName,
        Category::SchoolContest,
        Category::Certificate,
    ];
    /// Stable id.
    pub fn id(self) -> &'static str {
        match self {
            Category::LanguageTest => "language-test",
            Category::OutsideAward => "outside-award",
            Category::CertTest => "cert-test",
            Category::MockExam => "mock-exam",
            Category::Paper => "paper",
            Category::Book => "book",
            Category::Patent => "patent",
            Category::Overseas => "overseas",
            Category::ParentStatus => "parent-status",
            Category::Scholarship => "scholarship",
            Category::ProperName => "proper-name",
            Category::SchoolName => "school-name",
            Category::SchoolContest => "school-contest",
            Category::Certificate => "certificate",
        }
    }
    /// Name shown to teachers.
    pub fn name(self) -> &'static str {
        match self {
            Category::LanguageTest => "공인어학시험",
            Category::OutsideAward => "교외대회·교외상",
            Category::CertTest => "인증시험",
            Category::MockExam => "모의고사·학력평가 성적",
            Category::Paper => "논문·학회 발표",
            Category::Book => "도서 출간",
            Category::Patent => "지식재산권(특허 등)",
            Category::Overseas => "해외 활동",
            Category::ParentStatus => "부모·친인척의 사회경제적 지위",
            Category::Scholarship => "장학생·장학금",
            Category::ProperName => "대학명·기관명·상호명",
            Category::SchoolName => "학교를 알 수 있는 내용",
            Category::SchoolContest => "교내대회 참여·수상",
            Category::Certificate => "자격증",
        }
    }
    /// What the 기재요령 says, in one sentence.
    pub fn rule(self) -> &'static str {
        match self {
            Category::LanguageTest => "공인어학시험 참여 사실과 성적·수상 실적은 어떤 항목에도 쓸 수 없어요.",
            Category::OutsideAward => "교외대회 참여·수상 실적과 교외상(표창장·감사장·공로상)은 쓸 수 없어요.",
            Category::CertTest => "교내·외 인증시험 참여 사실과 성적은 쓸 수 없어요.",
            Category::MockExam => "모의고사·전국연합학력평가 성적(원점수·등급·백분위 등)은 쓸 수 없어요.",
            Category::Paper => "논문 투고·등재, 학회 발표 사실은 쓸 수 없어요.",
            Category::Book => "도서 출간 사실은 쓸 수 없어요.",
            Category::Patent => "특허·실용신안·상표·디자인 출원이나 등록 사실은 쓸 수 없어요.",
            Category::Overseas => "어학연수·해외 봉사 등 해외 활동 실적은 쓸 수 없어요.",
            Category::ParentStatus => "부모(친인척 포함)의 직업·직장·직위를 짐작하게 하는 내용은 쓸 수 없어요.",
            Category::Scholarship => "장학생·장학금 관련 내용은 쓸 수 없어요.",
            Category::ProperName => "특정 대학명·기관명·상호명·강사명은 쓸 수 없어요(교육관련기관은 예외).",
            Category::SchoolName => "학교명·재단명·축제명 등 학교를 알 수 있는 내용은 쓸 수 없어요.",
            Category::SchoolContest => "교내대회 참여 사실과 성적·수상 실적은 '수상경력' 항목에만 써요.",
            Category::Certificate => "자격증 명칭과 취득 사실은 '자격증 및 인증 취득상황' 항목에만 써요.",
        }
    }
    /// Parse [`Category::id`].
    pub fn from_id(s: &str) -> Option<Category> {
        Category::ALL.into_iter().find(|c| c.id() == s)
    }
}

/// A rule set: one school year and level of the 기재요령.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuleSet {
    /// School year (학년도).
    pub year: u16,
    /// School level.
    pub level: Level,
    /// The document, e.g. `2024학년도 학교생활기록부 기재요령(고등학교)`.
    pub title: &'static str,
    /// Areas with their limits.
    pub areas: Vec<Area>,
    /// Categories that apply, with the page they are on.
    pub categories: Vec<(Category, &'static str)>,
    /// Categories allowed in some areas: (category, area ids).
    pub allowed_in: Vec<(Category, &'static [&'static str])>,
}

impl RuleSet {
    /// The area with this id.
    pub fn area(&self, id: &str) -> Option<&Area> {
        self.areas.iter().find(|a| a.id == id)
    }
    /// Where a category is written, if it applies.
    pub fn source(&self, c: Category) -> Option<&'static str> {
        self.categories.iter().find(|(k, _)| *k == c).map(|(_, s)| *s)
    }
    /// Whether a category may be written in an area.
    pub fn allowed(&self, c: Category, area: &str) -> bool {
        self.allowed_in.iter().any(|(k, areas)| *k == c && areas.contains(&area))
    }
}

/// (year, level) of every rule set, newest first.
pub fn rulesets() -> Vec<(u16, Level)> {
    vec![(2025, Level::Middle), (2024, Level::High)]
}

/// The rule set for a year and level.
pub fn ruleset(year: u16, level: Level) -> Option<RuleSet> {
    match (year, level) {
        (2024, Level::High) => Some(high_2024()),
        (2025, Level::Middle) => Some(middle_2025()),
        _ => None,
    }
}

fn area(id: &'static str, name: &'static str, short: &'static str, chars: usize, source: &'static str) -> Area {
    Area { id, name, short, chars, source }
}

fn high_2024() -> RuleSet {
    const S: &str = "2024 기재요령(고) p.199";
    let p19 = "2024 기재요령(고) p.19";
    let p20 = "2024 기재요령(고) p.20";
    RuleSet {
        year: 2024,
        level: Level::High,
        title: "2024학년도 학교생활기록부 기재요령(고등학교)",
        areas: vec![
            area("subject", "과목별 세부능력 및 특기사항", "세특", 500, S),
            area("individual", "개인별 세부능력 및 특기사항", "개인별 세특", 500, S),
            area("behavior", "행동특성 및 종합의견", "행특", 500, S),
            area("autonomy", "자율활동 특기사항", "자율", 500, S),
            area("club", "동아리활동 특기사항", "동아리", 500, S),
            area("career", "진로활동 특기사항", "진로", 700, S),
            area("volunteer", "봉사활동실적 활동내용", "봉사", 250, S),
            area("reading", "독서활동상황(공통)", "독서 공통", 500, S),
            area("reading-subject", "독서활동상황(과목별)", "독서 과목별", 250, S),
            area("attendance", "출결상황 특기사항", "출결", 500, S),
            area("award", "수상경력 수상명", "수상명", 100, S),
            area("certificate", "자격증 및 인증 취득상황 명칭 또는 종류", "자격증", 100, S),
        ],
        categories: vec![
            (Category::LanguageTest, p19),
            (Category::OutsideAward, p19),
            (Category::CertTest, p19),
            (Category::MockExam, p19),
            (Category::Paper, p19),
            (Category::Book, p19),
            (Category::Patent, p19),
            (Category::Overseas, p19),
            (Category::ParentStatus, p19),
            (Category::Scholarship, p19),
            (Category::ProperName, p20),
            (Category::SchoolName, p20),
            (Category::SchoolContest, p20),
            (Category::Certificate, p20),
        ],
        allowed_in: vec![
            (Category::SchoolContest, &["award"]),
            (Category::Certificate, &["certificate"]),
            (Category::SchoolName, &["award"]),
        ],
    }
}

fn middle_2025() -> RuleSet {
    const S: &str = "2025 기재요령(중) p.202";
    let p27 = "2025 기재요령(중) p.27";
    let p28 = "2025 기재요령(중) p.28";
    RuleSet {
        year: 2025,
        level: Level::Middle,
        title: "2025학년도 학교생활기록부 기재요령(중학교)",
        areas: vec![
            area("subject", "과목별 세부능력 및 특기사항", "세특", 500, S),
            area("individual", "개인별 세부능력 및 특기사항", "개인별 세특", 500, S),
            area("behavior", "행동특성 및 종합의견", "행특", 500, S),
            area("autonomy", "자율·자치활동 특기사항(2~3학년은 자율활동)", "자율", 500, S),
            area("club", "동아리활동 특기사항", "동아리", 500, S),
            area("career", "진로활동 특기사항", "진로", 700, S),
            area("volunteer", "봉사활동실적 활동내용", "봉사", 250, S),
            area("free-career", "자유학기 진로탐색활동 특기사항", "자유학기 진로탐색", 1000, S),
            area("free-topic", "자유학기 주제선택활동 특기사항", "자유학기 주제선택", 1000, S),
            area("free-arts", "자유학기 예술·체육활동 특기사항", "자유학기 예술·체육", 1000, S),
            area("free-club", "자유학기 동아리활동 특기사항", "자유학기 동아리", 1000, S),
            area("reading", "독서활동상황(공통)", "독서 공통", 500, S),
            area("reading-subject", "독서활동상황(과목별)", "독서 과목별", 250, S),
            area("attendance", "출결상황 특기사항", "출결", 500, S),
            area("award", "수상경력 수상명", "수상명", 100, S),
        ],
        categories: vec![
            (Category::LanguageTest, p27),
            (Category::OutsideAward, p27),
            (Category::SchoolContest, p27),
            (Category::CertTest, p27),
            (Category::Paper, p27),
            (Category::Book, p27),
            (Category::Patent, p27),
            (Category::Overseas, p27),
            (Category::ParentStatus, p27),
            (Category::Scholarship, p27),
            (Category::ProperName, p28),
            (Category::Certificate, p28),
        ],
        allowed_in: vec![(Category::SchoolContest, &["award"])],
    }
}

// ------------------------------------------------------------------ findings

/// A suspected violation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    /// Byte range in the text.
    pub span: Range<usize>,
    /// Which rule matched, e.g. `language-test/word`.
    pub rule_id: String,
    /// What it is about.
    pub category: Category,
    /// Why, for teachers.
    pub message: String,
    /// Where the 기재요령 says so, e.g. `2024 기재요령(고) p.19`.
    pub source: String,
}

/// A keyword rule: any of `terms`, with one of `near` in the same sentence
/// when `near` is not empty, unless the term sits inside one of `except`.
struct Words {
    id: &'static str,
    cat: Category,
    terms: &'static [&'static str],
    near: &'static [&'static str],
    except: &'static [&'static str],
}

const WORDS: &[Words] = &[
    Words {
        id: "language-test/name",
        cat: Category::LanguageTest,
        terms: &[
            "TOEIC", "TOEFL", "TEPS", "HSK", "JPT", "JLPT", "DELF", "DALF", "TestDaF", "DSH", "DSD", "TORFL", "DELE", "토익", "토플",
            "텝스", "한자능력검정", "한자능력시험", "실용한자", "한자급수", "상공회의소한자", "상무한검", "한자자격검정",
        ],
        near: &[],
        except: &[],
    },
    Words {
        id: "outside-award/contest",
        cat: Category::OutsideAward,
        terms: &["교외 대회", "교외대회", "전국 대회", "전국대회", "국제 대회", "국제대회", "올림피아드"],
        near: &[],
        except: &[],
    },
    Words { id: "outside-award/outside", cat: Category::OutsideAward, terms: &["교외"], near: &["수상", "입상", "상을", "시상"], except: &["교외대회", "교외 대회"] },
    Words {
        id: "outside-award/prize",
        cat: Category::OutsideAward,
        terms: &["표창장", "감사장", "공로상", "교육감상", "장관상", "총장상", "도지사상", "구청장상", "군수상", "국회의원상"],
        near: &[],
        except: &[],
    },
    Words {
        id: "cert-test/test",
        cat: Category::CertTest,
        terms: &["인증시험", "인증 시험", "검정시험", "능력검정시험", "급수시험", "급 취득", "급을 취득", "급수를 취득"],
        near: &[],
        except: &[],
    },
    Words {
        id: "mock-exam/score",
        cat: Category::MockExam,
        terms: &["모의고사", "모의평가", "전국연합학력평가", "학력평가", "전국연합", "백분위", "표준점수"],
        near: &[],
        except: &[],
    },
    Words {
        id: "paper/paper",
        cat: Category::Paper,
        terms: &["논문"],
        near: &["투고", "게재", "등재", "학회", "학술지", "수록", "실렸", "실림"],
        except: &[],
    },
    Words { id: "paper/society", cat: Category::Paper, terms: &["학회", "학술대회", "학술 대회", "학회지"], near: &["발표", "참가", "참석", "투고", "게재", "등재"], except: &[] },
    Words {
        id: "book/publish",
        cat: Category::Book,
        terms: &["출간하", "출간함", "출간했", "출간을", "책을 출판", "책을 펴냄", "책을 펴내", "도서를 출판", "저서", "공저", "ISBN"],
        near: &[],
        except: &[],
    },
    Words {
        id: "patent/ip",
        cat: Category::Patent,
        terms: &["특허", "실용신안", "상표", "디자인권", "지식재산권", "지적재산권"],
        near: &["출원", "등록", "취득", "획득", "받았", "받음", "신청"],
        except: &[],
    },
    Words {
        id: "overseas/activity",
        cat: Category::Overseas,
        terms: &[
            "어학연수", "어학 연수", "해외 봉사", "해외봉사", "해외 연수", "해외연수", "해외 탐방", "해외탐방", "해외 캠프", "해외캠프", "해외 체험",
            "국외 봉사", "교환학생", "유학 생활", "유학을",
        ],
        near: &[],
        except: &[],
    },
    Words {
        id: "parent-status/job",
        cat: Category::ParentStatus,
        terms: &[
            "부모님", "아버지", "어머니", "아빠", "엄마", "부친", "모친", "삼촌", "외삼촌", "이모", "고모", "큰아버지", "작은아버지", "할아버지",
            "할머니", "숙부", "조부",
        ],
        near: &[
            "의사", "변호사", "판사", "검사", "교수", "국회의원", "대표이사", "사장", "회장", "원장", "CEO", "공무원", "기자", "약사", "한의사",
            "회계사", "세무사", "대기업", "임원", "운영하시", "근무하시", "재직", "직업", "직장", "회사",
        ],
        except: &[],
    },
    Words { id: "scholarship/word", cat: Category::Scholarship, terms: &["장학생", "장학금", "장학재단", "장학 재단"], near: &[], except: &[] },
    Words {
        id: "proper-name/university",
        cat: Category::ProperName,
        terms: &[
            "서울대", "연세대", "고려대", "카이스트", "KAIST", "포스텍", "POSTECH", "성균관대", "한양대", "서강대", "중앙대", "경희대", "이화여대",
            "한국외대", "서울시립대", "건국대", "동국대", "홍익대", "부산대", "경북대", "전남대", "충남대", "UNIST", "DGIST", "GIST", "하버드",
            "Harvard", "MIT", "스탠퍼드", "스탠포드", "Stanford", "옥스퍼드", "케임브리지",
        ],
        near: &[],
        except: &["서울대공원", "서울대입구", "고려대장경", "중앙대로", "부산대교"],
    },
    Words {
        id: "proper-name/company",
        cat: Category::ProperName,
        terms: &[
            "삼성전자", "삼성", "LG", "SK", "현대자동차", "현대차", "네이버", "카카오", "구글", "Google", "애플", "Apple", "마이크로소프트",
            "Microsoft", "테슬라", "Tesla", "유튜브", "YouTube", "넷플릭스", "쿠팡", "TED", "메가스터디", "대성마이맥", "이투스",
        ],
        near: &[],
        except: &["애플파이", "삼성분"],
    },
    Words {
        id: "school-contest/award",
        cat: Category::SchoolContest,
        terms: &["대회", "최우수상", "우수상", "장려상", "금상", "은상", "수상", "입상"],
        near: &[],
        except: &["수상 스키", "수상스키", "수상 레저", "수상레저", "수상 구조", "수상구조", "수상 안전", "수상안전", "수상가옥"],
    },
    Words {
        id: "certificate/name",
        cat: Category::Certificate,
        terms: &["자격증", "기능사", "산업기사", "컴퓨터활용능력", "워드프로세서", "ITQ", "GTQ", "MOS", "정보처리기사"],
        near: &[],
        except: &[],
    },
];

/// A suffix rule: a run of Hangul (at least `min` syllables) directly before
/// one of `suffixes`, unless the run is a generic word.
struct Suffix {
    id: &'static str,
    cat: Category,
    suffixes: &'static [&'static str],
    min: usize,
    generic: &'static [&'static str],
}

const SUFFIXES: &[Suffix] = &[
    Suffix {
        id: "proper-name/university-name",
        cat: Category::ProperName,
        suffixes: &["대학교", "대학원"],
        min: 2,
        generic: &["국립", "사립", "명문", "지방", "희망", "여러", "해외", "외국", "전문", "일반", "종합", "교육", "과학기술"],
    },
    Suffix {
        id: "proper-name/academy",
        cat: Category::ProperName,
        suffixes: &["학원", "재단"],
        min: 2,
        generic: &["사설", "입시", "보습", "영어", "수학", "논술", "다니는", "장학", "학교법인"],
    },
    Suffix {
        id: "school-name/school",
        cat: Category::SchoolName,
        suffixes: &["고등학교", "중학교", "초등학교", "고교", "여고", "여중"],
        min: 2,
        generic: &[
            "우리", "본교", "해당", "인근", "다른", "일반", "일반계", "특성화", "자율형", "자사", "과학", "외국어", "국제", "예술", "체육", "마이스터",
            "인문계", "실업계", "남자", "여자", "공립", "사립", "여러", "희망", "지역", "농어촌", "출신",
        ],
    },
    Suffix { id: "school-name/festival", cat: Category::SchoolName, suffixes: &["축제"], min: 2, generic: &["학교", "학급", "지역", "과학", "문화", "독서", "체육", "음악", "영화", "봄", "가을"] },
];

fn is_hangul(c: char) -> bool {
    ('\u{AC00}'..='\u{D7A3}').contains(&c)
}

fn is_word(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

/// Lower-case ASCII letters only (byte offsets stay the same).
fn fold(s: &str) -> String {
    s.chars().map(|c| c.to_ascii_lowercase()).collect()
}

/// Sentence ranges: split after `. ! ? 。` and at line breaks.
fn sentences(text: &str) -> Vec<Range<usize>> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut prev_end = false;
    for (i, c) in text.char_indices() {
        if c == '\n' || c == '\r' {
            out.push(start..i);
            start = i + c.len_utf8();
            prev_end = false;
            continue;
        }
        if prev_end && c.is_whitespace() {
            out.push(start..i);
            start = i;
        }
        prev_end = sentence_end(c);
    }
    out.push(start..text.len());
    out
}

/// Occurrences of `pat` (ASCII case-insensitive; ASCII word boundaries around
/// an ASCII pattern) in the folded text.
fn occurrences(folded: &str, text: &str, pat: &str) -> Vec<Range<usize>> {
    let p = fold(pat);
    let first_ascii = pat.chars().next().is_some_and(is_word);
    let last_ascii = pat.chars().last().is_some_and(is_word);
    let mut out = Vec::new();
    for (i, _) in folded.match_indices(&p) {
        let end = i + p.len();
        if first_ascii && text[..i].chars().next_back().is_some_and(is_word) {
            continue;
        }
        if last_ascii && text[end..].chars().next().is_some_and(is_word) {
            continue;
        }
        out.push(i..end);
    }
    out
}

/// Whether `span` lies inside an occurrence of one of `except`.
fn excepted(folded: &str, text: &str, span: &Range<usize>, except: &[&str]) -> bool {
    except.iter().any(|e| occurrences(folded, text, e).iter().any(|r| r.start <= span.start && span.end <= r.end))
}

fn message(cat: Category, matched: &str) -> String {
    format!("'{matched}': {}", cat.rule())
}

/// Find suspected violations of the rule set's 기재 금지 사항.
pub fn check(text: &str, rs: &RuleSet) -> Vec<Finding> {
    let folded = fold(text);
    let sents = sentences(text);
    let sentence_of = |at: usize| sents.iter().find(|r| r.start <= at && at < r.end.max(r.start + 1)).cloned().unwrap_or(0..text.len());
    let mut out: Vec<Finding> = Vec::new();
    let push = |span: Range<usize>, id: &str, cat: Category, out: &mut Vec<Finding>| {
        let Some(source) = rs.source(cat) else { return };
        out.push(Finding { message: message(cat, &text[span.clone()]), span, rule_id: id.into(), category: cat, source: source.into() });
    };
    for w in WORDS {
        for t in w.terms {
            for span in occurrences(&folded, text, t) {
                if excepted(&folded, text, &span, w.except) {
                    continue;
                }
                if !w.near.is_empty() {
                    let s = sentence_of(span.start);
                    let (fs, ts) = (&folded[s.clone()], &text[s.clone()]);
                    if !w.near.iter().any(|n| !occurrences(fs, ts, n).is_empty()) {
                        continue;
                    }
                }
                push(span, w.id, w.cat, &mut out);
            }
        }
    }
    for s in SUFFIXES {
        for suf in s.suffixes {
            for (i, _) in text.match_indices(suf) {
                let before = &text[..i];
                let run_start = before.char_indices().rev().take_while(|(_, c)| is_hangul(*c)).last().map_or(i, |(j, _)| j);
                let run = &text[run_start..i];
                if run.chars().count() < s.min || s.generic.iter().any(|g| run.ends_with(g) && run.len() - g.len() <= 3) {
                    continue;
                }
                // the suffix must end the word (대학교에서 is fine; 대학교수 is not 대학교)
                let after = text[i + suf.len()..].chars().next();
                if *suf == "대학교" && after == Some('수') {
                    continue;
                }
                push(run_start..i + suf.len(), s.id, s.cat, &mut out);
            }
        }
    }
    // keep the longest of overlapping findings (우수상 over 수상, 삼성전자 over 삼성)
    out.sort_by(|a, b| a.span.start.cmp(&b.span.start).then(b.span.end.cmp(&a.span.end)));
    let mut kept: Vec<Finding> = Vec::new();
    for f in out {
        match kept.last() {
            Some(k) if f.span.start < k.span.end => {}
            _ => kept.push(f),
        }
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bytes() {
        let r1 = ByteRules::default();
        let r2 = ByteRules { newline: 2 };
        assert_eq!(count("가나다", &r1), Count { bytes: 9, chars: 3, lines: 1 });
        assert_eq!(count("ab 1", &r1).bytes, 4);
        assert_eq!(count("가\n나", &r1).bytes, 7);
        assert_eq!(count("가\n나", &r2).bytes, 8);
        assert_eq!(count("가\r\n나", &r1), Count { bytes: 7, chars: 3, lines: 2 });
        assert_eq!(count("가\r\n나", &r2).bytes, 8);
        assert_eq!(count("", &r1), Count { bytes: 0, chars: 0, lines: 0 });
        assert_eq!(count("·", &r1).bytes, 2);
        assert_eq!(count("😀", &r1).bytes, 4);
    }

    #[test]
    fn trim() {
        let r = ByteRules::default();
        let t = "가나다. 라마바. 사아자.";
        assert_eq!(trim_to(t, 100, &r), Trim { cut: t.len(), sentence: true });
        let cut = trim_to(t, 25, &r);
        assert_eq!(&t[..cut.cut], "가나다. 라마바.");
        assert!(cut.sentence);
        let w = trim_to("가나다 라마바 사아자", 14, &r);
        assert_eq!(&"가나다 라마바 사아자"[..w.cut], "가나다");
        assert!(!w.sentence);
        let h = trim_to("가나다라마바", 7, &r);
        assert_eq!(h.cut, 6);
    }

    fn ids(text: &str, rs: &RuleSet) -> Vec<&'static str> {
        check(text, rs).into_iter().map(|f| f.category.id()).collect()
    }

    #[test]
    fn categories() {
        let rs = ruleset(2024, Level::High).unwrap();
        assert_eq!(ids("TOEIC 900점을 받음.", &rs), ["language-test"]);
        assert_eq!(ids("영어 시간에 토론을 주도함.", &rs), Vec::<&str>::new());
        assert_eq!(ids("과학 steps를 정리함.", &rs), Vec::<&str>::new());
        assert_eq!(ids("논문을 읽고 탐구 보고서를 씀.", &rs), Vec::<&str>::new());
        assert_eq!(ids("논문을 학술지에 투고함.", &rs), ["paper"]);
        assert_eq!(ids("서울대공원에서 생태 조사를 함.", &rs), Vec::<&str>::new());
        assert_eq!(ids("서울대학교 견학을 다녀옴.", &rs), ["proper-name"]);
        assert_eq!(ids("한빛고등학교 축제에서 공연함.", &rs), ["school-name"]);
        assert_eq!(ids("교내 과학탐구대회에서 우수상을 받음.", &rs), ["school-contest", "school-contest"]);
        assert_eq!(ids("아버지가 의사여서 의학에 관심을 가짐.", &rs), ["parent-status"]);
        assert_eq!(ids("아버지와 함께 요리를 함.", &rs), Vec::<&str>::new());
        assert_eq!(ids("수상 스키 원리를 탐구함.", &rs), Vec::<&str>::new());
        assert_eq!(ids("대학교수의 강연을 듣고", &rs), Vec::<&str>::new());
        assert!(rs.allowed(Category::SchoolContest, "award"));
        assert!(!rs.allowed(Category::SchoolContest, "subject"));
        let ms = ruleset(2025, Level::Middle).unwrap();
        assert_eq!(ids("모의고사 성적이 오름.", &ms), Vec::<&str>::new());
        assert_eq!(ids("모의고사 성적이 오름.", &rs), ["mock-exam"]);
    }
}
