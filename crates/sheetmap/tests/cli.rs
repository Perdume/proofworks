//! The `sheetmap` command: run, check, explain, fmt, value, and its exit codes.

use std::process::{Command, Output};

const EX: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/examples");

fn sheetmap(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sheetmap")).args(args).output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8(b.to_vec()).unwrap()
}

#[test]
fn run_writes_the_form_and_warns() {
    let out = sheetmap(&["run", &format!("{EX}/recipes/courier.json"), &format!("{EX}/orders.csv")]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(
        text(&out.stdout),
        "받는분,받는분 전화,우편번호,주소,품목,수량,배송 메시지,주문번호\r\n\
         김영희,010-9876-5432,48058,부산광역시 해운대구 센텀중앙로 79 101동 1203호,귤 10kg 특품,1,-,2026120900001\r\n\
         \"이철수, 박민지\",02-312-3456,135-080,대전 서구 둔산로 100,감 2kg,1000,부재 시 경비실,2026120900002\r\n\
         홍길동,010-1234-5678,06236,서울특별시 강남구 테헤란로 152 12층,사과 3kg,2,문 앞에 놓아 주세요,2026120900003\r\n\
         홍길동,010-1234-5678,06236,서울특별시 강남구 테헤란로 152 12층,배 5kg,2,문 앞에 놓아 주세요,2026120900003\r\n"
    );
    let err = text(&out.stderr);
    assert!(err.contains("2번째 줄 '우편번호' 값 '135-080'"), "{err}");
    assert!(err.contains("5줄 → 4줄, 정리 못 한 값 1개"), "{err}");
    // --strict turns a warning into exit code 1; -o writes a file, TSV by extension
    let dir = std::env::temp_dir().join(format!("sheetmap-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let o = dir.join("market.tsv");
    let out = sheetmap(&[
        "run",
        &format!("{EX}/recipes/market.json"),
        &format!("{EX}/orders.csv"),
        "-o",
        o.to_str().unwrap(),
        "--strict",
        "--bom",
    ]);
    assert_eq!(out.status.code(), Some(1));
    let written = std::fs::read_to_string(&o).unwrap();
    assert!(written.starts_with("\u{feff}주문일자\t수취인\t휴대폰"), "{written}");
    assert!(written.contains("\n20261209\t김영희\t01098765432\t48058\t"), "{written}");
    // a TSV source by extension, read back
    let out = sheetmap(&["run", &format!("{EX}/recipes/ledger.json"), o.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(
        text(&out.stderr).contains("원본 표에 이 열이 없어요: 주문번호, 상품명, 주문일시, 주문상태"),
        "{}",
        text(&out.stderr)
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn check_explain_fmt() {
    let out = sheetmap(&["check", &format!("{EX}/recipes/courier.json")]);
    assert_eq!(out.status.code(), Some(0));
    assert_eq!(text(&out.stdout), "레시피 버전 1: 출력 열 8개, 줄 단계 4개, 읽는 원본 열 11개\n");
    let out = sheetmap(&["explain", &format!("{EX}/recipes/courier.json")]);
    assert!(text(&out.stdout).starts_with("줄 정리: '주문상태' 값이 '취소'인 줄은 뺌\n"));
    for r in ["courier", "market", "ledger"] {
        let path = format!("{EX}/recipes/{r}.json");
        let out = sheetmap(&["fmt", &path]);
        assert_eq!(text(&out.stdout), std::fs::read_to_string(&path).unwrap(), "{r} is not in canonical form");
    }
    let dir = std::env::temp_dir().join(format!("sheetmap-cli2-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let bad = dir.join("v2.json");
    std::fs::write(&bad, r#"{"version":2,"columns":[]}"#).unwrap();
    let out = sheetmap(&["check", bad.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(2));
    assert!(text(&out.stderr).contains("모르는 레시피 버전이에요(2)"));
    std::fs::write(&bad, [0xb0u8, 0xa1]).unwrap();
    let out = sheetmap(&["check", bad.to_str().unwrap()]);
    assert!(text(&out.stderr).contains("UTF-8 글자가 아니에요"), "{}", text(&out.stderr));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn value_and_usage() {
    let out = sheetmap(&["value", "phone", "1012345678", "+82 2-312-3456", "010-1234-567"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(text(&out.stdout), "010-1234-5678\n02-312-3456\n010-1234-567\t(정리 못 함)\n");
    let out = sheetmap(&["value", "date", "12/09/2026", "--from", "MM/DD/YYYY", "--to", "YYYY년 M월 D일"]);
    assert_eq!(text(&out.stdout), "2026년 12월 9일\n");
    let out = sheetmap(&["value", "zip5", "6236"]);
    assert_eq!((out.status.code(), text(&out.stdout)), (Some(0), "06236\n".into()));
    assert_eq!(sheetmap(&[]).status.code(), Some(2));
    assert_eq!(sheetmap(&["frobnicate"]).status.code(), Some(2));
    assert!(text(&sheetmap(&["help"]).stdout).contains("sheetmap run 레시피.json"));
    println!(
        "cli: run (CSV/TSV, quoting, -o, --bom, --strict), check, explain, fmt, value and exit codes as documented"
    );
}
