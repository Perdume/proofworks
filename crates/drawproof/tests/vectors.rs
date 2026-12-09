//! SPEC.md's examples (made by the Python reference) are made byte for byte by the engine,
//! from the same typed inputs, and verify.
use drawproof::*;

fn spec_blocks() -> Vec<(String, String)> {
    let spec = std::fs::read_to_string("SPEC.md").expect("SPEC.md");
    let mut out = Vec::new();
    let mut rest = spec.as_str();
    while let Some(i) = rest.find("<!-- vector ") {
        let after = &rest[i + 12..];
        let name_end = after.find(" -->\n```text\n").expect("vector marker");
        let name = after[..name_end].to_string();
        let body = &after[name_end + 13..];
        let end = body.find("```\n").expect("closing fence");
        out.push((name, body[..end].to_string()));
        rest = &body[end..];
    }
    out
}

const LOTTO: &str = "2027-01-09 동행복권 로또 6/45 당첨번호 6개와 보너스 번호 (예시 값)";

struct Input {
    title: &'static str,
    notes: &'static [&'static str],
    kind: Kind,
    roster: String,
    slots: Option<&'static str>,
    secret: &'static str,
    beacon_format: BeaconFormat,
    beacon: &'static str,
    value: &'static str,
}

fn inputs(name: &str) -> Input {
    let lotto_value = "3, 11, 19, 27, 35, 42 + 보너스 7";
    match name {
        "pick" => Input {
            title: "2026 송년회 경품 추첨",
            notes: &["2027-01-09 20:00 3층 회의실, 진행 총무팀"],
            kind: Kind::Pick(3),
            roster: "김민수\n이서연\n박지훈\n최유진\n정하은\n강도윤\n조서윤\n윤지호\n장하준\n임수아\n한예준\n오지민\n".into(),
            slots: None,
            secret: "5f0c2a7e9b4d1386e2a0c7f4b9d3e518",
            beacon_format: BeaconFormat::Numbers,
            beacon: LOTTO,
            value: lotto_value,
        },
        "order" => Input {
            title: "동아리 발표 순서",
            notes: &[],
            kind: Kind::Order,
            roster: "1조 로봇팔\n2조 날씨 앱\n3조 급식 설문\n4조 화분 센서\n5조 도서 추천\n6조 버스 알림\n".into(),
            slots: None,
            secret: "c41d7e0b9a2f5836",
            beacon_format: BeaconFormat::None,
            beacon: "",
            value: "",
        },
        "groups" => Input {
            title: "신입 연수 조 편성",
            notes: &[],
            kind: Kind::Groups(3),
            roster: "\u{feff}김하늘\r\n  이준서 \r\n박서진\r\n최도현\r\n\r\n정유나\r\n강민재\r\n조은우\r\n윤서아\r\n장태윤\r\n임채원\r\n".into(),
            slots: None,
            secret: "8e1f3a6c0d9b2475a1c6e3f8b0d4972c",
            beacon_format: BeaconFormat::Text,
            beacon: "2027-01-02 09:00 KST 이후 첫 비트코인 블록의 해시 (예시 값)",
            value: "00000000000000000001A7C4E2B9D06F53C8A1E7B4D2F9063C5E8A1B7D4F2C90",
        },
        "tiers" => Input {
            title: "아파트 입주민 경품",
            notes: &["1등 상품권 30만원, 2등 10만원, 3등 3만원"],
            kind: Kind::Tiers(vec![
                Tier { size: 1, label: "1등".into() },
                Tier { size: 2, label: "2등".into() },
                Tier { size: 3, label: "3등".into() },
            ]),
            roster: [101, 102, 103]
                .iter()
                .flat_map(|d| [101, 102, 201, 202, 301].map(|h| format!("{d}동 {h}호\n")))
                .collect(),
            slots: None,
            secret: "2b7e151628aed2a6abf7158809cf4f3c",
            beacon_format: BeaconFormat::Numbers,
            beacon: "2027-01-08 코스피 종가 (예시 값)",
            value: "2,612.31",
        },
        "assign-waitlist" => Input {
            title: "지하주차장 지정석 배정",
            notes: &["지정석 5면, 신청 7세대; 못 받은 세대는 대기 순번"],
            kind: Kind::Assign,
            roster: "101동 1203호\n101동 704호\n102동 1501호\n102동 302호\n103동 905호\n103동 1102호\n104동 201호\n".into(),
            slots: Some("B1-01\nB1-02\nB1-03\nB2-11\nB2-12\n"),
            secret: "a9f3c2e17b5d0846c3e9f1a27b5d8046",
            beacon_format: BeaconFormat::Numbers,
            beacon: LOTTO,
            value: lotto_value,
        },
        "assign-flats" => Input {
            title: "임대주택 동호수 추첨",
            notes: &[],
            kind: Kind::Assign,
            roster: "김민수\n이서연\n박지훈\n최유진\n".into(),
            slots: Some("201동 101호\n201동 102호\n201동 201호\n201동 202호\n201동 301호\n201동 302호\n"),
            secret: "e4d909c290d0fb1ca068ffaddf22cbd0",
            beacon_format: BeaconFormat::Numbers,
            beacon: LOTTO,
            value: lotto_value,
        },
        _ => panic!("no inputs for vector {name}"),
    }
}

fn make(name: &str) -> Draw {
    let i = inputs(name);
    let roster = Roster::parse(&i.roster).unwrap();
    let slots = i.slots.map(|s| Roster::parse_as("slots", s).unwrap());
    let plan = Plan {
        title: i.title.into(),
        notes: i.notes.iter().map(|s| s.to_string()).collect(),
        kind: i.kind,
        beacon_format: i.beacon_format,
        beacon: i.beacon.into(),
    };
    let a = Announcement::new(&plan, &roster, slots.as_ref(), commitment(i.secret).unwrap()).unwrap();
    Draw::new(&a, &roster, slots.as_ref(), i.secret, Some(i.value)).unwrap()
}

fn trace(pick: &Draw) -> String {
    let seed = pick.seed;
    let mut s = Stream::new(seed);
    let mut out = vec![
        format!("seed {}", hex(&seed)),
        String::new(),
        "c  number (hex)      i  n   number mod n  j".into(),
        "-- ----------------  -  --  ------------  --".into(),
    ];
    let mut a: Vec<u64> = (0..12).collect();
    for i in 0..3u64 {
        let n = 12 - i;
        loop {
            let c = s.used();
            let x = s.next_u64();
            match reduce(x, n) {
                Some(v) => {
                    let j = i + v;
                    out.push(format!("{c:<2} {x:016x}  {i}  {n:<2}  {v:<12}  {j}"));
                    a.swap(i as usize, j as usize);
                    break;
                }
                None => out.push(format!("{c:<2} {x:016x}  {i}  {n:<2}  rejected")),
            }
        }
    }
    out.push(String::new());
    out.push(format!("winners (0-based): {:?}", &a[..3]));
    out.push(String::new());
    out.push("uniform(2^63 + 1) on a fresh stream of the same seed: limit = 2^63 + 1".into());
    let n = (1u64 << 63) + 1;
    let mut s = Stream::new(seed);
    loop {
        let c = s.used();
        let x = s.next_u64();
        match reduce(x, n) {
            Some(v) => {
                out.push(format!("{c:<2} {x:016x}  accepted, value {v}"));
                break;
            }
            None => out.push(format!("{c:<2} {x:016x}  rejected (not below the limit)")),
        }
    }
    out.join("\n") + "\n"
}

#[test]
fn spec_examples() {
    let blocks = spec_blocks();
    assert_eq!(blocks.len(), 7, "SPEC.md vector blocks");
    let mut names = Vec::new();
    for (name, body) in &blocks {
        if name == "trace" {
            assert_eq!(&trace(&make("pick")), body, "SPEC.md trace");
            continue;
        }
        let d = make(name);
        assert_eq!(&d.record(), body, "SPEC.md vector {name}");
        let v = verify(body);
        assert!(v.ok, "{name}: {:?}", v.checks);
        assert_eq!(v.draw.unwrap(), d);
        names.push(name.as_str());
    }
    // pick is the start of order for the same seed (SPEC 7); the trace's winners are the record's.
    let Outcome::Ranked(w) = make("pick").outcome else { panic!() };
    assert_eq!(w, [10, 1, 7]);
    println!("vectors: SPEC.md examples {} and the stream trace made byte for byte", names.join(", "));
}
