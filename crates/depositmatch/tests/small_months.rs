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
    // a home is who pays only where nobody stands beside it
    for people in ["이름", "성명", "학생", "주문자", "회원", "세대주", "입주자", "세입자", "임차인", "계약자"]
    {
        for home in ["호수", "동호수", "세대"] {
            is(
                format!("{home}\t{people}\t관리비\n101호\t김철수\t30000\n102호\t이영희\t30000\n"),
                1,
                "김철수 30000, 이영희 30000",
            );
        }
    }
    for beside in [
        "차종\t관리비\n101호\t소나타\t30000\n102호\t그랜저",
        "입금자명\t관리비\n101호\t김철수\t30000\n102호\t이영희",
        "연락처\t관리비\n101호\t010-1234-0001\t30000\n102호\t010-1234-0002",
    ] {
        is(format!("호수\t{beside}\t30000\n"), 1, "101호 30000, 102호 30000");
    }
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
    for due in ["3만원", "30000(할인)", "-30000", "면제", "-", "30.000", "10,000원 20,000원"] {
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
/// `(statement, roster, what must be told)`.
fn months(what: &str, cases: &[(String, &str, &str)]) {
    let seen = cases.iter().map(|(s, r, want)| {
        let got = match depositmatch::run(s.as_bytes(), r.as_bytes(), &Options::default()) {
            Ok(run) => told(&run),
            Err(e) => format!("{}: {}", e.code, e.message),
        };
        (format!("{s}{r}"), got, String::from(*want))
    });
    all_as_said(what, seen.collect());
}

/// A statement with one amount column and a column that says which way the money went.
fn one_way(heading: &str, rows: &[(&str, &str, &str)]) -> String {
    let mut s = format!("거래일시,{heading},거래금액,내용\n");
    for (i, (kind, amount, who)) in rows.iter().enumerate() {
        s += &format!("2026-03-{:02} 10:00:00,{kind},{amount},{who}\n", i + 2);
    }
    s
}

#[test]
fn money_out_and_cancelled_deposits() {
    let two = "이름,회비\n이영희,30000\n김민수,30000\n";
    let one = "이름,회비\n김민수,30000\n";
    let mut cases: Vec<(String, &str, &str)> = Vec::new();
    // which way the money went, under every heading and in every word banks use
    let in_only = "이영희 0/30000 안 냄, 김민수 30000/30000 냄 | 김민수=김민수";
    for h in
        ["구분", "입출금", "입/출금", "입출금여부", "입출금구분", "입금/출금", "입출", "거래유형", "거래종류", "유형"]
    {
        cases.push((one_way(h, &[("출금", "30000", "이영희"), ("입금", "30000", "김민수")]), two, in_only));
    }
    for (o, i) in [
        ("보냄", "받음"),
        ("출", "입"),
        ("송금", "입금"),
        ("인출", "입금"),
        ("결제", "입금"),
        ("지급", "입금"),
        ("출금이체", "타행입금"),
        ("체크카드결제", "이자입금"),
        ("-", "+"),
    ] {
        cases.push((one_way("구분", &[(o, "30000", "이영희"), (i, "30000", "김민수")]), two, in_only));
    }
    // 거래금액 written once over 출금 and 입금
    for (a, b, row) in [("출금", "입금", "30000,0"), ("입금", "출금", "0,30000")] {
        let (o, i) = (row, row.split(',').rev().collect::<Vec<_>>().join(","));
        let s = format!(
            "거래일시,거래금액,,잔액,내용\n,{a},{b},,\n2026-03-02,{o},70000,이영희\n2026-03-03,{i},100000,김민수\n"
        );
        cases.push((s, two, in_only));
    }
    // channels alone say nothing about the direction, so the sign does, as before
    let s = one_way("거래구분", &[("타행이체", "30000", "이영희"), ("폰뱅킹", "-30000", "김민수")]);
    cases.push((s, two, "이영희 30000/30000 냄, 김민수 0/30000 안 냄 | 이영희=이영희"));
    // a deposit the bank took back is nobody's money until someone has looked
    let back = "김민수 0/30000 안 냄 | 김민수?김민수";
    cases.push((one_way("구분", &[("입금", "30000", "김민수"), ("입금취소", "-30000", "김민수")]), one, back));
    cases.push((one_way("구분", &[("입금", "30000", "김민수"), ("입금취소", "30000", "김민수")]), one, back));
    cases.push((one_way("구분", &[("입금", "30000", "김민수"), ("입금", "-30000", "김민수")]), one, back));
    cases.push((one_way("구분", &[("입금", "30000", "김민수"), ("출금", "30000", "입금취소 김민수")]), one, back));
    cases.push((st(&[("김민수", "", "30000"), ("김민수", "", "-30,000")]), one, back));
    cases.push((st(&[("김민수", "", "30000"), ("김민수", "입금취소", "-30,000")]), one, back));
    cases.push((
        one_way("구분", &[("입금", "30000", "김민수"), ("입금취소", "-30000", "김민수"), ("입금", "30000", "김민수")]),
        one,
        "김민수 30000/30000 냄 | 김민수?김민수, 김민수=김민수",
    ));
    // money that came back is not someone paying
    cases.push((st(&[("김민수 환불", "", "30000")]), one, "김민수 0/30000 안 냄 | 김민수 환불?김민수"));
    cases.push((st(&[("환불김민수", "", "30000")]), one, "김민수 0/30000 안 냄 | 환불김민수?김민수"));
    cases.push((st(&[("김민수", "환불", "30000")]), one, back));
    cases.push((st(&[("김민수 3월 취소", "", "30000")]), one, "김민수 0/30000 안 냄 | 김민수 3월 취소?김민수"));
    // 정정민 and 반송희 are people
    let s = st(&[("정정민", "", "30000"), ("반송희 회비", "", "30000")]);
    let names = "정정민 30000/30000 냄, 반송희 30000/30000 냄 | 정정민=정정민, 반송희 회비=반송희";
    cases.push((s, "이름,회비\n정정민,30000\n반송희,30000\n", names));
    // columns that are no money: the bank, the account, the balance
    for (h, cell) in
        [("입금은행", "국민"), ("입금계좌번호", "110123456789"), ("입금후잔액", "130000"), ("거래후금액", "130000")]
    {
        let s = format!("거래일시,{h},입금액,출금액,보낸분\n2026-03-02,{cell},30000,0,김민수\n");
        cases.push((s, one, "김민수 30000/30000 냄 | 김민수=김민수"));
    }
    months("money out and cancelled deposits", &cases);
}

#[test]
fn digits_next_to_a_name() {
    let mut cases: Vec<(String, &str, String)> = Vec::new();
    // two people told apart by a number: a month, a year or an amount after the name is not it
    let two = "이름,회비\n김민수1,30000\n김민수2,30000\n";
    for who in [
        "김민수 2월회비",
        "김민수 12월회비",
        "김민수1월회비",
        "김민수 2개월분",
        "김민수 2학년",
        "김민수2월",
        "김민수 1차",
        "김민수12",
        "김민수2026년",
        "김민수",
        "김민수회비",
    ] {
        let want = format!("김민수1 0/30000 안 냄, 김민수2 0/30000 안 냄 | {who}?김민수1+김민수2");
        cases.push((st(&[(who, "", "30000")]), two, want));
    }
    for who in ["김민수2", "김민수 2", "김민수2회비", "김민수2 3월", "김민수2(3월)", "3월 김민수2"]
    {
        let want = format!("김민수1 0/30000 안 냄, 김민수2 30000/30000 냄 | {who}=김민수2");
        cases.push((st(&[(who, "", "30000")]), two, want));
    }
    // homes: 1101호 is not 101호
    let homes = "호수,관리비\n101호,30000\n102호,30000\n";
    for who in ["1101호", "2101호 관리비", "101-1102호"] {
        let want = format!("101호 0/30000 안 냄, 102호 0/30000 안 냄 | {who}-");
        cases.push((st(&[(who, "", "30000")]), homes, want));
    }
    for who in ["101호", "101호 관리비", "우성101호", "3동 101호", "101호1월", "1월 101호"] {
        let want = format!("101호 30000/30000 냄, 102호 0/30000 안 냄 | {who}=101호");
        cases.push((st(&[(who, "", "30000")]), homes, want));
    }
    let letters = "이름,회비\nA1,30000\nA2,30000\n";
    cases.push((st(&[("A12", "", "30000")]), letters, "A1 0/30000 안 냄, A2 0/30000 안 냄 | A12-".into()));
    cases.push((st(&[("A1 회비", "", "30000")]), letters, "A1 30000/30000 냄, A2 0/30000 안 냄 | A1 회비=A1".into()));
    // what tells two people of one name apart: 2반 is not in 12반, and a date or a bank word tells nothing
    let classes = "이름,반,회비\n김민수,1반,30000\n김민수,2반,30000\n";
    let years = "이름,입학년도,회비\n김민수,2025,30000\n김민수,2026,30000\n";
    let months_col = "이름,비고,회비\n김민수,3월,30000\n김민수,4월,30000\n";
    let how = "이름,납부방법,회비\n김민수,계좌이체,30000\n김민수,현금,30000\n";
    let kinds = "이름,구분,회비\n김민수,회원,30000\n김민수,준회원,30000\n";
    for (who, memo, ro) in [
        ("김민수12반", "", classes),
        ("김민수 11반", "", classes),
        ("김민수2026년3월", "", years),
        ("김민수", "2026년 3월", years),
        ("김민수3월", "", months_col),
        ("김민수", "계좌이체", how),
        ("김민수회원", "", kinds),
        ("김민수", "", classes),
    ] {
        let want = format!("김민수@2 0/30000 안 냄, 김민수@3 0/30000 안 냄 | {who}?김민수@2+김민수@3");
        cases.push((st(&[(who, memo, "30000")]), ro, want));
    }
    for (who, memo, ro) in [
        ("김민수2반", "", classes),
        ("김민수", "2반 회비", classes),
        ("2반김민수", "", classes),
        ("김민수(2026)", "", years),
        ("김민수준회원", "", kinds),
    ] {
        let want = format!("김민수@2 0/30000 안 냄, 김민수@3 30000/30000 냄 | {who}=김민수@3");
        cases.push((st(&[(who, memo, "30000")]), ro, want));
    }
    let cases: Vec<(String, &str, &str)> = cases.iter().map(|(s, r, w)| (s.clone(), *r, w.as_str())).collect();
    months("digits next to a name", &cases);
}

#[test]
fn the_sender_and_the_memo_both_name_people() {
    let two = "이름,보호자,회비\n김민수,,30000\n이영희,박지영,30000\n";
    let nobody = "김민수 0/30000 안 냄, 이영희 0/30000 안 냄";
    let both = "김민수 30000/30000 냄, 이영희 30000/30000 냄";
    let mut cases: Vec<(String, &str, String)> = Vec::new();
    // who sent it and whom it is for: someone has to say which
    for (who, memo) in
        [("김민수", "이영희 회비"), ("이영희맘", "김민수"), ("박지영", "김민수 3월"), ("김민수", "박지영")]
    {
        cases.push((st(&[(who, memo, "30000")]), two, format!("{nobody} | {who}?김민수+이영희")));
        cases.push((st(&[(who, memo, "60000")]), two, format!("{both} | {who}=김민수+이영희")));
    }
    // the same person twice, a stranger's name with a person's, a memo that names nobody
    for (who, memo) in
        [("이영희", "이영희 회비"), ("박지영", "이영희"), ("박도현", "이영희 3월"), ("이영희", "3월 회비")]
    {
        let want = format!("김민수 0/30000 안 냄, 이영희 30000/30000 냄 | {who}=이영희");
        cases.push((st(&[(who, memo, "30000")]), two, want));
    }
    let cases: Vec<(String, &str, &str)> = cases.iter().map(|(s, r, w)| (s.clone(), *r, w.as_str())).collect();
    months("the sender and the memo", &cases);
}

#[test]
fn a_shared_deposit_is_split_by_what_each_owes() {
    let ro = "이름,보호자,회비\n박서연,박지영,30000\n박서준,박지영,30000\n";
    let mut seen = Vec::new();
    let mut is = |rows: &[(&str, &str)], ro: &str, by_hand: &[(usize, &[usize])], want: &str| {
        let s = st(&rows.iter().map(|&(who, amount)| (who, "", amount)).collect::<Vec<_>>());
        seen.push((format!("{s}{ro}"), told(&go(&s, ro.as_bytes(), &decide(by_hand))), want.into()));
    };
    let paid = "박서연 30000/30000 냄, 박서준 30000/30000 냄";
    // after a part payment, whichever came first
    let want = format!("{paid} | 박서연=박서연, 박지영=박서연+박서준");
    is(&[("박서연", "20000"), ("박지영", "40000")], ro, &[(3, &[2, 3])], &want);
    let want = format!("{paid} | 박지영=박서연+박서준, 박서연=박서연");
    is(&[("박지영", "40000"), ("박서연", "20000")], ro, &[(2, &[2, 3])], &want);
    // two decided ones: the second fills what the first left
    let want = format!("{paid} | 하은맘=박서연+박서준, 하은맘=박서연+박서준");
    is(&[("하은맘", "40000"), ("하은맘", "20000")], ro, &[(2, &[2, 3]), (3, &[2, 3])], &want);
    // two months at once for both: both paid double, not one of them three times
    let want = "박서연 60000/30000 더 냄, 박서준 60000/30000 더 냄 | 박지영=박서연+박서준";
    is(&[("박지영", "120000")], ro, &[(2, &[2, 3])], want);
    let uneven = "이름,회비\n박서연,30000\n박서준,20000\n";
    let want = "박서연 60000/30000 더 냄, 박서준 40000/20000 더 냄 | 하은맘=박서연+박서준";
    is(&[("하은맘", "100000")], uneven, &[(2, &[2, 3])], want);
    // too little for both: in roster order
    let want = "박서연 30000/30000 냄, 박서준 10000/30000 덜 냄 | 박지영=박서연+박서준";
    is(&[("박지영", "40000")], ro, &[(2, &[2, 3])], want);
    let four = "이름,회비\n강도윤,30000\n강서아,30000\n";
    let want = "강도윤 30000/30000 냄, 강서아 30000/30000 냄 | 강도윤=강도윤, 강도윤외1=강도윤+강서아";
    is(&[("강도윤", "10000"), ("강도윤외1", "50000")], four, &[(3, &[2, 3])], want);
    // one of them has already paid: nothing of it is theirs, and they did not pay in two parts
    let want = format!("{paid} | 박서연=박서연, 박지영=박서연+박서준");
    is(&[("박서연", "30000"), ("박지영", "30000")], ro, &[(3, &[2, 3])], &want);
    let s = st(&[("박서연", "", "30000"), ("박지영", "", "30000")]);
    let run = go(&s, ro.as_bytes(), &decide(&[(3, &[2, 3])]));
    let notes: Vec<&str> = run.matched.people.iter().map(|p| p.note.as_str()).collect();
    seen.push((format!("{s}{ro}notes"), notes.join("|"), "|".into()));
    all_as_said("a shared deposit", seen);
}

#[test]
fn names_cut_by_the_bank_and_others_paid_for() {
    let mut cases: Vec<(String, &str, String)> = Vec::new();
    // 외1, wherever it stands after the name
    let kang = "이름,회비\n강도윤,30000\n강서아,30000\n";
    let nobody = "강도윤 0/30000 안 냄, 강서아 0/30000 안 냄";
    for who in [
        "강도윤외1",
        "강도윤회비외1",
        "강도윤님외1명",
        "강도윤엄마외1",
        "강도윤 외 1명",
        "강도윤 3월외1",
        "강도윤외1명회비",
        "강도윤 2명",
        "강도윤 2인분",
    ] {
        cases.push((st(&[(who, "", "60000")]), kang, format!("{nobody} | {who}?강도윤+강서아>강도윤+강서아")));
    }
    for who in ["강도윤외", "강도윤 외 3월", "강도윤회비외"] {
        cases.push((st(&[(who, "", "60000")]), kang, format!("{nobody} | {who}?강도윤+강서아")));
    }
    // 외 and the other's name: both are named
    let both = "강도윤 30000/30000 냄, 강서아 30000/30000 냄";
    cases.push((st(&[("강도윤외강서아", "", "60000")]), kang, format!("{both} | 강도윤외강서아=강도윤+강서아")));
    // the text ends where the bank's column ended, and a longer name begins the same way
    let kim = "이름,회비\n김민,30000\n김민수,30000\n";
    let none = "김민 0/30000 안 냄, 김민수 0/30000 안 냄";
    for who in ["3월회비 김민", "2026회비김민"] {
        cases.push((st(&[(who, "", "30000")]), kim, format!("{none} | {who}?김민+김민수")));
    }
    for who in ["김민", "회비김민", "김민 3월회비"] {
        cases.push((st(&[(who, "", "30000")]), kim, format!("김민 30000/30000 냄, 김민수 0/30000 안 냄 | {who}=김민")));
    }
    let firms = "거래처명,금액\n주식회사 한빛,30000\n주식회사 한빛전자,30000\n";
    let want =
        "주식회사 한빛 0/30000 안 냄, 주식회사 한빛전자 0/30000 안 냄 | 주식회사 한빛?주식회사 한빛+주식회사 한빛전자";
    cases.push((st(&[("주식회사 한빛", "", "30000")]), firms, want.into()));
    // only the longer name is on the roster
    let long = "이름,회비\n김민수,30000\n이영희,30000\n";
    let want = "김민수 0/30000 안 냄, 이영희 0/30000 안 냄 | 3월회비 김민?김민수>김민수";
    cases.push((st(&[("3월회비 김민", "", "30000")]), long, want.into()));
    // 이건모 is someone else than 이건; 모임비 and 부의금 are not part of a name
    let geon = "이름,회비\n이건,30000\n박준,30000\n";
    for who in ["이건모", "이건모 회비", "이건의", "이건부"] {
        let want = format!("이건 0/30000 안 냄, 박준 0/30000 안 냄 | {who}?이건>이건");
        cases.push((st(&[(who, "", "30000")]), geon, want));
    }
    for who in ["이건 모임비", "이건부의금", "이건 회비", "이건맘"] {
        cases.push((st(&[(who, "", "30000")]), geon, format!("이건 30000/30000 냄, 박준 0/30000 안 냄 | {who}=이건")));
    }
    let want = "김민수 30000/30000 냄, 이영희 0/30000 안 냄 | 김민수모=김민수";
    cases.push((st(&[("김민수모", "", "30000")]), long, want.into()));
    let cases: Vec<(String, &str, &str)> = cases.iter().map(|(s, r, w)| (s.clone(), *r, w.as_str())).collect();
    months("cut names and others paid for", &cases);
}
/// A name written thousands of times into one memo, or a page of text pasted there.
#[test]
fn a_long_memo_takes_no_longer_than_its_length() {
    let ro = "이름,회비\n김민수,30000\n이영희,30000\n남궁민서,30000\n";
    let mut slowest = 0f64;
    for unit in ["김민수", "김민수회비", "회비", "가나다라", "김민", "민수", "1", "김민수1월 "] {
        let s = st(&[("박도현", &unit.repeat(60_000 / unit.len()), "30000")]);
        let t = std::time::Instant::now();
        go(&s, ro.as_bytes(), &Options::default());
        slowest = slowest.max(t.elapsed().as_secs_f64());
        assert!(slowest < 5.0, "a memo of {unit} took {slowest:.1} s");
    }
    println!("small months, long memos: 60 KB of text in one cell in {slowest:.2} s");
}

/// `입금 N, 출금 N, 건너뜀 N`, the rows whose money was not counted, and whether all is clear.
fn counted(run: &Run) -> String {
    let j = report::statement(&run.statement);
    let num = |k: &str| j.get(k).and_then(Json::as_i64).unwrap_or(-1);
    let unread: Vec<String> = j
        .get("unread")
        .and_then(Json::as_arr)
        .unwrap_or_default()
        .iter()
        .map(|u| format!("{}행", u.get("row").and_then(Json::as_i64).unwrap_or(-1)))
        .collect();
    let told = report::findings(run).iter().filter(|f| f.0 == "depositmatch/unread" && f.1 == "medium").count();
    assert_eq!(told, unread.len(), "one finding for each row");
    let ok = if run.all_clear() { "모두 냄" } else { "볼 것 있음" };
    let (d, w, s) = (num("deposits"), num("withdrawals"), num("skipped"));
    format!("입금 {d}, 출금 {w}, 건너뜀 {s}, 못 읽음 [{}], {ok}", unread.join(" "))
}

#[test]
fn deposits_that_cannot_be_read_are_listed() {
    let ro = "이름,회비\n김민수,30000\n";
    let paid = ("김민수", "", "30000");
    let mut seen = Vec::new();
    let mut is = |s: String, want: &str| {
        let got = match depositmatch::run(s.as_bytes(), ro.as_bytes(), &Options::default()) {
            Ok(run) => counted(&run),
            Err(e) => format!("{}: {}", e.code, e.message),
        };
        seen.push((s, got, want.into()));
    };
    // an amount that is no number, with its date
    for amount in ["3만원", "30,000(취소)", "확인중", "30,000 30,000", "30,000원30,000원", "30.000"] {
        is(st(&[paid, ("이영희", "", amount)]), "입금 1, 출금 0, 건너뜀 0, 못 읽음 [3행], 볼 것 있음");
    }
    for amount in ["30,000 원", "₩ 30,000", "30, 000", "30000.00", "+30,000"] {
        is(st(&[("김민수", "", amount)]), "입금 1, 출금 0, 건너뜀 0, 못 읽음 [], 모두 냄");
    }
    for amount in ["", "-", "0"] {
        is(st(&[paid, ("이영희", "", amount)]), "입금 1, 출금 0, 건너뜀 1, 못 읽음 [], 모두 냄");
    }
    // an amount whose date is missing or cannot be read
    let first = st(&[paid]);
    for date in ["", "3월 5일", "어제"] {
        is(format!("{first}{date},이영희,,20000,\n"), "입금 1, 출금 0, 건너뜀 0, 못 읽음 [3행], 볼 것 있음");
    }
    // totals are no deposits, with a word for it or without
    for total in [
        ",합계,,30000,",
        "합 계,,,30000,",
        "총 1건,,,30000,",
        ",,,30000,",
        "이월잔액,,,500000,",
        "조회기간 합계금액,,,30000,",
    ] {
        is(format!("{first}{total}\n"), "입금 1, 출금 0, 건너뜀 1, 못 읽음 [], 모두 냄");
    }
    for total in ["2026-03-31,합계,,30000,", "2026-03-31,[일 계],입금 1건,30000,", "2026-03-31,,소계,30000,"] {
        is(format!("{first}{total}\n"), "입금 1, 출금 0, 건너뜀 1, 못 읽음 [], 모두 냄");
    }
    // but 계 beside a name, or at a time of day, is a savings club
    for memo in ["계", "합", "총 1명", "2월 이월"] {
        is(st(&[("김민수", memo, "30000")]), "입금 1, 출금 0, 건너뜀 0, 못 읽음 [], 모두 냄");
        is(format!("{first}2026-03-31,이영희,{memo},20000,\n"), "입금 2, 출금 0, 건너뜀 0, 못 읽음 [], 모두 냄");
        is(format!("{first},이영희,{memo},20000,\n"), "입금 1, 출금 0, 건너뜀 0, 못 읽음 [3행], 볼 것 있음");
    }
    is(st(&[paid, ("", "계", "20000")]), "입금 2, 출금 0, 건너뜀 0, 못 읽음 [], 모두 냄");
    is("날짜,구분,보낸분,메모,금액\n2026-03-02,입금,김민수,,30000\n2026-03-03,입금,,계,20000\n2026-03-31,,,일계,50000\n".into(), "입금 2, 출금 0, 건너뜀 1, 못 읽음 [], 모두 냄");
    is(
        "날짜,구분,보낸분,금액\n2026-03-02,입금,김민수,30000\n합계,입금,,30000\n합계,출금,,0\n".into(),
        "입금 1, 출금 0, 건너뜀 2, 못 읽음 [], 모두 냄",
    );
    // a kind that does not say which way, among rows that do
    let s = one_way("구분", &[("입금", "30000", "김민수"), ("출금", "5000", "가게"), ("이체", "30000", "이영희")]);
    is(s, "입금 1, 출금 1, 건너뜀 0, 못 읽음 [4행], 볼 것 있음");
    // a cancelled deposit that is not in the file
    let s = one_way("구분", &[("입금", "30000", "김민수"), ("입금취소", "-20000", "이영희")]);
    is(s, "입금 1, 출금 0, 건너뜀 0, 못 읽음 [3행], 볼 것 있음");
    // nothing readable at all
    let s = st(&[("김민수", "", "3만원")]);
    is(s, "no_rows: 거래내역의 입금 1줄에서 금액이나 날짜를 읽지 못했어요(2행). 입금액 열과 날짜 열을 확인해 주세요.");
    all_as_said("deposits that cannot be read", seen);
}

#[test]
fn which_column_names_the_sender() {
    let names = ["김민수", "이영희", "박지훈", "최유진", "정하늘", "한유진", "서지우", "오승민"];
    let mut seen = Vec::new();
    let mut is = |heads: &str, rows: Vec<String>, want: &str| {
        let s = format!("{heads}\n{}\n", rows.join("\n"));
        let r = depositmatch::statement(s.as_bytes(), &Options::default()).unwrap_or_else(|e| panic!("{e}\n{s}"));
        let of = |c: Option<usize>| c.map_or("없음", |c| r.names[c].as_str());
        let money = of(r.cols.inc.or(r.cols.amount));
        seen.push((s.clone(), format!("{} {} {money}", of(r.cols.date), of(r.cols.who)), want.into()));
    };
    let of = |n: usize, f: &dyn Fn(usize, &str) -> String| -> Vec<String> {
        names[..n].iter().enumerate().map(|(i, w)| f(i, w)).collect()
    };
    // the bank's channel is no one's name, however many channels there are
    let ways = ["스마트당행", "스마트타행", "ATM이체", "인터넷타행", "오픈뱅킹", "타행이체", "폰뱅킹", "CD공동"];
    for n in [1, 3, 8] {
        let rows = of(n, &|i, w| format!("2026/03/{:02},0,30000,{},{w}", i + 2, ways[i]));
        is("거래일자,출금금액,입금금액,거래내용,거래기록사항", rows, "거래일자 거래기록사항 입금금액");
        let rows = of(n, &|i, w| format!("2026/03/{:02},0,30000,{},{w}", i + 2, ways[0]));
        is("거래일자,출금금액,입금금액,내용,적요", rows, "거래일자 적요 입금금액");
    }
    // a list kept by hand
    for (heads, want) in [
        ("날짜,이름,금액", "날짜 이름 금액"),
        ("입금일,입금자,입금액", "입금일 입금자 입금액"),
        ("송금일,보내는 분,입금", "송금일 보내는 분 입금"),
        ("일자,송금인 성명,받은 금액", "일자 송금인 성명 받은 금액"),
    ] {
        is(heads, of(3, &|i, w| format!("2026-03-{:02},{w},30000", i + 2)), want);
    }
    // the same person every time is still who sent it
    let rows = of(5, &|i, _| format!("2026/03/{:02},0,30000,김민수,{}", i + 2, ways[i]));
    is("거래일자,출금금액,입금금액,내용,적요", rows, "거래일자 내용 입금금액");
    // a number, a bank, an account and a branch are no names, dates or amounts
    let rows = of(3, &|i, w| format!("2026030{i},2026-03-{:02},타행이체,0,30000,{w},0", i + 2));
    is("거래일련번호,거래일자,적요,출금액,입금액,내용,잔액", rows, "거래일자 내용 입금액");
    let rows = of(3, &|i, w| format!("2026-03-{:02},국민,1101234567{i},30000,0,{w}", i + 2));
    is("거래일시,입금은행,입금계좌번호,입금액,출금액,보낸분", rows, "거래일시 보낸분 입금액");
    let rows = of(3, &|i, w| format!("2026-03-{:02},국민은행,1101234567{i},30000,0,{w}", i + 2));
    is("거래일시,보낸분은행,보낸분계좌번호,입금액,출금액,내용", rows, "거래일시 내용 입금액");
    // the money itself, not the money that is left or the fee
    for other in ["거래후금액", "현재금액", "누적금액", "수수료금액", "입금후금액", "입금예정액"]
    {
        let rows = of(3, &|i, w| format!("2026-03-{:02},{w},{},30000", i + 2, 100_000 + i));
        is(&format!("거래일시,내용,{other},입금액"), rows.clone(), "거래일시 내용 입금액");
        is(&format!("거래일시,내용,{other},금액"), rows, "거래일시 내용 금액");
    }
    all_as_said("the statement's columns", seen);
}

#[test]
fn names_with_a_class_a_number_or_a_title() {
    let mut cases: Vec<(String, String, String)> = Vec::new();
    let paid = |name: &str, who: &str| format!("{name} 30000/30000 냄, 이영희 0/30000 안 냄 | {who}={name}");
    for name in [
        "1반 김철수",
        "1반김철수",
        "1학년 2반 김철수",
        "해님반 김철수",
        "[1반] 김철수",
        "(1반)김철수",
        "김철수 3반",
        "김철수3반",
        "1. 김철수",
        "1) 김철수",
        "01 김철수",
        "김철수 님",
        "김철수님",
        "김철수 학생",
        "2조 김철수 회원",
    ] {
        for who in ["김철수", "김철수맘", "김철수 3월"] {
            cases.push((
                st(&[(who, "", "30000")]),
                format!("이름\t회비\n{name}\t30000\n이영희\t30000\n"),
                paid(name, who),
            ));
        }
        // and the bank's text as the roster has it
        let who = name.replace(['[', ']', '(', ')', '.'], "");
        cases.push((
            st(&[(&who, "", "30000")]),
            format!("이름\t회비\n{name}\t30000\n이영희\t30000\n"),
            paid(name, &who),
        ));
    }
    // the class tells two people of one name apart
    let ro = "이름\t회비\n1반 김철수\t30000\n2반 김철수\t30000\n이영희\t30000\n";
    let rest = "이영희 0/30000 안 냄";
    for (who, want) in [
        (
            "김철수",
            format!("1반 김철수 0/30000 안 냄, 2반 김철수 0/30000 안 냄, {rest} | 김철수?1반 김철수+2반 김철수"),
        ),
        ("김철수 2반", format!("1반 김철수 0/30000 안 냄, 2반 김철수 30000/30000 냄, {rest} | 김철수 2반=2반 김철수")),
        ("2반김철수", format!("1반 김철수 0/30000 안 냄, 2반 김철수 30000/30000 냄, {rest} | 2반김철수=2반 김철수")),
        (
            "2반 김철수맘",
            format!("1반 김철수 0/30000 안 냄, 2반 김철수 30000/30000 냄, {rest} | 2반 김철수맘=2반 김철수"),
        ),
        (
            "12반 김철수",
            format!("1반 김철수 0/30000 안 냄, 2반 김철수 0/30000 안 냄, {rest} | 12반 김철수?1반 김철수+2반 김철수"),
        ),
    ] {
        cases.push((st(&[(who, "", "30000")]), ro.into(), want));
    }
    // a number, a class word or a title that is the name itself stays
    for (name, other) in
        [("365약국", "약국"), ("1004마트", "마트"), ("101호", "호"), ("김반", "김"), ("서원생", "서"), ("박회원", "박")]
    {
        let ro = format!("이름\t회비\n{name}\t30000\n이영희\t30000\n");
        cases.push((st(&[(name, "", "30000")]), ro.clone(), paid(name, name)));
        let none = format!("{name} 0/30000 안 냄, 이영희 0/30000 안 냄 | {other}-");
        cases.push((st(&[(other, "", "30000")]), ro, none));
    }
    // a class before the name in the bank's text only
    let ro = "이름\t회비\n김철수\t30000\n이영희\t30000\n";
    for who in ["1반김철수", "1반 김철수", "3월김철수", "2학년3반김철수", "2026년3월김철수회비"]
    {
        cases.push((st(&[(who, "", "30000")]), ro.into(), paid("김철수", who)));
    }
    let cases: Vec<(String, &str, &str)> = cases.iter().map(|(s, r, w)| (s.clone(), r.as_str(), w.as_str())).collect();
    months("a class, a number or a title with a name", &cases);
}

/// A workbook of one sheet from rows of `(value, number format)`: `""` = a text cell, `General`
/// or any other format = a number.
fn workbook(rows: &[Vec<(&str, &str)>], date1904: bool) -> Vec<u8> {
    merged_workbook(rows, date1904, &[])
}

/// The same with ranges such as `A2:A4` merged, whatever their cells hold.
fn merged_workbook(rows: &[Vec<(&str, &str)>], date1904: bool, merged: &[&str]) -> Vec<u8> {
    let merged: String = merged.iter().map(|m| format!("<mergeCell ref=\"{m}\"/>")).collect();
    let mut formats: Vec<&str> = vec!["General"];
    let mut data = String::new();
    for (r, row) in rows.iter().enumerate() {
        data += &format!("<row r=\"{}\">", r + 1);
        for (c, (value, format)) in row.iter().enumerate().filter(|(_, x)| !x.0.is_empty()) {
            let at = format!("{}{}", ooxml::col_name(c), r + 1);
            if format.is_empty() {
                data += &format!("<c r=\"{at}\" t=\"inlineStr\"><is><t>{value}</t></is></c>");
                continue;
            }
            let s = formats.iter().position(|f| f == format).unwrap_or(formats.len());
            if s == formats.len() {
                formats.push(format);
            }
            data += &format!("<c r=\"{at}\" s=\"{s}\"><v>{value}</v></c>");
        }
        data += "</row>";
    }
    let (mut codes, mut xfs) = (String::new(), String::new());
    for (i, f) in formats.iter().enumerate() {
        let id = if i == 0 { 0 } else { 163 + i };
        if i > 0 {
            codes += &format!("<numFmt numFmtId=\"{id}\" formatCode=\"{}\"/>", f.replace('"', "&quot;"));
        }
        xfs += &format!("<xf numFmtId=\"{id}\" applyNumberFormat=\"1\"/>");
    }
    let main = "xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"";
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let pkg = "http://schemas.openxmlformats.org/package/2006/relationships";
    let parts = [
        (
            "_rels/.rels",
            format!(
                "<Relationships xmlns=\"{pkg}\"><Relationship Id=\"r1\" Type=\"{rel}/officeDocument\" Target=\"xl/workbook.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/_rels/workbook.xml.rels",
            format!(
                "<Relationships xmlns=\"{pkg}\"><Relationship Id=\"r1\" Type=\"{rel}/worksheet\" Target=\"worksheets/sheet1.xml\"/><Relationship Id=\"r2\" Type=\"{rel}/styles\" Target=\"styles.xml\"/></Relationships>"
            ),
        ),
        (
            "xl/workbook.xml",
            format!(
                "<workbook {main} xmlns:r=\"{rel}\"><workbookPr date1904=\"{}\"/><sheets><sheet name=\"명단\" sheetId=\"1\" r:id=\"r1\"/></sheets></workbook>",
                u8::from(date1904)
            ),
        ),
        (
            "xl/styles.xml",
            format!(
                "<styleSheet {main}><numFmts count=\"{}\">{codes}</numFmts><cellXfs count=\"{}\">{xfs}</cellXfs></styleSheet>",
                formats.len() - 1,
                formats.len()
            ),
        ),
        (
            "xl/worksheets/sheet1.xml",
            format!("<worksheet {main}><sheetData>{data}</sheetData><mergeCells>{merged}</mergeCells></worksheet>"),
        ),
    ];
    let mut z = zipkit::write::Writer::new();
    for (name, xml) in parts {
        z.add_file(name.as_bytes(), xml.as_bytes(), &zipkit::write::FileOptions::default()).unwrap();
    }
    z.finish(b"")
}

#[test]
fn the_saved_roster_shows_what_the_roster_showed() {
    let t = |s| (s, "");
    let head = ["번호", "이름", "연락처", "학번", "할인율", "생일", "회비"].map(t).to_vec();
    let person = |no, name, phone, id, off, born, due| {
        vec![
            (no, "General"),
            (name, ""),
            (phone, "000-0000-0000"),
            (id, "00000"),
            (off, "0%"),
            (born, "yyyy-mm-dd"),
            (due, "#,##0"),
        ]
    };
    let rows = [
        vec![t("2026년 3월 회비 납부 명단")],
        vec![t("담당: 총무")],
        vec![],
        head,
        person("1", "이하은", "1012345678", "7", "0.1", "42130", "30000"),
        person("2", "김민수", "1098765432", "12", "0", "42193", "45000"),
        vec![t("합계"), t(""), t(""), t(""), t(""), t(""), ("75000", "#,##0")],
    ];
    let ro = workbook(&rows, false);
    let mut seen = Vec::new();
    let run = go(&st(&[("하은맘", "", "30000")]), &ro, &decide(&[(2, &[5])]));
    let (saved, added) = report::roster_xlsx(&run).unwrap();
    assert_eq!(added, 1);
    let back = depositmatch::roster(&saved, &Options::default()).unwrap();
    let show = |r: &depositmatch::table::Roster, cols: usize| -> Vec<String> {
        let mut v: Vec<String> = r
            .grid
            .iter()
            .map(|row| row.iter().take(cols).map(|c| c.text.as_str()).collect::<Vec<_>>().join("|"))
            .map(|line| String::from(line.trim_end_matches('|')))
            .collect();
        v.push(format!("머리글 {:?}", r.header));
        v.extend(r.people.iter().map(|p| format!("{}행 {} {:?}", p.row, p.name, p.due)));
        v
    };
    let (was, is) = (show(&run.roster, 7), show(&back, 7));
    for i in 0..was.len().max(is.len()) {
        let line = |v: &[String]| v.get(i).cloned().unwrap_or_default();
        // 45,000 comes back as the number 45000
        seen.push((format!("line {}", i + 1), line(&is).replace(',', ""), line(&was).replace(',', "")));
    }
    let new: Vec<&str> = back.grid.iter().map(|r| r.get(7).map_or("", |c| c.text.as_str())).collect();
    seen.push(("the new column".into(), new.join("|"), "|||입금자명|하은맘||".into()));
    let numbers: Vec<Option<f64>> = back.grid.get(4).into_iter().flatten().map(|c| c.num).collect();
    seen.push((
        "numbers".into(),
        format!("{numbers:?}"),
        "[Some(1.0), None, None, None, None, None, Some(30000.0), None]".into(),
    ));
    all_as_said("the saved roster", seen);
}

#[test]
fn the_one_amount_left_and_a_name_nobody_has() {
    let ro = "이름,회비\n김민수,30000\n이영희,40000\n";
    let mut seen = Vec::new();
    for (who, memo, why) in [
        ("현금입금", "", "이름은 없지만 남은 돈(40,000원)이 입금액과 같은 사람이 한 명뿐이에요"),
        ("", "3월 회비", "이름은 없지만 남은 돈(40,000원)이 입금액과 같은 사람이 한 명뿐이에요"),
        ("홍길동", "", "명단에 없는 이름이지만 남은 돈(40,000원)이 입금액과 같은 사람이 한 명뿐이에요"),
        ("현금입금", "홍길동", "명단에 없는 이름이지만 남은 돈(40,000원)이 입금액과 같은 사람이 한 명뿐이에요"),
    ] {
        let run = go(&st(&[(who, memo, "40000")]), ro.as_bytes(), &Options::default());
        let want = format!("김민수 0/30000 안 냄, 이영희 0/40000 안 냄 | {who}?이영희>이영희");
        seen.push((format!("{who}/{memo}"), told(&run), want));
        seen.push((format!("{who}/{memo} why"), run.matched.outcomes[0].why.join(" / "), why.into()));
    }
    all_as_said("an amount without a known name", seen);
}

/// 서진 is one person's whole name and what another is called; 김이 is a name, or the beginning of
/// 김이수 that the bank left; 박진부 may be a name of its own.
#[test]
fn a_text_that_may_name_someone_else_too() {
    let mut cases: Vec<(String, &str, String)> = Vec::new();
    let ro = "이름,회비\n서진,30000\n김서진,20000\n이영희,30000\n";
    let nobody = "서진 0/30000 안 냄, 김서진 0/20000 안 냄, 이영희 0/30000 안 냄";
    for (who, memo, amount, pick) in [
        ("서진맘", "", "30000", ">서진"),
        ("서진 회비", "", "20000", ">김서진"),
        ("서진엄마", "", "50000", ""),
        ("3월 서진", "", "30000", ">서진"),
        ("타행이체", "서진맘", "20000", ">김서진"),
    ] {
        let want = format!("{nobody} | {who}?서진+김서진{pick}");
        cases.push((st(&[(who, memo, amount)]), ro, want));
    }
    // the name alone, or with its surname, is that person's
    let want = "서진 30000/30000 냄, 김서진 20000/20000 냄, 이영희 0/30000 안 냄 | 서진=서진, 김서진맘=김서진";
    cases.push((st(&[("서진", "", "30000"), ("김서진맘", "", "20000")]), ro, want.into()));
    // so with a depositor name; and what tells two of one name apart tells these apart
    let alias = "이름,보호자,회비\n이영희,민수,30000\n박민수,,30000\n";
    let want = "이영희 0/30000 안 냄, 박민수 0/30000 안 냄 | 민수 회비?이영희+박민수";
    cases.push((st(&[("민수 회비", "", "30000")]), alias, want.into()));
    let classes = "이름,반,회비\n서진,1반,30000\n김서진,2반,30000\n박진,3반,30000\n";
    let want = "서진 0/30000 안 냄, 김서진 30000/30000 냄, 박진 0/30000 안 냄 | 서진 2반=김서진";
    cases.push((st(&[("서진 2반", "", "30000")]), classes, want.into()));
    // a class in the roster does not make 박진부 박진's father
    let want = "서진 0/30000 안 냄, 김서진 0/30000 안 냄, 박진 0/30000 안 냄 | 박진부?박진>박진";
    cases.push((st(&[("박진부", "", "30000")]), classes, want.into()));
    // a second name in doubt beside a clear one: whom it is for is not settled
    let ro = "이름,회비\n이영희,30000\n김이,20000\n김이수,40000\n";
    let nobody = "이영희 0/30000 안 냄, 김이 0/20000 안 냄, 김이수 0/40000 안 냄";
    for (who, amount, pick) in [
        ("이영희 회비 김이", "50000", ">이영희+김이"),
        ("이영희 회비 김이", "70000", ">이영희+김이수"),
        ("이영희 회비 김이", "30000", ">이영희"),
        ("이영희 3월 김이준", "60000", ""),
    ] {
        let two = if who.ends_with('준') { "이영희+김이" } else { "이영희+김이+김이수" };
        cases.push((st(&[(who, "", amount)]), ro, format!("{nobody} | {who}?{two}{pick}")));
    }
    // out of names that overlap, the ones that leave nothing over
    let ro = "이름,회비\n이서,10000\n민이하,20000\n이서민,40000\n김민,30000\n김민이,50000\n";
    let paid = |who: &str, a: i64, b: i64, c: i64| {
        let one = |n: &str, got: i64, due: i64| format!("{n} {got}/{due} {}", if got > 0 { "냄" } else { "안 냄" });
        let all = [one("이서", a, 10000), one("민이하", b, 20000), one("이서민", 0, 40000), one("김민", c, 30000)];
        format!("{}, 김민이 0/50000 안 냄 | {who}", all.join(", "))
    };
    cases.push((st(&[("이서민이하", "", "30000")]), ro, paid("이서민이하=이서+민이하", 10000, 20000, 0)));
    cases.push((st(&[("이서민이하", "", "20000")]), ro, paid("이서민이하?이서+민이하>민이하", 0, 0, 0)));
    cases.push((st(&[("김민이체", "", "30000")]), ro, paid("김민이체=김민", 0, 0, 30000)));
    let cases: Vec<(String, &str, &str)> = cases.iter().map(|(s, r, w)| (s.clone(), *r, w.as_str())).collect();
    months("texts that may name someone else too", &cases);
    // 서진맘 is taught to 김서진, whom it does not name plainly, and is theirs from then on
    let ro = "이름,회비\n서진,30000\n김서진,30000\n";
    let run = go(&st(&[("서진맘", "", "30000")]), ro.as_bytes(), &decide(&[(2, &[3])]));
    let (saved, added) = report::roster_xlsx(&run).unwrap();
    let next = go(&st(&[("서진맘", "", "30000")]), &saved, &Options::default());
    assert_eq!((added, told(&next)), (1, "서진 0/30000 안 냄, 김서진 30000/30000 냄 | 서진맘=김서진".into()));
}

#[test]
fn dates_and_times_as_banks_write_them() {
    let mut seen = Vec::new();
    let mut is = |what: &str, s: &[u8], want: &str| {
        let r = depositmatch::statement(s, &Options::default());
        let got = r.map(|r| r.deposits.iter().map(|d| d.date.clone()).collect::<Vec<_>>().join(", "));
        seen.push((what.into(), got.unwrap_or_else(|e| e.message), want.into()));
    };
    for (date, want) in [
        ("2026-03-04 14:22:10", "2026-03-04 14:22:10"),
        ("2026-03-04 오후 2:22:10", "2026-03-04 14:22:10"),
        ("2026-03-04 2:22:10 PM", "2026-03-04 14:22:10"),
        ("2026-03-04 오전 9:05", "2026-03-04 09:05"),
        ("2026-03-04 오전 12:05", "2026-03-04 00:05"),
        ("2026-03-04 오후 12:05", "2026-03-04 12:05"),
        ("2026-03-04 오후 14:22", "2026-03-04 14:22"),
        ("26.03.04", "2026-03-04"),
        ("2026년 3월 4일 오후 2시 22분", "2026-03-04 14:22"),
        ("20260304 142210", "2026-03-04 14:22:10"),
        ("26-03-04 14:22", "2026-03-04 14:22"),
        ("03-04-26", "2026-03-04"),
        ("3/4/26", "2026-03-04"),
        ("03/04/2026 14:22", "2026-03-04 14:22"),
        ("12-31-25", "2025-12-31"),
    ] {
        is(date, format!("거래일시,내용,입금액\n{date},김민수,30000\n").as_bytes(), want);
    }
    for (time, want) in
        [("오후 2:22:10", "14:22:10"), ("2:22 pm", "14:22"), ("14:22", "14:22"), ("오전 12:00:30", "00:00:30")]
    {
        let s = format!("거래일자,거래시간,내용,입금액\n2026-03-04,{time},김민수,30000\n");
        is(time, s.as_bytes(), &format!("2026-03-04 {want}"));
    }
    // a day number without a date format, in the 1900 and in the 1904 calendar
    let day = |n| {
        [
            vec![("거래일시", ""), ("내용", ""), ("입금액", "")],
            vec![(n, "General"), ("김민수", ""), ("30000", "General")],
        ]
    };
    is("day 46085.5 from 1900", &workbook(&day("46085.5"), false), "2026-03-04 12:00:00");
    is("day 44623.5 from 1904", &workbook(&day("44623.5"), true), "2026-03-04 12:00:00");
    all_as_said("dates and times", seen);
}

#[test]
fn total_rows_are_not_people() {
    let mut seen = Vec::new();
    for total in [
        "합계",
        "합계 (1명)",
        "합계: 2명",
        "총 2명",
        "총계",
        "총합계",
        "소 계",
        "계 (2명)",
        "인원 2명",
        "Total",
        "TOTAL (2)",
        "누계",
        "평균",
        "총 인원",
        "회비 합계",
        "2명",
        "- 이하 여백 -",
    ] {
        let (_, people) = read_roster(&format!("이름\t회비\n김민수\t30000\n이영희\t30000\n{total}\t60000\n"));
        seen.push((total.into(), people, "김민수 30000, 이영희 30000".into()));
    }
    // names that begin or end like one
    let (_, people) = read_roster("이름\t회비\n계민수\t30000\n계원\t30000\n계명\t30000\n박인원\t30000\n");
    let want = "계민수 30000, 계원 30000, 계명 30000, 박인원 30000";
    seen.push(("계민수, 계원, 계명, 박인원".into(), people, want.into()));
    let paid = st(&[("계원", "", "30000")]) + "2026-03-31,계 1건,,30000,\n";
    let run = go(&paid, "이름,회비\n계원,30000\n".as_bytes(), &Options::default());
    seen.push(("계원 pays".into(), told(&run), "계원 30000/30000 냄 | 계원=계원".into()));
    all_as_said("total rows", seen);
}

/// Two downloads that overlap, one after the other in one sheet.
#[test]
fn the_same_row_twice_is_one_deposit() {
    let head = "거래일시,보낸분,입금액,출금액,잔액\n";
    let ro = "이름,회비\n김민수,30000\n";
    let row = "2026-03-02 10:00:00,김민수,15000,,115000\n";
    let mut seen = Vec::new();
    for (rows, want) in [
        (format!("{row}{row}"), "김민수 15000/30000 덜 냄 | 김민수=김민수"),
        // the balance moved on: paid twice in one second
        (
            format!("{row}2026-03-02 10:00:00,김민수,15000,,130000\n"),
            "김민수 30000/30000 냄 | 김민수=김민수, 김민수=김민수",
        ),
        // no balance, or no time of day: nothing says it is the same one
        (row.replace("115000", "").repeat(2), "김민수 30000/30000 냄 | 김민수=김민수, 김민수=김민수"),
        (row.replace(" 10:00:00", "").repeat(2), "김민수 30000/30000 냄 | 김민수=김민수, 김민수=김민수"),
    ] {
        let run = go(&format!("{head}{rows}"), ro.as_bytes(), &Options::default());
        seen.push((rows, told(&run), want.into()));
    }
    let run = go(&format!("{head}{row}{row}"), ro.as_bytes(), &Options::default());
    let said = report::findings(&run).into_iter().find(|f| f.0 == "depositmatch/repeated").map(|f| f.2);
    seen.push((
        "what is said".into(),
        said.unwrap_or_default(),
        "거래내역 3행: 2행과 똑같은 줄이라 한 번만 셌어요".into(),
    ));
    all_as_said("a row that is there twice", seen);
}

/// A table as a web page has it: `^` is a cell merged with the one above.
fn html(table: &str) -> String {
    let rows: Vec<Vec<&str>> = table.lines().map(|l| l.split('|').map(str::trim).collect()).collect();
    let mut s = String::from("<html><head><meta charset=\"utf-8\"></head><body><table>");
    for (r, row) in rows.iter().enumerate() {
        s += "<tr>";
        for (c, text) in row.iter().enumerate().filter(|x| *x.1 != "^") {
            let down = rows[r + 1..].iter().take_while(|x| x.get(c) == Some(&"^")).count();
            s += &format!("<td rowspan={}>{text}</td>", down + 1);
        }
        s += "</tr>";
    }
    s + "</table></body></html>"
}

#[test]
fn a_record_of_several_lines_is_one_deposit() {
    let ro = "이름,회비\n김철수,30000\n이영희,30000\n박민수,30000\n";
    let (paid, no) = ("30000/30000 냄", "0/30000 안 냄");
    let mut seen = Vec::new();
    let mut is = |head: &str, rows: &[&str], want: &str, count: &str| {
        let table = format!("{head}\n{}", rows.join("\n"));
        let run = go(&html(&table), ro.as_bytes(), &Options::default());
        seen.push((table, format!("{} | {}", told(&run), counted(&run)), format!("{want} | {count}, 볼 것 있음")));
    };
    let head = "거래일시|보낸분|출금액|입금액|잔액";
    let two = format!("김철수 {paid}, 이영희 {paid}, 박민수 {no}");
    let rows = [
        "2026.03.02 10:00:00|김철수|0|30,000|130,000",
        "^|3월 회비|^|^|^",
        "2026.03.03 10:00:00|이영희|0|30,000|160,000",
        "^|모바일뱅킹|^|^|^",
    ];
    is(head, &rows, &format!("{two} | 김철수=김철수, 이영희=이영희"), "입금 2, 출금 0, 건너뜀 0, 못 읽음 []");
    // the name on a later line
    let rows = [
        "2026.03.02 10:00:00|타행이체||30,000|130,000",
        "^|김철수|^|^|^",
        "2026.03.03 10:00:00|||30,000|160,000",
        "^|이영희|^|^|^",
        "^|3월분|^|^|^",
    ];
    is(head, &rows, &format!("{two} | 타행이체=김철수, 이영희=이영희"), "입금 2, 출금 0, 건너뜀 0, 못 읽음 []");
    // with nothing but the day merged
    let rows = [
        "2026.03.02|타행이체|0|30,000|130,000",
        "^|김철수|||",
        "2026.03.03|이영희|0|30,000|160,000",
        "^|김이지|0|0|160,000",
    ];
    is(head, &rows, &format!("{two} | 타행이체=김철수, 이영희=이영희"), "입금 2, 출금 0, 건너뜀 1, 못 읽음 []");
    // and a second name there
    let rows = [
        "2026.03.02 10:00:00|김철수||30,000|130,000",
        "^|이영희 회비|^|^|^",
        "2026.03.03 10:00:00|박민수||90,000|220,000",
        "^|김철수 이영희 회비|^|^|^",
    ];
    let all = format!("김철수 {paid}, 이영희 {paid}, 박민수 {paid}");
    let want = format!("{all} | 김철수?김철수+이영희, 박민수=김철수+이영희+박민수");
    is(head, &rows, &want, "입금 2, 출금 0, 건너뜀 0, 못 읽음 []");
    // money that went out, came back or cannot be read is told once
    let rows = [
        "2026.03.02 10:00:00|김철수||30,000|130,000",
        "^|3월 회비|^|^|^",
        "2026.03.03 10:00:00|가게|5,000|0|125,000",
        "^|간식|^|^|^",
        "2026.03.04 10:00:00|입금취소||-30,000|95,000",
        "^|김철수|^|^|^",
        "2026.03.05 10:00:00|이영희||3만원|125,000",
        "^|3월 회비|^|^|^",
    ];
    let none = format!("김철수 {no}, 이영희 {no}, 박민수 {no}");
    is(head, &rows, &format!("{none} | 김철수?김철수"), "입금 1, 출금 2, 건너뜀 0, 못 읽음 [8행]");
    let rows = ["2026.03.02 10:00:00|박민수||30,000|130,000", "^|3월 회비 환불|^|^|^"];
    is(head, &rows, &format!("{none} | 박민수?박민수"), "입금 1, 출금 0, 건너뜀 0, 못 읽음 []");
    // one day over several deposits is something else, and so is one amount over days of their own
    let want = format!("{two} | 김철수=김철수, 이영희=이영희");
    let rows = ["2026.03.02|김철수||30,000|130,000", "^|이영희||30,000|160,000"];
    is(head, &rows, &want, "입금 2, 출금 0, 건너뜀 0, 못 읽음 []");
    let rows = ["2026.03.02|김철수||30,000|", "2026.03.03|이영희||^|"];
    is(head, &rows, &want, "입금 2, 출금 0, 건너뜀 0, 못 읽음 []");
    // the time below the date, and a heading for each line
    let rows = [
        "2026.03.02|김철수||30,000|130,000",
        "10:00:00|3월 회비|^|^|^",
        "2026.03.03|이영희||30,000|160,000",
        "10:01:00|국민은행|^|^|^",
    ];
    is(head, &rows, &want, "입금 2, 출금 0, 건너뜀 0, 못 읽음 []");
    let rows = [
        "^|메모|^|^|^",
        "2026.03.02 10:00:00|김철수||30,000|130,000",
        "^|3월 회비|^|^|^",
        "2026.03.03 10:00:00|이영희||30,000|160,000",
        "^|회비|^|^|^",
    ];
    is(head, &rows, &format!("{two} | =김철수, =이영희"), "입금 2, 출금 0, 건너뜀 0, 못 읽음 []");
    // some programs leave the value in every cell of a merged range
    let (t, n) = (|s| (s, ""), |s| (s, "#,##0"));
    let rows = [
        ["거래일시", "보낸분", "입금액"].map(t).to_vec(),
        vec![t("2026-03-02 10:00:00"), t("김철수"), n("30000")],
        vec![t("2026-03-02 10:00:00"), t("3월 회비"), n("30000")],
        vec![t("2026-03-03 10:00:00"), t("이영희"), n("30000")],
    ];
    let book = merged_workbook(&rows, false, &["A2:A3", "C2:C3"]);
    let run = depositmatch::run(&book, ro.as_bytes(), &Options::default()).unwrap();
    seen.push((".xlsx with every cell filled".into(), told(&run), want));
    all_as_said("records of several lines", seen);
}

#[test]
fn a_name_over_several_rows_is_one_person() {
    let mut seen = Vec::new();
    // next month the saved roster must say the same
    let mut read = |what: &str, ro: &[u8], paid: &[(&str, &str, &str)], amount: Option<i64>, want: &str| {
        let o = Options { amount, ..Options::default() };
        let run = go(&st(paid), ro, &o);
        let (saved, _) = report::roster_xlsx(&run).unwrap();
        for (what, run) in [(what, &run), ("the saved roster", &go(&st(paid), &saved, &o))] {
            let dues: Vec<&str> = run.roster.people.iter().filter_map(|p| p.due_text.as_deref()).collect();
            seen.push((String::from(what), format!("{} [{}]", told(run), dues.join(" ")), String::from(want)));
        }
    };
    let mut is = |table: &str, paid: &[(&str, &str, &str)], amount, want: &str| {
        read(table, html(table).as_bytes(), paid, amount, want);
    };
    is(
        "이름|회비|보호자\n박서준|60,000|이순자\n^|^|김철호\n이영희|50,000|최미나",
        &[("이순자", "", "30000"), ("김철호", "", "30000"), ("최미나", "", "50000")],
        None,
        "박서준 60000/60000 냄, 이영희 50000/50000 냄 | 이순자=박서준, 김철호=박서준, 최미나=이영희 []",
    );
    is(
        "반|이름|과목|수강료\n1반|김하은|수학|50,000\n^|^|영어|60,000\n^|이영희|수학|50,000\n2반|박서준|영어|60,000\n^|^|국어|상담",
        &[("김하은", "", "110000"), ("이영희", "", "50000"), ("박서준", "", "60000")],
        None,
        "김하은 110000/110000 냄, 이영희 50000/50000 냄, 박서준 0/? 안 냄 | 김하은=김하은, 이영희=이영희, 박서준?박서준>박서준 [상담]",
    );
    is(
        "이름|보호자\n박서준|이순자\n^|김철호\n이영희|최미나",
        &[("김철호", "", "30000"), ("이영희", "", "30000")],
        Some(30_000),
        "박서준 30000/30000 냄, 이영희 30000/30000 냄 | 김철호=박서준, 이영희=이영희 []",
    );
    is(
        "이름|과목|회비\n박서준|피아노|\n^|미술|40,000\n이영희|미술|",
        &[("박서준", "", "40000"), ("이영희", "", "30000")],
        Some(30_000),
        "박서준 40000/40000 냄, 이영희 30000/30000 냄 | 박서준=박서준, 이영희=이영희 []",
    );
    // without a header the saved one gets its first row
    is(
        "김하은|50,000\n^|60,000\n이영희|50,000\n박서준|40,000\n최지우|40,000\n정다은|40,000",
        &[("김하은", "", "110000")],
        None,
        "김하은 110000/110000 냄, 이영희 0/50000 안 냄, 박서준 0/40000 안 냄, 최지우 0/40000 안 냄, 정다은 0/40000 안 냄 | 김하은=김하은 []",
    );
    // a program that leaves the name in every cell of the range, and one with somebody else's in it
    let (t, n) = (|s| (s, ""), |s| (s, "#,##0"));
    let mut rows = vec![
        vec![t("이름"), t("회비")],
        vec![t("김하은"), n("50000")],
        vec![t("김하은"), n("60000")],
        vec![t(""), n("40000")],
        vec![t("박서준"), n("40000")],
    ];
    let paid = [("김하은", "", "150000")];
    let want = "김하은 150000/150000 냄, 박서준 0/40000 안 냄 | 김하은=김하은 []";
    read(".xlsx with the name in two of three cells", &merged_workbook(&rows, false, &["A2:A4"]), &paid, None, want);
    rows[2][0] = t("이영희");
    let want = "김하은@2 0/50000 안 냄, 이영희 0/60000 안 냄, 김하은@4 0/40000 안 냄, 박서준 0/40000 안 냄 | 김하은?김하은@2+김하은@4 []";
    read(".xlsx with another name between", &merged_workbook(&rows, false, &["A2:A4"]), &paid, None, want);
    // one depositor over two people, and a name learned for the second
    let ro = html("이름|회비|입금자명\n박서준|30,000|이순자\n박서연|30,000|^\n이영희|50,000|");
    let run = go(&st(&[("이순자", "", "60000"), ("김미라", "", "30000")]), ro.as_bytes(), &decide(&[(3, &[3])]));
    let (saved, _) = report::roster_xlsx(&run).unwrap();
    let run = go(&st(&[("이순자", "", "60000"), ("김미라", "", "30000")]), &saved, &Options::default());
    let want =
        "박서준 30000/30000 냄, 박서연 60000/30000 더 냄, 이영희 0/50000 안 냄 | 이순자=박서준+박서연, 김미라=박서연";
    seen.push(("a name learned for the second of two".into(), told(&run), want.into()));
    all_as_said("a name over several rows", seen);
}
