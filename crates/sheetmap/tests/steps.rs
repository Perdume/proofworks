//! Every column step, every row step, recipe checks and the Korean explanation, one by one.

use sheetmap::{
    ColRef, Column, PhoneStyle, Recipe, RecipeError, RowStep, Step, Table, Test, Warning, explain, run, validate,
};

fn name(s: &str) -> ColRef {
    ColRef::Name(s.into())
}

fn one(steps: Vec<Step>) -> Recipe {
    Recipe { version: 1, columns: vec![Column { name: "out".into(), steps }], rows: vec![] }
}

fn table() -> Table {
    Table::new(
        &["이름", "전화", "주소", "상세", "상품", "상태", "금액"],
        &[
            &["홍길동", "010-1234-5678", "서울 중구 세종대로 110", "3층", "사과/배", "결제완료", "12,000원"],
            &["김철수", "02 312 3456", "부산 해운대구", "", "귤", "취소", "3,500"],
            &["이영희", "1012345678", "  대전 서구  ", "101호", "감 / / 밤", "", "900"],
        ],
    )
}

/// The single output column of `steps` run on `table()`.
fn col(steps: Vec<Step>) -> (Vec<String>, Vec<Warning>) {
    let (t, w) = run(&one(steps), &table()).unwrap();
    (t.rows.into_iter().map(|mut r| r.remove(0)).collect(), w)
}

fn vals(steps: Vec<Step>) -> Vec<String> {
    let (v, w) = col(steps);
    assert!(w.is_empty(), "{w:?}");
    v
}

#[test]
fn col_const_join() {
    assert_eq!(vals(vec![Step::Col(name("이름"))]), ["홍길동", "김철수", "이영희"]);
    assert_eq!(vals(vec![Step::Col(ColRef::Index(5))]), ["결제완료", "취소", ""]);
    assert_eq!(vals(vec![Step::Const("CJ".into())]), ["CJ", "CJ", "CJ"]);
    // join skips empty values and trims
    assert_eq!(
        vals(vec![Step::Join { cols: vec![name("주소"), name("상세")], sep: " ".into() }]),
        ["서울 중구 세종대로 110 3층", "부산 해운대구", "대전 서구 101호"]
    );
    // a later producing step replaces the value so far
    assert_eq!(vals(vec![Step::Col(name("이름")), Step::Const("x".into())]), ["x", "x", "x"]);
    // no steps: empty column
    assert_eq!(vals(vec![]), ["", "", ""]);
}

#[test]
fn split_substr_replace_case_trim() {
    let s = |sep: &str, n: i64| vals(vec![Step::Col(name("상품")), Step::Split { sep: sep.into(), n }]);
    assert_eq!(s("/", 0), ["사과", "귤", "감"]);
    assert_eq!(s("/", 1), ["배", "", ""]);
    assert_eq!(s("/", -1), ["배", "귤", "밤"]);
    assert_eq!(s("/", -9), ["", "", ""]);
    assert_eq!(s("/", 9), ["", "", ""]);
    let sub = |start, len| vals(vec![Step::Col(name("주소")), Step::Trim, Step::Substr { start, len }]);
    assert_eq!(sub(0, Some(2)), ["서울", "부산", "대전"]);
    assert_eq!(sub(3, None), ["중구 세종대로 110", "해운대구", "서구"]);
    assert_eq!(sub(99, Some(3)), ["", "", ""]);
    assert_eq!(
        vals(vec![Step::Col(name("금액")), Step::Replace { find: ",".into(), with: "".into() }]),
        ["12000원", "3500", "900"]
    );
    assert_eq!(
        vals(vec![Step::Col(name("금액")), Step::Replace { find: "".into(), with: "x".into() }]),
        ["12,000원", "3,500", "900"]
    );
    assert_eq!(vals(vec![Step::Const("CJ Logistics ß".into()), Step::Upper]), ["CJ LOGISTICS SS"; 3]);
    assert_eq!(vals(vec![Step::Const("CJ Logistics".into()), Step::Lower]), ["cj logistics"; 3]);
    assert_eq!(
        vals(vec![Step::Col(name("주소")), Step::Trim]),
        ["서울 중구 세종대로 110", "부산 해운대구", "대전 서구"]
    );
}

#[test]
fn normalizing_steps_warn_and_keep() {
    assert_eq!(
        vals(vec![Step::Col(name("전화")), Step::Phone(PhoneStyle::Hyphen)]),
        ["010-1234-5678", "02-312-3456", "010-1234-5678"]
    );
    assert_eq!(
        vals(vec![Step::Col(name("전화")), Step::Phone(PhoneStyle::Digits)]),
        ["01012345678", "023123456", "01012345678"]
    );
    assert_eq!(vals(vec![Step::Col(name("금액")), Step::Number]), ["12000", "3500", "900"]);
    let (v, w) = col(vec![Step::Col(name("이름")), Step::Phone(PhoneStyle::Hyphen), Step::IfEmpty("-".into())]);
    assert_eq!(v, ["홍길동", "김철수", "이영희"]);
    assert_eq!(w, (0..3).map(|row| Warning { row, col: 0, why: "phone" }).collect::<Vec<_>>());
    let (v, w) = col(vec![Step::Col(name("상품")), Step::Zip5]);
    assert_eq!(v, ["사과/배", "귤", "감 / / 밤"]);
    assert!(w.iter().all(|w| w.why == "zip5") && w.len() == 3);
    let (_, w) = col(vec![Step::Col(name("상태")), Step::Date { from: vec![], to: "YYYY".into() }]);
    // the empty status stays empty without a warning
    assert_eq!(w, [Warning { row: 0, col: 0, why: "date" }, Warning { row: 1, col: 0, why: "date" }]);
    let (_, w) = col(vec![Step::Col(name("이름")), Step::Number]);
    assert!(w.iter().all(|w| w.why == "number") && w.len() == 3);
    assert_eq!(
        vals(vec![Step::Const("2026.12.9".into()), Step::Date { from: vec![], to: "YYYYMMDD".into() }]),
        ["20261209"; 3]
    );
}

#[test]
fn if_empty_and_lookup() {
    assert_eq!(vals(vec![Step::Col(name("상세")), Step::IfEmpty("없음".into())]), ["3층", "없음", "101호"]);
    assert_eq!(vals(vec![Step::Const("  ".into()), Step::IfEmpty("-".into())]), ["-", "-", "-"]);
    let map =
        vec![("결제완료".to_string(), "Y".to_string()), ("취소".into(), "N".into()), ("취소".into(), "dup".into())];
    assert_eq!(vals(vec![Step::Col(name("상태")), Step::Lookup { map: map.clone(), default: None }]), ["Y", "N", ""]);
    assert_eq!(vals(vec![Step::Col(name("상태")), Step::Lookup { map, default: Some("?".into()) }]), ["Y", "N", "?"]);
}

fn rows_of(rows: Vec<RowStep>) -> Vec<String> {
    let r = Recipe {
        version: 1,
        columns: vec![Column { name: "n".into(), steps: vec![Step::Col(name("이름")), Step::Const(String::new())] }],
        rows,
    };
    let mut r2 = r.clone();
    r2.columns[0].steps.pop();
    r2.columns.push(Column { name: "상품".into(), steps: vec![Step::Col(name("상품"))] });
    let (t, _) = run(&r2, &table()).unwrap();
    t.rows.iter().map(|r| format!("{}:{}", r[0], r[1])).collect()
}

#[test]
fn row_steps() {
    let f = |test, value: &str| rows_of(vec![RowStep::Filter { col: name("상태"), test, value: value.into() }]);
    assert_eq!(f(Test::Eq, " 취소 "), ["김철수:귤"]);
    assert_eq!(f(Test::Ne, "취소"), ["홍길동:사과/배", "이영희:감 / / 밤"]);
    assert_eq!(f(Test::Contains, "결제"), ["홍길동:사과/배"]);
    assert_eq!(f(Test::NotContains, "결제"), ["김철수:귤", "이영희:감 / / 밤"]);
    assert_eq!(f(Test::Empty, ""), ["이영희:감 / / 밤"]);
    assert_eq!(f(Test::NotEmpty, "ignored"), ["홍길동:사과/배", "김철수:귤"]);
    // explode: one row per non-empty piece, trimmed, the other cells copied
    assert_eq!(
        rows_of(vec![RowStep::Explode { col: name("상품"), sep: "/".into() }]),
        ["홍길동:사과", "홍길동:배", "김철수:귤", "이영희:감", "이영희:밤"]
    );
    // sort: text, stable, descending keeps equal keys in input order
    assert_eq!(
        rows_of(vec![RowStep::Sort { col: name("이름"), desc: false }]),
        ["김철수:귤", "이영희:감 / / 밤", "홍길동:사과/배"]
    );
    assert_eq!(
        rows_of(vec![
            RowStep::Explode { col: name("상품"), sep: "/".into() },
            RowStep::Sort { col: name("이름"), desc: true }
        ]),
        ["홍길동:사과", "홍길동:배", "이영희:감", "이영희:밤", "김철수:귤"]
    );
    // sort: numbers when every non-empty value is one (12,000원 > 3,500 > 900)
    assert_eq!(
        rows_of(vec![RowStep::Sort { col: name("금액"), desc: true }]),
        ["홍길동:사과/배", "김철수:귤", "이영희:감 / / 밤"]
    );
    assert_eq!(
        rows_of(vec![RowStep::Sort { col: name("금액"), desc: false }]),
        ["이영희:감 / / 밤", "김철수:귤", "홍길동:사과/배"]
    );
    // dedupe on trimmed values, first row kept
    let t = Table::new(&["a", "b"], &[&["1", "x"], &["1 ", "y"], &["2", "x"], &["1", "x"]]);
    let r = Recipe {
        version: 1,
        columns: vec![Column { name: "b".into(), steps: vec![Step::Col(name("b"))] }],
        rows: vec![RowStep::Dedupe { cols: vec![name("a")] }],
    };
    assert_eq!(run(&r, &t).unwrap().0.rows, [["x"], ["x"]]);
    let mut r2 = r.clone();
    r2.rows = vec![RowStep::Dedupe { cols: vec![name("a"), name("b")] }];
    assert_eq!(run(&r2, &t).unwrap().0.rows, [["x"], ["y"], ["x"]]);
}

#[test]
fn sort_empty_cells_and_mixed() {
    let t = Table::new(&["k"], &[&["10"], &[""], &["9"], &["NaN"], &["inf"]]);
    let sorted = |desc| {
        let r = Recipe {
            version: 1,
            columns: vec![Column { name: "k".into(), steps: vec![Step::Col(name("k"))] }],
            rows: vec![RowStep::Sort { col: name("k"), desc }],
        };
        run(&r, &t).unwrap().0.rows.concat()
    };
    // NaN and inf are not numbers to `number`, so the column sorts as text
    assert_eq!(sorted(false), ["", "10", "9", "NaN", "inf"]);
    let t2 = Table::new(&["k"], &[&["10"], &[""], &["9"], &["-1.5"]]);
    let r = Recipe {
        version: 1,
        columns: vec![Column { name: "k".into(), steps: vec![Step::Col(name("k"))] }],
        rows: vec![RowStep::Sort { col: name("k"), desc: false }],
    };
    assert_eq!(run(&r, &t2).unwrap().0.rows.concat(), ["", "-1.5", "9", "10"]);
}

#[test]
fn header_matching_and_missing_columns() {
    // spaces, runs of spaces and decomposed Hangul (macOS) still match
    let nfd = "\u{1107}\u{1161}\u{11ae}\u{1102}\u{1173}\u{11ab}\u{1107}\u{116e}\u{11ab}  \u{1112}\u{1162}\u{11ab}\u{1103}\u{1173}\u{1111}\u{1169}\u{11ab}";
    let t = Table::new(&[" 수령인 ", nfd, "x"], &[&["홍길동", "010 1234 5678", "1"]]);
    let r = Recipe {
        version: 1,
        columns: vec![
            Column { name: "a".into(), steps: vec![Step::Col(name("수령인"))] },
            Column {
                name: "b".into(), steps: vec![Step::Col(name("받는분 핸드폰")), Step::Phone(PhoneStyle::Hyphen)]
            },
            Column { name: "c".into(), steps: vec![Step::Col(ColRef::Index(2))] },
        ],
        rows: vec![],
    };
    assert_eq!(run(&r, &t).unwrap().0.rows, [["홍길동", "010-1234-5678", "1"]]);
    // an exact header wins over a looser one
    let t2 = Table::new(&["수령인 ", "수령인"], &[&["a", "b"]]);
    assert_eq!(
        run(&r.columns[..1].to_vec().pipe(|c| Recipe { columns: c, ..r.clone() }), &t2).unwrap().0.rows,
        [["b"]]
    );
    // every missing column is listed, and nothing runs
    let r3 = Recipe {
        version: 1,
        columns: vec![
            Column { name: "a".into(), steps: vec![Step::Col(name("없는열")), Step::Col(ColRef::Index(9))] },
            Column {
                name: "b".into(),
                steps: vec![Step::Join { cols: vec![name("수령인"), name("또없음")], sep: " ".into() }],
            },
        ],
        rows: vec![RowStep::Filter { col: name("상태"), test: Test::Ne, value: "취소".into() }],
    };
    assert_eq!(
        run(&r3, &t),
        Err(RecipeError::MissingColumns(vec!["상태".into(), "없는열".into(), "#10".into(), "또없음".into()]))
    );
    // a column past the header but inside a longer data row is there
    let t3 = Table::new(&["a"], &[&["1", "2", "3"], &["4"]]);
    let r4 = one(vec![Step::Col(ColRef::Index(2))]);
    assert_eq!(run(&r4, &t3).unwrap().0.rows, [["3"], [""]]);
}

trait Pipe: Sized {
    fn pipe<T>(self, f: impl FnOnce(Self) -> T) -> T {
        f(self)
    }
}
impl<T> Pipe for T {}

#[test]
fn validate_refuses_broken_recipes() {
    let bad = |r: Recipe, what: &str| match validate(&r) {
        Err(RecipeError::Format(m)) => assert!(m.contains(what), "{m:?} lacks {what:?}"),
        other => panic!("{other:?}"),
    };
    let c = |n: &str, steps| Column { name: n.into(), steps };
    bad(Recipe { version: 1, columns: vec![], rows: vec![] }, "출력 열이 하나도");
    bad(Recipe { version: 1, columns: vec![c(" ", vec![])], rows: vec![] }, "이름이 없어요");
    bad(Recipe { version: 1, columns: vec![c("a", vec![]), c(" a ", vec![])], rows: vec![] }, "두 번");
    bad(one(vec![Step::Split { sep: "".into(), n: 0 }]), "split");
    bad(one(vec![Step::Join { cols: vec![], sep: " ".into() }]), "join");
    bad(one(vec![Step::Col(ColRef::Index(16_384))]), "열 번호");
    bad(one(vec![Step::Date { from: vec!["MM/DD".into()], to: "YYYY".into() }]), "연(YYYY");
    bad(one(vec![Step::Date { from: vec![], to: "날짜".into() }]), "출력 형식");
    let mut r = one(vec![]);
    r.rows = vec![RowStep::Explode { col: name("a"), sep: "".into() }];
    bad(r.clone(), "explode");
    r.rows = vec![RowStep::Dedupe { cols: vec![] }];
    bad(r, "dedupe");
    assert_eq!(validate(&Recipe { version: 2, ..one(vec![]) }), Err(RecipeError::Version(2)));
    assert_eq!(run(&Recipe { version: 0, ..one(vec![]) }, &table()), Err(RecipeError::Version(0)));
    assert!(
        validate(&one(vec![Step::Date { from: vec!["YYMMDD".into(), "D.M.YYYY hh:mm".into()], to: "YY".into() }]))
            .is_ok()
    );
}

#[test]
fn explain_reads_as_korean() {
    let r = Recipe::from_json(
        r#"{"version":1,"columns":[
        {"name":"받는분","steps":[{"op":"col","col":"수령인"}]},
        {"name":"주소","steps":[{"op":"join","cols":["주소","상세주소"],"sep":" "}]},
        {"name":"전화","steps":[{"op":"col","col":3},{"op":"phone","style":"hyphen"}]},
        {"name":"품목","steps":[{"op":"col","col":"상품명"},{"op":"split","sep":",","n":-1},{"op":"replace","find":"개","with":""},{"op":"replace","find":"(1)","with":"하나"}]},
        {"name":"배송일","steps":[{"op":"col","col":"주문일"},{"op":"date","from":["MM/DD/YYYY"],"to":"YYYY-MM-DD"}]},
        {"name":"택배사","steps":[{"op":"col","col":"택배"},{"op":"lookup","map":{"CJ대한통운":"04","우체국":"01","한진":"05","롯데":"08"}}]},
        {"name":"비고","steps":[]}],
        "rows":[{"op":"filter","col":"주문상태","test":"ne","value":"취소"},
                {"op":"filter","col":"메모","test":"contains","value":"문 앞"},
                {"op":"filter","col":"송장","test":"empty"},
                {"op":"explode","col":"상품명","sep":"/"},
                {"op":"dedupe","cols":["주문번호","상품명"]},
                {"op":"sort","col":"주문일","desc":true}]}"#,
    )
    .unwrap();
    let e = explain(&r);
    let want = [
        "줄 정리: '주문상태' 값이 '취소'인 줄은 뺌",
        "줄 정리: '메모'에 '문 앞'이 들어 있는 줄만 남김",
        "줄 정리: '송장'이 빈 줄만 남김",
        "줄 정리: '상품명' 칸을 빗금(/)으로 나눠 여러 줄로 펼침(나머지 칸은 복사)",
        "줄 정리: '주문번호', '상품명' 값이 모두 같은 줄은 처음 것만 남김",
        "줄 정리: '주문일' 기준 내림차순 정렬(모두 숫자면 숫자 크기로)",
        "받는분 ← 원본 '수령인'",
        "주소 ← '주소', '상세주소'를 빈칸으로 이어 붙임(빈 값은 건너뜀)",
        "전화 ← 원본 4번째 열 → 전화번호 정리(010-1234-5678 꼴)",
        "품목 ← 원본 '상품명' → 쉼표(,)로 나눈 뒤에서 1번째 조각 → '개'를 지움 → '(1)'을 '하나'로 바꿈",
        "배송일 ← 원본 '주문일' → 'MM/DD/YYYY' 꼴 날짜를 'YYYY-MM-DD' 꼴로",
        "택배사 ← 원본 '택배' → 대응표로 바꿈('CJ대한통운'→'04', '우체국'→'01', '한진'→'05' 외 1개, 나머지는 그대로)",
        "비고 ← 빈칸",
    ];
    assert_eq!(e.lines().collect::<Vec<_>>(), want);
    println!("documented: explain writes one Korean line per step with matching particles ({} lines)", want.len());
}
