//! Small months: a statement and a roster of a few lines each, and what a treasurer must be
//! told. One test for each way a deposit was put under the wrong name, or left out without a
//! word.

use depositmatch::json::Json;
use depositmatch::{Decision, Options, Run, report};

/// A statement with one deposit a day: who sent it, the memo, the amount as written.
fn st(rows: &[(&str, &str, &str)]) -> String {
    let mut s = String::from("거래일시,보낸분,메모,입금액,출금액\n");
    for (i, (who, memo, amount)) in rows.iter().enumerate() {
        s += &format!("2026-03-{:02} 10:00:00,\"{who}\",{memo},\"{amount}\",\n", i + 2);
    }
    s
}

/// What the report tells: `이름 낸 돈/낼 돈 상태` for each person, then each deposit with `=` whom it
/// was given to, `?` its candidates (`>` the suggestion), `-` nobody, `x` unrelated.
fn told(run: &Run) -> String {
    let j = report::matched(run);
    let list = |v: &Json, k: &str| v.get(k).and_then(Json::as_arr).map(<[Json]>::to_vec).unwrap_or_default();
    let text = |v: &Json, k: &str| v.get(k).and_then(Json::as_str).map(String::from).unwrap_or_default();
    let num = |v: &Json, k: &str| v.get(k).and_then(Json::as_i64);
    let people = list(&j, "people");
    let name = |row: i64| {
        let of = |p: &Json| text(p, "name");
        let n = people.iter().find(|p| num(p, "row") == Some(row)).map(of).unwrap_or_default();
        if people.iter().filter(|p| of(p) == n).count() > 1 { format!("{n}@{row}") } else { n }
    };
    let names = |rows: Vec<i64>| rows.into_iter().map(name).collect::<Vec<_>>().join("+");
    let mut out: Vec<String> = Vec::new();
    for p in &people {
        let due = num(p, "due").map_or(String::from("?"), |d| d.to_string());
        let status = match text(p, "status").as_str() {
            "paid" => "냄",
            "short" => "덜 냄",
            "over" => "더 냄",
            "unpaid" => "안 냄",
            _ => "모름",
        };
        out.push(format!("{} {}/{due} {status}", name(num(p, "row").unwrap()), num(p, "paid").unwrap()));
    }
    let mut deps: Vec<String> = Vec::new();
    for d in &list(&j, "deposits") {
        let rows = |k: &str| list(d, k).iter().filter_map(|x| x.as_i64().or(num(x, "row"))).collect::<Vec<_>>();
        let what = match text(d, "verdict").as_str() {
            "sure" => format!("={}", names(rows("to"))),
            "check" if rows("suggest").is_empty() => format!("?{}", names(rows("candidates"))),
            "check" => format!("?{}>{}", names(rows("candidates")), names(rows("suggest"))),
            "none" => String::from("-"),
            _ => String::from("x"),
        };
        deps.push(format!("{}{what}", text(d, "who")));
    }
    format!("{} | {}", out.join(", "), deps.join(", "))
}

fn go(st: &str, ro: &[u8], o: &Options) -> Run {
    depositmatch::run(st.as_bytes(), ro, o).unwrap_or_else(|e| panic!("{e}\n{st}{}", String::from_utf8_lossy(ro)))
}

fn decide(d: &[(usize, &[usize])]) -> Options {
    Options {
        decide: d.iter().map(|(row, to)| Decision { row: *row, to: to.to_vec() }).collect(),
        ..Options::default()
    }
}

/// Compare everything first, then fail with all that differ.
fn all_as_said(what: &str, seen: Vec<(String, String, String)>) {
    let bad: Vec<String> = seen
        .iter()
        .filter(|(_, got, want)| got != want)
        .map(|(input, got, want)| format!("{input}\n    want {want}\n    got  {got}"))
        .collect();
    assert!(bad.is_empty(), "{what}: {} of {} differ\n{}", bad.len(), seen.len(), bad.join("\n"));
    println!("small months, {what}: {} as a careful person would say", seen.len());
}

/// The roster as it was read: the header row (0 = none), then `이름 낼 돈` for each person.
fn read_roster(ro: &str) -> (usize, String) {
    let r = match depositmatch::roster(ro.as_bytes(), &Options::default()) {
        Ok(r) => r,
        Err(e) => return (0, e.message),
    };
    let people = r.people.iter().map(|p| match p.due {
        Some(d) => format!("{} {d}", p.name),
        None => p.name.clone(),
    });
    (r.header.map_or(0, |h| h + 1), people.collect::<Vec<_>>().join(", "))
}

#[test]
fn roster_header_row() {
    let mut seen = Vec::new();
    let mut is = |ro: String, header: usize, people: &str| {
        let (h, p) = read_roster(&ro);
        seen.push((ro, format!("{h}: {p}"), format!("{header}: {people}")));
    };
    // a title holds a name word too, and is not the header
    let titles = [
        "회원 명단",
        "학생 명단",
        "3월 원생 명단",
        "참가자 명단",
        "2026학년도 3월 회비 명단",
        "회비 납부 명단",
        "아동명단",
        "주문자 목록",
        "이름순",
        "선수 명단",
        "3월 참가자",
        "원생 회비 현황",
    ];
    for t in titles {
        is(format!("{t}\t\n이름\t회비\n김철수\t50000\n이영희\t40000\n"), 2, "김철수 50000, 이영희 40000");
        is(format!("{t}\n\n번호\t이름\t회비\n1\t김철수\t50000\n2\t이영희\t40000\n"), 3, "김철수 50000, 이영희 40000");
        is(format!("{t}\n이름\n김철수\n이영희\n"), 2, "김철수, 이영희");
        is(format!("{t}\n학생\t회비\n김철수\t50000\n이영희\t40000\n"), 2, "김철수 50000, 이영희 40000");
    }
    is("담당자 이름\t홍길동\n이름\t회비\n김철수\t50000\n".into(), 2, "김철수 50000");
    // people are not headings: 박상호, 성명희 and 정원비 hold 상호, 성명 and 원비
    is("김철수\n박상호\n이영희\n".into(), 0, "김철수, 박상호, 이영희");
    is("김철수\n성명희\n남궁상호\n김 상호\n정원비\n".into(), 0, "김철수, 성명희, 남궁상호, 김 상호, 정원비");
    is("박상호\t30000\n김철수\t30000\n".into(), 0, "박상호 30000, 김철수 30000");
    is("김철수\t30000\n이상호\t30000\n이영희\t30000\n".into(), 0, "김철수 30000, 이상호 30000, 이영희 30000");
    is("정원비\t30000\n김철수\t30000\n".into(), 0, "정원비 30000, 김철수 30000");
    is("학생\t회비\n김철수\t50000\n이상호\t50000\n".into(), 1, "김철수 50000, 이상호 50000");
    // nor is what stands next to them
    is("김철수\t원생\t30000\n이영희\t원생\t30000\n".into(), 0, "김철수 30000, 이영희 30000");
    is("김철수\t30000\n박민준\t회비면제\n이영희\t30000\n".into(), 0, "김철수 30000, 박민준, 이영희 30000");
    is("이름\t구분\t비고\n김철수\t졸업생\t\n이영희\t원생\t회비 면제\n".into(), 1, "김철수, 이영희");
    // headings
    for h in [
        "상호",
        "거래처 상호",
        "상호(법인명)",
        "성명",
        "성명(한글)",
        "학생 성명",
        "주문자명",
        "참가자",
        "닉네임",
        "회원",
        "팀명",
    ] {
        is(format!("{h}\t금액\n한빛상사\t30000\n"), 1, "한빛상사 30000");
    }
    is("원생번호\t원생명\t회비\n101\t김철수\t50000\n102\t이영희\t50000\n".into(), 1, "김철수 50000, 이영희 50000");
    is("구매자ID\t구매자명\t주문금액\nkim1\t김철수\t50000\n".into(), 1, "김철수 50000");
    is("호수\t관리비\n101호\t30000\n102호\t30000\n".into(), 1, "101호 30000, 102호 30000");
    is(
        "반\t학생\t회비\n1반\t김철수\t50000\n1반\t이영희\t50000\n2반\t박민준\t50000\n2반\t최서연\t50000\n".into(),
        1,
        "김철수 50000, 이영희 50000, 박민준 50000, 최서연 50000",
    );
    is(
        "회원 구분\t닉네임\t회비\n정회원\t김철수\t30000\n정회원\t이영희\t30000\n준회원\t박민준\t20000\n".into(),
        1,
        "김철수 30000, 이영희 30000, 박민준 20000",
    );
    is("주문자\t상품\n김철수\t떡\n김철수\t빵\n이영희\t떡\n".into(), 1, "김철수, 김철수, 이영희");
    is("이름(입금자명)\t회비\n김철수\t30000\n이영희\t30000\n".into(), 1, "김철수 30000, 이영희 30000");
    is("입금자\n김철수\n이영희\n".into(), 1, "김철수, 이영희");
    is("이름\t회비\n김철수\t30000\n이름\t회비\n이영희\t30000\n".into(), 1, "김철수 30000, 이영희 30000");
    // without one: the class is not the name, the year is not the due
    is(
        "1반\t김철수\t30000\n1반\t이영희\t30000\n2반\t박민준\t30000\n".into(),
        0,
        "김철수 30000, 이영희 30000, 박민준 30000",
    );
    is("김철수\t2012\t30000\n이영희\t2013\t30000\n".into(), 0, "김철수 30000, 이영희 30000");
    // a title over names alone, and a running number and a telephone before the dues
    for t in titles {
        let (_, p) = read_roster(&format!("{t}\n김철수\n이영희\n"));
        seen.push((format!("{t} over names alone"), p, "김철수, 이영희".into()));
    }
    let (h, p) = read_roster("1\t김철수\t01012345678\t30000\n2\t이영희\t01023456789\t40000\n");
    seen.push(("1, 이름, 전화, 낼 돈".into(), format!("{h}: {p}"), "0: 김철수 30000, 이영희 40000".into()));
    all_as_said("the roster's header row", seen);
}

#[test]
fn dues_that_cannot_be_read() {
    let ten = st(&[("김철수", "", "10")]);
    let mut seen = Vec::new();
    // not a number: nothing is 확실, and every such person is named, whether they paid or not
    for due in ["3만원", "30000(할인)", "-30000", "면제", "-"] {
        for amount in [None, Some(30_000)] {
            let ro = format!("이름\t회비\n김철수\t{due}\n이영희\t{due}\n박민준\t30,000원\n");
            let run = go(&ten, ro.as_bytes(), &Options { amount, ..Options::default() });
            let want = "김철수 0/? 안 냄, 이영희 0/? 안 냄, 박민준 0/30000 안 냄 | 김철수?김철수>김철수";
            seen.push((ro.clone(), told(&run), want.into()));
            let named: Vec<String> = report::findings(&run)
                .into_iter()
                .filter(|f| f.0 == "depositmatch/due" && f.1 == "medium" && f.2.contains(&format!("'{due}'")))
                .map(|f| f.2.split(':').next().unwrap_or_default().into())
                .collect();
            seen.push((ro.clone(), named.join(", "), "명단 2행 김철수, 명단 3행 이영희".into()));
            // given to them by hand, the deposit still does not say that they paid enough
            let o = Options { amount, ..decide(&[(2, &[2])]) };
            let run = go(&ten, ro.as_bytes(), &o);
            let want = "김철수 10/? 모름, 이영희 0/? 안 냄, 박민준 0/30000 안 냄 | 김철수=김철수";
            seen.push((ro.clone(), told(&run), want.into()));
            let only = go(&ten, format!("이름\t회비\n김철수\t{due}\n").as_bytes(), &o);
            seen.push((ro, only.all_clear().to_string(), "false".into()));
        }
    }
    // the dues are where the amounts are, not where 회비 is first written
    let short = "김철수 10/30000 덜 냄 | 김철수=김철수";
    for ro in [
        "이름\t회비납부여부\t금액\n김철수\tX\t30000\n",
        "이름\t회비 상태\t회비\n김철수\t미납\t30000\n",
        "이름\t학부모회비\n김철수\t30000\n",
        "이름\t원생 회비\n김철수\t30000\n",
        "성명\t관리비\n김철수\t30000\n",
        "이름\t월세(원)\n김철수\t30,000\n",
        "이름\t3월 회비\n김철수\t30000\n",
        "이름\t회비 3월\n김철수\t30000\n",
    ] {
        seen.push((ro.into(), told(&go(&ten, ro.as_bytes(), &Options::default())), short.into()));
    }
    // 회비납부여부 alone holds no dues, so --amount counts
    let ro = "이름\t회비납부여부\n김철수\tX\n";
    let run = go(&ten, ro.as_bytes(), &Options { amount: Some(30_000), ..Options::default() });
    seen.push((ro.into(), told(&run), short.into()));
    // no dues at all: said once, and nobody is behind
    let run = go(&ten, "이름\n김철수\n".as_bytes(), &Options::default());
    let rules: Vec<_> = report::findings(&run).into_iter().map(|f| format!("{} {}", f.0, f.1)).collect();
    seen.push((
        "이름 alone".into(),
        format!("{} {}", rules.join(", "), run.all_clear()),
        "depositmatch/no-dues low true".into(),
    ));
    all_as_said("dues", seen);
}

/// Decide a month, save the roster with its new depositor names, and read next month with it.
fn next_month(this: &str, ro: &str, by_hand: &[(usize, &[usize])], next: &str) -> (Run, Run) {
    let first = go(this, ro.as_bytes(), &decide(by_hand));
    let (saved, _) = report::roster_xlsx(&first).unwrap();
    let second = go(next, &saved, &Options::default());
    (first, second)
}

#[test]
fn one_deposit_for_several_people_is_the_same_next_month() {
    let mut seen = Vec::new();
    let four = "이름,회비\n강도윤,30000\n강서아,30000\n이영희,30000\n";
    for text in ["강도윤외1", "강서아 강도윤맘외", "박서연맘"] {
        let s = st(&[(text, "", "60000")]);
        let (a, b) = next_month(&s, four, &[(2, &[2, 3])], &s);
        let want = format!("강도윤 30000/30000 냄, 강서아 30000/30000 냄, 이영희 0/30000 안 냄 | {text}=강도윤+강서아");
        seen.push((format!("{text}, this month"), told(&a), want.clone()));
        seen.push((format!("{text}, next month"), told(&b), want));
    }
    // a text that names them all already is not added
    let (a, _) =
        next_month(&st(&[("강도윤강서아", "", "50000")]), four, &[(2, &[2, 3])], &st(&[("이영희", "", "30000")]));
    seen.push(("강도윤강서아".into(), format!("{:?}", a.matched.learned), "[]".into()));
    // the saved cell holds several names split by / and ,: one text stays one name
    let two = "이름,회비\n윤지호,30000\n이하은,30000\n";
    for text in ["지후엄마/회비", "회비, 지후엄마", "지후엄마|회비·3월"] {
        let next = st(&[(text, "", "30000"), ("회비", "", "10000"), ("이하은 회비", "", "30000")]);
        let (_, b) = next_month(&st(&[(text, "", "30000")]), two, &[(2, &[2])], &next);
        let want = format!("윤지호 30000/30000 냄, 이하은 30000/30000 냄 | {text}=윤지호, 회비-, 이하은 회비=이하은");
        seen.push((format!("{text}, next month"), told(&b), want));
    }
    // a bank, a payment service or a channel is nobody's name
    for text in ["모바일이체", "국민은행", "토스", "카카오페이", "하나은행 스마트폰뱅킹", "CMS 이체 0312"]
    {
        let (a, _) = next_month(&st(&[(text, "", "30000")]), two, &[(2, &[2])], &st(&[("이하은", "", "30000")]));
        seen.push((text.into(), format!("{:?}", a.matched.learned), "[]".into()));
    }
    let (a, _) = next_month(&st(&[("하나맘", "", "30000")]), two, &[(2, &[2])], &st(&[("이하은", "", "30000")]));
    seen.push(("하나맘".into(), format!("{:?}", a.matched.learned), "[(0, \"하나맘\")]".into()));
    // one child's name that pays for both: the other learns it, and the sum says so the next time
    let s = st(&[("강도윤", "", "60000")]);
    let (a, b) = next_month(&s, four, &[(2, &[2, 3])], &s);
    seen.push(("강도윤 for two".into(), format!("{:?}", a.matched.learned), "[(1, \"강도윤\")]".into()));
    let want = "강도윤 0/30000 안 냄, 강서아 0/30000 안 냄, 이영희 0/30000 안 냄 | 강도윤?강도윤+강서아>강도윤+강서아";
    seen.push(("강도윤 for two, next month".into(), told(&b), want.into()));
    // the same words in a roster's own column (보호자: 어머니) name nobody either
    let ro = "이름,보호자,회비\n윤지호,어머니,30000\n이하은,어머니,30000\n김민수,회비/3월,30000\n";
    let run = go(&st(&[("윤지호 어머니 3월회비", "", "30000")]), ro.as_bytes(), &Options::default());
    let want = "윤지호 30000/30000 냄, 이하은 0/30000 안 냄, 김민수 0/30000 안 냄 | 윤지호 어머니 3월회비=윤지호";
    seen.push(("보호자: 어머니".into(), told(&run), want.into()));
    all_as_said("learned names", seen);
}
