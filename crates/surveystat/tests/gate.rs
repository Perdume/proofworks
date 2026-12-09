//! surveystat gate: recorded pandas figures, checkbox options with commas,
//! given lists and typed 기타 answers, robustness, the command line tool.
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;
use surveystat::json::{self, Json};
use surveystat::*;

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn table(name: &str) -> Table {
    Table::from_csv(&std::fs::read_to_string(data(name)).unwrap()).unwrap()
}

/// A small deterministic generator (SplitMix64).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn chance(&mut self, p: f64) -> bool {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64 <= p
    }
}

fn num(v: &Json) -> f64 {
    match v {
        Json::Num(x) => *x,
        _ => panic!("not a number: {v:?}"),
    }
}

fn counts(v: &Json) -> BTreeMap<String, usize> {
    match v {
        Json::Obj(m) => m.iter().map(|(k, v)| (k.clone(), num(v) as usize)).collect(),
        _ => BTreeMap::new(),
    }
}

/// The four committed surveys (from research/surveystat/gen.py, seed 30)
/// against the figures pandas gave for them (tests/data/pandas.json,
/// written by research/surveystat/oracle.py --record).
#[test]
fn fixtures() {
    let want = json::parse(&std::fs::read_to_string(data("pandas.json")).unwrap()).unwrap();
    let Json::Obj(forms) = want else { panic!() };
    let (mut figures, mut cols) = (0, 0);
    for (file, wcols) in &forms {
        let t = table(file);
        let qs = questions(&t, &[]);
        let Json::Arr(wcols) = wcols else { panic!() };
        assert_eq!(qs.len(), wcols.len(), "{file}");
        for (q, w) in qs.iter().zip(wcols) {
            let at = format!("{file} column {}", q.column + 1);
            cols += 1;
            assert_eq!(q.kind.id(), w.get("kind").and_then(Json::as_str).unwrap(), "{at} kind");
            let f = frequency(&t, q, None);
            assert_eq!(f.answered, num(w.get("answered").unwrap()) as usize, "{at}");
            assert_eq!(f.missing, num(w.get("missing").unwrap()) as usize, "{at}");
            figures += 3;
            if let Some(c) = w.get("counts") {
                let mut ours: BTreeMap<String, usize> =
                    q.choices.iter().zip(&f.counts).filter(|(_, n)| **n > 0).map(|(l, n)| (l.clone(), *n)).collect();
                ours.extend(f.other.iter().cloned());
                assert_eq!(ours, counts(c), "{at} counts");
                figures += ours.len();
            }
            if let Some(c) = w.get("months") {
                let ours: BTreeMap<String, usize> =
                    q.choices.iter().zip(&f.counts).filter(|(_, n)| **n > 0).map(|(l, n)| (l.clone(), *n)).collect();
                assert_eq!(ours, counts(c), "{at} months");
                figures += ours.len();
            }
            if let Some(c) = w.get("chosen") {
                let want = counts(c);
                for (l, n) in q.choices.iter().zip(&f.counts) {
                    assert_eq!(Some(n), want.get(l), "{at} chose {l}");
                    figures += 1;
                }
                assert_eq!(f.mentions, num(w.get("mentions").unwrap()) as usize, "{at} mentions");
                let Some(Json::Arr(typed)) = w.get("typed") else { panic!() };
                let mut ours: Vec<String> =
                    f.other.iter().flat_map(|(t, n)| std::iter::repeat_n(t.clone(), *n)).collect();
                ours.sort();
                let want: Vec<String> = typed.iter().map(|x| x.as_str().unwrap().to_string()).collect();
                assert_eq!(ours, want, "{at} typed 기타");
                figures += 2;
            }
            if let Some(m) = w.get("mean") {
                let st = stats(&t, q, None).unwrap();
                assert!(
                    (st.mean - num(m)).abs() <= 1e-12 * num(m).abs().max(1.0),
                    "{at} mean {} vs {}",
                    st.mean,
                    num(m)
                );
                assert_eq!(round_half_up(st.mean, 2), w.get("mean_text").and_then(Json::as_str).unwrap(), "{at}");
                assert_eq!(st.median, num(w.get("median").unwrap()), "{at} median");
                match w.get("sd") {
                    Some(Json::Num(sd)) => assert!((st.sd.unwrap() - sd).abs() <= 1e-12 * sd.max(1.0), "{at} sd"),
                    _ => assert_eq!(st.sd, None),
                }
                figures += 4;
            }
            if let Some(n) = w.get("texts") {
                assert_eq!(texts(&t, q, false).len(), num(n) as usize, "{at} texts");
                figures += 1;
            }
        }
    }
    println!("fixtures: {} surveys, {cols} columns, {figures} figures equal pandas (recorded)", forms.len());
}

const CHK: &[&[&str]] = &[
    &["독서", "운동", "코딩", "음악", "기타(학원, 과외 등)"],
    &["급식", "방과후", "상담, 진로 지도", "동아리"],
    &["알림장", "문자", "앱(하이클래스, 클래스팅)", "가정통신문"],
    &["주중(월~금)", "주말(토, 일)", "방학 중"],
    &["글쓰기, 토론", "수학, 과학 탐구", "예체능", "진로 체험"],
    &["박물관", "체험학습(농장, 숲)", "도서관", "공연, 전시 관람"],
    &["안전(교통, 학교폭력)", "건강", "학습 지원", "돌봄(아침, 저녁)"],
];

/// Nine options with commas in seven questions, 40-300 respondents, with
/// and without typed 기타 answers: every answer split right with learned
/// options and with the pasted list; a plain split at commas is wrong often.
#[test]
fn comma_options() {
    let mut r = Rng(0x5eed);
    let (mut answers, mut naive_bad, mut learned_bad, mut given_bad, mut kinds_bad, mut qn) = (0, 0, 0, 0, 0, 0);
    for round in 0..60 {
        let opts = CHK[round % CHK.len()];
        let typed_on = round % 2 == 1;
        let n = 40 + r.below(261);
        let mut cells = Vec::new();
        let mut truth = Vec::new();
        let mut serial = 0;
        for _ in 0..n {
            if r.chance(0.05) {
                cells.push(String::new());
                truth.push((vec![], None));
                continue;
            }
            let mut pick: Vec<usize> = Vec::new();
            let k = 1 + r.below(3);
            while pick.len() < k.min(opts.len()) {
                let x = r.below(opts.len());
                if !pick.contains(&x) {
                    pick.push(x);
                }
            }
            pick.sort();
            let typed = (typed_on && r.chance(0.1)).then(|| {
                serial += 1;
                if serial % 3 == 0 {
                    format!("직접{serial}, 덧붙임{serial}")
                } else {
                    format!("직접 입력 {serial}")
                }
            });
            let mut parts: Vec<String> = pick.iter().map(|&i| opts[i].to_string()).collect();
            parts.extend(typed.clone());
            cells.push(parts.join(", "));
            truth.push((pick, typed));
        }
        let refs: Vec<&str> = cells.iter().map(String::as_str).collect();
        qn += 1;
        kinds_bad += usize::from(infer("관심 있는 것을 모두 고르세요", &refs).kind != Kind::Check);
        let (learned, _) = learn_choices(&refs);
        let given: Vec<String> = opts.iter().map(|s| s.to_string()).collect();
        for (cell, (pick, typed)) in cells.iter().zip(&truth) {
            if cell.is_empty() {
                continue;
            }
            answers += 1;
            let mut want: Vec<String> = pick.iter().map(|&i| opts[i].to_string()).collect();
            let want_typed: Vec<String> = typed.iter().cloned().collect();
            let mut plain: Vec<String> = cell.split(", ").map(str::to_string).collect();
            plain.retain(|p| !want_typed.iter().any(|t| t.contains(p.as_str())));
            naive_bad += usize::from(plain != want);
            for (list, bad) in [(&learned, &mut learned_bad), (&given, &mut given_bad)] {
                let (k, rest) = split_check(cell, list);
                let got: Vec<String> = k.iter().map(|&i| list[i].clone()).collect();
                *bad += usize::from(got != want || rest != want_typed);
            }
            want.clear();
        }
    }
    assert_eq!((learned_bad, given_bad, kinds_bad), (0, 0, 0));
    println!(
        "checkbox: {answers} answers in {qn} questions (9 options with commas, typed 기타 in half): split at commas {naive_bad} wrong ({:.1}%), learned options 0, pasted list 0; kind checkbox {qn}/{qn}",
        naive_bad as f64 * 100.0 / answers as f64
    );
    assert!(naive_bad * 5 > answers);
}

/// A pasted option list wins; answers outside it are counted apart as
/// typed 기타; a one-choice question with many typed answers keeps the
/// repeated values as options.
#[test]
fn given_lists_and_typed_answers() {
    let mut rows = Vec::new();
    for i in 0..60 {
        let check = match i % 10 {
            0 => "독서, 기타(학원, 과외 등)".to_string(),
            1 => "운동".to_string(),
            2 => format!("독서, 운동, 피아노{i}, 바이올린{i}"),
            3 => format!("나만의 취미 {i}"),
            4 => "코딩, 음악".to_string(),
            5 => "독서, 운동".to_string(),
            6 => "운동, 코딩".to_string(),
            7 => "음악".to_string(),
            8 => "독서, 음악".to_string(),
            _ => String::new(),
        };
        let single = match i % 5 {
            0 | 1 => "버스".to_string(),
            2 => "도보".to_string(),
            3 => "자전거".to_string(),
            _ => format!("킥보드 {i}"),
        };
        rows.push(vec![check, single, ["1학년", "2학년", "3학년"][i % 3].to_string()]);
    }
    let t = Table { header: vec!["관심사".into(), "통학 방법".into(), "학년".into()], rows };
    // learned
    let qs = questions(&t, &[]);
    assert_eq!(qs[0].kind, Kind::Check, "{}", qs[0].guess.reason);
    assert_eq!(qs[0].choices, ["독서", "운동", "코딩", "음악", "기타(학원, 과외 등)"]);
    assert_eq!(qs[1].kind, Kind::Single, "{}", qs[1].guess.reason);
    assert_eq!(qs[1].guess.confidence, Confidence::Medium);
    assert_eq!(qs[1].choices, ["도보", "버스", "자전거"]);
    let f = frequency(&t, &qs[1], None);
    assert_eq!((f.answered, f.counts.clone(), f.other_respondents), (60, vec![12, 24, 12], 12));
    // given list for the checkboxes: 기타(학원, 과외 등) is one option, the rest typed
    let list = ["독서", "운동", "코딩", "음악", "기타(학원, 과외 등)"].map(String::from).to_vec();
    let opts = vec![ColumnOptions { choices: Some(list.clone()), ..Default::default() }];
    let qs = questions(&t, &opts);
    assert!(qs[0].given);
    assert_eq!(qs[0].choices, list);
    let f = frequency(&t, &qs[0], None);
    assert_eq!(f.answered, 54);
    assert_eq!(f.counts, vec![24, 24, 12, 18, 6]);
    assert_eq!(f.other_respondents, 12);
    assert_eq!(f.mentions, 96);
    assert!(f.other.iter().any(|(t, n)| t == "피아노2, 바이올린2" && *n == 1));
    assert!(f.other.iter().any(|(t, _)| t == "나만의 취미 3"));
    assert_eq!(pct(f.counts[0], f.answered), "44.4");
    assert_eq!(pct(f.counts[0], f.mentions), "25.0");
    // cross: checkbox target by 학년, shares over who answered in the group
    let c = crosstab(&t, &qs[2], &qs[0]);
    assert_eq!(c.groups, ["1학년", "2학년", "3학년"]);
    assert_eq!(c.base.iter().sum::<usize>(), 54);
    assert_eq!(c.counts.iter().map(|r| r[0]).sum::<usize>(), 24);
    // a checkbox group puts a respondent in each chosen group
    let c = crosstab(&t, &qs[0], &qs[2]);
    assert_eq!(c.members[0].len(), 24);
    assert_eq!(c.members[1].len(), 24);
}

/// Forced kinds, scales and their direction, grids as one table, texts,
/// dates by month.
#[test]
fn settings_and_tables() {
    let t = table("form01.csv");
    let mut opts = vec![ColumnOptions::default(); t.header.len()];
    let lik = t.header.iter().position(|h| h.contains("만족한다")).unwrap();
    opts[lik].reverse = true;
    let qs = questions(&t, &opts);
    assert_eq!(qs[lik].scores.first().copied().flatten(), Some(1.0));
    let plain = questions(&t, &[]);
    let (a, b) = (stats(&t, &qs[lik], None).unwrap().mean, stats(&t, &plain[lik], None).unwrap().mean);
    assert!((a + b - 6.0).abs() < 1e-12, "reversed 5-point mean {a} + {b} = 6");
    // a forced kind
    opts[1].kind = Some(Kind::Text);
    let qs = questions(&t, &opts);
    assert!(qs[1].forced && qs[1].kind == Kind::Text);
    // settings from JSON and column references
    let mut o2 = vec![ColumnOptions::default(); t.header.len()];
    let v = json::parse(r#"{"q2": "text", "만족한다": {"scale": "매우 그렇다|그렇다|보통이다|그렇지 않다|전혀 그렇지 않다", "reverse": true}}"#).unwrap();
    apply_settings(&t.header, &mut o2, &v).unwrap();
    assert_eq!(o2[1].kind, Some(Kind::Text));
    assert!(o2[lik].reverse && o2[lik].scale.as_ref().unwrap().len() == 5);
    assert!(column_ref(&t.header, "q99").is_err());
    assert!(column_ref(&t.header, "고르세요").is_err(), "several titles hold it");
    assert!(apply_settings(&t.header, &mut o2, &json::parse(r#"{"2": "nope"}"#).unwrap()).is_err());
    // grids
    let t0 = table("form00.csv");
    let qs = questions(&t0, &[]);
    let g = grid_tables(&t0, &qs);
    assert_eq!(g.len(), 2);
    assert_eq!(g[0].rows, ["수업", "급식", "시설"]);
    assert_eq!(g[0].choices.len(), 5);
    for (k, &m) in g[0].members.iter().enumerate() {
        assert_eq!(g[0].freq[k], frequency(&t0, &qs[m], None));
    }
    // texts: no empty or 없음, longest first keeps every answer
    let tq = qs.iter().find(|q| q.kind == Kind::Text).unwrap();
    let a = texts(&t0, tq, false);
    let b = texts(&t0, tq, true);
    assert_eq!(a.len(), b.len());
    assert!(a.iter().all(|(_, s)| s != "없음" && !s.is_empty()));
    assert!(b.windows(2).all(|w| w[0].1.chars().count() >= w[1].1.chars().count()));
    println!("settings: reversed scales, forced kinds, JSON settings, grid tables, texts ok");
}

/// Junk tables: no panic, and the JSON report parses.
#[test]
fn robustness() {
    let mut r = Rng(7);
    let pieces = [
        "",
        " ",
        ",",
        ", ",
        "(",
        ")",
        "[x]",
        "매우 그렇다",
        "1",
        "2.5",
        "-3",
        "2026. 3. 5",
        "오후 2:07",
        "a, b",
        "\"",
        "\n",
        "기타(",
        "없음",
        "😀",
        "9999999999999999999",
        "0.000001",
        "1e5",
        "  , ,",
        "[",
        "]",
    ];
    let mut n = 0;
    for _ in 0..3000 {
        let cols = 1 + r.below(5);
        let rows = r.below(40);
        let header: Vec<String> =
            (0..cols).map(|_| (0..r.below(3)).map(|_| pieces[r.below(pieces.len())]).collect()).collect();
        let body: Vec<Vec<String>> = (0..rows)
            .map(|_| {
                (0..r.below(cols + 2))
                    .map(|_| (0..r.below(4)).map(|_| pieces[r.below(pieces.len())]).collect())
                    .collect()
            })
            .collect();
        let t = Table { header, rows: body };
        let mut opts = vec![ColumnOptions::default(); cols];
        if r.chance(0.3) {
            let c = r.below(cols);
            opts[c].kind = Some(Kind::ALL[r.below(9)]);
            if r.chance(0.5) {
                opts[c].choices = Some(vec![pieces[r.below(pieces.len())].to_string(), "a, b".into()]);
            }
        }
        let qs = questions(&t, &opts);
        for q in &qs {
            let f = frequency(&t, q, None);
            assert_eq!(f.answered + f.missing, t.rows.len());
            let _ = stats(&t, q, None);
            let _ = texts(&t, q, true);
        }
        let by = (cols > 1).then(|| r.below(cols));
        let j = report_json_fields(&t, &qs, by, r.chance(0.5));
        json::parse(&format!("{{{j}}}")).unwrap_or_else(|e| panic!("{e}: {j}"));
        let _ = report_text(&t, &qs, by, false);
        let _ = findings(&t, &qs);
        n += 1;
    }
    for s in ["", "\"", "a,\"b", "\u{feff}", "\r\n\r\n", "a\rb\rc"] {
        let _ = Table::from_csv(s);
    }
    println!("robustness: {n} junk tables, no panic, every JSON report parses");
}

fn cli(args: &[&str], stdin: Option<&[u8]>) -> (i32, String, String) {
    use std::io::Write;
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_surveystat"));
    cmd.args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    let mut si = child.stdin.take().unwrap();
    si.write_all(stdin.unwrap_or(b"")).unwrap();
    drop(si);
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into(),
        String::from_utf8_lossy(&o.stderr).into(),
    )
}

#[test]
fn command_line() {
    let f0 = data("form00.csv");
    let f0 = f0.to_str().unwrap();
    let (rc, out, _) = cli(&["--json", "--by", "2", f0], None);
    assert_eq!(rc, 0);
    let v = json::parse(out.trim_end()).unwrap();
    assert_eq!(v.get("ok"), Some(&Json::Bool(true)));
    assert_eq!(v.get("input").and_then(Json::as_str), Some(f0));
    assert!(matches!(v.get("cross"), Some(Json::Obj(_))));
    // options and kinds from the command line
    let (rc, out, _) = cli(
        &["--json", "--options", "4=알림장|문자|앱(하이클래스, 클래스팅)|가정통신문", "--kind", "2=text", f0],
        None,
    );
    assert_eq!(rc, 0);
    let v = json::parse(out.trim_end()).unwrap();
    let Some(Json::Arr(qs)) = v.get("questions") else { panic!() };
    assert_eq!(qs[3].get("given"), Some(&Json::Bool(true)));
    assert_eq!(qs[1].get("kind").and_then(Json::as_str), Some("text"));
    // standard input, text output
    let csv = std::fs::read(data("form06.csv")).unwrap();
    let (rc, out, _) = cli(&[], Some(&csv));
    assert_eq!(rc, 0);
    assert!(out.starts_with("응답 48명"), "{out}");
    // not UTF-8, unclosed quote, empty: exit 1, one JSON line each
    let (rc, out, _) = cli(&["--json", "-"], Some(b"\xff\xfe,a\n"));
    assert_eq!(rc, 1);
    let v = json::parse(out.trim_end()).unwrap();
    assert_eq!(v.get("ok"), Some(&Json::Bool(false)));
    assert!(v.get("error").is_some());
    let (rc, _, err) = cli(&["-"], Some(b"a,\"b\n1,2\n"));
    assert_eq!(rc, 1);
    assert!(err.contains("never closed"), "{err}");
    let (rc, _, _) = cli(&["--json", "-"], Some(b""));
    assert_eq!(rc, 1);
    // a setting that names no column: exit 1 for that input
    let (rc, _, err) = cli(&["--by", "없는 열", f0], None);
    assert_eq!((rc, err.contains("no column")), (1, true));
    // usage errors: exit 2
    assert_eq!(cli(&["--no-such-option", f0], None).0, 2);
    assert_eq!(cli(&["--kind", "2=nope", f0], None).0, 2);
    assert_eq!(cli(&["--options", f0], None).0, 2);
    assert_eq!(cli(&["/no/such/file.csv"], None).0, 2);
    let (rc, out, _) = cli(&["--help"], None);
    assert!(rc == 0 && out.contains("사용법:") && out.contains("종료 코드:"));
    println!("cli: JSON lines, options, kinds, standard input, exit codes 0/1/2");
}

/// Hand-made files in the export shapes (not real exports: see README):
/// Google's CSV download (`2026/03/05 2:07:33 오후 GMT+9`, quoted cells,
/// CRLF) and a Naver Form sheet saved as CSV (`응답일시`, `2026.03.05 14:07`).
#[test]
fn export_shapes() {
    let t = table("google-shape.csv");
    let qs = questions(&t, &[]);
    let kinds: Vec<Kind> = qs.iter().map(|q| q.kind).collect();
    use Kind::*;
    assert_eq!(kinds, [Timestamp, Single, Check, Likert, Grid, Grid, Scale, Text]);
    assert_eq!(qs[2].choices, ["알림장", "문자", "앱(하이클래스, 클래스팅)", "가정통신문", "학교 홈페이지 공지"]);
    assert_eq!(frequency(&t, &qs[0], None).counts, [9]);
    let txt = texts(&t, &qs[7], false);
    assert_eq!(txt.len(), 5, "{txt:?}");
    let t = table("naver-shape.csv");
    let qs = questions(&t, &[]);
    let kinds: Vec<Kind> = qs.iter().map(|q| q.kind).collect();
    assert_eq!(kinds, [Timestamp, Text, Single, Number, Check, Likert, Text]);
    assert_eq!(qs[4].choices, ["지인 추천", "홍보물", "기타(SNS, 블로그)"]);
    let f = frequency(&t, &qs[4], None);
    assert_eq!((f.counts.clone(), f.mentions), (vec![4, 3, 3], 10));
    let st = stats(&t, &qs[3], None).unwrap();
    assert_eq!((round_half_up(st.mean, 2).as_str(), st.median), ("39.83", 39.5));
    println!("export shapes: Google CSV download shape, Naver Form sheet shape: kinds and options right");
}

/// The surveyreport stand-in's own checks (its `kinds` test), so the app's
/// switch to this crate changes nothing it relies on.
#[test]
fn stub_contract() {
    let lik = ["매우 그렇다", "그렇다", "보통이다", "", "그렇다"];
    assert_eq!(infer("만족한다", &lik).kind, Kind::Likert);
    assert_eq!(infer("영역별 만족도 [수업]", &lik).kind, Kind::Grid);
    assert_eq!(infer("추천 의향(1~5)", &["1", "5", "3"]).kind, Kind::Scale);
    assert_eq!(infer("독서 시간", &["1", "15", "3"]).kind, Kind::Number);
    assert_eq!(infer("타임스탬프", &["2026. 3. 5 오후 2:07:33"]).kind, Kind::Timestamp);
    let single: Vec<&str> = ["1학년", "2학년", "3학년"].iter().cycle().take(30).copied().collect();
    assert_eq!(infer("학년", &single).kind, Kind::Single);
    assert_eq!(infer("하고 싶은 말", &["좋아요", "급식이 맛있어요", "시설이 낡았어요"]).kind, Kind::Text);
    assert_eq!(Kind::from_id("check"), Some(Kind::Check));
    assert!(Kind::ALL.iter().all(|k| Kind::from_id(k.id()) == Some(*k) && !k.label().is_empty()));
    assert_eq!(score_text(4.0), "4");
    assert_eq!(number("3.5"), Some(3.5));
    assert_eq!(number("1,000"), None);
    assert_eq!(grid_parts("만족도 [수업]"), Some(("만족도".into(), "수업".into())));
    assert_eq!(scale_of(["매우 만족", "보통"]), Some(3));
}
