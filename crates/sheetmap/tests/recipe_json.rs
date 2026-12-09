//! Recipe JSON: parse → write is the identity on random recipes, unknown versions and
//! keys are refused with a reason, and no input makes reading or running panic.

mod common;
use common::{Rng, scaled};
use sheetmap::json::{self, Value};
use sheetmap::{ColRef, Column, PhoneStyle, Recipe, RecipeError, RowStep, Step, Table, Test, run, validate};

const PIECES: [&str; 18] =
    ["수령인", "주소", "a", " ", "", "\"", "\\", "\n", "\t", "\u{1}", "/", "😀", "\u{2028}", "é", "{", "0", "-", "'"];

fn text(g: &mut Rng) -> String {
    (0..g.below(4)).map(|_| *g.pick(&PIECES)).collect()
}

fn nonempty(g: &mut Rng) -> String {
    let t = text(g);
    if t.is_empty() { "/".into() } else { t }
}

fn colref(g: &mut Rng) -> ColRef {
    if g.chance(30) { ColRef::Index(g.below(40)) } else { ColRef::Name(text(g)) }
}

fn step(g: &mut Rng) -> Step {
    match g.below(15) {
        0 => Step::Col(colref(g)),
        1 => Step::Const(text(g)),
        2 => Step::Join { cols: (0..1 + g.below(3)).map(|_| colref(g)).collect(), sep: text(g) },
        3 => Step::Split { sep: nonempty(g), n: g.below(9) as i64 - 4 },
        4 => Step::Substr { start: g.below(5), len: if g.chance(50) { Some(g.below(5)) } else { None } },
        5 => Step::Replace { find: text(g), with: text(g) },
        6 => Step::Trim,
        7 => Step::Upper,
        8 => Step::Lower,
        9 => Step::Phone(if g.chance(50) { PhoneStyle::Hyphen } else { PhoneStyle::Digits }),
        10 => Step::Zip5,
        11 => Step::Date {
            from: (0..g.below(3))
                .map(|_| g.pick(&["YYYY-MM-DD", "MM/DD/YY", "D.M.YYYY hh:mm", "YYMMDD"]).to_string())
                .collect(),
            to: g.pick(&["YYYY-MM-DD", "YYYY년 M월 D일", "hh:mm", "YYYYMMDDhhmmss"]).to_string(),
        },
        12 => Step::Number,
        13 => Step::IfEmpty(text(g)),
        _ => Step::Lookup {
            map: (0..g.below(4)).map(|_| (text(g), text(g))).collect(),
            default: if g.chance(50) { Some(text(g)) } else { None },
        },
    }
}

fn row_step(g: &mut Rng) -> RowStep {
    match g.below(4) {
        0 => RowStep::Filter {
            col: colref(g),
            test: *g.pick(&[Test::Eq, Test::Ne, Test::Contains, Test::NotContains, Test::Empty, Test::NotEmpty]),
            value: text(g),
        },
        1 => RowStep::Dedupe { cols: (0..1 + g.below(3)).map(|_| colref(g)).collect() },
        2 => RowStep::Explode { col: colref(g), sep: nonempty(g) },
        _ => RowStep::Sort { col: colref(g), desc: g.chance(50) },
    }
}

pub fn recipe(g: &mut Rng) -> Recipe {
    let n = 1 + g.below(6);
    let columns = (0..n)
        .map(|i| Column { name: format!("{}{i}", text(g)), steps: (0..g.below(5)).map(|_| step(g)).collect() })
        .collect();
    Recipe { version: 1, columns, rows: (0..g.below(4)).map(|_| row_step(g)).collect() }
}

#[test]
fn round_trip_random_recipes() {
    let mut g = Rng(1);
    let n = scaled(20_000);
    for _ in 0..n {
        let r = recipe(&mut g);
        validate(&r).unwrap();
        let s = r.to_json();
        let back = Recipe::from_json(&s).unwrap_or_else(|e| panic!("{e}: {s}"));
        assert_eq!(back, r, "{s}");
        assert_eq!(back.to_json(), s);
        // a generic JSON parse and write keeps the text too
        assert_eq!(json::parse(&s).unwrap().to_string(), s);
    }
    println!(
        "roundtrip: {n} random recipes (every step and row step, odd text) read back equal and write the same bytes"
    );
}

#[test]
fn canonical_form() {
    // the shape the 양식 변환기 app saves (map of tests/data/recipes/b-upload.json there)
    let saved = r#"{"version":1,"columns":[{"name":"주문일자","steps":[{"op":"col","col":"주문일자"},{"op":"date","from":[],"to":"YYYYMMDD"}]},{"name":"수취인","steps":[{"op":"col","col":"받는분"},{"op":"trim"}]},{"name":"휴대폰","steps":[{"op":"col","col":"받는분 핸드폰"},{"op":"phone","style":"digits"}]},{"name":"우편번호","steps":[{"op":"col","col":"우편번호"},{"op":"zip5"}]},{"name":"주소","steps":[{"op":"col","col":"주소"},{"op":"trim"}]},{"name":"상품","steps":[{"op":"col","col":"상품명"},{"op":"trim"}]},{"name":"수량","steps":[{"op":"col","col":"수량"},{"op":"replace","find":"개","with":""},{"op":"number"}]},{"name":"배송요청사항","steps":[{"op":"col","col":"배송메모"},{"op":"if_empty","value":"-"}]}],"rows":[{"op":"explode","col":"상품명","sep":"/"}]}"#;
    assert_eq!(Recipe::from_json(saved).unwrap().to_json(), saved);
    // optional keys get their defaults, white space and key order do not matter
    let loose = "\u{feff} { \"rows\" : [ {\"col\":\"상태\",\"op\":\"filter\",\"test\":\"empty\"}, {\"op\":\"sort\",\"col\":0} ],
        \"columns\" : [ {\"name\":\"a\"}, {\"name\":\"b\",\"steps\":[{\"op\":\"phone\"},{\"op\":\"date\",\"to\":\"YY\"},
        {\"op\":\"substr\",\"start\":1,\"len\":null},{\"op\":\"lookup\",\"map\":{},\"default\":null},{\"op\":\"col\",\"col\":2.0}]} ],
        \"version\" : 1.0 }";
    assert_eq!(
        Recipe::from_json(loose).unwrap().to_json(),
        r#"{"version":1,"columns":[{"name":"a","steps":[]},{"name":"b","steps":[{"op":"phone","style":"hyphen"},{"op":"date","from":[],"to":"YY"},{"op":"substr","start":1},{"op":"lookup","map":{}},{"op":"col","col":2}]}],"rows":[{"op":"filter","col":"상태","test":"empty","value":""},{"op":"sort","col":0,"desc":false}]}"#
    );
}

fn err(s: &str) -> RecipeError {
    Recipe::from_json(s).expect_err(s)
}

fn format_err(s: &str, has: &str) {
    match err(s) {
        RecipeError::Format(m) => assert!(m.contains(has), "{s}: {m:?} lacks {has:?}"),
        e => panic!("{s}: {e:?}"),
    }
}

#[test]
fn versions() {
    let body = r#""columns":[{"name":"a","steps":[]}]"#;
    for v in ["0", "2", "-1", "99", "1000000000000"] {
        assert_eq!(err(&format!("{{\"version\":{v},{body}}}")), RecipeError::Version(v.parse().unwrap()), "{v}");
    }
    // the version is checked before anything else: a newer recipe with new keys and
    // steps is reported as a newer version, not as a broken file
    assert_eq!(
        err(r#"{"version":2,"columns":[{"name":"a","steps":[{"op":"regex"}]}],"sheets":[]}"#),
        RecipeError::Version(2)
    );
    format_err(&format!("{{{body}}}"), "'version'이 빠졌어요");
    format_err(&format!("{{\"version\":\"1\",{body}}}"), "정수");
    format_err(&format!("{{\"version\":1.5,{body}}}"), "정수");
    format_err("[1]", "{...}");
    assert_eq!(
        RecipeError::Version(2).to_string(),
        "이 프로그램이 모르는 레시피 버전이에요(2). 이 프로그램은 버전 1을 읽어요."
    );
}

#[test]
fn unknown_keys_steps_and_types() {
    let col = |s: &str| format!(r#"{{"version":1,"columns":[{{"name":"전화","steps":[{s}]}}]}}"#);
    format_err(&col(r#"{"op":"col","col":"a","colum":"b"}"#), "모르는 키 'colum'");
    format_err(&col(r#"{"op":"col","col":"a","col":"b"}"#), "두 번");
    format_err(&col(r#"{"op":"regex","find":"a"}"#), "모르는 단계 'regex'");
    format_err(&col(r#"{"op":"phone","style":"dots"}"#), "style");
    format_err(&col(r#"{"op":"split","sep":"/"}"#), "'n'가 빠졌어요");
    format_err(&col(r#"{"op":"split","sep":"/","n":1.5}"#), "정수");
    format_err(&col(r#"{"op":"split","sep":"","n":1}"#), "구분자가 비어");
    format_err(&col(r#"{"op":"substr","start":-1}"#), "0 이상");
    format_err(&col(r#"{"op":"col","col":-1}"#), "열 번호");
    format_err(&col(r#"{"op":"col","col":16384}"#), "열 번호");
    format_err(&col(r#"{"op":"col","col":true}"#), "이름(글자)이나 번호");
    format_err(&col(r#"{"op":"lookup","map":{"a":1}}"#), "대응표 'a'");
    format_err(&col(r#"{"op":"date","from":"YYYY","to":"YY"}"#), "글자 목록");
    format_err(&col(r#"{"col":"a"}"#), "'op'");
    format_err(&col(r#""col""#), "'op'");
    format_err(r#"{"version":1,"columns":[{"name":"a","steps":[],"width":3}]}"#, "모르는 키 'width'");
    format_err(r#"{"version":1,"columns":[{"steps":[]}]}"#, "'name'가 빠졌어요");
    format_err(r#"{"version":1,"columns":[]}"#, "하나도");
    format_err(r#"{"version":1,"columns":{}}"#, "'columns'는 목록");
    format_err(r#"{"version":1}"#, "'columns'");
    format_err(r#"{"version":1,"columns":[{"name":"a"}],"rows":[{"op":"filter","col":"a","test":"gt"}]}"#, "test는");
    format_err(r#"{"version":1,"columns":[{"name":"a"}],"rows":[{"op":"sort","col":"a","desc":"yes"}]}"#, "desc");
    format_err(r#"{"version":1,"columns":[{"name":"a"}],"rows":[{"op":"pivot"}]}"#, "모르는 줄 단계");
    format_err(r#"{"version":1,"columns":[{"name":"a"}],"extra":1}"#, "모르는 키 'extra'");
    // the message says where: column, step number and step name
    format_err(&col(r#"{"op":"trim"},{"op":"split","sep":"/","n":"x"}"#), "1번째 출력 열 '전화'의 2번째 단계(split)");
    // JSON syntax errors carry the byte position
    format_err(r#"{"version":1,"columns":[}"#, "번째 바이트");
}

#[test]
fn json_reader_edges() {
    assert_eq!(json::parse(r#""\ud83d\ude00\u00e9\/""#).unwrap(), Value::Str("😀é/".into()));
    for bad in [
        r#""\ud83d""#,
        r#""\ude00""#,
        r#""\ud83d\u0041""#,
        "\"\u{1}\"",
        r#""\x""#,
        "01",
        "1.",
        ".5",
        "-",
        "1e",
        "[1,]",
        "{\"a\":1,}",
        "tru",
        "\"abc",
        "[1] 2",
        "",
        "1e400",
    ] {
        assert!(json::parse(bad).is_err(), "{bad:?}");
    }
    assert_eq!(json::parse("123456789012345678901234567890").unwrap(), Value::Float(1.2345678901234568e29));
    assert_eq!(json::parse(" -0 ").unwrap(), Value::Int(0));
    let deep = "[".repeat(100_000);
    assert!(json::parse(&deep).unwrap_err().contains("너무 깊게"));
    let ok = "[".repeat(json::MAX_DEPTH) + &"]".repeat(json::MAX_DEPTH);
    assert!(json::parse(&ok).is_ok());
    // control characters are escaped on the way out and read back
    let v = Value::Str("a\u{1}\u{1f}\"\\\n\u{7f}".into());
    assert_eq!(v.to_string(), r#""a\u0001\u001f\"\\\n""#.replace("\\n\"", "\\n\u{7f}\""));
    assert_eq!(json::parse(&v.to_string()).unwrap(), v);
}

const MUTATIONS: [&str; 22] = [
    "{",
    "}",
    "[",
    "]",
    "\"",
    "\\",
    "\\u",
    "\\ud800",
    ":",
    ",",
    "-",
    "0",
    "1e999",
    "null",
    "true",
    "\"op\"",
    "\"version\"",
    "2",
    "\u{0}",
    "😀",
    "\u{feff}",
    "99999999999999999999",
];

#[test]
fn fuzz_reading_never_panics() {
    let mut g = Rng(7);
    let seeds: Vec<String> = (0..64).map(|_| recipe(&mut g).to_json()).collect();
    let n = scaled(150_000);
    let (mut ok, mut version) = (0, 0);
    for _ in 0..n {
        let mut s: Vec<char> = g.pick(&seeds).chars().collect();
        for _ in 0..1 + g.below(4) {
            let at = g.below(s.len() + 1);
            match g.below(4) {
                0 if !s.is_empty() => {
                    let end = (at + 1 + g.below(8)).min(s.len());
                    s.drain(at.min(end)..end);
                }
                1 => s.splice(at..at, g.pick(&MUTATIONS).chars()).for_each(drop),
                2 if at < s.len() => s[at] = char::from(32 + g.below(95) as u8),
                _ => {
                    let a = g.below(s.len() + 1);
                    let b = (a + g.below(20)).min(s.len());
                    let piece: Vec<char> = s[a..b].to_vec();
                    s.splice(at..at, piece).for_each(drop);
                }
            }
        }
        let text: String = s.into_iter().collect();
        match Recipe::from_json(&text) {
            Ok(r) => {
                ok += 1;
                assert_eq!(Recipe::from_json(&r.to_json()).unwrap(), r);
            }
            Err(RecipeError::Version(_)) => version += 1,
            Err(_) => {}
        }
    }
    println!(
        "robustness: {n} mutated recipe texts read without a panic ({ok} still valid and round-trip, {version} other versions)"
    );
}

#[test]
fn fuzz_running_never_panics() {
    let mut g = Rng(11);
    let n = scaled(20_000);
    let cells = [
        "",
        " ",
        "010-1234-5678",
        "6236",
        "2026.12.9",
        "1,200원",
        "a/b/c",
        "수령인",
        "46000.5",
        "😀",
        "x\u{301}",
        "0",
        "-",
    ];
    let mut rows_out = 0usize;
    for _ in 0..n {
        let r = recipe(&mut g);
        // headers drawn from the same pool so most references resolve
        let mut header: Vec<String> = (0..g.below(6)).map(|_| text(&mut g)).collect();
        if g.chance(70) {
            // most tables have every column the recipe names
            for c in sheetmap::sources(&r) {
                match c {
                    ColRef::Name(n) => header.push(n),
                    ColRef::Index(i) => header.resize(header.len().max(i + 1), String::new()),
                }
            }
        }
        let width = header.len();
        let rows: Vec<Vec<String>> =
            (0..g.below(8)).map(|_| (0..g.below(width + 3)).map(|_| g.pick(&cells).to_string()).collect()).collect();
        let t = Table { header, rows };
        let a = run(&r, &t);
        assert_eq!(run(&r, &t), a, "not deterministic");
        if let Ok((out, w)) = a {
            assert_eq!(out.header.len(), r.columns.len());
            assert!(out.rows.iter().all(|row| row.len() == r.columns.len()));
            assert!(w.iter().all(|w| w.row < out.rows.len() && w.col < r.columns.len()));
            rows_out += out.rows.len();
        }
    }
    println!(
        "robustness: {n} random recipes on random tables ran without a panic, twice each with equal results ({rows_out} rows out)"
    );
}
