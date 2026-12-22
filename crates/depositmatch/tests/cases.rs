//! depositmatch gate: the designed month (every statement format x every roster format
//! against expected/*.tsv, written from the truth, not from the files), decisions and the
//! learned depositor names, a randomized property check (no wrong 확실, order independence,
//! named deposits found), errors, mutated files without a panic, the CLI, and timing.

use depositmatch::matching::{Status, Verdict};
use depositmatch::{Decision, Options, Run, report};
use std::path::PathBuf;
use std::time::Instant;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn read(name: &str) -> Vec<u8> {
    std::fs::read(data(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

const STATEMENTS: &[&str] = &[
    "statement.xlsx",
    "statement-biff.xls",
    "statement-html.xls",
    "statement-2003.xls",
    "statement-cp949.csv",
    "statement-signed.csv",
    "statement-utf16.txt",
];
const ROSTERS: &[&str] = &["roster.xlsx", "roster-cp949.csv", "roster-paste.txt"];

/// expected/<name>.tsv without its header line, split on tabs.
fn expected(name: &str) -> Vec<Vec<String>> {
    let text = String::from_utf8(read(&format!("expected/{name}.tsv"))).unwrap();
    text.lines().skip(1).map(|l| l.split('\t').map(String::from).collect()).collect()
}

fn people_list(s: &str) -> Vec<usize> {
    s.split('+').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect()
}

fn to_people(run: &Run, k: usize) -> Vec<usize> {
    let mut v: Vec<usize> = run.matched.outcomes[k].to.iter().map(|t| t.0).collect();
    v.sort_unstable();
    v
}

fn check_deposits(run: &Run, label: &str) -> usize {
    let want = expected("deposits");
    assert_eq!(run.statement.deposits.len(), want.len(), "{label}: deposits");
    for (k, w) in want.iter().enumerate() {
        let d = &run.statement.deposits[k];
        let o = &run.matched.outcomes[k];
        assert_eq!(d.who, w[1], "{label}: deposit {k} who");
        assert_eq!(d.amount.to_string(), w[2], "{label}: deposit {k} amount");
        assert_eq!(o.verdict.id(), w[3], "{label}: deposit {k} ({}) verdict; why {:?}", d.who, o.why);
        assert_eq!(to_people(run, k), people_list(&w[4]), "{label}: deposit {k} ({}) to", d.who);
        assert_eq!(o.suggest, people_list(&w[5]), "{label}: deposit {k} ({}) suggest", d.who);
        if o.verdict == Verdict::Check {
            for p in &o.suggest {
                assert!(o.candidates.iter().any(|c| c.0 == *p), "{label}: deposit {k} suggestion not a candidate");
            }
        }
    }
    want.len()
}

fn check_people(run: &Run, name: &str, label: &str) -> usize {
    let want = expected(name);
    assert_eq!(run.roster.people.len(), want.len(), "{label}: people");
    for (p, w) in want.iter().enumerate() {
        let r = &run.matched.people[p];
        assert_eq!(run.roster.people[p].name, w[1], "{label}: person {p} name");
        assert_eq!(r.status.id(), w[2], "{label}: person {p} ({}) status", w[1]);
        assert_eq!(r.paid.to_string(), w[3], "{label}: person {p} ({}) paid", w[1]);
    }
    want.len()
}

#[test]
fn designed_month() {
    let mut pairs = 0;
    let mut deposits = 0;
    let mut people = 0;
    for s in STATEMENTS {
        for r in ROSTERS {
            let label = format!("{s} + {r}");
            let run =
                depositmatch::run(&read(s), &read(r), &Options::default()).unwrap_or_else(|e| panic!("{label}: {e}"));
            deposits += check_deposits(&run, &label);
            people += check_people(&run, "people", &label);
            assert_eq!(run.statement.withdrawals, 3, "{label}: withdrawals");
            assert_eq!(run.roster.duplicates.len(), 1, "{label}: 김민수 twice");
            let s = &run.matched.summary;
            assert_eq!((s.sure, s.check, s.none, s.skip), (10, 8, 2, 0), "{label}: summary");
            assert_eq!(s.in_total, 800_012, "{label}: in_total");
            assert_eq!(s.due_total, 785_000, "{label}: due_total");
            pairs += 1;
        }
    }
    // the report's people and deposits agree across formats, row numbers aside
    let base =
        summary_json(&depositmatch::run(&read("statement.xlsx"), &read("roster.xlsx"), &Options::default()).unwrap());
    for s in STATEMENTS {
        let run = depositmatch::run(&read(s), &read("roster.xlsx"), &Options::default()).unwrap();
        assert_eq!(summary_json(&run), base, "{s}: report differs from statement.xlsx");
    }
    println!("designed month: {pairs} file pairs, {deposits} deposits and {people} people as expected");
}

/// The parts of the MATCH report that do not depend on the file's layout.
fn summary_json(run: &Run) -> String {
    let st = &run.statement;
    let mut out = format!("{:?}\n", run.matched.summary);
    for (d, o) in st.deposits.iter().zip(&run.matched.outcomes) {
        out +=
            &format!("{} {} {} {} {:?} {:?} {:?}\n", d.who, d.memo, d.amount, o.verdict.id(), o.to, o.suggest, o.why);
    }
    for r in &run.matched.people {
        out += &format!("{:?} {} {:?} {:?} {}\n", r.status, r.paid, r.deposits.len(), r.pending.len(), r.note);
    }
    out
}

fn decisions_from_expected(run: &Run) -> Vec<Decision> {
    // choices in make_fixtures.py: every suggestion taken, 이수진 marked unrelated
    let want = expected("deposits");
    let mut out = Vec::new();
    for (k, w) in want.iter().enumerate() {
        if w[3] != "check" {
            continue;
        }
        let row = run.statement.deposits[k].row;
        let to: Vec<usize> = if w[1] == "이수진" {
            Vec::new()
        } else {
            people_list(&w[5]).iter().map(|&p| run.roster.people[p].row).collect()
        };
        out.push(Decision { row, to });
    }
    out
}

#[test]
fn decisions_and_learned_names() {
    let (sb, rb) = (read("statement.xlsx"), read("roster.xlsx"));
    let first = depositmatch::run(&sb, &rb, &Options::default()).unwrap();
    let o = Options { decide: decisions_from_expected(&first), ..Options::default() };
    let run = depositmatch::run(&sb, &rb, &o).unwrap();
    check_people(&run, "decided", "decided");
    let s = &run.matched.summary;
    assert_eq!((s.sure, s.check, s.none, s.skip), (17, 0, 2, 1));
    let learned: Vec<(String, String)> =
        run.matched.learned.iter().map(|(p, t)| (run.roster.people[*p].name.clone(), t.clone())).collect();
    let want = [
        ("이하은", "하은맘"),
        ("남궁민서", "남궁민"),
        ("윤지호", "윤지후"),
        ("강도윤", "강도윤외1"),
        ("강서아", "강도윤외1"),
    ];
    assert_eq!(learned, want.map(|(a, b)| (String::from(a), String::from(b))), "learned names");
    // 현금입금 (a bank label) and names already on the roster are not learned
    let (bytes, added) = report::roster_xlsx(&run).unwrap();
    assert_eq!(added, 5);
    // next month: the roster with the learned names makes those deposits 확실
    let next = depositmatch::run(&sb, &bytes, &Options::default()).unwrap();
    let new_roster = depositmatch::roster(&bytes, &Options::default()).unwrap();
    assert_eq!(new_roster.people.len(), 22);
    assert_eq!(new_roster.cols.alias.len(), 2, "보호자 and 입금자명");
    let mut became_sure = Vec::new();
    for (k, o) in next.matched.outcomes.iter().enumerate() {
        if o.verdict == Verdict::Sure && first.matched.outcomes[k].verdict != Verdict::Sure {
            became_sure.push(next.statement.deposits[k].who.clone());
            assert_eq!(o.to, run.matched.outcomes[k].to, "the people chosen, each with the same amount");
        }
    }
    assert_eq!(became_sure, ["하은맘", "남궁민", "윤지후", "강도윤외1"]);
    // a CSV roster comes back as a workbook too, with its numbers as numbers
    let rc = read("roster-cp949.csv");
    let first = depositmatch::run(&sb, &rc, &Options::default()).unwrap();
    let o = Options { decide: decisions_from_expected(&first), ..Options::default() };
    let run = depositmatch::run(&sb, &rc, &o).unwrap();
    let (bytes, added) = report::roster_xlsx(&run).unwrap();
    assert_eq!(added, 5);
    let back = depositmatch::roster(&bytes, &Options::default()).unwrap();
    assert_eq!(
        back.people.iter().map(|p| p.due).collect::<Vec<_>>(),
        run.roster.people.iter().map(|p| p.due).collect::<Vec<_>>()
    );
    // decisions are checked
    let bad = Options { decide: vec![Decision { row: 7, to: vec![4] }], ..Options::default() };
    assert_eq!(depositmatch::run(&sb, &rb, &bad).unwrap_err().code, "input", "row 7 is a withdrawal");
    let bad = Options { decide: vec![Decision { row: 12, to: vec![99] }], ..Options::default() };
    assert_eq!(depositmatch::run(&sb, &rb, &bad).unwrap_err().code, "input", "roster row 99");
    // the result workbook is the same bytes every time
    assert_eq!(report::xlsx(&run).unwrap(), report::xlsx(&run).unwrap());
    println!("decisions: 7 choices, 5 depositor names learned, next month 4 more deposits 확실");
}

#[test]
fn options_and_names_only_roster() {
    let sb = read("statement.xlsx");
    // names only, no header: the due comes from the amount option
    let o = Options { amount: Some(50_000), ..Options::default() };
    let run = depositmatch::run(&sb, &read("roster-names.txt"), &o).unwrap();
    assert_eq!(run.roster.header, None);
    assert_eq!(run.roster.people.len(), 21);
    assert!(run.roster.people.iter().all(|p| p.due == Some(50_000)));
    let chul = run.roster.people.iter().position(|p| p.name == "김철수").unwrap();
    assert_eq!(run.matched.people[chul].status, Status::Paid);
    assert_eq!(run.matched.people[chul].note, "2번에 나눠 냈어요");
    // fuzzy off: no given-name, cut or similar candidates (하은맘 still meets the one person
    // who owes 40,000원; 이수진 still holds the name 이수, glued)
    let o = Options { fuzzy: false, ..Options::default() };
    let run = depositmatch::run(&sb, &read("roster.xlsx"), &o).unwrap();
    for (d, out) in run.statement.deposits.iter().zip(&run.matched.outcomes) {
        if ["남궁민", "윤지후"].contains(&d.who.as_str()) {
            assert_eq!(out.verdict, Verdict::None, "{} without fuzzy", d.who);
        }
        if d.who == "이수진" {
            assert!(out.verdict == Verdict::Check && out.why[0].contains("붙어 있어요"), "{:?}", out.why);
        }
        if d.who == "하은맘" {
            assert!(out.verdict == Verdict::Check && out.why[0].starts_with("명단에 없는 이름이지만"), "{:?}", out.why);
        }
    }
    // columns and header chosen by hand (JSON as the page sends it)
    let json = r#"{"statement":{"header":5,"columns":{"date":0,"in":5,"out":4,"who":3,"memo":-1}},"fuzzy":true}"#;
    let o = Options::from_json(json).unwrap();
    let run = depositmatch::run(&sb, &read("roster.xlsx"), &o).unwrap();
    assert_eq!(run.statement.cols.who, Some(3));
    assert_eq!(run.statement.cols.memo, None);
    // who = 송금메모 now: only 배서윤's memo names someone
    let sure: Vec<&str> = run
        .statement
        .deposits
        .iter()
        .zip(&run.matched.outcomes)
        .filter(|(_, o)| o.verdict == Verdict::Sure)
        .map(|(d, _)| d.who.as_str())
        .collect();
    assert_eq!(sure, ["배서윤 회비"]);
    assert_eq!(Options::from_json("{").unwrap_err().code, "input");
    println!("options: names-only roster, --amount, --no-fuzzy, columns by hand");
}

#[test]
fn errors() {
    let rb = read("roster.xlsx");
    let code = |s: &[u8]| depositmatch::run(s, &rb, &Options::default()).unwrap_err().code;
    assert_eq!(code(b""), "empty");
    assert_eq!(code(b"PK\x03\x04garbage"), "zip");
    let enc =
        std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../xlslegacy/tests/data/hand/lo-encrypted.xlsx"));
    if let Ok(enc) = enc {
        let e = depositmatch::run(&enc, &rb, &Options::default()).unwrap_err();
        assert_eq!(e.code, "encrypted");
        assert!(e.message.contains("파일 암호 열기"));
    }
    // a table without an amount column
    assert_eq!(code("이름,전화\n김철수,010-1234-5678\n".as_bytes()), "no_columns");
    let e = depositmatch::run("이름,전화\n김철수,010\n".as_bytes(), &rb, &Options::default()).unwrap_err();
    let j = report::error(&e).to_string();
    assert!(j.contains("\"preview\":[[\"이름\",\"전화\"]"), "{j}");
    // withdrawals only
    assert_eq!(code("날짜,내용,출금,입금\n2026-03-02,가게,1000,0\n".as_bytes()), "no_rows");
    // a sheet that does not exist
    let o = Options::from_json(r#"{"statement":{"sheet":5}}"#).unwrap();
    let e = depositmatch::run(&read("statement.xlsx"), &rb, &o).err().map(|e| e.code);
    assert_eq!(e, Some("sheet"));
    // pack and unpack
    let p = depositmatch::pack(b"abc", b"de");
    assert_eq!(depositmatch::unpack(&p).unwrap(), (&b"abc"[..], &b"de"[..]));
    assert_eq!(depositmatch::unpack(&[9, 0, 0, 0, 1]).unwrap_err().code, "input");
    println!("errors: empty, zip, encrypted, no_columns, no_rows, sheet, input");
}

// ---- randomized check

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.below(v.len())]
    }
}

const SURNAMES: &[&str] = &[
    "김", "이", "박", "최", "정", "강", "조", "윤", "장", "임", "한", "오", "서", "신", "권", "황", "안", "송", "류",
    "홍", "전", "고", "문", "양", "손", "배", "백", "허", "남", "심", "노", "하", "곽", "성", "차", "주", "우", "구",
    "민", "진",
];
const DOUBLE: &[&str] = &["남궁", "황보", "제갈", "선우"];
const GIVEN: &[&str] = &[
    "민", "서", "준", "지", "현", "우", "수", "영", "예", "하", "은", "도", "윤", "시", "아", "유", "주", "진", "연",
    "원", "채", "다", "소", "재", "건", "태", "성", "호", "승", "혜", "나", "린", "율", "온", "별", "솔", "빈", "경",
    "동", "석", "훈", "희", "정", "미", "숙", "철", "환", "혁", "규", "찬",
];

fn name(rng: &mut Rng) -> String {
    let sur = if rng.below(25) == 0 { *rng.pick(DOUBLE) } else { *rng.pick(SURNAMES) };
    format!("{sur}{}{}", rng.pick(GIVEN), rng.pick(GIVEN))
}

/// What a generated deposit really is.
#[derive(Clone, Debug)]
enum Truth {
    /// Names its payers plainly: must be 확실 for exactly them.
    Named(Vec<usize>),
    /// Only a weak hint of this person: never 확실.
    Weak(usize),
    /// Same name as someone else without the tag: never 확실.
    Ambiguous(Vec<usize>),
    /// Someone not on the roster: never 확실.
    Stranger,
}

struct Case {
    roster: String,
    rows: Vec<(String, String, i64, Truth)>,
    names: Vec<String>,
}

fn gen_case(rng: &mut Rng, people: usize, strangers: usize) -> Case {
    let mut names: Vec<String> = Vec::new();
    let mut tags: Vec<String> = Vec::new();
    let mut alias: Vec<String> = vec![String::new(); people];
    let mut dues: Vec<i64> = Vec::new();
    while names.len() < people {
        // a same-name pair now and then
        if !names.is_empty() && rng.below(15) == 0 && names.len() + 1 < people {
            let n = names[rng.below(names.len())].clone();
            if names.iter().filter(|x| **x == n).count() == 1 {
                names.push(n);
                tags.push(format!("{}반", 6 + tags.len() % 4));
                dues.push(10_000 * (1 + rng.below(6) as i64));
                continue;
            }
        }
        let n = name(rng);
        // no name inside another (or equal)
        if names.iter().any(|x| x.contains(&n) || n.contains(x.as_str())) {
            continue;
        }
        names.push(n);
        tags.push(format!("{}반", 1 + rng.below(5)));
        dues.push(10_000 * (1 + rng.below(6) as i64));
    }
    // same-name people get distinct tags
    for i in 0..people {
        for j in 0..i {
            if names[i] == names[j] && tags[i] == tags[j] {
                tags[i] = format!("{}반", 10 + i);
            }
        }
    }
    let dup = |p: usize, names: &[String]| names.iter().filter(|x| **x == names[p]).count() > 1;
    let used = |t: &str, names: &[String], alias: &[String]| {
        names.iter().chain(alias.iter()).any(|x| !x.is_empty() && (t.contains(x.as_str()) || x.contains(t)))
    };
    // guardians: unique names that contain no roster name; a few shared by two siblings
    let mut sibling_pairs = Vec::new();
    for p in 0..people {
        if rng.below(6) != 0 || !alias[p].is_empty() {
            continue;
        }
        let g = name(rng);
        if used(&g, &names, &alias) {
            continue;
        }
        alias[p] = g.clone();
        if rng.below(4) == 0 {
            let q = rng.below(people);
            if q != p && alias[q].is_empty() && !dup(q, &names) && !dup(p, &names) {
                alias[q] = g;
                sibling_pairs.push((p.min(q), p.max(q)));
            }
        }
    }
    let shared =
        |p: usize, alias: &[String]| !alias[p].is_empty() && alias.iter().filter(|a| **a == alias[p]).count() > 1;
    let mut roster = String::from("이름\t반\t보호자\t회비\n");
    for p in 0..people {
        roster += &format!("{}\t{}\t{}\t{}\n", names[p], tags[p], alias[p], dues[p]);
    }
    let mut rows: Vec<(String, String, i64, Truth)> = Vec::new();
    for &(p, q) in &sibling_pairs {
        if rng.below(2) == 0 {
            rows.push((alias[p].clone(), String::new(), dues[p] + dues[q], Truth::Named(vec![p, q])));
        }
    }
    let glue = ["회비", "맘", "님", "3월", " 회비", "(4월분)", "엄마"];
    for p in 0..people {
        let n = &names[p];
        let due = dues[p];
        let d = dup(p, &names);
        match rng.below(12) {
            0 => {}
            1 | 2 => {
                if d {
                    rows.push((n.clone(), String::new(), due, Truth::Ambiguous(same(p, &names))));
                } else {
                    rows.push((n.clone(), String::new(), due, Truth::Named(vec![p])));
                }
            }
            3 => {
                let t = if d { format!("{n}{}", tags[p]) } else { format!("{n}{}", rng.pick(&glue)) };
                rows.push((t, String::new(), due, Truth::Named(vec![p])));
            }
            4 if !alias[p].is_empty() && !shared(p, &alias) => {
                rows.push((alias[p].clone(), String::new(), due, Truth::Named(vec![p])));
            }
            5 if !d && due >= 20_000 => {
                rows.push((n.clone(), String::new(), 10_000, Truth::Named(vec![p])));
                rows.push((n.clone(), String::new(), due - 10_000, Truth::Named(vec![p])));
            }
            6 if !d => rows.push((n.clone(), String::from("2개월분"), due * 2, Truth::Named(vec![p]))),
            7 if !d => {
                let given: String = n.chars().skip(if n.chars().count() == 4 { 2 } else { 1 }).collect();
                rows.push((format!("{given}맘"), String::new(), due, Truth::Weak(p)));
            }
            8 if !d && n.chars().count() >= 3 => {
                let cut: String = n.chars().take(n.chars().count() - 1).collect();
                if !used(&cut, &names, &alias) {
                    rows.push((cut, String::new(), due, Truth::Weak(p)));
                }
            }
            9 if !d => {
                // one jamo off: the last vowel moves (ㅏ<->ㅓ etc.) when it can
                let cs: Vec<char> = n.chars().collect();
                let last = *cs.last().unwrap() as u32 - 0xAC00;
                let (l, v, t) = (last / 588, (last % 588) / 28, last % 28);
                let v2 = if v == 0 {
                    4
                } else if v == 4 {
                    0
                } else {
                    v
                };
                if v2 != v {
                    let c = char::from_u32(0xAC00 + l * 588 + v2 * 28 + t).unwrap();
                    let s: String = cs[..cs.len() - 1].iter().chain(std::iter::once(&c)).collect();
                    if !used(&s, &names, &alias) {
                        rows.push((s, String::new(), due, Truth::Weak(p)));
                    }
                }
            }
            10 if !d => {
                let mut who = name(rng);
                while used(&who, &names, &alias) {
                    who = name(rng);
                }
                rows.push((who, format!("{n} 회비"), due, Truth::Named(vec![p])));
            }
            _ if !d => rows.push((n.clone(), String::new(), due / 2, Truth::Named(vec![p]))),
            _ => {}
        }
    }
    for _ in 0..strangers {
        let mut who = name(rng);
        while used(&who, &names, &alias) {
            who = name(rng);
        }
        let amount = if rng.below(3) == 0 { dues[rng.below(people)] } else { 1000 * (1 + rng.below(80) as i64) };
        rows.push((who, String::new(), amount, Truth::Stranger));
    }
    // shuffle
    for i in (1..rows.len()).rev() {
        let j = rng.below(i + 1);
        rows.swap(i, j);
    }
    Case { roster, rows, names }
}

/// What stands beside a name in [`gen_close`]: 김민수1 and `2월회비` make the same text as 김민수
/// and `12월회비`.
const BESIDE: &[&str] =
    &["회비", "맘", "님", "엄마", " 회비", "(4월분)", "3월", "2월", "12월", "월회비", "2월회비", "12월회비"];

/// A name of few syllables, so that one stands in another (이수, 이수진, 김이수); one with a number at
/// its end (김민수1, 김민수12); or a home (101호, 1101호).
fn close_name(rng: &mut Rng, names: &[String]) -> String {
    const SYLLABLES: [&str; 8] = ["민", "수", "이", "진", "지", "건", "서", "하"];
    match rng.below(8) {
        0 if !names.is_empty() => {
            let n = rng.pick(names).trim_end_matches(|c: char| c.is_ascii_digit() || c == '호');
            format!("{n}{}", rng.pick(&["1", "2", "12"]))
        }
        1 => format!("{}호", rng.pick(&["1", "11", "101", "111", "112", "1101", "1112", "2101"])),
        k => {
            let given: String = (0..if k == 2 { 1 } else { 2 }).map(|_| *rng.pick(&SYLLABLES)).collect();
            format!("{}{given}", rng.pick(&["김", "이", "박", "민"]))
        }
    }
}

/// A roster of names that stand in each other, some written with a class, a number or a title, and
/// deposits whose text can be taken for someone else: with a word beside the name, a letter that
/// makes it another name, a month after its number, a second person beside it or in the memo, or
/// its end cut off.
fn gen_close(rng: &mut Rng, people: usize) -> Case {
    let mut names: Vec<String> = Vec::new();
    while names.len() < people {
        let n = close_name(rng, &names);
        if !names.contains(&n) && n.chars().any(|c| !c.is_ascii_digit()) {
            names.push(n);
        }
    }
    let mut alias = vec![String::new(); people];
    for p in 0..people {
        let a = close_name(rng, &[]);
        if rng.below(4) == 0 && a != names[p] && !alias.contains(&a) {
            alias[p] = a;
        }
    }
    let dues: Vec<i64> = (0..people).map(|_| 10_000 * (1 + rng.below(6) as i64)).collect();
    let mut roster = String::from("이름\t보호자\t회비\n");
    for p in 0..people {
        let n = &names[p];
        let cell = match rng.below(24) {
            0 if !n.ends_with('호') => format!("{n}(1반)"),
            1 if !n.ends_with('호') => format!("2반 {n}"),
            2 if !n.ends_with('호') => format!("{}. {n}", p + 1),
            3 if n.chars().count() == 3 && !n.contains(|c: char| c.is_ascii_digit()) => format!("{n}님"),
            _ => n.clone(),
        };
        roster += &format!("{cell}\t{}\t{}\n", alias[p], dues[p]);
    }
    // whom a text names, by how such texts are made here: a name or a depositor name, then the same
    // without its number or its surname, alone or with one word beside it
    let short = |n: &str| {
        let plain = String::from(n.trim_end_matches(|c: char| c.is_ascii_digit()));
        let given: String = plain.chars().skip(1).collect();
        [plain, given].into_iter().filter(|x| x.chars().count() >= 2 && !x.contains('호')).collect::<Vec<_>>()
    };
    let with =
        |t: &str, n: &str| !n.is_empty() && t.strip_prefix(n).is_some_and(|w| w.is_empty() || BESIDE.contains(&w));
    let truth = |t: &str| -> Truth {
        let of = |f: &dyn Fn(usize) -> bool| (0..people).filter(|&p| f(p)).collect::<Vec<usize>>();
        let exact = of(&|p| t == names[p] || t == alias[p]);
        let full = of(&|p| with(t, &names[p]) || with(t, &alias[p]));
        let part = of(&|p| short(&names[p]).iter().any(|n| with(t, n)));
        let numbered = |&p: &usize| names[p] != t && names[p].trim_end_matches(|c: char| c.is_ascii_digit()) == t;
        let all = match exact.len() {
            0 => of(&|p| full.contains(&p) || part.contains(&p)),
            _ => of(&|p| exact.contains(&p) || numbered(&p)),
        };
        match (all.len(), full.len()) {
            (0, _) => Truth::Stranger,
            (1, 0) => Truth::Weak(all[0]),
            (1, _) => Truth::Named(all),
            _ => Truth::Ambiguous(all),
        }
    };
    let mut rows: Vec<(String, String, i64, Truth)> = Vec::new();
    for p in 0..people {
        let (n, q) = (names[p].as_str(), rng.below(people));
        let letters = n.chars().all(|c| !c.is_ascii_digit());
        let given: String = n.chars().skip(1).collect();
        let (who, memo, amount, truth) = match rng.below(12) {
            0 => (String::from(n), String::new(), dues[p], truth(n)),
            1 | 2 => {
                let t = format!("{n}{}", rng.pick(BESIDE));
                let truth = truth(&t);
                (t, String::new(), dues[p], truth)
            }
            3 if !alias[p].is_empty() => {
                let t = format!("{}{}", alias[p], rng.pick(&["", "회비", " 회비", "3월"]));
                let truth = truth(&t);
                (t, String::new(), dues[p], truth)
            }
            4 if letters && given.chars().count() == 2 => {
                let t = format!("{given}{}", rng.pick(&["맘", "엄마", "회비"]));
                let truth = truth(&t);
                (t, String::new(), dues[p], truth)
            }
            // someone whose name holds this one
            5 | 6 => {
                let t = match n.strip_suffix('호') {
                    Some(home) => format!("{}{home}호", rng.pick(&["1", "2", "31"])),
                    None if rng.below(3) == 0 => format!("최{n}"),
                    None if n.chars().count() == 2 => format!("{n}{}", rng.pick(&["모", "의", "부", "랑", "우"])),
                    None => format!("{n}{}", rng.pick(&["우", "영"])),
                };
                let truth = truth(&t);
                (t, String::new(), dues[p], truth)
            }
            // a second person in the memo
            7 if q != p => {
                let memo = format!("{} 회비", names[q]);
                let (Truth::Named(a), Truth::Named(b)) = (truth(n), truth(&memo)) else { continue };
                if rng.below(2) == 0 {
                    (String::from(n), memo, dues[p] + dues[q], Truth::Named(vec![a[0].min(b[0]), a[0].max(b[0])]))
                } else {
                    let amount = if rng.below(2) == 0 { dues[p] } else { dues[q] };
                    (String::from(n), memo, amount, Truth::Ambiguous(vec![p, q]))
                }
            }
            // two people in one text, and one who paid for someone unnamed
            10 if q != p => {
                let t = format!("{n}{}{}", rng.pick(&[" ", ",", "/", ""]), names[q]);
                let both = Truth::Named(vec![p.min(q), p.max(q)]);
                if rng.below(2) == 0 {
                    (t, String::new(), dues[p] + dues[q], both)
                } else {
                    (t, String::new(), dues[p], Truth::Stranger)
                }
            }
            11 if q != p => {
                let word = rng.pick(&["", "회비", "맘", " 3월 "]);
                let t = format!("{n}{word}{}", rng.pick(&["외1", " 외 1명", "외", "2명"]));
                (t, String::new(), dues[p] + dues[q], Truth::Stranger)
            }
            // no name but the memo's
            8 => {
                let memo = format!("{n} 회비");
                let truth = truth(&memo);
                (String::from("타행이체"), memo, dues[p], truth)
            }
            // cut off where the bank's column ended
            9 if letters && n.chars().count() == 3 => {
                let cut: String = n.chars().take(2).collect();
                let goes_on = |p: &usize| names[*p].starts_with(&cut) || alias[*p].starts_with(&cut);
                let all: Vec<usize> = (0..people).filter(goes_on).collect();
                let truth = if all.len() == 1 { Truth::Weak(p) } else { Truth::Ambiguous(all) };
                (format!("3월분 회비 {cut}"), String::new(), dues[p], truth)
            }
            _ => continue,
        };
        rows.push((who, memo, amount, truth));
    }
    Case { roster, rows, names }
}

fn same(p: usize, names: &[String]) -> Vec<usize> {
    (0..names.len()).filter(|&q| names[q] == names[p]).collect()
}

fn statement_text(rows: &[(String, String, i64, Truth)], order: &[usize]) -> String {
    let mut s = String::from("거래일시\t보낸분\t메모\t출금액\t입금액\n");
    for &i in order {
        let (who, memo, amount, _) = &rows[i];
        // the minute makes each row findable after a shuffle
        s +=
            &format!("2026-03-{:02} {:02}:{:02}\t{who}\t{memo}\t0\t{amount}\n", 1 + i / 1440 % 28, i / 60 % 24, i % 60);
    }
    s
}

/// How many rosters and deposits a randomized check saw, and how many of the named and the weak
/// ones were found.
#[derive(Default)]
struct Tally {
    cases: usize,
    deposits: usize,
    named: usize,
    named_sure: usize,
    weak: usize,
    weak_found: usize,
}

fn rounds(n: usize, rng: &mut Rng, make: impl Fn(&mut Rng) -> Case) -> Tally {
    let mut seen = Tally::default();
    for round in 0..n {
        let case = make(rng);
        let order: Vec<usize> = (0..case.rows.len()).collect();
        let st = statement_text(&case.rows, &order);
        let run = match depositmatch::run(st.as_bytes(), case.roster.as_bytes(), &Options::default()) {
            Ok(r) => r,
            Err(e) if e.code == "no_rows" => continue,
            Err(e) => panic!("round {round}: {e}\n{}", case.roster),
        };
        assert_eq!(run.roster.people.len(), case.names.len(), "round {round}: roster read");
        assert_eq!(run.statement.deposits.len(), case.rows.len(), "round {round}: statement read");
        seen.cases += 1;
        for (k, o) in run.matched.outcomes.iter().enumerate() {
            seen.deposits += 1;
            let (who, memo, amount, truth) = &case.rows[k];
            let to = to_people(&run, k);
            let ctx = || {
                format!("round {round}: '{who}' / '{memo}' {amount}: {truth:?} -> {:?} {to:?} {:?}", o.verdict, o.why)
            };
            match truth {
                Truth::Named(ps) => {
                    seen.named += 1;
                    if o.verdict == Verdict::Sure {
                        assert_eq!(&to, ps, "wrong 확실: {}", ctx());
                        seen.named_sure += 1;
                    }
                }
                Truth::Weak(p) => {
                    seen.weak += 1;
                    assert_ne!(o.verdict, Verdict::Sure, "weak hint taken as 확실: {}", ctx());
                    if o.candidates.iter().any(|c| c.0 == *p) {
                        seen.weak_found += 1;
                    }
                }
                Truth::Ambiguous(ps) => {
                    assert_ne!(o.verdict, Verdict::Sure, "same name taken as 확실: {}", ctx());
                    assert!(
                        o.verdict == Verdict::Check && ps.iter().all(|p| o.candidates.iter().any(|c| c.0 == *p)),
                        "{}",
                        ctx()
                    );
                }
                Truth::Stranger => {
                    assert_ne!(o.verdict, Verdict::Sure, "stranger taken as 확실: {}", ctx());
                }
            }
            // the split adds up
            if o.verdict == Verdict::Sure {
                assert_eq!(o.to.iter().map(|t| t.1).sum::<i64>(), *amount, "{}", ctx());
            }
        }
        // totals agree
        let paid: i64 = run.matched.people.iter().map(|r| r.paid).sum();
        assert_eq!(paid, run.matched.summary.paid_total, "round {round}: paid_total");
        // order independence: the same deposits shuffled give the same outcome each
        let mut order: Vec<usize> = (0..case.rows.len()).collect();
        for i in (1..order.len()).rev() {
            let j = rng.below(i + 1);
            order.swap(i, j);
        }
        let st2 = statement_text(&case.rows, &order);
        let run2 = depositmatch::run(st2.as_bytes(), case.roster.as_bytes(), &Options::default()).unwrap();
        for (pos, &i) in order.iter().enumerate() {
            let (a, b) = (&run.matched.outcomes[i], &run2.matched.outcomes[pos]);
            assert_eq!(
                (a.verdict, &a.to, &a.suggest),
                (b.verdict, &b.to, &b.suggest),
                "round {round}: order changed deposit {i}"
            );
        }
        let brief = |r: &Run| -> Vec<(i64, Status, String, usize, usize)> {
            r.matched
                .people
                .iter()
                .map(|p| (p.paid, p.status, p.note.clone(), p.deposits.len(), p.pending.len()))
                .collect()
        };
        assert_eq!(brief(&run), brief(&run2), "round {round}: order changed people");
    }
    seen
}

fn found(what: &str, t: &Tally, named: usize, weak: usize) {
    let Tally { cases, deposits, named: n, named_sure, weak: w, weak_found } = t;
    println!(
        "randomized{what}: {cases} rosters, {deposits} deposits, 0 wrong 확실; named {named_sure}/{n} 확실, weak hints offered {weak_found}/{w}; order-independent"
    );
    assert!(named_sure * 100 >= n * named, "named deposits found {named_sure}/{n}");
    assert!(weak_found * 100 >= w * weak, "weak hints offered {weak_found}/{w}");
}

#[test]
fn randomized_no_wrong_sure() {
    let t = rounds(150, &mut Rng(0x9E37_79B9_7F4A_7C15), |rng| {
        let people = 5 + rng.below(60);
        let strangers = 3 + rng.below(15);
        gen_case(rng, people, strangers)
    });
    found("", &t, 95, 90);
}

#[test]
fn randomized_close_names() {
    let t = rounds(600, &mut Rng(0x2545_F491_4F6C_DD1D), |rng| {
        let people = 4 + rng.below(26);
        gen_close(rng, people)
    });
    found(", names in names", &t, 90, 90);
}

// ---- robustness

fn mutate(rng: &mut Rng, b: &[u8]) -> Vec<u8> {
    let mut v = b.to_vec();
    match rng.below(5) {
        0 if !v.is_empty() => v.truncate(rng.below(v.len())),
        1 => {
            for _ in 0..1 + rng.below(8) {
                if !v.is_empty() {
                    let i = rng.below(v.len());
                    v[i] = rng.next() as u8;
                }
            }
        }
        2 => {
            let i = rng.below(v.len() + 1);
            let junk: Vec<u8> =
                (0..1 + rng.below(40)).map(|_| *rng.pick(b"\t,\"\n\r0123456789-.<>&;=PK\x00\xff")).collect();
            v.splice(i..i, junk);
        }
        3 if v.len() > 2 => {
            let i = rng.below(v.len() - 1);
            let n = rng.below(v.len() - i);
            v.drain(i..i + n);
        }
        _ => {
            if !v.is_empty() {
                let i = rng.below(v.len());
                let j = rng.below(v.len());
                v.swap(i, j);
            }
        }
    }
    v
}

/// Mutate one part of an .xlsx and zip it again (so the XML readers see the damage).
fn mutate_xlsx(rng: &mut Rng, b: &[u8]) -> Vec<u8> {
    let a = zipkit::read::Archive::open(b).unwrap();
    let mut w = zipkit::write::Writer::new();
    let files: Vec<_> = a.entries.iter().filter(|e| !e.is_dir()).collect();
    let target = rng.below(files.len());
    for (i, e) in files.iter().enumerate() {
        let mut data = a.extract(b, e, 1 << 24).unwrap();
        if i == target {
            data = mutate(rng, &data);
        }
        let opts = zipkit::write::FileOptions { method: zipkit::write::Method::Deflate(6), ..Default::default() };
        w.add_file(&e.name, &data, &opts).unwrap();
    }
    w.finish(b"")
}

#[test]
fn mutated_files_do_not_panic() {
    let mut rng = Rng(0xD1B5_4A32_D192_ED03);
    let rb = read("roster.xlsx");
    let sb = read("statement.xlsx");
    let mut runs = 0;
    let all: Vec<&str> = STATEMENTS.iter().chain(ROSTERS).copied().chain(["roster-names.txt"]).collect();
    for f in &all {
        let b = read(f);
        for i in 0..250 {
            let m = if f.ends_with(".xlsx") && i % 2 == 0 { mutate_xlsx(&mut rng, &b) } else { mutate(&mut rng, &b) };
            let _ = depositmatch::run(&m, &rb, &Options::default());
            let _ = depositmatch::run(&sb, &m, &Options::default());
            if let Ok(r) = depositmatch::run(&m, &m, &Options::default()) {
                let _ = report::xlsx(&r);
                let _ = report::roster_xlsx(&r);
                let _ = report::matched(&r).to_string();
            }
            runs += 3;
        }
    }
    // odd options
    for json in [
        r#"{"statement":{"header":0}}"#,
        r#"{"statement":{"header":99999,"columns":{"date":9999,"who":-5}}}"#,
        r#"{"roster":{"header":0,"columns":{"name":50,"amount":50,"alias":[1,1,99]}}}"#,
        r#"{"amount":-5,"decide":[{"row":0,"to":[0]}]}"#,
        r#"{"decide":"x","fuzzy":"y","roster":[]}"#,
    ] {
        if let Ok(o) = Options::from_json(json) {
            let _ = depositmatch::run(&sb, &rb, &o);
        }
        runs += 1;
    }
    println!("depositmatch robustness: {runs} runs on mutated statements, rosters and options, no panic");
}

// ---- CLI

fn cli(args: &[&str]) -> (i32, String, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_depositmatch")).args(args).output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stdout).into(),
        String::from_utf8_lossy(&out.stderr).into(),
    )
}

#[test]
fn command_line() {
    let s = data("statement.xlsx");
    let r = data("roster.xlsx");
    let (s, r) = (s.to_str().unwrap(), r.to_str().unwrap());
    let (code, out, _) = cli(&["--help"]);
    assert_eq!(code, 0);
    assert!(out.contains("사용법") && out.contains("종료 코드"));
    assert_eq!(cli(&[]).0, 2);
    assert_eq!(cli(&["--bogus", s, r]).0, 2);
    assert_eq!(cli(&[s]).0, 2, "one file");
    assert_eq!(cli(&[s, "/nonexistent/roster.xlsx"]).0, 2);
    assert_eq!(cli(&["--decide", "x=1", s, r]).0, 2);
    let (code, out, _) = cli(&[s, r]);
    assert_eq!(code, 1, "findings");
    assert!(out.contains("명단 22명: 냄 9, 덜 냄 1, 더 냄 1, 안 냄 11"), "{out}");
    let (code, out, _) = cli(&["--json", s, r]);
    assert_eq!(code, 1);
    assert!(out.starts_with("{\"input\":[") && out.contains("\"ok\":false") && out.ends_with("}\n"));
    assert!(out.contains("\"rule\":\"depositmatch/check\""));
    // an unreadable file: exit 1 and, with --json, one line with the error
    let empty = std::env::temp_dir().join(format!("depositmatch-empty-{}.csv", std::process::id()));
    std::fs::write(&empty, b"").unwrap();
    let (code, out, _) = cli(&["--json", empty.to_str().unwrap(), r]);
    assert_eq!(code, 1);
    assert!(out.contains("\"error\":\"empty\"") && out.contains("depositmatch/empty"), "{out}");
    std::fs::remove_file(&empty).ok();
    // inspect
    let (code, out, _) = cli(&["--inspect", "--json", s]);
    assert_eq!(code, 0);
    assert!(out.contains("\"statement\":{\"kind\":\"xlsx\"") && out.contains("\"roster\":null"), "{out}");
    // files: -o and --roster-out give the library's bytes
    let dir = std::env::temp_dir().join(format!("depositmatch-cli-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (o1, o2) = (dir.join("out.xlsx"), dir.join("roster.xlsx"));
    let (code, _, err) =
        cli(&["--decide", "13=11,14=12,16=13", "-o", o1.to_str().unwrap(), "--roster-out", o2.to_str().unwrap(), s, r]);
    assert_eq!(code, 1, "{err}");
    let o = Options {
        decide: vec![
            Decision { row: 13, to: vec![11] },
            Decision { row: 14, to: vec![12] },
            Decision { row: 16, to: vec![13] },
        ],
        ..Options::default()
    };
    let run = depositmatch::run(&read("statement.xlsx"), &read("roster.xlsx"), &o).unwrap();
    assert_eq!(std::fs::read(&o1).unwrap(), report::xlsx(&run).unwrap());
    assert_eq!(std::fs::read(&o2).unwrap(), report::roster_xlsx(&run).unwrap().0);
    std::fs::remove_dir_all(&dir).ok();
    // all clear: exit 0
    let dir = std::env::temp_dir().join(format!("depositmatch-ok-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("s.csv"), "날짜,보낸분,입금\n2026-03-02,김철수,30000\n2026-03-03,이영희,30000\n").unwrap();
    std::fs::write(dir.join("r.txt"), "김철수\n이영희\n").unwrap();
    let (code, out, _) =
        cli(&["--amount", "30000", dir.join("s.csv").to_str().unwrap(), dir.join("r.txt").to_str().unwrap()]);
    assert_eq!(code, 0, "{out}");
    std::fs::remove_dir_all(&dir).ok();
    println!("command line: help, usage errors, findings, unreadable file, inspect, files, all clear");
}

// ---- timing

fn big(people: usize, deposits: usize) -> (String, String) {
    let mut rng = Rng(0x2545_F491_4F6C_DD1D);
    let mut names: Vec<String> = Vec::new();
    while names.len() < people {
        let n = name(&mut rng);
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let mut roster = String::from("이름\t회비\n");
    for n in &names {
        roster += &format!("{n}\t30000\n");
    }
    let mut st = String::from("거래일시\t보낸분\t입금액\n");
    for i in 0..deposits {
        let who = match i % 4 {
            0 | 1 => names[rng.below(people)].clone(),
            2 => format!("{}회비", names[rng.below(people)]),
            _ => name(&mut rng),
        };
        st += &format!("2026-{:02}-{:02}\t{who}\t30000\n", 1 + i % 12, 1 + i % 28);
    }
    (st, roster)
}

fn timed(people: usize, deposits: usize) -> f64 {
    let (st, ro) = big(people, deposits);
    let t = Instant::now();
    let run = depositmatch::run(st.as_bytes(), ro.as_bytes(), &Options::default()).unwrap();
    let j = report::matched(&run).to_string();
    let x = report::xlsx(&run).unwrap();
    let secs = t.elapsed().as_secs_f64();
    assert_eq!(run.statement.deposits.len(), deposits);
    assert!(!j.is_empty() && !x.is_empty());
    secs
}

#[test]
fn timing() {
    let a = timed(1_000, 20_000);
    let b = timed(1_000, 40_000);
    println!(
        "depositmatch timing: 20,000 deposits x 1,000 people in {:.2} s (JSON and workbook included); 40,000 in {:.2} s",
        a, b
    );
    assert!(a < 20.0, "20,000 deposits took {a:.2} s");
    assert!(b < a * 3.5 + 0.5, "time grows faster than the deposits: {a:.2} s -> {b:.2} s");
}
