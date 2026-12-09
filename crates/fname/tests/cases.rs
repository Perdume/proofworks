//! Hand-written cases: the Windows rules from Microsoft's documents (there is no Windows here
//! to ask), the other targets, the synthetic roster from the brief, and whole-folder plans.

use fname::{
    At, Code, FileIn, Kind, Level, Meta, Os, Person, Roster, Rule, Rules, SortBy, check, is_valid, match_roster, plan,
    simulate,
};

fn errors(name: &str, os: Os) -> Vec<&'static str> {
    let mut v: Vec<&'static str> =
        check(name, os).iter().filter(|i| i.level == Level::Error).map(|i| i.code.name()).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// (name, target, error codes). Sources: Microsoft "Naming Files, Paths, and Namespaces";
/// "Restrictions and limitations in OneDrive and SharePoint"; "What are the file path length
/// limits?"; Apple "Rename files, folders, and disks on Mac"; Linux limits.h.
const NAME_CASES: &[(&str, Os, &[&str])] = &[
    ("보고서.hwp", Os::Windows, &[]),
    ("보고서.hwp", Os::All, &[]),
    // Device names, alone, with an extension, with spaces before the dot, any case.
    ("CON", Os::Windows, &["reserved_name"]),
    ("con", Os::Windows, &["reserved_name"]),
    ("CON.txt", Os::Windows, &["reserved_name"]),
    ("Con.Txt", Os::Windows, &["reserved_name"]),
    ("NUL.tar.gz", Os::Windows, &["reserved_name"]),
    ("nul .txt", Os::Windows, &["reserved_name"]),
    ("PRN.hwp", Os::Windows, &["reserved_name"]),
    ("AUX", Os::Windows, &["reserved_name"]),
    ("COM1.jpg", Os::Windows, &["reserved_name"]),
    ("COM9", Os::Windows, &["reserved_name"]),
    ("COM¹", Os::Windows, &["reserved_name"]),
    ("LPT³.txt", Os::Windows, &["reserved_name"]),
    ("lpt5.doc", Os::Windows, &["reserved_name"]),
    ("CONIN$", Os::Windows, &["reserved_name"]),
    ("conout$.log", Os::Windows, &["reserved_name"]),
    ("COM10", Os::Windows, &[]),
    ("COM0", Os::Windows, &[]),
    ("COM0", Os::OneDrive, &["reserved_name"]),
    ("LPT0.txt", Os::OneDrive, &["reserved_name"]),
    ("CONSOLE.txt", Os::Windows, &[]),
    ("CON_.txt", Os::Windows, &[]),
    ("my CON.txt", Os::Windows, &[]),
    ("CON.txt", Os::Linux, &[]),
    ("CON.txt", Os::MacOs, &[]),
    ("CON.txt", Os::All, &["reserved_name"]),
    // Trailing period or space.
    ("a.", Os::Windows, &["trailing_dot_space"]),
    ("a ", Os::Windows, &["trailing_dot_space"]),
    ("보고서.hwp.", Os::Windows, &["trailing_dot_space"]),
    ("a.", Os::OneDrive, &["trailing_dot_space"]),
    ("a.", Os::Linux, &[]),
    ("a.", Os::MacOs, &[]),
    (".hidden", Os::Windows, &[]),
    (".", Os::Windows, &["dot_name"]),
    ("..", Os::Linux, &["dot_name"]),
    ("", Os::Linux, &["empty"]),
    // Reserved characters.
    ("a<b", Os::Windows, &["forbidden_char"]),
    ("a>b", Os::Windows, &["forbidden_char"]),
    ("보고서:최종", Os::Windows, &["forbidden_char"]),
    ("say \"hi\"", Os::Windows, &["forbidden_char"]),
    ("a/b", Os::Windows, &["forbidden_char"]),
    ("a\\b", Os::Windows, &["forbidden_char"]),
    ("a|b", Os::Windows, &["forbidden_char"]),
    ("왜?", Os::Windows, &["forbidden_char"]),
    ("*.txt", Os::Windows, &["forbidden_char"]),
    ("a\u{1}b", Os::Windows, &["control_char"]),
    ("tab\there", Os::Windows, &["control_char"]),
    ("a\u{1f}", Os::Windows, &["control_char"]),
    ("a\u{7f}", Os::Windows, &[]),
    ("a:b", Os::MacOs, &["forbidden_char"]),
    ("a/b", Os::MacOs, &["forbidden_char"]),
    ("a\\b", Os::MacOs, &[]),
    ("a:b", Os::Linux, &[]),
    ("a/b", Os::Linux, &["forbidden_char"]),
    ("a\0b", Os::Linux, &["control_char"]),
    ("a\u{1}b", Os::Linux, &[]),
    ("a?b", Os::OneDrive, &["forbidden_char"]),
    ("：？", Os::Windows, &[]), // full-width look-alikes are fine
    // OneDrive's own.
    ("~$보고서.docx", Os::OneDrive, &["onedrive_prefix"]),
    ("~$보고서.docx", Os::Windows, &[]),
    ("a_vti_b.txt", Os::OneDrive, &["onedrive_vti"]),
    ("A_VTI_B.txt", Os::OneDrive, &["onedrive_vti"]),
    (".lock", Os::OneDrive, &["onedrive_name"]),
    ("Desktop.ini", Os::OneDrive, &["onedrive_name"]),
    (" a.txt", Os::OneDrive, &["leading_space"]),
    (" a.txt", Os::Windows, &[]),
    ("forms", Os::OneDrive, &[]), // a warning: only at the root of a library
];

#[test]
fn name_rules() {
    for (name, os, want) in NAME_CASES {
        assert_eq!(errors(name, *os), *want, "{name:?} on {os:?}");
    }
    println!("cases: {} hand-written name checks", NAME_CASES.len());
}

#[test]
fn lengths() {
    let n255: String = "a".repeat(255);
    let n256: String = "a".repeat(256);
    assert!(is_valid(&n255, Os::Windows));
    assert_eq!(errors(&n256, Os::Windows), ["too_long"]);
    // 255 UTF-16 units on Windows and macOS; 255 UTF-8 bytes on Linux.
    let h85: String = "가".repeat(85);
    let h86: String = "가".repeat(86);
    let h255: String = "가".repeat(255);
    assert!(is_valid(&h255, Os::Windows));
    assert!(is_valid(&h255, Os::MacOs));
    assert!(is_valid(&h85, Os::Linux));
    assert_eq!(errors(&h86, Os::Linux), ["too_long"]);
    assert_eq!(errors(&h86, Os::All), ["too_long"]);
    // An emoji outside the BMP is two UTF-16 units.
    let e128: String = "😀".repeat(128);
    assert_eq!(errors(&e128, Os::Windows), ["too_long"]);
    // Path length is a warning, and only when the folder is known.
    let dir = format!("C:\\{}", "d".repeat(250));
    let w = fname::check_in("보고서.hwp", Os::Windows, Some(&dir));
    assert!(w.iter().any(|i| i.code == Code::PathTooLong && i.level == Level::Warning));
    assert!(fname::check_in("보고서.hwp", Os::Windows, Some("C:\\Users")).iter().all(|i| i.code != Code::PathTooLong));
}

#[test]
fn warnings() {
    let nfd = fname::nfd("한글.hwp");
    let w = check(&nfd, Os::Windows);
    assert!(w.iter().any(|i| i.code == Code::NotNfc && i.level == Level::Warning));
    assert!(check(&nfd, Os::MacOs).is_empty());
    let w = check(".bashrc", Os::MacOs);
    assert!(w.iter().any(|i| i.code == Code::Hidden && i.level == Level::Warning));
}

fn roster() -> Roster {
    Roster {
        people: vec![
            Person::new("10201", "이민"),
            Person::new("10202", "이민수"),
            Person::new("10203", "김서연"),
            Person::new("10204", "김서연"),
            Person::new("10205", "박지호"),
            Person { aliases: vec![String::from("Yerin")], ..Person::new("10206", "최예린") },
            Person::new("10207", "정하은"),
        ],
    }
}

/// (file name, kind, person) for the synthetic roster: a short name inside a longer one,
/// namesakes, number-only files, numbers inside longer numbers, NFD names, aliases.
const ROSTER_CASES: &[(&str, Kind, Option<usize>)] = &[
    ("이민수_독후감.hwp", Kind::One, Some(1)),
    ("이민_독후감.hwp", Kind::One, Some(0)),
    ("독후감 이민.hwp", Kind::One, Some(0)),
    ("이민수보고서.hwp", Kind::Check, None), // 이민수 glued to 보고서
    ("2반이민수.hwp", Kind::One, Some(1)),   // number + 반 before the name
    ("3번 이민수.hwp", Kind::One, Some(1)),
    ("김서연.hwp", Kind::Check, None), // namesakes
    ("10203 김서연.hwp", Kind::One, Some(2)),
    ("10204_김서연_독후감.hwp", Kind::One, Some(3)),
    ("10203.hwp", Kind::One, Some(2)),
    ("10205.pdf", Kind::One, Some(4)),
    ("2026102051.hwp", Kind::None, None),    // the number inside a longer number
    ("10201_이민수.hwp", Kind::Check, None), // number says 이민, name says 이민수
    ("10201_10202.hwp", Kind::Check, None),
    ("박지호_정하은_모둠.hwp", Kind::Check, None),
    ("yerin-report.docx", Kind::One, Some(5)),
    ("YERIN.docx", Kind::One, Some(5)),
    ("보고서 최종(1).hwp", Kind::None, None),
    ("KakaoTalk_20260302_1234.jpg", Kind::None, None),
];

#[test]
fn roster_cases() {
    let r = roster();
    for (name, kind, person) in ROSTER_CASES {
        let m = match_roster(name, &r);
        assert_eq!((m.kind, m.person), (*kind, *person), "{name}: {}", m.reason);
        // The same answer for the decomposed name a Mac sends.
        let d = match_roster(&fname::nfd(name), &r);
        assert_eq!((d.kind, d.person), (*kind, *person), "NFD {name}");
    }
    let m = match_roster("김서연.hwp", &r);
    assert_eq!(m.candidates, [2, 3]);
    assert!(m.reason.contains("동명이인"), "{}", m.reason);
    let m = match_roster("이민수보고서.hwp", &r);
    assert_eq!(m.candidates, [1]);
    assert!(m.reason.contains("확인"), "{}", m.reason);
    println!("cases: {} roster matches (and their NFD forms)", ROSTER_CASES.len());
}

fn files(names: &[&str]) -> Vec<FileIn> {
    names.iter().map(|n| FileIn::new(n)).collect()
}

fn run(p: &fname::Plan, input: &[FileIn]) -> Vec<String> {
    let orig: Vec<String> = input.iter().map(|f| f.name.clone()).collect();
    let after = simulate(&orig, &[], &p.steps, p.order_key).unwrap();
    assert_eq!(simulate(&after, &[], &p.undo().steps, p.order_key).unwrap(), orig);
    after
}

#[test]
fn teacher_folder() {
    // Collected homework: a roster template, copy marks, a namesake, a missing student.
    let input = files(&[
        "이민수_독후감 최종(1).hwp",
        "독후감_10203_김서연.hwp",
        "김서연 독후감.hwp",
        "박지호 - 복사본.hwp",
        "이민수_독후감.hwp",
        "KakaoTalk_20260302_1234.jpg",
        &fname::nfd("10206 최예린.hwpx"),
    ]);
    let mut rules = Rules::new(vec![Rule::Template { pattern: String::from("{학번}_{이름}_{과제}") }]);
    rules.roster = Some(roster());
    rules.vars.push((String::from("과제"), String::from("독후감")));
    let p = plan(&input, &rules, Os::Windows);
    let new: Vec<&str> = p.files.iter().map(|r| r.to.as_str()).collect();
    assert_eq!(
        new,
        [
            "10202_이민수_독후감.hwp",
            "10203_김서연_독후감.hwp",
            "김서연 독후감.hwp",
            "10205_박지호_독후감.hwp",
            "10202_이민수_독후감_2.hwp",
            "KakaoTalk_20260302_1234.jpg",
            "10206_최예린_독후감.hwpx",
        ]
    );
    let code_of = |f: usize| -> Vec<Code> { p.issues.iter().filter(|i| i.file == Some(f)).map(|i| i.code).collect() };
    assert!(code_of(2).contains(&Code::RosterCheck));
    assert!(code_of(4).contains(&Code::DuplicateName));
    assert!(code_of(5).contains(&Code::RosterNone));
    let missing: Vec<usize> =
        p.issues.iter().filter(|i| i.code == Code::RosterMissing).filter_map(|i| i.person).collect();
    assert_eq!(missing, [0, 3, 6]); // 이민, the second 김서연, 정하은
    let dup: Vec<usize> = p.issues.iter().filter(|i| i.code == Code::RosterDuplicate).filter_map(|i| i.file).collect();
    assert_eq!(dup, [0, 4]);
    run(&p, &input);
}

#[test]
fn photos_by_date() {
    let mut input = files(&["IMG_0003.JPG", "IMG_0001.JPG", "IMG_0002.JPG", "메모.txt"]);
    let dates = ["2026-03-02 09:00:00", "2026-03-01 10:00:00", "2026-03-02 08:00:00"];
    for (f, d) in input.iter_mut().zip(dates) {
        f.meta = Meta { taken: fname::DateTime::parse(d), modified: None };
    }
    let rules = Rules::new(vec![
        Rule::Replace {
            find: String::from("IMG_*"),
            with: String::from("사진"),
            wildcard: true,
            ignore_case: false,
            first_only: false,
            part: fname::Part::Stem,
        },
        Rule::Date {
            from: fname::DateFrom::Taken,
            format: String::from("YYYY-MM-DD"),
            at: At::Prefix,
            sep: String::from("_"),
        },
        Rule::Number {
            start: 1,
            step: 1,
            width: 2,
            at: At::Suffix,
            sep: String::from("_"),
            sort: SortBy::Taken,
            descending: false,
        },
        Rule::ExtCase(fname::Case::Lower),
    ]);
    let p = plan(&input, &rules, Os::All);
    let new: Vec<&str> = p.files.iter().map(|r| r.to.as_str()).collect();
    assert_eq!(new, ["2026-03-02_사진_03.jpg", "2026-03-01_사진_01.jpg", "2026-03-02_사진_02.jpg", "메모_04.txt"]);
    assert!(p.issues.iter().any(|i| i.code == Code::NoDate && i.file == Some(3)));
    run(&p, &input);
}

#[test]
fn cycles_and_chains() {
    // A three-cycle and a chain into a free name.
    let input = files(&["1.txt", "2.txt", "3.txt", "a.txt", "b.txt"]);
    let pairs = [("1.txt", "2.txt"), ("2.txt", "3.txt"), ("3.txt", "1.txt"), ("a.txt", "b.txt"), ("b.txt", "c.txt")];
    let rules =
        Rules::new(vec![Rule::Map { pairs: pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect() }]);
    let p = plan(&input, &rules, Os::Windows);
    assert_eq!(run(&p, &input), ["2.txt", "3.txt", "1.txt", "b.txt", "c.txt"]);
    assert_eq!(p.steps.iter().filter(|s| s.temp).count(), 2); // one cycle: out to a temporary name and back
    assert_eq!(p.steps.len(), 6);
    // The chain runs from its free end.
    let pos = |from: &str| p.steps.iter().position(|s| s.from == from).unwrap();
    assert!(pos("b.txt") < pos("a.txt"));
    assert!(p.issues.iter().any(|i| i.code == Code::Cycle));
}

#[test]
fn mac_names_and_case() {
    let nfd = fname::nfd("보고서.HWP");
    let input = files(&[&nfd, "사진.JPG"]);
    let rules = Rules::new(vec![Rule::ExtCase(fname::Case::Lower)]);
    let p = plan(&input, &rules, Os::Windows);
    assert_eq!(p.files[0].to, "보고서.hwp");
    assert!(p.files[0].reasons.iter().any(|r| r == "맥 한글 합치기"));
    // Both renames only change case or normalization, so each goes through a temporary name.
    assert_eq!(p.steps.len(), 4);
    assert!(p.issues.iter().filter(|i| i.code == Code::ViaTemp).count() == 2);
    run(&p, &input);
    // Linux tells the names apart, but the step order is still safe on a Mac.
    let p = plan(&input, &rules, Os::Linux);
    assert_eq!(p.order_key, Os::All);
}

#[test]
fn fixes_and_conflicts() {
    let input = files(&["CON.txt", "보고서:최종.hwp", "a.", "목록.txt"]);
    let rules = Rules { existing: vec![String::from("CON_.txt"), String::from("a")], ..Rules::default() };
    let p = plan(&input, &rules, Os::Windows);
    let new: Vec<&str> = p.files.iter().map(|r| r.to.as_str()).collect();
    assert_eq!(new, ["CON__2.txt", "보고서_최종.hwp", "a_2", "목록.txt"]);
    assert!(p.issues.iter().any(|i| i.code == Code::ExistingConflict && i.file == Some(0)));
    assert!(p.issues.iter().any(|i| i.code == Code::Reserved && i.file == Some(0)));
    assert!(p.issues.iter().any(|i| i.code == Code::ForbiddenChar && i.file == Some(1)));
    // Linux keeps every one of these names.
    let p = plan(&input, &Rules::default(), Os::Linux);
    assert_eq!(p.changed(), 0);
}

#[test]
fn copy_marks_numbered() {
    let input =
        files(&["보고서 최종(1).hwp", "보고서 최종 - 복사본.hwp", "보고서 최종.hwp", "보고서 최종 복사본 2.hwp"]);
    let p = plan(&input, &Rules::new(vec![Rule::StripCopy]), Os::Windows);
    let new: Vec<&str> = p.files.iter().map(|r| r.to.as_str()).collect();
    // The unchanged file keeps its name; the others follow in natural order of their old names.
    assert_eq!(new, ["보고서 최종_4.hwp", "보고서 최종_2.hwp", "보고서 최종.hwp", "보고서 최종_3.hwp"]);
    run(&p, &input);
}

#[test]
fn bad_rules_are_reported() {
    let input = files(&["a.txt"]);
    let rules = Rules::new(vec![
        Rule::Template { pattern: String::from("{학번}_{모름}") },
        Rule::Replace {
            find: String::new(),
            with: String::from("x"),
            wildcard: false,
            ignore_case: false,
            first_only: false,
            part: fname::Part::Stem,
        },
        Rule::Insert { text: String::from("ok_"), at: At::Prefix },
    ]);
    let p = plan(&input, &rules, Os::Windows);
    assert_eq!(p.issues.iter().filter(|i| i.code == Code::BadRule).count(), 2);
    assert_eq!(p.files[0].to, "ok_a.txt");
}

#[test]
fn roster_column_named_like_a_builtin() {
    // A class list's 번호 is the attendance number: `{번호}` takes the column, not the file's
    // place in the folder, and the plan says so once; `{순번}` is still the file number.
    let input = files(&["박지호 독후감.hwp", "이민수_독후감.hwp", "최예린.hwp", "메모.txt"]);
    let class = Roster::from_csv("번호,이름\n2,이민수\n3,김서연\n5,박지호\n6,최예린\n");
    let mut rules = Rules::new(vec![Rule::Template { pattern: String::from("{번호}번_{이름}_{과제}") }]);
    rules.roster = Some(class.clone());
    rules.vars.push((String::from("과제"), String::from("독후감")));
    let p = plan(&input, &rules, Os::Windows);
    let new: Vec<&str> = p.files.iter().map(|r| r.to.as_str()).collect();
    assert_eq!(new, ["5번_박지호_독후감.hwp", "2번_이민수_독후감.hwp", "6번_최예린_독후감.hwp", "메모.txt"]);
    let told: Vec<(&str, Level)> =
        p.issues.iter().filter(|i| i.code == Code::Shadowed).map(|i| (i.message.as_str(), i.level)).collect();
    assert_eq!(
        told,
        [("'{번호}'에는 명단의 '번호' 열 값을 넣었어요. 파일 순서 번호는 '{순번}'으로 쓰세요", Level::Info)]
    );
    assert_eq!(Code::Shadowed.name(), "shadowed_placeholder");
    run(&p, &input);

    let mut rules = Rules::new(vec![Rule::Template { pattern: String::from("{순번}_{이름}") }]);
    rules.roster = Some(class);
    let p = plan(&input, &rules, Os::Windows);
    let new: Vec<&str> = p.files.iter().map(|r| r.to.as_str()).collect();
    assert_eq!(new, ["2_박지호.hwp", "3_이민수.hwp", "4_최예린.hwp", "메모.txt"]);
    assert!(!p.issues.iter().any(|i| i.code == Code::Shadowed));

    // A variable wins too; without a roster or a variable the built-ins are as before.
    let input = files(&["b.txt", "a.txt"]);
    let mut rules = Rules::new(vec![Rule::Template { pattern: String::from("{날짜}_{n}_{원래이름}") }]);
    rules.vars.push((String::from("날짜"), String::from("3월")));
    let p = plan(&input, &rules, Os::Windows);
    assert_eq!(p.files[0].to, "3월_2_b.txt");
    let told: Vec<&str> = p.issues.iter().filter(|i| i.code == Code::Shadowed).map(|i| i.message.as_str()).collect();
    assert_eq!(told, ["'{날짜}'에는 직접 정한 '날짜' 값을 넣었어요. 파일 날짜는 '{date}'로 쓰세요"]);
    let p = plan(&input, &Rules::new(vec![Rule::Template { pattern: String::from("{번호}_{원래이름}") }]), Os::Windows);
    assert_eq!(p.files[0].to, "2_b.txt");
    assert!(!p.issues.iter().any(|i| i.code == Code::Shadowed));
}

#[test]
fn csv_undo_list() {
    let input = files(&["b.txt", "a.txt", "보고서, 최종.hwp"]);
    let rules = Rules::new(vec![Rule::Map {
        pairs: vec![
            (String::from("a.txt"), String::from("b.txt")),
            (String::from("b.txt"), String::from("a.txt")),
            (String::from("보고서, 최종.hwp"), String::from("=SUM(1).hwp")),
        ],
    }]);
    let p = plan(&input, &rules, Os::Windows);
    let csv = p.to_csv();
    assert!(csv.starts_with("\u{FEFF}순서,지금 이름,바꿀 이름,이유\r\n"));
    assert!(csv.contains("\"=SUM(1).hwp\""), "{csv}"); // a formula-looking cell is quoted
    let back = fname::Plan::from_csv(&csv, Os::Windows).unwrap();
    let after = run(&p, &input);
    let orig: Vec<String> = input.iter().map(|f| f.name.clone()).collect();
    // Undo from the saved list alone.
    let undo = back.undo();
    let mut names = after.clone();
    let restored = simulate(&names, &[], &undo.steps, Os::All).unwrap();
    assert_eq!(restored, orig);
    names.clear();
}
