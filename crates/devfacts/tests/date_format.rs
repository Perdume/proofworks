//! date_format: the traps it exists for, its arguments and errors, and the
//! parts the recorded-library replay does not reach (default instants in a
//! zone, wall-clock instants in DST gaps and folds, translations, the
//! cross-family check, dialects that are not covered).

mod common;
use common::*;

fn df(args: Json) -> Json {
    ok("date_format", args)
}

fn args(pattern: &str, dialect: &str) -> Vec<(&'static str, Json)> {
    vec![("pattern", s(pattern)), ("dialect", s(dialect))]
}

fn with(mut a: Vec<(&'static str, Json)>, extra: Vec<(&'static str, Json)>) -> Json {
    a.extend(extra);
    obj(a)
}

fn outputs(v: &Json) -> Vec<String> {
    arr_of(v, "renders").iter().map(|r| str_of(r, "output").to_string()).collect()
}

fn rules(v: &Json) -> Vec<(String, String)> {
    arr_of(v, "findings").iter().map(|f| (str_of(f, "rule").to_string(), str_of(f, "severity").to_string())).collect()
}

fn has_rule(v: &Json, rule: &str, severity: &str) -> bool {
    rules(v).iter().any(|(r, sv)| r == rule && sv == severity)
}

fn other<'a>(v: &'a Json, dialect: &str) -> &'a Json {
    arr_of(v, "other_dialects").iter().find(|o| str_of(o, "dialect") == dialect).unwrap_or_else(|| panic!("{dialect}"))
}

#[test]
fn week_year_at_the_default_trap_instants() {
    let r = call("date_format", obj(args("YYYY-MM-dd", "java")));
    assert!(!r.is_error);
    let v = r.structured.unwrap();
    assert_eq!(outputs(&v), ["2026-12-29", "2027-01-01", "2024-02-29", "2025-07-04"]);
    let at: Vec<&str> = arr_of(&v, "renders").iter().map(|r| str_of(r, "at")).collect();
    assert_eq!(at, ["2025-12-29T13:05:09.123456789Z", "2027-01-01T00:00:00Z", "2024-02-29T12:00:00Z", "2025-07-04T09:08:07.5Z"]);
    let note = str_of(&arr_of(&v, "renders")[0], "note");
    assert!(note.contains("week-based year is 2026") && note.contains("ISO week 2026-W01") && note.contains("day 363 of 2025"), "{note}");
    assert!(has_rule(&v, "week-year", "high"));
    assert_eq!((str_of(&v, "dialect"), str_of(&v, "family"), str_of(&v, "timezone"), str_of(&v, "locale")), ("java", "ldml", "UTC", "en"));
    // date-fns refuses YYYY; SimpleDateFormat and ICU print the same.
    assert!(!bool_of(other(&v, "date-fns"), "accepted"));
    assert!(bool_of(other(&v, "java-sdf"), "same") && bool_of(other(&v, "icu"), "same"));
    assert!(r.summary.starts_with("java prints \"YYYY-MM-dd\" as \"2026-12-29\" at 2025-12-29T13:05:09.123456789Z"), "{}", r.summary);
    assert!(r.summary.contains("High: YYYY is the week-based year"), "{}", r.summary);
    assert!(r.summary.contains("date-fns rejects it"), "{}", r.summary);
    println!("documented: date_format YYYY prints 2026 on 2025-12-29, date-fns rejects it");
}

#[test]
fn simpledateformat_fraction_and_the_other_ldml_libraries() {
    let r = call("date_format", obj(args("yyyy-MM-dd HH:mm:ss.SSSSSS", "java-sdf")));
    let v = r.structured.unwrap();
    assert_eq!(outputs(&v)[0], "2025-12-29 13:05:09.000123");
    assert!(has_rule(&v, "sdf-millis", "high"));
    let java = other(&v, "java");
    assert!(!bool_of(java, "same"));
    let d = &arr_of(java, "differences")[0];
    assert_eq!((str_of(d, "at"), str_of(d, "output")), ("2025-12-29T13:05:09.123456789Z", "2025-12-29 13:05:09.123456"));
    assert!(r.summary.contains("java prints \"2025-12-29 13:05:09.123456\""), "{}", r.summary);
    assert!(r.summary.contains("icu and date-fns print \"2025-12-29 13:05:09.123000\""), "{}", r.summary);
    // compare: false leaves the other libraries out.
    let v = df(with(args("yyyy", "java-sdf"), vec![("compare", b(false))]));
    assert!(arr_of(&v, "other_dialects").is_empty());
}

#[test]
fn a_pattern_of_the_other_family() {
    // strftime syntax in an LDML library: '%' is literal, Y the week year.
    let r = call("date_format", obj(args("%Y-%m-%d", "java")));
    let v = r.structured.unwrap();
    assert_eq!(outputs(&v)[0], "%2026-%5-%29");
    let f = arr_of(&v, "findings").iter().find(|f| str_of(f, "rule") == "strftime-syntax").expect("strftime-syntax");
    assert_eq!((str_of(f, "severity"), num_of(f, "start"), num_of(f, "end")), ("high", 0, 8));
    assert!(str_of(f, "message").contains("in java write yyyy-MM-dd"), "{}", str_of(f, "message"));
    // An LDML pattern in a strftime library prints itself.
    let v = df(obj(args("yyyy-MM-dd'T'HH:mm:ss", "python")));
    assert_eq!(outputs(&v), vec!["yyyy-MM-dd'T'HH:mm:ss"; 4]);
    let f = arr_of(&v, "findings").iter().find(|f| str_of(f, "rule") == "no-conversions").expect("no-conversions");
    assert!(str_of(f, "message").contains("in python write %Y-%m-%dT%H:%M:%S"), "{}", str_of(f, "message"));
    assert_eq!(str_of(f, "severity"), "high");
    // PHP date() letters given to the php (strftime) dialect.
    let v = df(obj(args("Y-m-d H:i:s", "php")));
    let f = arr_of(&v, "findings").iter().find(|f| str_of(f, "rule") == "no-conversions").expect("no-conversions");
    assert!(str_of(f, "message").contains("prints it unchanged"), "{}", str_of(f, "message"));
    assert_eq!(str_of(f, "severity"), "medium");
    // A real strftime pattern and plain literal text are not flagged.
    for (p, d) in [("%Y-%m-%d", "c"), ("yyyy-MM-dd", "java"), ("-", "c"), ("'at' HH:mm", "java")] {
        let v = df(obj(args(p, d)));
        assert!(!rules(&v).iter().any(|(r, _)| r == "no-conversions" || r == "strftime-syntax"), "{p} {d}: {:?}", rules(&v));
    }
}

#[test]
fn python_epoch_seconds_and_zones() {
    let r = call("date_format", with(args("%s", "python"), vec![("timezone", s("Asia/Seoul"))]));
    let v = r.structured.unwrap();
    // The default instants are wall-clock times in the zone.
    let first = &arr_of(&v, "renders")[0];
    assert_eq!((str_of(first, "at"), str_of(first, "local")), ("2025-12-29T04:05:09.123456789Z", "2025-12-29T13:05:09.123456789+09:00"));
    assert!(str_of(first, "note").contains("KST +09:00"), "{}", str_of(first, "note"));
    // Python reads the wall clock as if it were in the process zone.
    assert_eq!(str_of(first, "output"), "1767013509");
    assert_eq!(str_of(&arr_of(other(&v, "c"), "differences")[0], "output"), "1766981109");
    assert!(bool_of(other(&v, "php"), "same"));
    assert!(has_rule(&v, "epoch-wall-clock", "high"));
    // A fixed offset and UTC.
    let v = df(with(args("XXX", "java"), vec![("timezone", s("+05:30"))]));
    assert_eq!(outputs(&v)[0], "+05:30");
    let v = df(with(args("XXX", "java"), vec![("timezone", s("UTC"))]));
    assert_eq!(outputs(&v)[0], "Z");
}

#[test]
fn instants_in_every_accepted_form() {
    let ny = ("timezone", s("America/New_York"));
    let v = df(with(
        args("yyyy-MM-dd HH:mm:ss.SSS XXX", "java"),
        vec![
            ("instants", strings(&["2025-12-29T13:05:09.123Z", "2025-12-29T22:05:09+09:00", "2025-12-29T08:05:09", "@1767013509.5", "@-1"])),
            ny.clone(),
        ],
    ));
    assert_eq!(
        outputs(&v),
        [
            "2025-12-29 08:05:09.123 -05:00",
            "2025-12-29 08:05:09.000 -05:00",
            "2025-12-29 08:05:09.000 -05:00",
            "2025-12-29 08:05:09.500 -05:00",
            "1969-12-31 18:59:59.000 -05:00"
        ]
    );
    // A wall-clock time in a DST gap moves later by the gap; in a fold the
    // earlier instant is taken; both say so.
    let v = df(with(args("HH:mm XXX", "java"), vec![("instants", strings(&["2025-03-09T02:30:00", "2025-11-02T01:30:00"])), ny]));
    assert_eq!(outputs(&v), ["03:30 -04:00", "01:30 -04:00"]);
    let notes: Vec<&str> = arr_of(&v, "renders").iter().map(|r| str_of(r, "note")).collect();
    assert!(notes[0].contains("does not exist in America/New_York (a DST gap)"), "{}", notes[0]);
    assert!(notes[1].contains("occurs twice in America/New_York (a DST fold)"), "{}", notes[1]);
    // Outside 1583..=9999 the render fails for that instant only.
    let v = df(with(args("yyyy", "java"), vec![("instants", strings(&["1500-01-01T00:00:00Z", "2025-01-01T00:00:00Z"]))]));
    let rs = arr_of(&v, "renders");
    assert!(matches!(get(&rs[0], "output"), Some(Json::Null)) && str_of(&rs[0], "error").contains("outside the supported range"));
    assert_eq!(str_of(&rs[1], "output"), "2025");
    // now is accepted.
    assert_eq!(arr_of(&df(with(args("yyyy", "java"), vec![("instants", strings(&["now"]))])), "renders").len(), 1);
}

#[test]
fn translations() {
    let v = df(with(args("%Y-%m-%dT%H:%M:%S.%f%z", "python"), vec![("translate_to", strings(&["java", "ruby", "date-fns", "java"]))]));
    let tr = arr_of(&v, "translations");
    assert_eq!(tr.len(), 3, "duplicates are dropped");
    let get_tr = |to: &str| tr.iter().find(|t| str_of(t, "to") == to).unwrap();
    assert_eq!((str_of(get_tr("java"), "pattern"), bool_of(get_tr("java"), "verified")), ("yyyy-MM-dd'T'HH:mm:ss.SSSSSSxxxx", true));
    // Ruby prints microseconds with %6N.
    assert_eq!((str_of(get_tr("ruby"), "pattern"), bool_of(get_tr("ruby"), "verified")), ("%Y-%m-%dT%H:%M:%S.%6N%z", true));
    let dfns = get_tr("date-fns");
    assert!(!bool_of(dfns, "verified"));
    assert_eq!(str_of(&arr_of(dfns, "untranslatable")[0], "text"), "%f");
    // The week-based year has no date-fns token in en.
    let r = call("date_format", with(args("YYYY", "java"), vec![("translate_to", strings(&["date-fns"]))]));
    let t = &arr_of(r.structured.as_ref().unwrap(), "translations")[0];
    assert!(!bool_of(t, "verified") && str_of(&arr_of(t, "untranslatable")[0], "text") == "YYYY");
    assert!(r.summary.contains("Translation: date-fns has no exact translation"), "{}", r.summary);
    // A rejected pattern has nothing to translate.
    let r = call("date_format", with(args("YYYY", "date-fns"), vec![("translate_to", strings(&["java"]))]));
    let v = r.structured.unwrap();
    assert!(!bool_of(&v, "accepted") && arr_of(&v, "tokens").is_empty() && arr_of(&v, "renders").iter().all(|r| matches!(get(r, "output"), Some(Json::Null))));
    assert!(str_of(&arr_of(&v, "translations")[0], "error").contains("rejects"));
    assert!(r.summary.starts_with("date-fns rejects \"YYYY\": use `yyyy` instead of `YYYY`"), "{}", r.summary);
    assert!(r.summary.contains("java, java-sdf and icu accept it"), "{}", r.summary);
    println!("documented: date_format translations are verified or list the tokens without an equivalent");
}

#[test]
fn ruby_fraction_widths_are_fields() {
    let v = df(obj(args("%H:%M:%S.%3N|%6N", "ruby")));
    assert_eq!(outputs(&v)[0], "13:05:09.123|123456");
    assert!(rules(&v).is_empty(), "{:?}", rules(&v));
}

#[test]
fn zone_history_caveat() {
    let at = |t: &str, zone: &str| with(args("zzzz", "java"), vec![("instants", strings(&[t])), ("timezone", s(zone))]);
    let v = df(at("1999-08-16T23:05:09Z", "America/Mexico_City"));
    let f = arr_of(&v, "findings").iter().find(|f| str_of(f, "rule") == "zone-history").expect("zone-history");
    assert!(str_of(f, "message").contains("in America/Mexico_City in 1999"), "{}", str_of(f, "message"));
    for (t, zone) in [("2025-08-16T23:05:09Z", "America/Mexico_City"), ("1999-08-16T23:05:09Z", "UTC"), ("1999-08-16T23:05:09Z", "+05:30")] {
        let v = df(at(t, zone));
        assert!(!rules(&v).iter().any(|(r, _)| r == "zone-history"), "{t} {zone}");
    }
    // Offsets come from the tz database and carry no caveat.
    let v = df(with(args("XXX", "java"), vec![("instants", strings(&["1999-08-16T23:05:09Z"])), ("timezone", s("America/Mexico_City"))]));
    assert_eq!(outputs(&v), ["-05:00"]);
    assert!(rules(&v).is_empty());
}

#[test]
fn icu_generic_names_in_a_repeated_hour() {
    // 01:59:59 AKDT on 2033-11-06 comes again an hour later as AKST: ICU
    // prints the partial-location form there, which the tool does not have.
    let call_at = |d: &str, t: &str| df(with(args("v", d), vec![("instants", strings(&[t])), ("timezone", s("America/Anchorage"))]));
    let v = call_at("icu", "2033-11-06T09:59:59Z");
    let f = arr_of(&v, "findings").iter().find(|f| str_of(f, "rule") == "zone-name-fold").expect("zone-name-fold");
    assert!(str_of(f, "message").contains("at 2033-11-06T01:59:59-08:00"), "{}", str_of(f, "message"));
    assert_eq!((num_of(f, "start"), num_of(f, "end")), (0, 1));
    // Asked for java, the note is about the ICU column of other_dialects.
    let v = call_at("java", "2033-11-06T09:59:59Z");
    assert!(rules(&v).iter().any(|(r, _)| r == "zone-name-fold"));
    // The second pass and ordinary times carry no note.
    for t in ["2033-11-06T10:59:59Z", "2033-07-01T12:00:00Z"] {
        assert!(!rules(&call_at("icu", t)).iter().any(|(r, _)| r == "zone-name-fold"), "{t}");
    }
}

#[test]
fn argument_errors_say_what_to_send() {
    let e = err("date_format", obj(args("YYYY-MM-DD", "moment")));
    assert!(e.contains("\"moment\" is not covered") && e.contains("YYYY is the calendar year") && e.contains("java ("), "{e}");
    let e = err("date_format", obj(args("2006-01-02", "go")));
    assert!(e.contains("Mon Jan 2 15:04:05 MST 2006"), "{e}");
    let e = err("date_format", obj(args("x", "cobol")));
    assert!(e.starts_with("dialect \"cobol\" is not covered. Covered dialects:"), "{e}");
    let e = err("date_format", with(args("x", "java"), vec![("translate_to", strings(&["dayjs"]))]));
    assert!(e.starts_with("translate_to \"dayjs\" is not covered"), "{e}");
    let e = err("date_format", with(args("x", "java"), vec![("timezone", s("Mars/Olympus"))]));
    assert!(e.contains("timezone \"Mars/Olympus\": unknown time zone"), "{e}");
    let e = err("date_format", with(args("x", "java"), vec![("timezone", s("../../etc/passwd"))]));
    assert!(e.contains("unknown time zone"), "{e}");
    let e = err("date_format", with(args("x", "java"), vec![("locale", s("ko-KR"))]));
    assert!(e.contains("use en, en-US or en-GB"), "{e}");
    let e = err("date_format", with(args("x", "java"), vec![("instants", strings(&["29/12/2025"]))]));
    assert!(e.contains("is not RFC 3339"), "{e}");
    let e = err("date_format", with(args("x", "java"), vec![("instants", strings(&["@1e9"]))]));
    assert!(e.contains("whole seconds"), "{e}");
    // Aliases and locale spellings are accepted.
    for (d, name) in [("Kotlin", "java"), ("SimpleDateFormat", "java-sdf"), ("swift", "icu"), ("strftime", "c"), ("py", "python")] {
        assert_eq!(str_of(&df(obj(args("y", d))), "dialect"), name);
    }
    assert_eq!(str_of(&df(with(args("y", "java"), vec![("locale", s("en_GB"))])), "locale"), "en-GB");
    // Schema: missing pattern, an empty one, too many instants.
    err("date_format", obj(vec![("dialect", s("java"))]));
    err("date_format", obj(args("", "java")));
    let many: Vec<Json> = (0..101).map(|_| s("now")).collect();
    err("date_format", with(args("y", "java"), vec![("instants", arr(many))]));
    println!("documented: date_format argument errors name the fix; moment, Go and other uncovered dialects are refused with what differs");
}
