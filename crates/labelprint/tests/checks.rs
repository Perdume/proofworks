//! The notes: every postcode prefix against the region table, every rule on a row made to
//! trigger it and on nothing else, a clean list of every 시·도 with no note, particles.

mod common;
use common::*;
use labelprint::check::{eun, euro};
use labelprint::jv;
use labelprint::region::{self, Postcode, Region};

#[test]
fn every_two_digit_prefix() {
    // the table in region.rs, written out once more from research/labelprint/README.md
    let want: &[(u32, u32, &str)] = &[
        (1, 9, "서울"),
        (10, 20, "경기"),
        (21, 23, "인천"),
        (24, 26, "강원"),
        (27, 29, "충북"),
        (30, 30, "세종"),
        (31, 33, "충남"),
        (34, 35, "대전"),
        (36, 40, "경북"),
        (41, 43, "대구"),
        (44, 45, "울산"),
        (46, 49, "부산"),
        (50, 53, "경남"),
        (54, 56, "전북"),
        (57, 60, "전남"),
        (61, 62, "광주"),
        (63, 63, "제주"),
    ];
    for two in 0..100u32 {
        let expect = want.iter().find(|(a, b, _)| (*a..=*b).contains(&two)).map(|w| w.2);
        assert_eq!(region::region_of_prefix(two).map(Region::name), expect, "{two:02}");
        let code = format!("{two:02}123");
        match (region::postcode(&code), expect) {
            (Postcode::Valid(c, r), Some(name)) => assert_eq!((c.as_str(), r.name()), (code.as_str(), name)),
            (Postcode::Unknown(c), None) => assert_eq!(c, code),
            (p, e) => panic!("{code}: {p:?} {e:?}"),
        }
    }
}

#[test]
fn postcode_shapes() {
    assert_eq!(region::postcode(""), Postcode::Empty);
    assert_eq!(region::postcode(" 06234 "), Postcode::Valid("06234".into(), Region::Seoul));
    assert_eq!(region::postcode("(06234)"), Postcode::Valid("06234".into(), Region::Seoul));
    assert_eq!(region::postcode("우)48058"), Postcode::Valid("48058".into(), Region::Busan));
    assert_eq!(region::postcode("6234"), Postcode::LostZero("06234".into(), Region::Seoul));
    assert_eq!(region::postcode("135-080"), Postcode::Old("135-080".into()));
    assert_eq!(region::postcode("135080"), Postcode::Old("135080".into()));
    assert_eq!(region::postcode("99999"), Postcode::Unknown("99999".into()));
    for bad in ["06-234", "0623", "062345a", "서울", "1234567", "12 345"] {
        assert!(matches!(region::postcode(bad), Postcode::Bad(_) | Postcode::Old(_) | Postcode::LostZero(..)), "{bad}");
    }
    assert!(matches!(region::postcode("0623"), Postcode::Bad(_)), "0 + 0623 = 00623: no such prefix");
}

#[test]
fn address_regions() {
    for (a, want) in [
        ("서울 강남구 테헤란로 1", Some("서울")),
        ("서울시 강남구", Some("서울")),
        ("광주광역시 북구 용봉로 77", Some("광주")),
        ("광주 북구 용봉로 77", Some("광주")),
        ("광주시 오포읍 문형리", Some("경기")),
        ("광주시 어딘가", None),
        ("제주시 문연로 6", Some("제주")),
        ("전남광주통합특별시 북구 용봉로 77", Some("전남광주")),
        ("광주특별시 북구 용봉로 77", Some("전남광주")),
        ("강원도 춘천시 중앙로 1", Some("강원")),
        ("수원시 영통구 도청로 30", None),
        ("", None),
    ] {
        assert_eq!(region::address_region(a).map(|(r, _)| r.name()), want, "{a}");
    }
}

fn notes(csv: &str) -> Vec<(String, i64)> {
    let (v, _) = run("read", csv.as_bytes(), "{\"name\":\"a.csv\"}");
    assert_eq!(err(&v), None);
    rules(&v)
}

#[test]
fn a_clean_list_of_every_region_has_no_note() {
    let rows = [
        ("04524", "서울특별시 중구 세종대로 110"),
        ("16508", "경기도 수원시 영통구 도청로 30"),
        ("21554", "인천광역시 남동구 정각로 29"),
        ("24266", "강원특별자치도 춘천시 중앙로 1"),
        ("28515", "충청북도 청주시 상당구 상당로 82"),
        ("30151", "세종특별자치시 한누리대로 2130"),
        ("32255", "충청남도 홍성군 홍북읍 충남대로 21"),
        ("35242", "대전광역시 서구 둔산로 100"),
        ("36759", "경상북도 안동시 풍천면 도청대로 455"),
        ("41911", "대구광역시 중구 공평로 88"),
        ("43100", "대구광역시 군위군 군위읍 군청로 200"),
        ("44675", "울산광역시 남구 중앙로 201"),
        ("47545", "부산광역시 연제구 중앙대로 1001"),
        ("51154", "경상남도 창원시 의창구 중앙대로 300"),
        ("54968", "전북특별자치도 전주시 완산구 효자로 225"),
        ("61945", "전남광주통합특별시 서구 내방로 111"),
        ("58564", "전남광주통합특별시 무안군 삼향읍 오룡길 1"),
        ("63122", "제주특별자치도 제주시 문연로 6"),
        ("22382", "인천광역시 영종구 영종대로 85"),
    ];
    let mut csv = String::from("이름,우편번호,주소\n");
    for (i, (c, a)) in rows.iter().enumerate() {
        csv.push_str(&format!("사람{i},{c},{a}\n"));
    }
    assert_eq!(notes(&csv), vec![]);
}

#[test]
fn each_rule_on_its_row() {
    let csv = "이름,우편번호,주소\n\
        가,135-080,서울특별시 강남구 역삼동 1\n\
        나,99123,서울특별시 강남구 테헤란로 1\n\
        다,0623,서울특별시 강남구 테헤란로 1\n\
        라,48058,서울특별시 강남구 테헤란로 1\n\
        마,39009,경상북도 군위군 군위읍 군청로 200\n\
        바,39009,대구광역시 군위군 군위읍 군청로 200\n\
        사,61945,광주광역시 서구 내방로 111\n\
        아,22311,인천광역시 중구 제물량로 1\n\
        자,22382,인천광역시 중구 영종대로 85\n\
        차,22382,인천광역시 서구 검단로 1\n\
        카,6234,서울특별시 강남구 테헤란로 1\n\
        ,06234,서울특별시 강남구 테헤란로 1\n\
        타,,서울특별시 강남구 테헤란로 1\n\
        파,06234,\n\
        가,135-080,서울특별시 강남구 역삼동 1\n\
        하,43100,경상북도 군위군 군위읍 군청로 200\n";
    let got = notes(csv);
    let want: Vec<(String, i64)> = [
        ("old-postcode", 2),
        ("bad-postcode", 3),
        ("bad-postcode", 4),
        ("region-mismatch", 5),
        ("area-moved", 6),
        ("area-moved", 7),
        ("new-postcode-area", 10),
        ("new-postcode-area", 11),
        ("missing-address", 15),
        ("old-postcode", 16),
        ("renamed-area", 8),
        ("renamed-area", 9),
        ("lost-zero", 12),
        ("missing-name", 13),
        ("missing-postcode", 14),
        ("duplicate", 16),
        ("area-moved", 17),
    ]
    .iter()
    .map(|(r, n)| (r.to_string(), *n))
    .collect();
    // severity first (medium, then low), then row
    let mut want_sorted = want.clone();
    want_sorted.sort_by_key(|(r, n)| (std::cmp::Reverse(labelprint::check::severity(r)), *n, r.clone()));
    assert_eq!(got, want_sorted);
}

#[test]
fn the_same_person_at_the_same_address() {
    let dup = |rows: &str| -> Vec<i64> {
        let csv = format!("회사,담당자,주소,상세주소\n{rows}");
        let (v, _) = run("read", csv.as_bytes(), "{\"name\":\"a.csv\"}");
        let mut noted: Vec<i64> = rules(&v).into_iter().filter(|(r, _)| r == "duplicate").map(|(_, n)| n).collect();
        noted.sort();
        // what the note says and what --skip-duplicates leaves out are the same rows
        let (v, _) = run("layout", csv.as_bytes(), "{\"name\":\"a.csv\",\"boxes\":true,\"skip_duplicates\":true}");
        let kept: Vec<i64> = jv::arr_of(&v, "boxes").iter().map(|b| n(b, "row")).collect();
        let all = csv.lines().count() as i64;
        assert_eq!((2..=all).filter(|r| !kept.contains(r)).collect::<Vec<_>>(), noted, "{rows}");
        noted
    };
    const A: &str = "서울특별시 강남구 테헤란로 123";
    // another company in the building, another house number, another floor
    assert_eq!(dup(&format!("가나상사,인사담당자,{A},\n다라물산,인사담당자,{A},\n")), vec![]);
    assert_eq!(dup(&format!("가나상사,인사담당자,{A},\n가나상사,인사담당자,서울특별시 강남구 테헤란로 12-3,\n")), vec![]);
    assert_eq!(dup("가나상사,김민준,세종대로 1,10호\n가나상사,김민준,세종대로 11,0호\n"), vec![]);
    // the same, however it is spaced, punctuated, split or capitalised
    assert_eq!(dup(&format!("가나 상사,Kim Minsu,{A},101동 202호\n가나상사,KIM MINSU,\"서울특별시 강남구 테헤란로123, 101동 202호\",\n")), vec![3]);
    assert_eq!(dup("가나상사,김민준,세종대로 12-3,\n가나상사,김민준,세종대로 12–3,\n가나상사,김민준,세종대로 12 - 3,\n"), vec![3, 4]);
}

#[test]
fn parts_of_the_address_in_other_columns() {
    let told = |csv: &str| -> Option<String> {
        let (v, _) = run("read", csv.as_bytes(), "{\"name\":\"a.csv\"}");
        jv::arr_of(&v, "findings").iter().find(|f| s(f, "rule") == "labelprint/address-parts").map(|f| s(f, "message"))
    };
    let m = told("이름,주소,동,호\n김민준,서울특별시 강남구 테헤란로 123,3,202\n이서연,서울특별시 강남구 테헤란로 123,,\n박도윤,서울특별시 강남구 테헤란로 123,103,1502\n").unwrap();
    assert!(m.contains("‘동’, ‘호’ 열") && m.contains("2줄"), "{m}");
    let m = told("이름,주소,동,호\n김민준,서울특별시 강남구 테헤란로 123,3동,202호\n").unwrap();
    assert!(m.contains(" ‘호’ 열"), "3동 is printed as the rest of the address: {m}");
    let m = told("성명,우편번호,시/도,시군구명,도로명,건물번호,상세주소\n김민준,06234,서울특별시,강남구,테헤란로,123,101동 202호\n").unwrap();
    assert!(m.contains("‘시/도’, ‘시군구명’, ‘건물번호’ 열") && m.contains("1줄"), "{m}");
    let m = told("이름,시도,주소\n김민준,경기도,수원시 영통구 도청로 30\n").unwrap();
    assert!(m.contains("‘시도’ 열"), "{m}");
    // the address has them, or needs no more
    assert_eq!(told("이름,시도,주소,동,호\n김민준,서울,서울특별시 강남구 테헤란로 123 101동 202호,101,202호\n"), None);
    assert_eq!(told("이름,주소,동,호\n김민준,서울특별시 강남구 테헤란로 123 101-202,101,202\n"), None);
    assert_eq!(told("이름,주소,읍면동\n김민준,서울특별시 강남구 테헤란로 123,역삼동\n"), None);
}

#[test]
fn no_postcode_column_is_one_note() {
    let v = notes("이름,주소\n김민준,서울특별시 강남구 테헤란로 1\n이서연,부산광역시 해운대구 센텀중앙로 79\n");
    assert_eq!(v, vec![("missing-postcode".to_string(), 0)]);
}

#[test]
fn particles() {
    for (w, e, r) in [
        ("06234", "는", "로"),
        ("135-080", "은", "으로"),
        ("04521", "은", "로"),
        ("43107", "은", "로"),
        ("43108", "은", "로"),
        ("43103", "은", "으로"),
        ("서울", "은", "로"),
        ("부산", "은", "으로"),
        ("대구", "는", "로"),
        ("세종", "은", "으로"),
        ("경기", "는", "로"),
    ] {
        assert_eq!((eun(w), euro(w)), (e, r), "{w}");
    }
}
