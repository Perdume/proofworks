//! The `kanon` binary: exit codes, the JSON line, --apply with delete and
//! star, refused files. The written table is checked here on its own: every
//! class of its quasi values has at least k rows and l sensitive values.
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::process::{Command, Output, Stdio};

const BIN: &str = env!("CARGO_BIN_EXE_kanon");
const PEOPLE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/people300.csv");
const QI: &str = "나이:age,성별:keep,주소:region,진료일:date";

fn run(args: &[&str], stdin: Option<&[u8]>) -> Output {
    let mut c = Command::new(BIN);
    c.args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    let mut child = c.spawn().expect("spawn kanon");
    if let Some(b) = stdin {
        child.stdin.take().unwrap().write_all(b).unwrap();
    }
    child.wait_with_output().unwrap()
}

fn tmp(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("kanon-cli-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d.join(name)
}

fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}

/// Every class of the table's quasi columns has >= k rows and >= l distinct
/// values in each sensitive column; returns the number of classes.
fn classes_ok(csv: &str, qi: &[&str], sens: &[&str], k: usize, l: usize) -> usize {
    let recs = kanon::csv::read(csv).unwrap();
    let h = &recs[0];
    let at = |n: &str| {
        h.iter()
            .position(|x| x == n)
            .unwrap_or_else(|| panic!("no column {n} in {h:?}"))
    };
    let q: Vec<usize> = qi.iter().map(|n| at(n)).collect();
    let s: Vec<usize> = sens.iter().map(|n| at(n)).collect();
    let mut g: HashMap<Vec<&str>, (usize, Vec<HashSet<&str>>)> = HashMap::new();
    for r in &recs[1..] {
        let e = g
            .entry(q.iter().map(|&i| r[i].as_str()).collect())
            .or_insert_with(|| (0, vec![HashSet::new(); s.len()]));
        e.0 += 1;
        for (j, &i) in s.iter().enumerate() {
            e.1[j].insert(r[i].as_str());
        }
    }
    for (key, (n, sets)) in &g {
        assert!(*n >= k, "class {key:?} has {n} rows < k={k}");
        for set in sets {
            assert!(
                set.len() >= l,
                "class {key:?} has {} sensitive values < l={l}",
                set.len()
            );
        }
    }
    g.len()
}

#[test]
fn report_and_json() {
    let o = run(
        &[
            PEOPLE,
            "--qi",
            QI,
            "--sensitive",
            "진단",
            "--id",
            "번호",
            "--k",
            "5",
            "--l",
            "2",
        ],
        None,
    );
    assert_eq!(
        o.status.code(),
        Some(1),
        "raw data has people alone: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    let t = out(&o);
    assert!(
        t.contains("자료: 300명, 준식별자 4개 (나이, 성별, 주소, 진료일)"),
        "{t}"
    );
    assert!(t.contains("최소 통과 조합 (k=5, l=2"), "{t}");
    assert!(
        t.contains("'적정' 판단과 다른 자료와의 결합 위험은 기관 절차가 정해요"),
        "{t}"
    );

    let o = run(
        &[
            PEOPLE,
            "--qi",
            QI,
            "--sensitive",
            "진단",
            "--id",
            "번호",
            "--l",
            "2",
            "--json",
        ],
        None,
    );
    assert_eq!(o.status.code(), Some(1));
    let j = out(&o);
    assert_eq!(j.lines().count(), 1, "one JSON line");
    for want in [
        "{\"input\":",
        "\"ok\":false",
        "\"rule\":\"kanon/unique\",\"severity\":\"high\"",
        "\"rule\":\"kanon/below-k\"",
        "\"rows\":300",
        "\"quasi\":[{\"column\":\"나이\",\"kind\":\"age\",\"levels\":[",
        "\"sensitive\":[\"진단\"]",
        "\"search\":{\"k\":5,\"l\":2,\"suppress\":0.01,\"suppress_rows\":3,",
        "\"candidates\":[{\"rank\":1,\"node\":[",
    ] {
        assert!(j.contains(want), "missing {want} in {j}");
    }
    println!("cli: report and --json on 300 people (exit 1, one line, every field)");
}

#[test]
fn apply_delete_and_star() {
    let res = tmp("delete.csv");
    let r = res.to_str().unwrap();
    let o = run(
        &[
            PEOPLE,
            "--qi",
            QI,
            "--sensitive",
            "진단",
            "--id",
            "번호",
            "--l",
            "2",
            "--apply",
            "1",
            "-o",
            r,
            "--json",
        ],
        None,
    );
    let j = out(&o);
    assert_eq!(o.status.code(), Some(0), "{j}");
    assert!(
        j.contains("\"applied\":{\"rank\":1,")
            && j.contains("\"mode\":\"delete\"")
            && j.ends_with(",\"ok\":true}}\n"),
        "{j}"
    );
    let csv = std::fs::read_to_string(&res).unwrap();
    assert!(
        csv.starts_with("\u{feff}나이,성별,주소,진료일,진단\r\n"),
        "BOM, CRLF, identifier column dropped: {:?}",
        csv.lines().next()
    );
    let n = classes_ok(&csv, &["나이", "성별", "주소", "진료일"], &["진단"], 5, 2);
    let rows = csv.lines().count() - 1;
    assert!(rows >= 297, "at most 1% deleted: {rows}");

    // star: small classes keep their rows with * quasi values
    let res = tmp("star.csv");
    let r = res.to_str().unwrap();
    let o = run(
        &[
            PEOPLE, "--qi", QI, "--k", "5", "--apply", "1", "--star", "-o", r, "--json",
        ],
        None,
    );
    let j = out(&o);
    let csv = std::fs::read_to_string(&res).unwrap();
    assert_eq!(csv.lines().count(), 301, "star keeps every row");
    let starred = csv
        .lines()
        .filter(|l| l.split(',').skip(1).take(4).all(|v| v == "*"))
        .count();
    let ok = starred == 0 || starred >= 5;
    assert!(j.contains("\"mode\":\"star\""));
    assert_eq!(
        o.status.code(),
        Some(if ok { 0 } else { 1 }),
        "{starred} starred rows: {j}"
    );
    assert_eq!(j.contains("kanon/applied-below-k"), !ok);

    // the table on stdout when no -o and no --json; the report goes to stderr
    let o = run(&[PEOPLE, "--qi", QI, "--apply", "1"], None);
    assert_eq!(o.status.code(), Some(0));
    assert!(
        out(&o).starts_with("번호,나이,성별,주소,진료일,진단\r\n"),
        "no BOM on stdout"
    );
    assert!(String::from_utf8_lossy(&o.stderr).contains("1번 조합으로 바꿈"));
    println!(
        "cli: --apply delete ({n} classes, {rows} rows, all >= k=5, l=2), --star ({starred} starred), stdout"
    );
}

#[test]
fn stdin_unread_and_refused() {
    let csv = "나이,주소\n34,서울 종로구\n35,서울 종로구\n36,화성 어딘가\n";
    let o = run(
        &["--qi", "나이:age,주소:region", "--k", "2", "--json", "-"],
        Some(csv.as_bytes()),
    );
    let j = out(&o);
    assert!(j.starts_with("{\"input\":\"-\""), "{j}");
    assert!(
        j.contains("\"rule\":\"kanon/unread-values\",\"severity\":\"low\""),
        "{j}"
    );
    assert!(
        j.contains(
            "\"unknown\":[{\"column\":\"주소\",\"count\":1,\"examples\":[\"화성 어딘가\"]}]"
        ),
        "{j}"
    );

    // not UTF-8 (CP949 bytes): refused, exit 1, one JSON line
    let o = run(
        &["--qi", "a:keep", "--json"],
        Some(b"a\n\xbc\xad\xbf\xef\n"),
    );
    assert_eq!(o.status.code(), Some(1));
    let j = out(&o);
    assert!(
        j.contains("\"ok\":false,\"error\":\"UTF-8이 아니에요 (3바이트째)"),
        "{j}"
    );
    let o = run(&["--qi", "a:keep"], Some(b"a\n\xbc\xad\n"));
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("CSV UTF-8"));

    // an unclosed quote: refused
    let o = run(&["--qi", "a:keep", "--json"], Some(b"a\n\"x\n"));
    assert_eq!(o.status.code(), Some(1));
    assert!(out(&o).contains("2번째 줄에서 연 따옴표가 닫히지 않았어요"));
    println!("cli: stdin, unread values, non-UTF-8 and unclosed quote refused (exit 1)");
}

#[test]
fn usage_errors() {
    let cases: &[&[&str]] = &[
        &[PEOPLE, "--qi", "없는열:age"],
        &[PEOPLE, "--qi", QI, "--l", "2"],
        &[PEOPLE, "--qi", QI, "--apply", "1", "--json"],
        &[PEOPLE, "--qi", "나이:color"],
        &[PEOPLE, "--qi", QI, "--max", "진단=1"],
        &[PEOPLE, "--qi", QI, "--k", "0"],
        &[PEOPLE, "--qi", QI, "--suppress", "2"],
        &[PEOPLE, "--qi", QI, "--apply", "999"],
        &[PEOPLE],
        &["/no/such/file.csv", "--qi", QI],
    ];
    for args in cases {
        let o = run(args, None);
        assert_eq!(
            o.status.code(),
            Some(2),
            "{args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(o.stdout.is_empty(), "{args:?} wrote to stdout");
        assert!(!o.stderr.is_empty(), "{args:?} said nothing");
    }
    println!("cli: {} usage and I/O errors exit 2", cases.len());
}
