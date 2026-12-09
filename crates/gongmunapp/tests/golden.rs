//! The ten fixture documents of the web app (`apps/gongmun/tests/fixtures`,
//! built from the examples of the 2025 행정업무운영 편람 and the 경기도교육청
//! guide) through the native engine:
//!
//! - the findings and the fully fixed text match the recorded
//!   `apps/gongmun/tests/golden.json`, which the Node test also checks against
//!   the WebAssembly engine embedded in the committed page (native == WASM);
//! - independently of the recording, each document raises the problems listed
//!   by hand below, and its fixed text holds the lines listed by hand;
//! - the fixed text checks again with nothing fixable left, and only the
//!   listed problems that need a person (no mechanical fix) remain;
//! - fixing is idempotent, and line breaks, tabs and full-width spaces that
//!   no rule touches come out unchanged (CRLF document);
//! - the settings: 민원 문서 모드 clears the honorific, 쌍점 양쪽 띄움 허용
//!   clears the colons, and nothing else changes.
//!
//! `GONGMUNAPP_RECORD=1 cargo test -p gongmunapp --test golden` rewrites the file.

use gongmunapp::json::{self, Json, push_str};
use std::fmt::Write as _;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn fixtures() -> Vec<(String, String)> {
    let dir = root().join("apps/gongmun/tests/fixtures");
    let mut v: Vec<(String, String)> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.ends_with(".txt"))
        .map(|n| {
            let t = std::fs::read_to_string(dir.join(&n)).unwrap();
            (n, t)
        })
        .collect();
    v.sort();
    v
}

/// The other setting a fixture is also checked with.
fn alt(name: &str) -> Option<&'static str> {
    match name {
        "05-petition.txt" => Some(r#"{"petition":true}"#),
        "10-colon-both.txt" => Some(r#"{"colon_both":true}"#),
        _ => None,
    }
}

/// Per fixture, by hand: (rule, text) of every finding in order, the problems
/// left for a person after fixing everything, and lines the fixed text holds.
#[allow(clippy::type_complexity)]
fn expected(
    name: &str,
) -> (
    Vec<(&'static str, &'static str)>,
    Vec<&'static str>,
    Vec<&'static str>,
) {
    match name {
        "01-meeting.txt" => (
            vec![
                ("date", "2026.12.2."),
                ("colon", " :"),
                ("date", "2027.1.13"),
                ("date-weekday", "목"),
                ("time", "오후 2시 30분"),
                ("colon", " :"),
                ("colon", " :"),
                ("date", "2027-01-08"),
                ("end-missing", ""),
            ],
            vec![],
            vec![
                "1. 관련: 기획예산과-1052(2026. 12. 2.)",
                "  가. 일시: 2027. 1. 13.(수) 14:30",
                "3. 발표 자료는 2027. 1. 8.까지 제출하여 주시기 바랍니다.  끝.",
            ],
        ),
        "02-budget.txt" => (
            vec![
                ("amount", "45,000,000원"),
                ("amount-mismatch", "금38,250,000원(금삼천팔백오십만원)"),
                ("amount", "6,750,000원"),
                ("spelling", "율"),
                ("amount", "113,560원"),
            ],
            vec![],
            vec![
                "  가. 배정액: 금45,000,000원(금사천오백만원)",
                "  나. 집행액: 금38,250,000원(금삼천팔백이십오만원)",
                "  라. 집행률: 85%",
                "2. 물품 구입비 금113,560원(금일십일만삼천오백육십원)은 2026. 12. 18.(금)까지 정산하여 주시기 바랍니다.  끝.",
            ],
        ),
        "03-items.txt" => (
            vec![
                ("item-space", ""),
                ("item-seq", "다."),
                ("item-order", "(1)"),
                ("end-missing", ""),
            ],
            vec!["item-order"],
            vec!["  가. 학생 정서 지원 강화", "  나. 운영: 담임 교사 중심"],
        ),
        "04-attach.txt" => (
            vec![
                ("end", " 끝."),
                ("end-extra", " 끝."),
                ("attach", " "),
                ("attach-number", "1. "),
                ("end-extra", ""),
                ("attach", ""),
            ],
            vec![],
            vec![
                "1. 2026년 서식 승인 결과를 붙임과 같이 알려 드리니 업무에 참고하시기 바랍니다.",
                "붙임  서식 승인 목록 1부.  끝.",
            ],
        ),
        "05-petition.txt" => (
            vec![("honorific", "선생님")],
            vec![],
            vec![
                "  나. 그 밖에 궁금하신 사항은 교육지원과(☎ 031-123-4567)로 문의하여 주시면 교장께서 친절히 안내하여 드리겠습니다.  끝.",
            ],
        ),
        "06-words.txt" => (
            vec![
                ("spelling", "워크샵"),
                ("purify", "금번"),
                ("spelling", "워크샵"),
                ("purify", "매뉴얼"),
                ("purify", "바우처"),
                ("spelling", "워크샵"),
                ("purify", "익일"),
                ("spelling", "년도"),
                ("foreign", "MOU"),
            ],
            vec!["purify"],
            vec![
                "제목  2027년 교원 역량 강화 워크숍 개최 안내",
                "  가. 내용: 수업 매뉴얼 공유, 교육 이용권 활용 방안",
                "2. 워크숍 결과는 다음 날까지 2027 회계 연도 사업 계획에 반영합니다.",
                "3. 이번 행사는 대학과 맺은 업무 협약(MOU)에 따라 진행합니다.  끝.",
            ],
        ),
        "07-spacing.txt" => (
            vec![
                ("spacing", "계약시"),
                ("spacing", "승인후"),
                ("spacing", ""),
                ("spelling", "몇일"),
                ("spacing", ""),
            ],
            vec![],
            vec![
                "1. 용역 계약 시 다음 사항을 지켜 주시기 바랍니다.",
                "  가. 부서장 승인 후 계약을 체결할 수 있습니다.",
                "  나. 계약 기간은 며칠 이내로 정하지 말고 날짜를 적습니다.",
                "  다. 연간 처리량 10만 톤 이상 시설은 별도 심사를 받습니다.  끝.",
            ],
        ),
        "08-period.txt" => (
            vec![
                ("range", " ~ "),
                ("range", " ~ "),
                ("time", "12시 10분"),
                ("time", "6:00 PM"),
                ("time", "9:5"),
                ("time", "3시"),
            ],
            vec!["time"],
            vec![
                "  가. 기간: 2026. 12. 28.(월)~2027. 2. 26.(금)",
                "  나. 운영 시간: 09:00~13:30",
                "  다. 급식 시간: 12:10",
                "  라. 귀가 지도: 18:00",
                "  마. 교사 회의: 매주 금요일 09:05부터",
            ],
        ),
        "09-hwp-paste.txt" => (
            vec![
                ("colon", "\t:"),
                ("colon", "\t:"),
                ("colon", " :"),
                ("colon", " :"),
                ("time", "오전 9시"),
                ("time", "오후 5시"),
                ("colon", "\u{3000}:\u{3000}"),
                ("attach", "\t"),
                ("end-missing", ""),
            ],
            vec![],
            vec![
                "수신\u{3000}\u{3000}각 학교장\r",
                "\t가.\t분야:\t바이올린, 컴퓨터\r",
                "3.\t접수 장소: 행정실(09:00~17:00)\r",
                "4.\t문의: 교무실(☎ 031-987-6543)\r",
                "붙임  1. 채용 공고문 1부.\r",
                "\t2. 응시 원서 1부.  끝.\r",
            ],
        ),
        "10-colon-both.txt" => (
            vec![("colon", " :"); 5],
            vec![],
            vec![
                "1. 관련: 교육부 학교안전정보과-2345(2026. 11. 20.)",
                "  다. 소요 예산: 금1,500,000원(금일백오십만원)",
                "      2. 결과 보고 양식 1부.  끝.",
            ],
        ),
        _ => panic!("no hand-written expectation for {name}"),
    }
}

fn meta(o: &gongmunapp::Output) -> Json {
    json::parse(&o.meta).expect("meta is JSON")
}

fn findings(m: &Json) -> Vec<Json> {
    m.get("findings").unwrap().as_arr().unwrap().to_vec()
}

fn s<'a>(f: &'a Json, k: &str) -> &'a str {
    f.get(k).and_then(Json::as_str).unwrap_or("")
}

fn n(f: &Json, k: &str) -> usize {
    f.get(k).and_then(Json::as_usize).unwrap()
}

/// `[start, end, u16_start, u16_end, rule, fix]` per finding.
fn record_findings(out: &mut String, fs: &[Json]) {
    out.push('[');
    for (k, f) in fs.iter().enumerate() {
        if k > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "[{},{},{},{},",
            n(f, "start"),
            n(f, "end"),
            n(f, "u16_start"),
            n(f, "u16_end")
        );
        push_str(out, s(f, "rule"));
        out.push(',');
        match f.get("fix").and_then(Json::as_str) {
            Some(x) => push_str(out, x),
            None => out.push_str("null"),
        }
        out.push(']');
    }
    out.push(']');
}

fn record() -> String {
    let fx = fixtures();
    assert_eq!(fx.len(), 10, "ten fixture documents");
    let mut out = String::from("{\"fixtures\":[\n");
    for (k, (name, text)) in fx.iter().enumerate() {
        let c = gongmunapp::run("check", text.as_bytes(), b"{}");
        let fs = findings(&meta(&c));
        let fixed = gongmunapp::run("fix", text.as_bytes(), b"{}");
        let fixed_text = String::from_utf8(fixed.data.clone()).unwrap();
        let left = findings(&meta(&gongmunapp::run(
            "check",
            fixed_text.as_bytes(),
            b"{}",
        )));
        if k > 0 {
            out.push_str(",\n");
        }
        out.push_str("{\"file\":");
        push_str(&mut out, name);
        out.push_str(",\n \"findings\":");
        record_findings(&mut out, &fs);
        out.push_str(",\n \"fixed\":");
        push_str(&mut out, &fixed_text);
        out.push_str(",\n \"left\":[");
        for (i, f) in left.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            out.push('[');
            push_str(&mut out, s(f, "rule"));
            out.push(',');
            push_str(&mut out, s(f, "text"));
            out.push(']');
        }
        out.push(']');
        if let Some(o) = alt(name) {
            let a = findings(&meta(&gongmunapp::run(
                "check",
                text.as_bytes(),
                o.as_bytes(),
            )));
            out.push_str(",\n \"alt\":{\"options\":");
            out.push_str(o);
            out.push_str(",\"findings\":");
            record_findings(&mut out, &a);
            out.push('}');
        }
        out.push('}');
    }
    out.push_str("\n]}\n");
    out
}

#[test]
fn golden_json_matches_the_native_engine() {
    let path = root().join("apps/gongmun/tests/golden.json");
    let now = record();
    if std::env::var_os("GONGMUNAPP_RECORD").is_some() {
        std::fs::write(&path, &now).unwrap();
        println!("recorded {}", path.display());
        return;
    }
    let was =
        std::fs::read_to_string(&path).expect("golden.json (record with GONGMUNAPP_RECORD=1)");
    assert!(
        was == now,
        "apps/gongmun/tests/golden.json differs from the engine; review and re-record with GONGMUNAPP_RECORD=1"
    );
    let parsed = json::parse(&was).unwrap();
    println!(
        "fixtures: {} documents match golden.json",
        parsed.get("fixtures").unwrap().as_arr().unwrap().len()
    );
}

#[test]
fn hand_written_expectations() {
    let mut total = 0;
    for (name, text) in fixtures() {
        let (want, want_left, lines) = expected(&name);
        let fs = findings(&meta(&gongmunapp::run("check", text.as_bytes(), b"{}")));
        let got: Vec<(String, String)> = fs
            .iter()
            .map(|f| (s(f, "rule").to_string(), s(f, "text").to_string()))
            .collect();
        let want_owned: Vec<(String, String)> = want
            .iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect();
        assert_eq!(got, want_owned, "{name}: findings");
        total += got.len();
        for f in &fs {
            let (a, b) = (n(f, "start"), n(f, "end"));
            assert!(text.is_char_boundary(a) && text.is_char_boundary(b));
            assert_eq!(&text[a..b], s(f, "text"));
            let u0: usize = text[..a].chars().map(char::len_utf16).sum();
            assert_eq!(n(f, "u16_start"), u0, "{name}: UTF-16 start");
            assert!(!s(f, "message").is_empty() && !s(f, "source").is_empty());
        }

        let fixed = gongmunapp::run("fix", text.as_bytes(), b"{}");
        let fixed_text = String::from_utf8(fixed.data).unwrap();
        for l in &lines {
            assert!(
                fixed_text.split('\n').any(|x| x == *l),
                "{name}: fixed text lacks the line {l:?}\n{fixed_text}"
            );
        }
        // nothing fixable left; what is left needs a person
        let left = findings(&meta(&gongmunapp::run(
            "check",
            fixed_text.as_bytes(),
            b"{}",
        )));
        assert!(
            left.iter()
                .all(|f| f.get("fix").and_then(Json::as_str).is_none()),
            "{name}: fixable problems left after fixing everything"
        );
        let left_rules: Vec<&str> = left.iter().map(|f| s(f, "rule")).collect();
        assert_eq!(left_rules, want_left, "{name}: problems left for a person");
        // idempotent
        let again = gongmunapp::run("fix", fixed_text.as_bytes(), b"{}");
        assert_eq!(again.data, fixed_text.as_bytes(), "{name}: fix twice");
        assert_eq!(meta(&again).get("changed"), Some(&Json::Bool(false)));
        // line structure kept
        assert_eq!(
            text.matches('\n').count(),
            fixed_text.matches('\n').count(),
            "{name}: line count"
        );
        assert_eq!(
            text.matches("\r\n").count(),
            fixed_text.matches("\r\n").count(),
            "{name}: CRLF"
        );
        for (a, b) in text.split('\n').zip(fixed_text.split('\n')) {
            let lead = |l: &str| -> String {
                l.chars()
                    .take_while(|c| matches!(c, ' ' | '\t' | '\u{3000}'))
                    .collect()
            };
            assert_eq!(lead(a), lead(b), "{name}: indentation of {a:?}");
        }
    }
    println!(
        "expectations: 10 documents, {total} findings as written by hand, nothing fixable left after fixing, idempotent, indentation and line breaks kept"
    );
}

#[test]
fn settings_change_only_their_rule() {
    for (name, text) in fixtures() {
        let Some(o) = alt(&name) else { continue };
        let base = findings(&meta(&gongmunapp::run("check", text.as_bytes(), b"{}")));
        let with = findings(&meta(&gongmunapp::run(
            "check",
            text.as_bytes(),
            o.as_bytes(),
        )));
        let rule = if o.contains("petition") {
            "honorific"
        } else {
            "colon"
        };
        assert!(base.iter().any(|f| s(f, "rule") == rule), "{name}");
        assert!(with.is_empty(), "{name} with {o}: {with:?}");
        // the fixed text with the setting is the text itself
        let f = gongmunapp::run("fix", text.as_bytes(), o.as_bytes());
        assert_eq!(f.data, text.as_bytes(), "{name}: nothing to fix with {o}");
    }
    println!("settings: 민원 문서 모드 and 쌍점 양쪽 띄움 clear exactly their rule");
}

#[test]
fn one_at_a_time_reaches_nothing_fixable() {
    // the page's 하나씩 고치기: always the first fixable finding, until none
    for (name, text) in fixtures() {
        let mut cur = text.clone();
        for step in 0..200 {
            let fs = findings(&meta(&gongmunapp::run("check", cur.as_bytes(), b"{}")));
            let Some(f) = fs
                .iter()
                .find(|f| f.get("fix").and_then(Json::as_str).is_some())
            else {
                break;
            };
            let pick = format!(
                "{{\"pick\":[[{},{},\"{}\"]]}}",
                n(f, "start"),
                n(f, "end"),
                s(f, "rule")
            );
            let a = gongmunapp::run("apply", cur.as_bytes(), pick.as_bytes());
            assert_eq!(n(&meta(&a), "applied"), 1, "{name} step {step}");
            let next = String::from_utf8(a.data).unwrap();
            assert_ne!(next, cur, "{name} step {step}: no change");
            cur = next;
            assert!(step < 199, "{name}: does not settle");
        }
        let all = gongmunapp::run("fix", text.as_bytes(), b"{}");
        assert_eq!(
            cur.as_bytes(),
            all.data.as_slice(),
            "{name}: one at a time differs from fix all"
        );
    }
    println!("one at a time: every document reaches the fix-all text");
}
