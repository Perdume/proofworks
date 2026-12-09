//! No panics on random text, valid spans, `fix_all` idempotent and leaving
//! nothing fixable behind, and linear time on adversarial input.
mod common;

use common::{Rng, examples};
use gongmun::{Options, apply, check, fix_all_with};
use std::time::Instant;

const PIECES: &[&str] = &[
    "2026",
    ".",
    ". ",
    "12",
    "9",
    "09",
    "-",
    "/",
    "년",
    "월",
    "일",
    "(",
    ")",
    "（",
    "수",
    "목",
    "요일",
    "~",
    " ~ ",
    "∼",
    "오후",
    "오전",
    "3",
    "시",
    "분",
    " ",
    "  ",
    "\u{3000}",
    "\t",
    "\n",
    "\r\n",
    ":",
    "：",
    ",",
    "，",
    "원",
    "금",
    "113,560",
    "1,000",
    "천원",
    "만",
    "총",
    "일십일만",
    "1.",
    "가.",
    "1)",
    "가)",
    "(1)",
    "(가)",
    "①",
    "㉮",
    "하.",
    "거.",
    "붙임",
    "첨부",
    "끝.",
    "끝",
    "1부",
    "이하 빈칸",
    "학생",
    "등",
    "교장선생님",
    "과장님",
    "MOU",
    "AI",
    "(AI)",
    "워크샵",
    "년도",
    "률",
    "율",
    "백분",
    "입니다",
    "할수",
    "있다",
    "제 ",
    "50여명",
    "가량",
    "쯤",
    "는",
    "은",
    "을",
    "를",
    "으로",
    "로",
    "ㆍ",
    "·",
    "’26",
    "PM",
    "pm",
    "a.m.",
    "교육주체",
    "[",
    "]",
    "「",
    "」",
    "x",
    "é",
    "😀",
    "\u{feff}",
    "\u{0}",
];

fn random_text(rng: &mut Rng, max: usize) -> String {
    let n = rng.below(max as u64) as usize;
    let mut s = String::new();
    for _ in 0..n {
        if rng.below(10) == 0 {
            // a random scalar value now and then
            let c = char::from_u32(rng.below(0x11_0000) as u32).unwrap_or('?');
            s.push(c);
        } else {
            s.push_str(PIECES[rng.below(PIECES.len() as u64) as usize]);
        }
    }
    s
}

fn spans_ok(text: &str, opts: &Options) {
    for f in check(text, opts) {
        assert!(
            f.span.start <= f.span.end && f.span.end <= text.len(),
            "{f:?} in {text:?}"
        );
        assert!(
            text.is_char_boundary(f.span.start) && text.is_char_boundary(f.span.end),
            "{f:?} in {text:?}"
        );
        assert!(gongmun::rule(f.rule_id).is_some());
        assert!(!f.message.is_empty() && !f.source.is_empty());
    }
}

fn settles(text: &str, opts: &Options) -> String {
    let once = fix_all_with(text, &[], opts);
    let twice = fix_all_with(&once, &[], opts);
    assert_eq!(once, twice, "fix_all is not idempotent on {text:?}");
    let left: Vec<_> = check(&once, opts)
        .into_iter()
        .filter(|f| f.fix.is_some())
        .collect();
    assert!(
        left.is_empty(),
        "fixable findings left after fix_all on {text:?} -> {once:?}: {left:?}"
    );
    once
}

#[test]
fn random_texts_do_not_panic() {
    let n: usize = std::env::var("GONGMUN_FUZZ")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(200_000);
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let opts = [
        Options::default(),
        Options {
            require_end: false,
            colon_both_sides: true,
            petition: true,
        },
    ];
    let mut findings = 0usize;
    for k in 0..n {
        let s = random_text(&mut rng, 24);
        let o = &opts[k % 2];
        spans_ok(&s, o);
        let found = check(&s, o);
        findings += found.len();
        let _ = apply(&s, &found);
    }
    println!(
        "robustness: {n} random texts, {findings} findings, no panic, every span on a character boundary"
    );
}

#[test]
fn fix_all_is_idempotent() {
    let seed: u64 = std::env::var("GONGMUN_SEED")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0x2545_F491_4F6C_DD1D);
    let len: usize = std::env::var("GONGMUN_LEN")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(16);
    let mut rng = Rng(seed);
    let mut n = 0;
    for ex in examples() {
        settles(&ex.input, &ex.opts);
        settles(&ex.input, &Options::default());
        n += 2;
    }
    let iters: usize = std::env::var("GONGMUN_IDEMPOTENT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20_000);
    for k in 0..iters {
        let s = random_text(&mut rng, len);
        let o = if k % 2 == 0 {
            Options::default()
        } else {
            Options {
                require_end: false,
                ..Options::default()
            }
        };
        settles(&s, &o);
        n += 1;
    }
    println!(
        "idempotent: fix_all(fix_all(x)) == fix_all(x) and nothing fixable left, {n} texts (examples + random)"
    );
}

#[test]
fn realistic_drafts_settle() {
    let drafts = [
        "수신  각 학교장\n제목  2027학년도 교원 연수 안내\n\n1.관련:교육부-1234(2026.11.3.)\n2. 2027학년도 교원 연수를 다음과 같이 실시하오니 교장선생님께서는 소속 교원이 참석할수 있도록 협조 바랍니다.\n  가. 일시 : 2026년 12월 9일(목) 오후 2시~오후 5시 30분\n  나. 장소 : 경기도교육청 7층 회의실\n  다. 대상 : 교사,교감 등\n  마. 참가비 : 1인당 30,000원\n붙임 1. 연수 계획 1부\n     2. 참가 신청서 1부.",
        "1. 워크샵 개최 계획\n  가. 기간: 2026.12.21 ~ 12.23\n  나. 시간: 9:30 ~ 18시\n  다. 예산: 총 1,500,000원(금일백오십만원)\n  라. 레크레이션 및 리더쉽 교육 (외부 강사)\n2. 기타 자세한 사항은 붙임 참고 바랍니다.  끝.",
    ];
    let want: [&[&str]; 2] = [
        &[
            "1. 관련: 교육부-1234(2026. 11. 3.)",
            "2026. 12. 9.(수) 14:00~17:30",
            "교장께서는",
            "참석할 수 있도록",
            "교사, 교감 등",
            "라. 참가비: 1인당 금30,000원(금삼만원)",
            "붙임  1. 연수 계획 1부.",
            "2. 참가 신청서 1부.  끝.",
        ],
        &[
            "워크숍",
            "2026. 12. 21.~12. 23.",
            "09:30~18:00",
            "레크리에이션 및 리더십 교육(외부 강사)",
        ],
    ];
    for (d, w) in drafts.iter().zip(want) {
        let fixed = settles(d, &Options::default());
        for piece in w {
            assert!(fixed.contains(piece), "{piece:?} missing in\n{fixed}");
        }
    }
    let fixed = settles(drafts[0], &Options::default());
    println!("drafts: two messy drafts settle; first becomes:\n{fixed}");
}

#[test]
fn linear_time() {
    let unit: &[&str] = &[
        "1.", "(", "((", "2026.", "12.", "끝.", " ", ",", ":", "1,", "~", "가.", "님", "율", "000",
        "0", "금", "원", "(금", "붙임\n", "\n  1. ",
    ];
    let mut worst = 0.0f64;
    for u in unit {
        let small: String = u.repeat(4_000);
        let large: String = u.repeat(16_000);
        let opts = Options::default();
        let t0 = Instant::now();
        let _ = check(&small, &opts);
        let a = t0.elapsed().as_secs_f64();
        let t1 = Instant::now();
        let _ = check(&large, &opts);
        let b = t1.elapsed().as_secs_f64();
        let ratio = b / a.max(1e-4);
        worst = worst.max(ratio);
        assert!(b < 2.0, "{u:?}: {b:.3}s for 16,000 repetitions");
        assert!(
            ratio < 12.0,
            "{u:?}: x4 input took x{ratio:.1} time ({a:.4}s -> {b:.4}s)"
        );
    }
    // JSON with UTF-16 offsets for many findings in a long text
    let busy = "장소:본관 2026.12.9 ".repeat(20_000);
    let found = check(&busy, &Options::default());
    let t = Instant::now();
    let json = gongmun::findings_json(&busy, &found);
    let js = t.elapsed().as_secs_f64();
    assert!(
        js < 1.0,
        "findings_json took {js:.2}s for {} findings",
        found.len()
    );
    // offsets agree with counting from the start, also for unsorted input
    let mut rev = found.clone();
    rev.reverse();
    let tail = &rev[..50];
    let one: String = tail
        .iter()
        .map(|f| gongmun::findings_json(&busy, core::slice::from_ref(f)))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        gongmun::findings_json(&busy, tail),
        format!(
            "[{}]",
            one.replace("],[", ",")
                .trim_start_matches('[')
                .trim_end_matches(']')
        )
    );
    assert!(json.len() > busy.len());
    let busy_count = found.len();
    // a long realistic document
    let doc = "1. 일시: 2026. 12. 9.(수) 14:00~16:00\n  가. 장소: 본관 3층, 회의실\n  나. 예산: 금113,560원(금일십일만삼천오백육십원)\n".repeat(5_000);
    let t = Instant::now();
    let found = check(&doc, &Options::default());
    let secs = t.elapsed().as_secs_f64();
    assert!(secs < 2.0);
    println!(
        "linear time: 21 adversarial patterns, x4 input -> at most x{worst:.1} time; findings_json for {} findings in {:.0} ms; {:.1} MB document checked in {:.0} ms ({} findings)",
        busy_count,
        js * 1000.0,
        doc.len() as f64 / 1e6,
        secs * 1000.0,
        found.len()
    );
}
