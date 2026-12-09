//! Korean personal names. A name is only taken when something points at it:
//! a label (`성명: 홍길동`, `이름은 홍길동`), an honorific (`홍길동님`,
//! `김철수 씨`) or a title (`홍길동 과장`, `홍길동 고객님`). The candidate must
//! start with a Korean surname and must not be a common noun.

use crate::chars::*;
use crate::scan::Scanner;
use crate::{Confidence, Kind, Reason};

const SURNAMES2: &[&str] = &["남궁", "황보", "제갈", "선우", "독고", "사공", "서문", "동방", "어금", "망절", "장곡", "소봉"];
const SURNAME1: SylSet = SylSet::of(SURNAMES1);
const SURNAMES1: &str = "김이박최정강조윤장임한오서신권황안송류유전홍고문양손배백허남심노하곽성차주우구민나진지엄채원천방공현함변염여추도소석선설마길연위표명기반라왕금옥육인맹제모탁국어은편용예경봉사부가복태목형계피두감음빈동온호범좌팽승리로";

/// Labels after which a name follows directly (`성명 홍길동`, `이름은 홍길동`).
const STRONG: &[&str] = &[
    "성명", "이름", "성함", "고객명", "고객이름", "예금주", "수령인", "수령자", "수취인", "받는분", "받는사람", "받으시는분",
    "주문자", "주문자명", "보내는분", "보내는사람", "대표자", "대표자명", "환자명", "학생명", "직원명", "회원명", "사원명",
    "신청인", "신청자", "계약자", "피보험자", "보호자", "작성자", "담당자", "명의자", "수신인", "발신인", "세대주",
    "임차인", "임대인", "의뢰인", "구매자", "가입자", "소유자", "참석자", "지원자", "응시자", "채무자", "채권자", "상담자",
];
/// Labels that need a colon (`고객: 홍길동`).
const WEAK: &[&str] = &[
    "고객", "환자", "학생", "담당", "직원", "회원", "대표", "상담원", "기사", "수신", "발신", "작성", "보낸이", "받는이", "분",
    "사람",
];
const LABEL_PARTICLES: &[&str] = &["", "은", "는", "이", "가", "란"];

/// Words after a name (as their own word): `홍길동 과장님`, `김철수 씨`.
const TITLES: &[&str] = &[
    "님", "씨", "고객님", "고객", "회원님", "회원", "과장", "대리", "부장", "차장", "팀장", "실장", "사장", "선생님", "선생",
    "교수님", "교수", "원장", "대표님", "대표", "이사", "주임", "사원", "매니저", "기사님", "환자분", "환자", "학생", "군",
    "양", "변호사", "세무사", "작가", "감독", "박사", "선배", "후배", "님께", "씨께", "어르신", "보호자", "학부모", "담당자",
];
/// Titles that can be glued to a name before 님/씨: `홍길동고객님`.
const GLUED_TITLES: &[&str] = &[
    "고객", "회원", "과장", "대리", "부장", "차장", "팀장", "실장", "사장", "선생", "교수", "원장", "대표", "이사", "주임",
    "기사", "매니저", "작가", "감독", "박사", "변호사", "세무사", "간호사", "의사", "약사", "선배", "후배",
];

/// Endings stripped from a candidate (longest first).
const ENDINGS: &[&str] = &[
    "입니다", "이에요", "이예요", "이고요", "이라고", "님께서", "예요", "이고", "이며", "님께", "님이", "님은", "님의",
    "님을", "씨가", "씨는", "씨의", "께서", "에게", "한테", "라고", "이랑", "님", "씨", "께", "랑",
];
/// One-syllable particles, stripped only from 4+ syllable runs (`홍길동이`),
/// because many names end in these syllables (`김가은`, `이하은`).
const PARTICLES: &[&str] = &["은", "는", "이", "가", "을", "를", "의", "과", "와", "도", "만"];

/// Common nouns that start with a surname syllable.
const STOP: &[&str] = &[
    "고객", "회원", "선생", "사장", "부장", "차장", "과장", "대리", "팀장", "실장", "원장", "교수", "기사", "손님", "주인",
    "대표", "이사", "상무", "전무", "주임", "사원", "박사", "작가", "감독", "의사", "환자", "여러분", "형님", "누님", "언니",
    "오빠", "이모", "고모", "삼촌", "아버", "어머", "할머", "할아버", "아드", "사모", "사위", "신랑", "신부", "도련", "아가",
    "하느", "부처", "임금", "공주", "왕자", "선배", "후배", "동생", "친구", "자기", "당신", "그분", "이분", "저분", "담임",
    "반장", "회장", "총장", "소장", "국장", "처장", "청장", "시장", "군수", "구청장", "이장", "통장", "장관", "위원", "의원",
    "기자", "변호사", "세무사", "회계사", "판사", "검사", "간호사", "약사", "수의사", "목사", "스님", "전도사", "집사",
    "권사", "장로", "상담사", "매니저", "마음", "부모", "조부모", "장모", "장인", "서방", "고객센터", "수녀", "신도",
    "성도", "교우", "형제", "자매", "부인", "남편", "아내", "주민", "시민", "국민", "학생", "학부모", "보호자", "직원",
    "원생", "문의", "정보", "이번", "다음", "지난", "오늘", "내일", "모두", "우리", "저희", "여기", "거기", "변경", "수정",
    "확인", "등록", "입력", "검색", "미상", "없음", "기재", "공란", "미기재", "생략", "비공개", "모름", "삭제", "추가",
    "작성", "표기", "기입", "순서", "목록", "명단", "전체", "기타", "해당", "본인", "대리인", "성명", "이름", "성함",
    "주소", "연락처", "전화", "번호", "담당", "담당자", "고객님", "회원님", "가족", "부모님", "어르신", "사용자", "이용자",
    "구매자", "판매자", "신청자", "제가", "저는", "나는", "내가", "그가", "그녀", "모든", "여러", "각각", "주문", "배송",
    "결제", "상품", "문자", "메일", "전화번호", "주민", "조회", "안내", "공지", "참고", "기준", "필수", "선택", "예시",
    "홍보", "고급", "신규", "기존", "정상", "이상", "이하", "미만", "초과", "최근", "최대", "최소", "방문", "도착",
    "출발", "완료", "대기", "취소", "반품", "교환", "환불", "문서", "자료", "사진", "파일", "제목", "내용", "비고",
];

/// Does `v` start with a two-syllable surname (남궁, 황보, 선우, ...)?
pub(crate) fn two_syllable_surname(v: &str) -> bool {
    SURNAMES2.iter().any(|s| v.starts_with(s))
}

fn starts_with_surname(c: &[u8]) -> Option<usize> {
    if c.len() >= 9 && SURNAMES2.iter().any(|s| c.starts_with(s.as_bytes())) {
        return Some(2);
    }
    if SURNAME1.first(c) {
        return Some(1);
    }
    None
}

fn in_list(t: &[u8], l: &[&str]) -> bool {
    l.iter().any(|w| eq(t, w))
}

/// A plausible name: 2-4 syllables (3-4 with a two-syllable surname), not a common noun.
fn valid(c: &[u8]) -> Option<bool> {
    let n = c.len() / 3;
    if !(2..=4).contains(&n) || in_list(c, STOP) {
        return None;
    }
    match starts_with_surname(c) {
        Some(2) if n >= 3 => Some(true),
        Some(1) => Some(true),
        _ => Some(false),
    }
}

/// The name inside a run that follows a label: strip endings and particles.
fn extract(run: &[u8]) -> Option<(usize, bool)> {
    let n = run.len() / 3;
    for e in ENDINGS {
        if run.len() > e.len() && run.ends_with(e.as_bytes()) {
            let c = &run[..run.len() - e.len()];
            if let Some(sur) = valid(c) {
                return Some((c.len(), sur));
            }
        }
    }
    if n >= 4 {
        for p in PARTICLES {
            if run.ends_with(p.as_bytes()) {
                let c = &run[..run.len() - 3];
                if let Some(sur) = valid(c) {
                    return Some((c.len(), sur));
                }
            }
        }
    }
    valid(run).map(|sur| (run.len(), sur))
}

/// First syllables of every label (a quick filter; a test keeps it in sync).
const LABEL_FIRST: &str = "가계고구기담대명받발보분사상성세소수신예응의이임작주지직참채피학환회";
/// First syllables of every title.
const TITLE_FIRST: &str = "감고과교군기님담대매박변보부사선세실씨양어원이작주차팀학환회후";

const LABEL_SET: SylSet = SylSet::of(LABEL_FIRST);
const TITLE_SET: SylSet = SylSet::of(TITLE_FIRST);



/// Does a value end at `e`: end of text or line, punctuation, or a space
/// followed by something that is not a Hangul word (a number, a bracket) or
/// by a title (`홍길동 과장`).
fn standalone(b: &[u8], hi: usize, e: usize) -> bool {
    if e >= hi {
        return true;
    }
    match b[e] {
        b'\n' | b'\r' | b',' | b')' | b'(' | b'/' | b'|' | b';' | b'.' | b'\t' | b'"' | b'<' | b'[' => true,
        b' ' => {
            let q = e + 1;
            if !hangul_at(b, hi, q) {
                return true;
            }
            let r = &b[q..hangul_run_end(b, hi, q)];
            TITLES.iter().any(|t| r.starts_with(t.as_bytes()) && r.len() - t.len() <= 9)
        }
        _ => false,
    }
}

/// Called at the start of every Hangul run.
pub(crate) fn names_at(s: &mut Scanner, i: usize) {
    if !s.on(Kind::Name) {
        return;
    }
    let (b, lo, hi) = (s.b, s.lo, s.hi);
    let e = hangul_run_end(b, hi, i);
    let run = &b[i..e];
    if run.len() < 3 {
        return;
    }

    // 1. label, then the name
    let mut strong = false;
    let mut weak = false;
    for p in LABEL_PARTICLES.iter().filter(|_| LABEL_SET.first(run)) {
        if !run.ends_with(p.as_bytes()) {
            continue;
        }
        let head = &run[..run.len() - p.len()];
        if in_list(head, STRONG) {
            strong = true;
        } else if p.is_empty() && in_list(head, WEAK) {
            weak = true;
        }
    }
    if strong || weak {
        let mut p = e;
        let mut colon = false;
        let lim = (e + 8).min(hi);
        while p < lim {
            match b[p] {
                b' ' | b'\t' | b'=' | b'-' | b'|' | b')' | b'>' => p += 1,
                b':' => {
                    colon = true;
                    p += 1
                }
                0xEF if p + 3 <= hi && &b[p..p + 3] == "：".as_bytes() => {
                    colon = true;
                    p += 3
                }
                _ => break,
            }
        }
        if p > e && hangul_at(b, hi, p) && (strong || colon) {
            let e2 = hangul_run_end(b, hi, p);
            // after a weak label the name must stand alone (`고객: 홍길동,`),
            // not open a sentence (`고객: 문의가 있습니다`)
            let alone = strong || standalone(b, hi, e2);
            if let Some((len, sur)) = extract(&b[p..e2]).filter(|_| alone) {
                let conf = match (sur, strong) {
                    (true, true) => Confidence::High,
                    (true, false) => Confidence::Medium,
                    (false, _) => Confidence::Low,
                };
                s.push(p, p + len, Kind::Name, conf, Reason::NameLabel, 0);
            }
        }
    }

    // 2. honorific glued to the name: 홍길동님, 김철수씨는, 홍길동고객님
    let n = run.len() / 3;
    for k in 2..n.min(7) {
        let syl = &run[k * 3..k * 3 + 3];
        if syl != "님".as_bytes() && syl != "씨".as_bytes() {
            continue;
        }
        let mut c = &run[..k * 3];
        for t in GLUED_TITLES {
            if c.len() >= t.len() + 6 && c.ends_with(t.as_bytes()) {
                c = &c[..c.len() - t.len()];
                break;
            }
        }
        if valid(c) == Some(true) {
            s.push(i, i + c.len(), Kind::Name, Confidence::Medium, Reason::NameHonorific, 0);
        }
        break;
    }

    // 3. a title as its own word after the name: 홍길동 과장님, 김철수 씨
    if i >= lo + 7 && b[i - 1] == b' ' && TITLE_SET.first(run) && TITLES.iter().any(|t| run.starts_with(t.as_bytes()) && run.len() - t.len() <= 9) {
        let pe = i - 1;
        let ps = hangul_run_start(b, lo, pe);
        if ps < pe && valid(&b[ps..pe]) == Some(true) {
            s.push(ps, pe, Kind::Name, Confidence::Medium, Reason::NameTitle, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_syllable_filters_cover_the_lists() {
        for w in STRONG.iter().chain(WEAK) {
            assert!(LABEL_SET.first(w.as_bytes()), "{w}");
        }
        for w in TITLES {
            assert!(TITLE_SET.first(w.as_bytes()), "{w}");
        }
    }
}
