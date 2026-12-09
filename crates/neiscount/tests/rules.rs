//! The built-in rules: every year and level loads, the limits are the guide's tables (typed
//! in a second time here from the PDFs, so a slip in either copy fails), the schema rejects
//! mistakes a yearly update could make, and areas and added terms work.

use neiscount::{BUILTIN, Level, RuleError, RuleSet, check, check_area};

/// area=chars (0: no limit), from the tables "영역별 입력 가능 최대 글자수".
const TABLES: &[(u16, Level, &str, &str)] = &[
    (
        2024,
        Level::High,
        "p.199",
        "student_name=20 address=300 personal_note=500 attendance_note=500 award_name=100 award_participants=25 license=100 autonomous=500 club=500 career=700 volunteer=250 subject_note=500 individual_note=500 reading_common=500 reading_subject=250 behavior=500 major_1=60 major_2=60 remarks=250",
    ),
    (
        2025,
        Level::High,
        "p.258",
        "student_name=20 address=300 personal_note=500 attendance_note=500 award_name=100 award_participants=25 license=100 autonomous=500 club=500 career=700 volunteer=250 daily_life=1000 subject_note=500 individual_note=500 reading_common=500 reading_subject=250 behavior=500 major_1=60 major_2=60 remarks=250",
    ),
    (
        2025,
        Level::Middle,
        "p.202",
        "student_name=20 address=300 personal_note=500 attendance_note=500 award_name=100 award_participants=25 autonomous=500 club=500 career=700 volunteer=250 daily_life=1000 free_career=1000 free_topic=1000 free_arts=1000 free_club=1000 subject_note=500 individual_note=500 reading_common=500 reading_subject=250 behavior=500",
    ),
    (
        2025,
        Level::Elementary,
        "p.172",
        "student_name=20 address=300 personal_note=500 attendance_note=500 activities_1_4=2000 activities_5_6=1000 career=700 volunteer=250 daily_life=1000 subject_note=500 behavior=500",
    ),
    (
        2026,
        Level::High,
        "p.208",
        "student_name=20 address=300 personal_note=500 attendance_note=500 award_name=100 award_participants=25 license=100 autonomous=500 club=500 career=500 volunteer=50 daily_life=1000 subject_note=500 individual_note=500 reading_common=500 reading_subject=250 behavior=300 major_1=60 major_2=60 remarks=250",
    ),
    (
        2026,
        Level::Middle,
        "p.162",
        "student_name=20 address=300 personal_note=500 attendance_note=500 award_name=100 award_participants=25 autonomous=500 club=500 career=500 volunteer=50 daily_life=1000 free_career=1000 free_topic=1000 free_arts=1000 free_club=1000 subject_note=500 individual_note=500 reading_common=500 reading_subject=250 behavior=300",
    ),
    (
        2026,
        Level::Elementary,
        "p.150",
        "student_name=20 address=300 personal_note=500 attendance_note=500 activities=0 career=0 volunteer=50 daily_life=0 subject_achievement=0 behavior=0",
    ),
];

#[test]
fn limits_match_the_guides_tables() {
    for &(year, level, page, table) in TABLES {
        let set = RuleSet::builtin(year, level).unwrap();
        let got: Vec<String> = set.limits.iter().map(|l| format!("{}={}", l.area, l.chars.unwrap_or(0))).collect();
        assert_eq!(got.join(" "), table, "{year} {level}");
        assert!(set.limits.iter().all(|l| l.page == page), "{year} {level}: page");
        for l in &set.limits {
            assert_eq!(l.bytes(), l.chars.map(|c| c as usize * 3));
        }
        assert_eq!(set.byte_rules.newline, 1, "{year}: the guide says Enter is 1 byte");
    }
    println!("documented: {} limit tables (2024 high, 2025 and 2026 every level) match the guides", TABLES.len());
}

#[test]
fn every_builtin_loads() {
    for (year, _) in BUILTIN {
        for level in Level::ALL {
            match RuleSet::builtin(year, level) {
                Ok(set) => {
                    assert_eq!((set.year, set.level), (year, level));
                    assert!(set.rules.len() >= 20, "{year} {level}: {} rules", set.rules.len());
                    // Every category of the guide is there (mock exams and the school name are
                    // high-school items).
                    let cats: Vec<&str> = set.categories().iter().map(|c| c.0).collect();
                    let mut want = vec![
                        "lang-test",
                        "contest-outside",
                        "outside-award",
                        "cert-test",
                        "paper",
                        "book",
                        "ip",
                        "overseas",
                        "parent",
                        "scholarship",
                        "university",
                        "org",
                        "contest-school",
                        "license",
                    ];
                    if level == Level::High {
                        want.extend(["mock-exam", "school-name"]);
                    }
                    for w in want {
                        assert!(cats.contains(&w), "{year} {level}: no {w}");
                    }
                    if level != Level::High {
                        assert!(!cats.contains(&"mock-exam") && !cats.contains(&"school-name"));
                    }
                }
                Err(RuleError::NoBuiltin { .. }) => assert!(year == 2024 && level != Level::High),
                Err(e) => panic!("{year} {level}: {e}"),
            }
        }
    }
    for level in Level::ALL {
        assert_eq!(RuleSet::latest(level).year, 2026);
    }
    assert_eq!(RuleSet::builtin_years(Level::High), [2024, 2025, 2026]);
    assert_eq!(RuleSet::builtin_years(Level::Middle), [2025, 2026]);
    assert!(matches!(RuleSet::builtin(2023, Level::High), Err(RuleError::NoBuiltin { .. })));
}

#[test]
fn sources_cite_the_guide() {
    let cases = [
        (2024, "토익 점수", "2024 기재요령 p.19 3.가"),
        (2024, "교내 과학탐구대회 참가", "2024 기재요령 p.20 3.파"),
        (2024, "자격증 취득", "2024 기재요령 p.20 3.하"),
        (2025, "토익 점수", "2025 기재요령 p.27 3.가"),
        (2025, "서울대 탐방", "2025 기재요령 p.28 3.타"),
        (2026, "교내 과학탐구대회 참가", "2026 기재요령 p.18 3.나"),
        (2026, "한빛고등학교 축제", "2026 기재요령 p.19 4"),
    ];
    for (year, text, source) in cases {
        let set = RuleSet::builtin(year, Level::High).unwrap();
        let f = check(text, &set);
        assert_eq!(f.len(), 1, "{year} {text}: {f:?}");
        assert_eq!(f[0].source, source, "{year} {text}");
    }
}

#[test]
fn areas_allow_what_the_guide_allows() {
    let set = RuleSet::builtin(2026, Level::High).unwrap();
    let contest = "교내 과학탐구대회 최우수상";
    assert!(!check(contest, &set).is_empty());
    assert!(check_area(contest, &set, Some("award_name")).is_empty());
    // An outside contest is never allowed, not even in the award section.
    assert!(!check_area("전국 과학 전람회 금상", &set, Some("award_name")).is_empty());
    assert!(check_area("컴퓨터활용능력 1급", &set, Some("license")).is_empty());
    assert!(!check_area("컴퓨터활용능력 1급", &set, Some("subject_note")).is_empty());
    // Middle school has no licence section: a licence is forbidden everywhere.
    let ms = RuleSet::builtin(2026, Level::Middle).unwrap();
    assert!(!check_area("컴퓨터활용능력 1급", &ms, Some("license")).is_empty());
    assert!(check_area("한빛고등학교장", &set, Some("award_issuer")).is_empty());
    assert!(check_area("서울대학교병원", &set, Some("volunteer_place")).is_empty());
    // Areas: the limits table first, then areas only rules name.
    let areas = set.areas();
    assert_eq!(&areas[..3], ["student_name", "address", "personal_note"]);
    assert!(areas.contains(&"award_issuer") && areas.contains(&"volunteer_place"));
    assert_eq!(areas.len(), set.limits.len() + 2);
}

#[test]
fn the_schools_own_names_can_be_added() {
    let mut set = RuleSet::builtin(2026, Level::High).unwrap();
    let text = "가람제에서 사회를 맡고 가람인의 날 행사를 기획함. 가람고 학생으로서 자부심을 가짐.";
    assert!(check(text, &set).is_empty());
    set.add_terms("school-own", &["가람제", "가람인", "가람고"]).unwrap();
    let f = check(text, &set);
    let hits: Vec<&str> = f.iter().map(|f| &text[f.span.clone()]).collect();
    assert_eq!(hits, ["가람제", "가람인", "가람고"]);
    assert!(f.iter().all(|f| f.category == "school-name"));
    assert!(matches!(set.add_terms("no-such-rule", &["x"]), Err(RuleError::Schema(_))));
}

#[test]
fn spans_cover_names_before_terms() {
    let set = RuleSet::builtin(2026, Level::High).unwrap();
    let t = "한빛고등학교 축제에서 김철수 교수의 특강을 들음.";
    let hits: Vec<&str> = check(t, &set).iter().map(|f| &t[f.span.clone()]).collect();
    assert_eq!(hits, ["한빛고등학교", "김철수 교수"]);
}

fn bad(src: &str) -> String {
    match RuleSet::from_toml(src, Level::High) {
        Err(e) => e.to_string(),
        Ok(_) => panic!("accepted:\n{src}"),
    }
}

const HEAD: &str = "year = 2027\ntitle = \"t\"\nlevels = [\"high\"]\n[bytes]\nhangul = 3\nascii = 1\nenter = 1\n";

#[test]
fn schema_mistakes_are_caught() {
    let rule = "[[rule]]\nid = \"r\"\ncategory = \"c\"\nlabel = \"l\"\nmessage = \"m\"\nitem = \"3.가\"\npage = \"p.1\"\nterms = [\"토익\"]\n";
    // A good file reads.
    let ok = RuleSet::from_toml(&format!("{HEAD}{rule}"), Level::High).unwrap();
    assert_eq!(ok.rules[0].source, "2027 기재요령 p.1 3.가");
    assert_eq!(check("토익 점수", &ok).len(), 1);
    for (src, why) in [
        (format!("{HEAD}{rule}termz = [\"x\"]\n"), "unknown key"),
        (format!("{HEAD}{rule}overrides = [\"nope\"]\n"), "overrides unknown"),
        (format!("{HEAD}{rule}name_before = \"maybe\"\n"), "name_before"),
        (format!("{HEAD}{rule}levels = [\"middle\"]\n"), "not one of the file's levels"),
        (format!("{HEAD}{rule}terms_from = [\"nowhere.full\"]\n"), "no built-in dictionary"),
        (format!("{HEAD}{rule}{rule}"), "used twice"),
        (format!("{HEAD}{}", rule.replace("[\"토익\"]", "[\"  \"]")), "empty term"),
        (format!("{HEAD}{rule}near = [\"{}\"]\n", "가".repeat(65)), "longer than 64"),
        (HEAD.replace("enter = 1", "enter = 1.5"), "decimal integers"),
        (HEAD.replace("hangul = 3", "hangul = 2"), "hangul = 3"),
        (HEAD.replace("year = 2027\n", ""), "year"),
        (
            format!("{HEAD}[[limit]]\narea = \"a\"\ngroup = \"g\"\nname = \"n\"\nchars = 0\npage = \"p.1\"\n"),
            "positive",
        ),
        (
            format!(
                "{HEAD}[[limit]]\narea = \"a\"\ngroup = \"g\"\nname = \"n\"\npage = \"p.1\"\n[[limit]]\narea = \"a\"\ngroup = \"g\"\nname = \"n\"\npage = \"p.1\"\n"
            ),
            "listed twice",
        ),
    ] {
        let e = bad(&src);
        assert!(e.contains(why), "expected {why:?} in {e:?}");
    }
}

#[test]
fn touching_findings_of_one_category_merge() {
    // 경시 and 대회 are separate terms of contest-school; written together they are one span.
    let ms = RuleSet::builtin(2026, Level::Middle).unwrap();
    let text = "교내 수학경시대회에 참가하여";
    let f = check_area(text, &ms, Some("club"));
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!((&text[f[0].span.clone()], f[0].category), ("경시대회", "contest-school"));
    // With a space between them they stay two findings, each underlining its own word.
    let f = check_area("교내 수학 경시 대회에 참가하여", &ms, Some("club"));
    assert_eq!(f.iter().map(|f| f.category).collect::<Vec<_>>(), ["contest-school", "contest-school"]);
    // Different categories that touch stay apart.
    let hs = RuleSet::builtin(2026, Level::High).unwrap();
    let f = check("토익서울대", &hs);
    assert_eq!(f.iter().map(|f| f.category).collect::<Vec<_>>(), ["lang-test", "university"]);
}
