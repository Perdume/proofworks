//! text_measure: the traps it exists for, its arguments, and the cut it
//! returns. The engine's recorded oracles go through the tool in
//! text_measure_oracle.rs.

mod common;
use common::*;

fn target<'a>(r: &'a Json, i: usize) -> &'a Json {
    &arr_of(r, "targets")[i]
}

fn lengths(r: &Json) -> (usize, usize, usize, usize, Option<usize>) {
    let l = get(r, "lengths").unwrap();
    let width = match get(l, "width") {
        Some(Json::Number(x)) => Some(*x as usize),
        _ => None,
    };
    (num_of(l, "utf8"), num_of(l, "utf16"), num_of(l, "code_points"), num_of(l, "graphemes"), width)
}

fn opt_num(v: &Json, key: &str) -> Option<usize> {
    match get(v, key) {
        Some(Json::Number(x)) => Some(*x as usize),
        Some(Json::Null) => None,
        other => panic!("{key}: expected a number or null, got {other:?}"),
    }
}

fn opt_bool(v: &Json, key: &str) -> Option<bool> {
    match get(v, key) {
        Some(Json::Bool(x)) => Some(*x),
        Some(Json::Null) => None,
        other => panic!("{key}: expected a boolean or null, got {other:?}"),
    }
}

fn args(text: &str, targets: Json, limit: Option<usize>) -> Json {
    let mut pairs = vec![("text", s(text)), ("targets", targets)];
    if let Some(l) = limit {
        pairs.push(("limit", n(l)));
    }
    obj(pairs)
}

fn one(text: &str, t: &str, limit: Option<usize>) -> Json {
    let target = match limit {
        Some(l) => obj(vec![("target", s(t)), ("limit", n(l))]),
        None => s(t),
    };
    let r = ok("text_measure", obj(vec![("text", s(text)), ("targets", arr(vec![target]))]));
    arr_of(&r, "targets")[0].clone()
}

#[test]
fn every_unit_of_an_emoji_family() {
    let r = ok("text_measure", obj(vec![("text", s("👨‍👩‍👧 가족"))]));
    assert_eq!(lengths(&r), (25, 11, 8, 4, Some(7)));
    assert_eq!(str_of(&r, "unicode"), "17.0.0");
    let summary = call("text_measure", obj(vec![("text", s("👨‍👩‍👧 가족"))])).summary;
    assert!(summary.starts_with("\"👨\u{200d}👩\u{200d}👧 가족\" is 25 UTF-8 bytes (Rust/Go len), 11 UTF-16 units (JavaScript .length, HTML maxlength), 8 code points (Python len), 4 grapheme clusters (what a reader sees) and 7 terminal cells."), "{summary}");
}

#[test]
fn default_targets_are_every_platform_and_column() {
    let r = ok("text_measure", obj(vec![("text", s("Hi 😀 https://example.com 똠"))]));
    let names: Vec<&str> = arr_of(&r, "targets").iter().map(|t| str_of(t, "target")).collect();
    assert_eq!(
        names,
        [
            "x",
            "sms",
            "cp949",
            "euc_kr",
            "mysql_utf8mb4",
            "mysql_utf8mb3",
            "postgres",
            "sqlserver_nvarchar",
            "sqlserver_varchar_utf8",
            "oracle_byte",
            "oracle_char",
            "oracle_nvarchar2"
        ]
    );
    // The textmeasure README's platform table for the same text.
    let x = target(&r, 0);
    assert_eq!((opt_num(x, "length"), opt_num(x, "limit"), opt_bool(x, "fits")), (Some(32), Some(280), Some(true)));
    let xd = get(x, "x").unwrap();
    assert_eq!((num_of(xd, "urls"), num_of(xd, "emoji")), (1, 1));
    let sms = target(&r, 1);
    let sd = get(sms, "sms").unwrap();
    assert_eq!((str_of(sd, "encoding"), num_of(sd, "units"), opt_num(sms, "length")), ("UCS-2", 27, Some(1)));
    let non: Vec<&str> = arr_of(sd, "non_gsm").iter().map(|c| str_of(c, "code_point")).collect();
    assert_eq!(non, ["U+1F600", "U+B620"]);
    let cp = target(&r, 2);
    assert_eq!((opt_num(cp, "length"), str_of(cp, "outcome"), num_of(cp, "form_bytes")), (None, "refused", 35));
    let ek = target(&r, 3);
    let missing: Vec<&str> = arr_of(ek, "refused").iter().map(|c| str_of(c, "char")).collect();
    assert_eq!(missing, ["😀", "똠"]);
    let lens: Vec<Option<usize>> = arr_of(&r, "targets")[4..].iter().map(|t| opt_num(t, "length")).collect();
    assert_eq!(lens, [Some(26), Some(26), Some(26), Some(27), Some(31), Some(31), Some(26), Some(27)]);
    let mb3 = target(&r, 5);
    assert_eq!((str_of(mb3, "outcome"), opt_bool(mb3, "fits")), ("refused", Some(false)));
    assert!(str_of(mb3, "error").contains("1366"));
    // Without a limit a column only measures.
    let pg = target(&r, 6);
    assert_eq!((str_of(pg, "outcome"), opt_bool(pg, "fits"), opt_num(pg, "limit")), ("measured", None, None));
    assert!(str_of(pg, "message").contains("fits PostgreSQL varchar(26) or longer"));
}

#[test]
fn one_curly_quote_makes_an_sms_ucs2() {
    let straight = "a".repeat(100) + "'";
    let curly = "a".repeat(100) + "\u{2019}";
    let t = one(&straight, "sms", None);
    assert_eq!((opt_num(&t, "length"), opt_bool(&t, "fits")), (Some(1), Some(true)));
    let t = one(&curly, "sms", None);
    assert_eq!((opt_num(&t, "length"), opt_bool(&t, "fits"), str_of(&t, "outcome")), (Some(2), Some(false), "over"));
    assert!(str_of(&t, "message").contains("UCS-2 because U+2019"), "{}", str_of(&t, "message"));
    // The cut keeps one UCS-2 message: 70 units... but GSM-7 without the quote
    // holds all 100 letters in one message.
    let cut = get(&t, "cut").unwrap();
    assert_eq!((num_of(cut, "index"), num_of(cut, "length")), (100, 1));
    let curly2 = "가".repeat(80);
    let t = one(&curly2, "sms", Some(1));
    let cut = get(&t, "cut").unwrap();
    assert_eq!(num_of(cut, "index"), 70);
}

#[test]
fn sms_limit_counts_messages() {
    let e = err("text_measure", args("hi", arr(vec![obj(vec![("target", s("sms")), ("limit", n(160))])]), None));
    assert!(e.contains("number of messages"), "{e}");
    // A global limit does not apply to sms or x: they keep their own.
    let r = ok("text_measure", args("hi", strings(&["sms", "x", "utf16"]), Some(1)));
    assert_eq!(opt_num(target(&r, 0), "limit"), Some(1));
    assert_eq!(opt_num(target(&r, 1), "limit"), Some(280));
    assert_eq!(opt_num(target(&r, 2), "limit"), Some(1));
    assert_eq!(str_of(target(&r, 2), "outcome"), "over");
    let t = one("hi", "sms", Some(3));
    assert_eq!(opt_num(&t, "limit"), Some(3));
}

#[test]
fn ambiguous_and_uncovered_targets_are_refused_with_the_choices() {
    for name in ["characters", "chars", "length", "Characters"] {
        let e = err("text_measure", args("hi", strings(&[name]), None));
        assert!(e.contains("ambiguous") && e.contains("utf16") && e.contains("code_points") && e.contains("graphemes"), "{e}");
    }
    let e = err("text_measure", args("hi", strings(&["varchar"]), Some(10)));
    assert!(e.contains("mysql_utf8mb4") && e.contains("oracle_char"), "{e}");
    let e = err("text_measure", args("hi", strings(&["mssql"]), None));
    assert!(e.contains("sqlserver_nvarchar") && e.contains("sqlserver_varchar_utf8"), "{e}");
    let e = err("text_measure", args("hi", strings(&["kakao"]), None));
    assert!(e.contains("not covered") && e.contains("cp949"), "{e}");
    let e = err("text_measure", args("hi", strings(&["sqlite"]), None));
    assert!(e.contains("ignored"), "{e}");
    let e = err("text_measure", args("hi", strings(&["no-such-thing"]), None));
    assert!(e.contains("not covered") && e.contains("Targets: units utf8"), "{e}");
    // A limit with no target does not say what it counts.
    let e = err("text_measure", obj(vec![("text", s("hi")), ("limit", n(5))]));
    assert!(e.contains("limit needs targets"), "{e}");
    let e = err("text_measure", args("hi", arr(vec![]), Some(5)));
    assert!(e.contains("at least one target"), "{e}");
    // Schema errors.
    let e = err("text_measure", obj(vec![("text", s("hi")), ("targets", arr(vec![n(3)]))]));
    assert!(e.contains("targets"), "{e}");
    let e = err("text_measure", obj(vec![("targets", strings(&["x"]))]));
    assert!(e.contains("text"), "{e}");
}

#[test]
fn aliases_name_the_unit() {
    let cases = [
        ("js", "utf16"),
        ("html-maxlength", "utf16"),
        ("JavaScript", "utf16"),
        ("python", "code_points"),
        ("swift", "graphemes"),
        ("bytes", "utf8"),
        ("go", "utf8"),
        ("wcwidth", "width"),
        ("twitter", "x"),
        ("mysql", "mysql_utf8mb4"),
        ("PostgreSQL", "postgres"),
        ("nvarchar", "sqlserver_nvarchar"),
        ("oracle", "oracle_byte"),
        ("VARCHAR2(n CHAR)", "oracle_char"),
        ("euc-kr", "euc_kr"),
    ];
    for (alias, name) in cases {
        let t = one("abc", alias, None);
        assert_eq!(str_of(&t, "target"), name, "{alias}");
    }
}

#[test]
fn columns_count_their_own_unit() {
    let text = "😀😀😀";
    let fits: Vec<(String, bool)> = ["mysql_utf8mb4", "postgres", "oracle_char", "sqlserver_nvarchar", "oracle_nvarchar2", "sqlserver_varchar_utf8", "oracle_byte"]
        .iter()
        .map(|c| {
            let t = one(text, c, Some(3));
            (c.to_string(), opt_bool(&t, "fits").unwrap())
        })
        .collect();
    let expect = [true, true, true, false, false, false, false];
    for ((c, got), want) in fits.iter().zip(expect) {
        assert_eq!(*got, want, "{c}");
    }
    let t = one(text, "sqlserver_nvarchar", Some(3));
    assert_eq!(str_of(&t, "error"), "Msg 2628: String or binary data would be truncated");
    assert_eq!(str_of(&t, "counts"), "UTF-16 code units");
    let cut = get(&t, "cut").unwrap();
    assert_eq!((num_of(cut, "utf16"), num_of(cut, "graphemes"), num_of(cut, "length")), (2, 1, 2));
    let t = one(text, "oracle_byte", Some(12));
    assert_eq!(str_of(&t, "outcome"), "fits");
}

#[test]
fn trailing_blanks_null_and_refused_characters() {
    // MySQL, PostgreSQL and SQL Server drop excess trailing spaces; Oracle fails.
    for (col, outcome) in [("mysql_utf8mb4", "trimmed"), ("postgres", "trimmed"), ("sqlserver_nvarchar", "trimmed"), ("oracle_char", "over")] {
        let t = one("abc  ", col, Some(3));
        assert_eq!(str_of(&t, "outcome"), outcome, "{col}");
        if outcome == "trimmed" {
            assert_eq!(opt_bool(&t, "fits"), Some(true));
            let stored = get(&t, "stored").unwrap();
            assert_eq!(num_of(stored, "index"), 3);
            assert!(get(&t, "cut").unwrap() == &Json::Null);
        }
    }
    // MySQL also drops a trailing tab or newline; PostgreSQL does not.
    assert_eq!(str_of(&one("abc\t\n", "mysql_utf8mb4", Some(3)), "outcome"), "trimmed");
    assert_eq!(str_of(&one("abc\t\n", "postgres", Some(3)), "outcome"), "over");
    // Oracle stores '' as NULL.
    let t = one("", "oracle_char", Some(5));
    assert_eq!((str_of(&t, "outcome"), opt_bool(&t, "fits")), ("stored_as_null", Some(true)));
    // NUL anywhere fails in PostgreSQL; utf8mb3 fails on an emoji within n.
    let t = one("ab\0", "postgres", Some(10));
    assert_eq!(str_of(&t, "outcome"), "refused");
    assert!(str_of(&t, "error").contains("22021"));
    let cut = get(&t, "cut").unwrap();
    assert_eq!((num_of(cut, "byte"), str_of(get(cut, "stopped_before").unwrap(), "code_point")), (2, "U+0000"));
    let t = one("a😀", "mysql_utf8mb3", Some(10));
    assert_eq!(str_of(&t, "outcome"), "refused");
    assert!(str_of(&t, "message").contains("utf8mb4 stores it"));
    // An emoji past n is a length error in MySQL (1406), not 1366.
    let t = one("abc😀", "mysql_utf8mb3", Some(2));
    assert_eq!(str_of(&t, "outcome"), "over");
    assert!(str_of(&t, "error").contains("1406"));
    // Oracle VARCHAR2(n CHAR) never holds more than 4,000 bytes.
    let big = "가".repeat(1500); // 1,500 characters, 4,500 bytes
    let t = one(&big, "oracle_char", Some(2000));
    assert_eq!(str_of(&t, "outcome"), "over");
    assert!(str_of(&t, "message").contains("4,500 bytes is over Oracle's 4,000 bytes"), "{}", str_of(&t, "message"));
    let cut = get(&t, "cut").unwrap();
    assert_eq!(num_of(cut, "byte"), 3999);
}

#[test]
fn korean_legacy_encodings() {
    let t = one("똠방각하", "euc_kr", None);
    assert_eq!(str_of(&t, "outcome"), "refused");
    assert!(str_of(&t, "message").contains("CP949 has U+B620 똠"), "{}", str_of(&t, "message"));
    let t = one("똠방각하", "cp949", Some(6));
    assert_eq!((opt_num(&t, "length"), str_of(&t, "outcome")), (Some(8), "over"));
    let cut = get(&t, "cut").unwrap();
    assert_eq!((num_of(cut, "index"), str_of(cut, "before"), str_of(cut, "after")), (3, "똠방각", "하"));
    let t = one("가😀나", "cp949", Some(100));
    assert_eq!((str_of(&t, "outcome"), num_of(&t, "form_bytes")), ("refused", 4 + "&#128512;".len()));
    let cut = get(&t, "cut").unwrap();
    assert_eq!(str_of(get(cut, "stopped_before").unwrap(), "char"), "😀");
}

#[test]
fn x_weighs_urls_and_cuts_outside_them() {
    let text = "Read this: https://example.com/a/very/long/path ok";
    let t = one(text, "x", Some(30));
    assert_eq!((opt_num(&t, "length"), str_of(&t, "outcome")), (Some(37), "over"));
    let cut = get(&t, "cut").unwrap();
    // Keeping part of the URL would leave a broken link that weighs less.
    assert_eq!(&text[..num_of(cut, "byte")], "Read this: ");
    let t = one("", "x", None);
    assert_eq!((str_of(&t, "outcome"), get(&t, "cut").unwrap()), ("refused", &Json::Null));
    let t = one("a\u{FFFE}b", "x", None);
    assert_eq!(str_of(&t, "outcome"), "refused");
    assert_eq!(str_of(&arr_of(&t, "refused")[0], "code_point"), "U+FFFE");
    // Hangul and CJK weigh 2.
    let t = one(&"가".repeat(141), "x", None);
    assert_eq!((opt_num(&t, "length"), opt_bool(&t, "fits")), (Some(282), Some(false)));
    assert_eq!(num_of(get(&t, "cut").unwrap(), "index"), 140);
}

#[test]
fn textarea_counts_line_breaks_once_and_submits_crlf() {
    let t = one("ab\ncd", "utf16", Some(5));
    assert_eq!(str_of(&t, "outcome"), "fits");
    let ta = get(&t, "textarea").unwrap();
    assert_eq!((num_of(ta, "length"), num_of(ta, "submitted")), (5, 6));
    assert!(str_of(&t, "message").contains("a server checking 5 UTF-16 units rejects it"), "{}", str_of(&t, "message"));
    let t = one("ab\r\ncd", "utf16", None);
    let ta = get(&t, "textarea").unwrap();
    assert_eq!((num_of(ta, "length"), num_of(ta, "submitted")), (5, 6));
    assert!(get(&one("abcd", "utf16", None), "textarea").is_none());
}

#[test]
fn width_controls_and_ambiguous_characters() {
    let t = one("a\u{7}b", "width", Some(1));
    assert_eq!((str_of(&t, "outcome"), opt_bool(&t, "fits")), ("unmeasurable", Some(false)));
    assert_eq!(str_of(&arr_of(&t, "refused")[0], "code_point"), "U+0007");
    let t = one("a\u{7}b", "width", None);
    assert_eq!(opt_bool(&t, "fits"), None);
    let r = ok("text_measure", obj(vec![("text", s("①★°")), ("targets", strings(&["width"]))]));
    assert_eq!(opt_num(target(&r, 0), "length"), Some(3));
    let r = ok("text_measure", obj(vec![("text", s("①★°")), ("targets", strings(&["width"])), ("ambiguous_wide", b(true))]));
    assert_eq!(opt_num(target(&r, 0), "length"), Some(6));
    assert!(bool_of(&r, "ambiguous_wide"));
}

#[test]
fn hidden_characters_are_listed_with_every_index() {
    let text = "pay\u{200B}pal \u{202E}cba\u{E0069}\u{E0067}";
    let r = ok("text_measure", obj(vec![("text", s(text)), ("targets", arr(vec![]))]));
    let hidden = arr_of(&r, "hidden");
    let kinds: Vec<&str> = hidden.iter().map(|h| str_of(h, "kind")).collect();
    assert_eq!(kinds, ["invisible", "bidi", "tag", "tag"]);
    assert_eq!((num_of(&hidden[1], "byte"), num_of(&hidden[1], "utf16"), num_of(&hidden[1], "index")), (10, 8, 8));
    assert_eq!(str_of(&hidden[0], "name"), "ZERO WIDTH SPACE");
    assert_eq!(str_of(&r, "hidden_tag_text"), "ig");
    assert_eq!(num_of(&r, "hidden_total"), 4);
    let summary = call("text_measure", obj(vec![("text", s(text)), ("targets", arr(vec![]))])).summary;
    assert!(summary.starts_with("\"pay\\u{200B}pal \\u{202E}cba\\u{E0069}\\u{E0067}\""), "{summary}");
    assert!(summary.contains("U+200B ZERO WIDTH SPACE (invisible) at Python index 3, JavaScript index 3"), "{summary}");
    assert!(summary.contains("Text hidden in tag characters: \"ig\""), "{summary}");
    // Emoji parts are not hidden characters.
    let parts = "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} \u{2764}\u{FE0F} \u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F} 1\u{FE0F}\u{20E3}";
    let r = ok("text_measure", obj(vec![("text", s(parts)), ("targets", arr(vec![]))]));
    assert_eq!(num_of(&r, "hidden_total"), 0);
}

/// The cut is the longest start that fits, between grapheme clusters: the
/// kept text fits when measured again, and one more cluster does not (for
/// the units whose lengths add up).
#[test]
fn the_cut_is_the_longest_start_that_fits() {
    let texts = [
        "👍🏽 Hello, 世界! e\u{301} क्षि 🇰🇷 abc  ",
        "가나다라마바사아자차카타파하 ",
        "naïve café — “quoted” text 😀😀😀",
        "a\u{0}b😀c",
    ];
    let additive = ["utf8", "utf16", "code_points", "graphemes", "width", "cp949", "mysql_utf8mb4", "mysql_utf8mb3", "postgres", "sqlserver_nvarchar", "sqlserver_varchar_utf8", "oracle_byte", "oracle_char", "oracle_nvarchar2"];
    let mut checked = 0;
    for text in texts {
        let bounds = textmeasure::grapheme_boundaries(text);
        for t in additive.iter().chain(["x", "sms"].iter()) {
            for limit in [0, 1, 2, 3, 5, 8, 13, 21] {
                if *t == "sms" && limit == 0 {
                    continue;
                }
                let r = one(text, t, Some(limit));
                let Json::Object(_) = get(&r, "cut").unwrap() else { continue };
                let cut = get(&r, "cut").unwrap();
                let end = num_of(cut, "byte");
                assert!(bounds.contains(&end), "{t} {limit}: cut {end} is not a cluster boundary of {text:?}");
                let kept = &text[..end];
                assert_eq!(num_of(cut, "utf16"), kept.encode_utf16().count());
                assert_eq!(num_of(cut, "index"), kept.chars().count());
                assert_eq!(num_of(cut, "graphemes") + num_of(cut, "dropped_graphemes"), bounds.len() - 1);
                if !kept.is_empty() {
                    let again = one(kept, t, Some(limit));
                    assert_eq!(opt_bool(&again, "fits"), Some(true), "{t} {limit}: {kept:?} does not fit");
                    assert_eq!(opt_num(&again, "length"), Some(num_of(cut, "length")), "{t} {limit}: {kept:?}");
                }
                if additive.contains(t) && get(cut, "stopped_before").unwrap() == &Json::Null {
                    let next = bounds[bounds.iter().position(|&x| x == end).unwrap() + 1];
                    let more = one(&text[..next], t, Some(limit));
                    assert_ne!(str_of(&more, "outcome"), "fits", "{t} {limit}: {:?} also fits", &text[..next]);
                }
                checked += 1;
            }
        }
    }
    assert!(checked > 200, "{checked}");
}

#[test]
fn long_text_is_shortened_in_the_summary() {
    let text = "abcdefghij".repeat(10);
    let summary = call("text_measure", obj(vec![("text", s(&text)), ("targets", strings(&["utf8"]))])).summary;
    assert!(summary.starts_with(&format!("\"{}\"... (100 grapheme clusters) is 100 UTF-8 bytes", &text[..40])), "{summary}");
}
