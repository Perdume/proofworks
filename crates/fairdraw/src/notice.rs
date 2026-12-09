//! Plain Korean for the organizer and the participants: what kind of draw, the
//! announcement notice (약속 공지문), the result notice (결과 공지문), errors, checks and
//! warnings. Developer words (hash, SHA-256, NFC) stay out of the main text.

use drawproof::{Announcement, BeaconFormat, Draw, Error, Kind, Outcome, hex};

/// The first 16 hex digits of a fingerprint in groups of four: `b97d 2b00 1efd c899`.
/// SPEC.md 9.3: 16 digits are enough to tie a record to the announcement.
pub fn short(h: &[u8; 32]) -> String {
    let x = hex(h);
    format!("{} {} {} {}", &x[0..4], &x[4..8], &x[8..12], &x[12..16])
}

/// What the draw decides, in one line: `12명 중 3명 당첨 (뽑힌 순서대로)`.
pub fn kind_line(a: &Announcement) -> String {
    let m = a.roster_count;
    match &a.kind {
        Kind::Pick(k) => format!("{m}명 중 {k}명 당첨 (뽑힌 순서대로)"),
        Kind::Order => format!("{m}명 전체 순서 정하기"),
        Kind::Tiers(t) => {
            let parts: Vec<String> = t.iter().map(|t| format!("{} {}명", t.label, t.size)).collect();
            format!("{m}명 중 등수별 당첨: {}", parts.join(", "))
        }
        Kind::Groups(g) => {
            let (q, r) = (m / g, m % g);
            if r == 0 {
                format!("{m}명을 {g}개 조로 나누기 (조마다 {q}명)")
            } else {
                format!("{m}명을 {g}개 조로 나누기 (앞의 {r}개 조 {}명, 나머지 {q}명)", q + 1)
            }
        }
        Kind::Assign => {
            let n = a.slots.map_or(0, |s| s.0);
            if n >= m {
                format!("{m}명에게 자리 {n}개 중 하나씩 배정")
            } else {
                format!("{m}명 중 {n}명에게 자리 배정, 나머지 {}명은 대기 순번", m - n)
            }
        }
    }
}

/// How the public value takes part, in one line.
pub fn beacon_line(a: &Announcement) -> String {
    match (a.beacon_format, &a.beacon) {
        (BeaconFormat::None, _) | (_, None) => {
            String::from("없음 (주최자의 비밀만으로 정해져요. 모두가 주최자를 믿는 경우에만 쓰세요)")
        }
        (BeaconFormat::Numbers, Some(b)) => format!("{b} (숫자만 씀)"),
        (BeaconFormat::Text, Some(b)) => format!("{b} (글자 그대로)"),
    }
}

/// The announcement notice: what to post before the draw (with the roster file).
pub fn announcement(a: &Announcement) -> String {
    let fp = a.sha256();
    let mut s = String::new();
    s.push_str(&format!("[추첨 약속] {}\n", a.title));
    for n in &a.notes {
        s.push_str(&format!("· {n}\n"));
    }
    s.push_str(&format!("· 추첨 방법: {}\n", kind_line(a)));
    if let Some((n, h)) = a.slots {
        s.push_str(&format!("· 자리 목록: {n}개 (목록 지문 {})\n", short(&h)));
    }
    s.push_str(&format!("· 섞는 데 쓸 공개 값: {}\n", beacon_line(a)));
    s.push_str(&format!("· 약속 번호: {}\n", short(&fp)));
    s.push_str(&format!("· 명단 지문: {} ({}명)\n", short(&a.roster_sha256), a.roster_count));
    s.push('\n');
    s.push_str("이 추첨은 결과를 아무도 미리 정할 수 없게 진행합니다.\n");
    s.push_str("1. 지금: 명단과 추첨 방법, 주최자만 아는 비밀을 이 약속 번호로 묶어 공지합니다. 이후에는 명단도 비밀도 바꿀 수 없습니다.\n");
    if a.beacon_format != BeaconFormat::None {
        s.push_str("2. 추첨 날: 아직 아무도 모르는 공개 값이 나오면, 주최자가 비밀을 공개하고 둘을 섞어 결과를 냅니다.\n");
    } else {
        s.push_str("2. 추첨 날: 주최자가 비밀을 공개하고 그것으로 결과를 냅니다.\n");
    }
    s.push_str("3. 결과와 함께 검증 기록을 공개합니다. 누구나 '공정한 추첨기' 파일의 '결과 확인'에 붙여 넣어 같은 결과가 나오는지, 약속 번호가 이 공지와 같은지 확인할 수 있습니다.\n");
    s.push_str("명단(첨부)에 빠지거나 잘못된 이름이 있으면 추첨 전에 알려 주세요.\n");
    s.push('\n');
    s.push_str("== 약속 내용 (기계 확인용, 고치지 마세요) ==\n");
    s.push_str(&a.text());
    s.push_str(&format!("약속 번호 전체: {}\n", hex(&fp)));
    s
}

/// The result in plain lines: `1. 한예준` or `1조: 조은우, 정유나` or `한예준 → B1-01`.
pub fn result_lines(d: &Draw) -> Vec<String> {
    let e = d.roster.entries();
    let name = |i: u32| e[i as usize].as_str();
    match &d.outcome {
        Outcome::Ranked(p) => p.iter().enumerate().map(|(r, &i)| format!("{}. {}", r + 1, name(i))).collect(),
        Outcome::Grouped(g) => {
            let tiers = matches!(d.announcement.kind, Kind::Tiers(_));
            g.iter()
                .map(|g| {
                    let who: Vec<&str> = g.members.iter().map(|&i| name(i)).collect();
                    if tiers {
                        format!("{}: {}", g.label, who.join(", "))
                    } else {
                        format!("{}조: {}", g.label, who.join(", "))
                    }
                })
                .collect()
        }
        Outcome::Assigned { pairs, waitlist, .. } => {
            let s = d.slots.as_ref().map(|s| s.entries()).unwrap_or(&[]);
            let mut v: Vec<String> = pairs.iter().map(|&(i, j)| format!("{} → {}", name(i), s[j as usize])).collect();
            for (w, &i) in waitlist.iter().enumerate() {
                v.push(format!("{} → 대기 {}번", name(i), w + 1));
            }
            v
        }
    }
}

/// The result notice: the result, then the whole record (last, so that pasting the whole
/// notice into the checker works).
pub fn result(d: &Draw) -> String {
    let a = &d.announcement;
    let mut s = String::new();
    s.push_str(&format!("[추첨 결과] {}\n", a.title));
    s.push_str(&format!("· 추첨 방법: {}\n", kind_line(a)));
    if let Some(v) = &d.beacon_value {
        s.push_str(&format!("· 공개 값: {v} ({})\n", a.beacon.as_deref().unwrap_or("")));
    }
    s.push_str(&format!("· 약속 번호: {} (추첨 전 공지와 같은지 확인하세요)\n", short(&a.sha256())));
    s.push('\n');
    for l in result_lines(d) {
        s.push_str(&l);
        s.push('\n');
    }
    s.push('\n');
    s.push_str("확인하는 법: 아래 검증 기록 전체를 '공정한 추첨기' 파일의 '결과 확인'에 붙여 넣고, 추첨 전에 공지된 약속 번호를 넣으세요. 누가 계산해도 같은 결과가 나옵니다.\n");
    s.push('\n');
    s.push_str(&d.record());
    s
}

fn what(w: &str) -> &str {
    match w {
        "roster" => "명단",
        "slots" => "자리 목록",
        "title" => "추첨 이름",
        "note" => "메모",
        "notes" => "메모 줄",
        "tier label" => "등수 이름",
        "tier size" => "등수별 인원",
        "tiers" => "등수",
        "winners in all tiers" => "모든 등수의 당첨 인원 합",
        "public value description" => "공개 값 설명",
        "public value" => "공개 값",
        "secret" => "비밀",
        "count" => "당첨 인원",
        "groups" => "조 수",
        "roster-count" => "명단 인원",
        "slots-count" => "자리 수",
        other => other,
    }
}

/// An engine error in plain Korean.
pub fn error(e: &Error) -> String {
    match e {
        Error::Utf8 { what: w, .. } => format!("{}: 글자를 읽을 수 없는 부분이 있어요", what(w)),
        Error::Empty { what: w } => format!("{}이(가) 비어 있어요", what(w)),
        Error::TooMany { what: w, max } => format!("{}: {max}줄까지 쓸 수 있어요", what(w)),
        Error::TooLong { what: w, line: 0, .. } => format!("{}이(가) 너무 길어요", what(w)),
        Error::TooLong { what: w, line, .. } => format!("{} {line}번째 줄이 너무 길어요", what(w)),
        Error::Control { what: w, line: 0, .. } => format!("{}에 보이지 않는 제어 문자가 있어요", what(w)),
        Error::Control { what: w, line, .. } => format!("{} {line}번째 줄에 보이지 않는 제어 문자가 있어요", what(w)),
        Error::NotClean { what: w, line } => format!("{} {line}번째 줄의 띄어쓰기나 빈 줄이 기록 형식과 달라요", what(w)),
        Error::SecretChar { .. } => String::from("비밀에는 영문·숫자·기호만 쓸 수 있어요 (띄어쓰기 없이)"),
        Error::Range { what: w, value, min, max } => {
            if min > max {
                format!("{}: {value}은(는) 쓸 수 없어요", what(w))
            } else {
                format!("{}: {value}은(는) 쓸 수 없어요 ({min}~{max})", what(w))
            }
        }
        Error::TooManyLines { what: w, max } => format!("{}: {max}개까지 쓸 수 있어요", what(w)),
        Error::Slots { needed: true } => String::from("자리 배정에는 자리 목록이 필요해요"),
        Error::Slots { needed: false } => String::from("자리 목록은 자리 배정에서만 써요"),
        Error::UnexpectedBeaconValue => String::from("이 추첨은 공개 값 없이 약속했어요. 공개 값을 지워 주세요"),
        Error::MissingBeaconValue => String::from("약속한 공개 값을 넣어 주세요"),
        Error::BeaconDescription { needed: true } => String::from("어떤 공개 값을 쓸지 적어 주세요 (예: 날짜와 로또 회차)"),
        Error::BeaconDescription { needed: false } => String::from("공개 값을 쓰지 않으면 설명도 비워 주세요"),
        Error::BeaconNoNumbers => String::from("공개 값에 숫자가 없어요"),
        Error::ListMismatch { what: w, expected_len, found_len, .. } => format!(
            "{}이(가) 약속한 것과 달라요 (약속 {expected_len}개, 지금 {found_len}개{})",
            what(w),
            if expected_len == found_len { ", 내용이 다름" } else { "" }
        ),
        Error::CommitmentMismatch => String::from("비밀이 약속 번호와 맞지 않아요"),
        Error::Syntax { line, why } => format!("{line}번째 줄 형식이 맞지 않아요 ({why})"),
    }
}

/// A verification check's name and what it means, in plain Korean.
pub fn check_label(id: &str) -> (&'static str, &'static str) {
    match id {
        "format" => ("기록 형식", "검증 기록이 정해진 형식대로 쓰였어요"),
        "announcement-hash" => ("약속 내용", "약속 내용(명단 지문, 방법, 비밀의 지문, 공개 값)이 약속 번호와 맞아요"),
        "roster-hash" => ("명단", "기록 속 명단이 약속한 명단과 한 글자도 다르지 않아요"),
        "slots-hash" => ("자리 목록", "기록 속 자리 목록이 약속한 목록과 같아요"),
        "commitment" => ("비밀", "공개된 비밀이 추첨 전에 약속한 그 비밀이에요"),
        "beacon-value" => ("공개 값", "공개 값이 정해진 형식으로 적혀 있어요"),
        "seed" => ("씨앗", "약속 번호·비밀·공개 값을 섞은 씨앗을 다시 계산해도 같아요"),
        "result" => ("결과", "씨앗으로 다시 뽑아 보니 기록과 똑같은 결과가 나왔어요"),
        "published" => ("공지된 약속 번호", "추첨 전에 공지된 약속 번호와 이 기록의 약속 번호가 같아요"),
        _ => ("확인", ""),
    }
}

/// What failing a check means, in plain Korean.
pub fn check_failed(id: &str) -> &'static str {
    match id {
        "format" => "검증 기록의 형식이 맞지 않아요. 일부가 빠졌거나 고쳐졌어요",
        "announcement-hash" => "약속 내용이 기록에 적힌 약속 번호와 맞지 않아요. 약속 내용이 고쳐졌어요",
        "roster-hash" => "명단이 약속한 명단과 달라요. 이름이 바뀌었거나 빠지거나 더해졌어요",
        "slots-hash" => "자리 목록이 약속한 목록과 달라요",
        "commitment" => "공개된 비밀이 약속한 비밀이 아니에요",
        "beacon-value" => "공개 값이 정해진 형식으로 적혀 있지 않아요",
        "seed" => "씨앗이 약속 번호·비밀·공개 값으로 계산한 값과 달라요",
        "result" => "다시 뽑은 결과가 기록의 결과와 달라요. 결과가 고쳐졌어요",
        "published" => "추첨 전에 공지된 약속 번호와 달라요. 다른 약속으로 만든 기록이에요",
        _ => "맞지 않아요",
    }
}

/// A verification warning in plain Korean.
pub fn warning(code: &str) -> &'static str {
    match code {
        "no-beacon" => "공개 값 없이 뽑았어요. 주최자가 비밀을 여러 번 바꿔 보며 결과를 고를 수 있었으니, 주최자를 모두가 믿는 경우에만 받아들이세요",
        "short-secret" => "비밀이 짧아요. 짧은 비밀은 추첨 전에 다른 사람이 맞혀 결과를 미리 알 수 있어요",
        "duplicates" => "명단에 같은 이름이 두 번 이상 있어요. 번호(#)로 구별하세요",
        "not-nfc" => "명단 글자 일부가 표준과 다른 방식으로 적혀 있어요 (다른 프로그램이 만든 기록)",
        "repaired" => "줄바꿈이나 공백, 자모가 풀린 글자처럼 메신저가 바꾼 부분을 되돌려 읽었어요",
        _ => "",
    }
}
