//! The fairdraw gate: every operation the page calls, run natively.
//!
//! - vectors: drawproof SPEC.md's six examples, typed as the page sends them (byte order
//!   mark, CR LF, `03, 11 + 보너스 07`), made byte for byte through `announce` → `draw`, and
//!   verified against their published fingerprint.
//! - tamper: a changed roster line, seed digit, secret, public value, title or fingerprint,
//!   swapped or renamed result lines are all refused, each by the check that should catch
//!   it; a re-made consistent record passes alone and is refused against the published
//!   fingerprint; 20,000 random edits never yield a different draw that passes.
//! - files: rosters from openpyxl and ooxml .xlsx, CP949 CSV, UTF-16 text, pasted ranges;
//!   phone numbers cut to four digits; refusals in words.
//! - keep: the keep file round trip, tampered keep files refused.
//! - ops: 3,000 mutated inputs through every operation, always one JSON object, no panic.
//! - golden: apps/fairdraw/tests/golden.json (FAIRDRAW_BLESS=1 rewrites it), which the Node
//!   test replays through the WebAssembly engine in the committed page.
//! - perf: a 100,000-entry roster announced, drawn and verified.

use std::time::Instant;

use jsonguard::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn call(op: &str, input: &[u8], opts: &str) -> (Value, String, Vec<u8>) {
    let o = fairdraw::run(op, input, opts.as_bytes());
    let j = jsonguard::parse(o.meta.as_bytes()).unwrap_or_else(|e| panic!("{op}: meta is not JSON ({e:?}): {}", o.meta));
    (j, o.meta, o.data)
}

fn s(v: &Value, k: &str) -> String {
    fairdraw::jv::str_of(v, k)
}

fn err(v: &Value) -> Option<String> {
    fairdraw::jv::get(v, "error").and_then(fairdraw::jv::as_str)
}

fn ok_of(v: &Value) -> bool {
    fairdraw::jv::bool_of(v, "ok", false)
}

fn failed_checks(v: &Value) -> Vec<String> {
    fairdraw::jv::arr_of(v, "checks").iter().filter(|c| !ok_of(c)).map(|c| s(c, "id")).collect()
}

struct Case {
    name: String,
    plan: String,
    beacon_value: String,
    record: String,
}

fn cases() -> Vec<Case> {
    let text = std::fs::read(format!("{ROOT}/crates/fairdraw/tests/data/spec-cases.json")).unwrap();
    let v = jsonguard::parse(&text).unwrap();
    let Value::Array(a) = v else { panic!("spec-cases.json is not an array") };
    a.iter()
        .map(|c| Case {
            name: s(c, "name"),
            plan: json_text(fairdraw::jv::get(c, "plan").unwrap()),
            beacon_value: s(c, "beacon_value"),
            record: s(c, "record"),
        })
        .collect()
}

/// Write a jsonguard value back as JSON text.
fn json_text(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.raw.clone(),
        Value::String(u) => fairdraw::jv::string(&String::from_utf16(u).unwrap()),
        Value::Array(a) => format!("[{}]", a.iter().map(json_text).collect::<Vec<_>>().join(",")),
        Value::Object(m) => format!(
            "{{{}}}",
            m.iter()
                .map(|(k, v)| format!("{}:{}", fairdraw::jv::string(&String::from_utf16(k).unwrap()), json_text(v)))
                .collect::<Vec<_>>()
                .join(",")
        ),
    }
}

/// SPEC.md's `<!-- vector NAME -->` blocks.
fn spec_blocks() -> Vec<(String, String)> {
    let spec = std::fs::read_to_string(format!("{ROOT}/crates/drawproof/SPEC.md")).unwrap();
    let mut out = Vec::new();
    let mut lines = spec.lines();
    while let Some(l) = lines.next() {
        if let Some(name) = l.strip_prefix("<!-- vector ").and_then(|x| x.strip_suffix(" -->")) {
            assert_eq!(lines.next(), Some("```text"));
            let mut body = String::new();
            for l in lines.by_ref() {
                if l == "```" {
                    break;
                }
                body.push_str(l);
                body.push('\n');
            }
            out.push((name.to_string(), body));
        }
    }
    out
}

fn make(c: &Case) -> (String, String, String) {
    let (a, _, _) = call("announce", c.plan.as_bytes(), "{}");
    assert_eq!(err(&a), None, "{}: announce", c.name);
    let keep = s(&a, "keep");
    let input = format!("{{\"keep\":{},\"beacon_value\":{}}}", fairdraw::jv::string(&keep), fairdraw::jv::string(&c.beacon_value));
    let (d, _, data) = call("draw", input.as_bytes(), "{}");
    assert_eq!(err(&d), None, "{}: draw", c.name);
    let fp = s(fairdraw::jv::get(fairdraw::jv::get(&d, "draw").unwrap(), "announcement").unwrap(), "sha256");
    (keep, String::from_utf8(data).unwrap(), fp)
}

#[test]
fn vectors() {
    let blocks = spec_blocks();
    let cases = cases();
    let records: Vec<&(String, String)> = blocks.iter().filter(|(n, _)| n != "trace").collect();
    assert_eq!(records.len(), cases.len(), "every SPEC.md record has a typed case");
    for c in &cases {
        let (_, rec, fp) = make(c);
        let spec = &records.iter().find(|(n, _)| *n == c.name).unwrap_or_else(|| panic!("{} not in SPEC.md", c.name)).1;
        assert_eq!(&rec, spec, "{}: the record differs from SPEC.md", c.name);
        assert_eq!(rec, c.record, "{}: the record differs from the Python reference", c.name);
        for published in [fp.clone(), fp[..16].to_string(), format!("{} {} {} {}", &fp[0..4], &fp[4..8], &fp[8..12], &fp[12..16])] {
            let (v, _, _) = call("verify", rec.as_bytes(), &format!("{{\"published\":\"{published}\"}}"));
            assert!(ok_of(&v), "{}: verify with {published}: {:?}", c.name, failed_checks(&v));
        }
    }
    println!("vectors: {} SPEC.md examples made byte for byte through announce and draw, each verified against its fingerprint", cases.len());
}

/// Replace line `n` (0-based) of `text`.
fn with_line(text: &str, n: usize, f: impl Fn(&str) -> String) -> String {
    text.split_inclusive('\n')
        .enumerate()
        .map(|(i, l)| if i == n { format!("{}\n", f(l.trim_end_matches('\n'))) } else { l.to_string() })
        .collect()
}

fn line_index(text: &str, pred: impl Fn(&str) -> bool) -> usize {
    text.lines().position(pred).expect("line")
}

/// Change one character in the middle of a string to a different one of the same kind.
fn nudge(s: &str) -> String {
    let mut c: Vec<char> = s.chars().collect();
    let i = c.len() / 2;
    c[i] = match c[i] {
        '0'..='8' => ((c[i] as u8) + 1) as char,
        '9' => '0',
        'a'..='e' => ((c[i] as u8) + 1) as char,
        'f' => 'a',
        '가'..='힝' => char::from_u32(c[i] as u32 + 1).unwrap(),
        x => if x == 'x' { 'y' } else { 'x' },
    };
    c.into_iter().collect()
}

/// [`nudge`] the value of a `key: value` line.
fn nudge_value(l: &str) -> String {
    let (k, v) = l.split_once(": ").expect("key: value");
    format!("{k}: {}", nudge(v))
}

#[test]
fn tamper() {
    let mut refused = 0;
    for c in cases() {
        let (_, rec, fp) = make(&c);
        let opts = format!("{{\"published\":\"{fp}\"}}");
        let lines: Vec<&str> = rec.lines().collect();
        let roster_at = line_index(&rec, |l| l == "== roster ==") + 1;
        let result_at = line_index(&rec, |l| l == "== result ==") + 1;
        let entries: Vec<usize> = (result_at..lines.len()).filter(|&i| lines[i].contains('#')).collect();
        let field = |k: &str| line_index(&rec, |l| l.starts_with(&format!("{k}: ")));
        let mut tampered: Vec<(&str, String, &[&str])> = vec![
            ("roster line changed", with_line(&rec, roster_at, nudge), &["roster-hash"]),
            ("seed digit changed", with_line(&rec, field("seed"), nudge_value), &["seed"]),
            ("secret changed", with_line(&rec, field("secret"), nudge_value), &["commitment"]),
            ("title changed", with_line(&rec, field("title"), |l| format!("{l} 2")), &["announcement-hash"]),
            ("fingerprint changed", with_line(&rec, field("announcement-sha256"), nudge_value), &["announcement-hash"]),
            ("count changed", with_line(&rec, field("roster-count"), |l| l.replace(": ", ": 1")), &["format"]),
            (
                "result name changed",
                with_line(&rec, entries[0], |l| {
                    let (a, b) = l.rsplit_once(' ').unwrap();
                    format!("{a} {}", nudge(b))
                }),
                &["result"],
            ),
        ];
        // two result lines swapped (the order of winners), keeping the numbering
        let (i, j) = (entries[0], entries[1]);
        let swapped: String = rec
            .split_inclusive('\n')
            .enumerate()
            .map(|(k, l)| {
                let body = |n: usize| lines[n].split_once(' ').map_or(lines[n], |(_, b)| b);
                let num = |n: usize| lines[n].split_once(' ').map_or("", |(a, _)| a);
                if k == i && lines[i].contains(". #") {
                    format!("{} {}\n", num(i), body(j))
                } else if k == j && lines[j].contains(". #") {
                    format!("{} {}\n", num(j), body(i))
                } else if k == i {
                    format!("{}\n", lines[j])
                } else if k == j {
                    format!("{}\n", lines[i])
                } else {
                    l.to_string()
                }
            })
            .collect();
        tampered.push(("result order swapped", swapped, &["result"]));
        if rec.contains("beacon-value: ") {
            tampered.push(("public value changed", with_line(&rec, field("beacon-value"), nudge_value), &["seed"]));
        }
        // a roster line dropped, with the count lowered to match: the hash catches it
        let dropped: String = rec
            .split_inclusive('\n')
            .enumerate()
            .filter(|(k, _)| *k != roster_at)
            .map(|(k, l)| if k == field("roster-count") { format!("roster-count: {}\n", lines[k][14..].parse::<u32>().unwrap() - 1) } else { l.to_string() })
            .collect();
        tampered.push(("roster line dropped", dropped, &["announcement-hash", "roster-hash"]));
        for (what, t, expect) in &tampered {
            assert_ne!(t, &rec, "{}: {what}: no change", c.name);
            let (v, _, _) = call("verify", t.as_bytes(), &opts);
            assert!(!ok_of(&v), "{}: {what}: accepted", c.name);
            let failed = failed_checks(&v);
            assert!(expect.iter().any(|e| failed.iter().any(|f| f == e)), "{}: {what}: failed {failed:?}, want one of {expect:?}", c.name);
            refused += 1;
        }
        // a whole new consistent record (one name changed, everything recomputed): it passes
        // on its own, and only the published fingerprint tells it apart
        let mut plan = c.plan.clone();
        let first = rec.lines().nth(roster_at).unwrap();
        plan = plan.replacen(first, &nudge(first), 1);
        assert_ne!(plan, c.plan);
        let forged = Case { name: c.name.clone(), plan, beacon_value: c.beacon_value.clone(), record: String::new() };
        let (_, frec, ffp) = make(&forged);
        assert_ne!(ffp, fp);
        let (alone, _, _) = call("verify", frec.as_bytes(), "{}");
        assert!(ok_of(&alone), "{}: the re-made record is consistent", c.name);
        assert!(!fairdraw::jv::bool_of(&alone, "published_checked", true));
        let (v, _, _) = call("verify", frec.as_bytes(), &opts);
        assert!(!ok_of(&v));
        assert_eq!(failed_checks(&v), vec!["published"], "{}: re-made record", c.name);
        refused += 1;
    }
    println!("tamper: {refused} tampered records refused, each by the check that should catch it (roster line, seed digit, secret, public value, title, fingerprint, result names and order, a re-made record against the published fingerprint)");
}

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
}

#[test]
fn fuzz_records() {
    let n: usize = std::env::var("FAIRDRAW_FUZZ").ok().and_then(|x| x.parse().ok()).unwrap_or(20_000);
    let cases = cases();
    let made: Vec<(String, String)> = cases.iter().map(|c| { let (_, r, fp) = make(c); (r, fp) }).collect();
    let mut rng = Rng(0x00fa_1d0a_2026_1209);
    let (mut refused, mut same) = (0, 0);
    let pieces = ["\n", " ", "#", "1", "0", "a", "김", "\r\n", "\u{feff}", "== result ==\n", ". ", "\u{1100}"];
    for _ in 0..n {
        let (rec, fp) = &made[rng.below(made.len())];
        let mut b: Vec<u8> = rec.clone().into_bytes();
        for _ in 0..1 + rng.below(3) {
            match rng.below(5) {
                0 if !b.is_empty() => {
                    let i = rng.below(b.len());
                    b[i] ^= 1 << rng.below(8);
                }
                1 if !b.is_empty() => {
                    let i = rng.below(b.len());
                    b.remove(i);
                }
                2 => {
                    let i = rng.below(b.len() + 1);
                    let p = pieces[rng.below(pieces.len())].as_bytes();
                    b.splice(i..i, p.iter().copied());
                }
                _ => {
                    // swap two lines
                    let t = String::from_utf8_lossy(&b).into_owned();
                    let mut ls: Vec<&str> = t.split('\n').collect();
                    if ls.len() > 2 {
                        let (x, y) = (rng.below(ls.len()), rng.below(ls.len()));
                        ls.swap(x, y);
                    }
                    b = ls.join("\n").into_bytes();
                }
            }
        }
        let (v, _, _) = call("verify", &b, &format!("{{\"published\":\"{fp}\"}}"));
        if ok_of(&v) {
            // accepted only when it is the same draw (line ends, spaces, a byte order mark)
            let t = String::from_utf8(b.clone()).unwrap();
            let (r, _) = drawproof::repair(&fairdraw::extract_record(&t).0);
            let r = if drawproof::verify(&r).ok { r } else { drawproof::nfc(&r) };
            assert_eq!(&r, rec, "a changed record was accepted: {t:?}");
            same += 1;
        } else {
            refused += 1;
        }
    }
    println!("fuzz: {n} randomly edited records: {refused} refused, {same} accepted and each the same draw after tidying (line ends, spaces)");
}

fn read(bytes: &[u8], opts: &str) -> Value {
    let (v, _, _) = call("read", bytes, opts);
    v
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{ROOT}/apps/fairdraw/tests/fixtures/{name}")).unwrap()
}

const NAMES: [&str; 12] = ["김민수", "이서연", "박지훈", "최유진", "정하은", "강도윤", "조서윤", "윤지호", "장하준", "임수아", "한예준", "오지민"];

fn xlsx(rows: &[Vec<&str>]) -> Vec<u8> {
    let mut w = ooxml::WorkbookWriter::new();
    w.start_sheet("명단", ooxml::SheetOptions { header_rows: 1, text_columns: vec![], autofilter: false });
    for r in rows {
        let vals: Vec<ooxml::Value<'_>> = r
            .iter()
            .map(|c| if c.is_empty() { ooxml::Value::Empty } else if c.bytes().all(|b| b.is_ascii_digit()) { ooxml::Value::Number(c) } else { ooxml::Value::Text(c) })
            .collect();
        w.push_row(&vals);
    }
    let pkg = w.finish();
    let mut z = zipkit::write::Writer::new();
    let opt = zipkit::write::FileOptions { method: zipkit::write::Method::Deflate(6), ..Default::default() };
    for p in &pkg.parts {
        z.add_file(p.name.as_bytes(), &p.data, &opt).unwrap();
    }
    z.finish(b"")
}

#[test]
fn roster_files() {
    let names = NAMES.join("\n") + "\n";
    // openpyxl: a hidden first sheet, then 번호 이름 연락처 동 호
    let v = read(&fixture("roster-openpyxl.xlsx"), "{\"name\":\"신청자.xlsx\"}");
    assert_eq!(err(&v), None);
    assert_eq!((s(&v, "format"), fairdraw::jv::get(&v, "sheet").and_then(fairdraw::jv::as_u32)), ("xlsx".into(), Some(1)));
    assert_eq!(s(&v, "text"), names, "이름 column chosen by its heading");
    let v = read(&fixture("roster-openpyxl.xlsx"), "{\"columns\":[1,2]}");
    assert!(s(&v, "text").starts_with("김민수 1001\n이서연 1038\n"), "phone cut to 4 digits: {}", s(&v, "text"));
    assert!(fairdraw::jv::bool_of(&v, "phone_last4", false));
    let v = read(&fixture("roster-openpyxl.xlsx"), "{\"columns\":[1,2],\"phone\":\"full\"}");
    assert!(s(&v, "text").starts_with("김민수 010-0000-1001\n"));
    let v = read(&fixture("roster-openpyxl.xlsx"), "{\"columns\":[3,4]}");
    assert!(s(&v, "text").starts_with("101동 1203호\n101동 704호\n"), "{}", s(&v, "text"));
    // CP949 CSV, Excel's Korean save
    let v = read(&fixture("roster-cp949.csv"), "{\"name\":\"명단.csv\"}");
    assert_eq!((s(&v, "format"), s(&v, "encoding"), s(&v, "text")), ("csv".into(), "cp949".into(), names.clone()));
    // 동 and 호 columns become "101동 1203호"
    let v = read(&fixture("roster-dongho.csv"), "{\"name\":\"세대.csv\"}");
    assert!(s(&v, "text").starts_with("101동 1203호\n"), "{}", s(&v, "text"));
    // a pasted range from a spreadsheet (tabs), no headings: the name column, not the numbers
    let pasted: String = NAMES.iter().enumerate().map(|(i, n)| format!("{}\t{n}\t010-1234-{:04}\n", i + 1, i)).collect();
    let v = read(pasted.as_bytes(), "{}");
    assert_eq!((s(&v, "format"), s(&v, "text")), ("tsv".into(), names.clone()));
    // one per line with a heading line and blank lines, CR LF
    let v = read("이름\r\n김민수\r\n\r\n이서연\r\n".as_bytes(), "{}");
    assert_eq!(s(&v, "text"), "김민수\n이서연\n");
    assert!(fairdraw::jv::arr_of(&v, "notes").iter().any(|n| fairdraw::jv::as_str(n).unwrap().contains("제목")));
    // UTF-16 LE with BOM (Notepad's "Unicode")
    let mut u16 = vec![0xFF, 0xFE];
    for c in "김민수\r\n이서연\r\n".encode_utf16() {
        u16.extend_from_slice(&c.to_le_bytes());
    }
    let v = read(&u16, "{}");
    assert_eq!((s(&v, "encoding"), s(&v, "text")), ("utf-16le".into(), "김민수\n이서연\n".into()));
    // xlsx written by this workspace's writer: 성명 and 휴대폰, numbers as numbers
    let mut rows = vec![vec!["순번", "성명", "휴대폰"]];
    let phones: Vec<String> = (0..12).map(|i| format!("010-9{i:03}-{:04}", 1000 + i)).collect();
    let nums: Vec<String> = (1..=12).map(|i| i.to_string()).collect();
    for i in 0..12 {
        rows.push(vec![nums[i].as_str(), NAMES[i], phones[i].as_str()]);
    }
    let v = read(&xlsx(&rows), "{}");
    assert_eq!(err(&v), None);
    assert_eq!(s(&v, "text"), names);
    let list = fairdraw::jv::get(&v, "list").unwrap();
    assert_eq!(fairdraw::jv::get(list, "count").and_then(fairdraw::jv::as_u32), Some(12));
    // duplicates pointed out with their numbers
    let v = read("김민수\n이서연\n김민수\n".as_bytes(), "{}");
    let d = &fairdraw::jv::arr_of(fairdraw::jv::get(&v, "list").unwrap(), "duplicates")[0];
    assert_eq!(s(d, "entry"), "김민수");
    // refusals in words
    for (bytes, want) in [
        (&[0xD0u8, 0xCF, 0x11, 0xE0, 0, 0][..], "옛 엑셀"),
        (&b"\x89PNG\r\n\x1a\n...."[..], "명단 파일이 아니에요"),
        (&b"PK\x03\x04garbage"[..], "엑셀 파일을 열지 못했어요"),
    ] {
        let v = read(bytes, "{}");
        assert!(err(&v).is_some_and(|e| e.contains(want)), "{:?}", err(&v));
    }
    let v = read(b"   \n\n", "{}");
    assert!(fairdraw::jv::get(fairdraw::jv::get(&v, "list").unwrap(), "error").is_some(), "an empty roster is refused");
    println!("files: openpyxl and ooxml .xlsx (hidden sheet skipped), CP949 CSV, UTF-16 text, pasted ranges, 동·호 columns, phone numbers cut to 4 digits, refusals in words");
}

#[test]
fn keep_file() {
    for c in cases() {
        let (keep, rec, _) = make(&c);
        let (v, _, _) = call("load", keep.as_bytes(), "{}");
        assert_eq!(err(&v), None, "{}", c.name);
        assert_eq!(s(&v, "keep"), keep, "load gives the same keep file");
        // CR LF, a BOM and trailing spaces from a messenger are fine
        let messy = format!("\u{feff}{}", keep.replace('\n', "  \r\n"));
        let (v, _, _) = call("load", messy.as_bytes(), "{}");
        assert_eq!(err(&v), None, "{}: messy keep", c.name);
        let roster_at = line_index(&keep, |l| l == "== roster ==") + 1;
        let secret_at = line_index(&keep, |l| l == "== secret ==") + 1;
        let ann_at = line_index(&keep, |l| l.starts_with("title: "));
        for (what, t, want) in [
            ("roster", with_line(&keep, roster_at, nudge), "명단"),
            ("secret", with_line(&keep, secret_at, nudge), "비밀"),
            ("announcement", with_line(&keep, ann_at, |l| format!("{l}!")), "약속 번호"),
            ("record", rec.clone(), "검증 기록"),
            ("cut", keep[..keep.len() / 2].to_string(), ""),
        ] {
            let (v, _, _) = call("load", t.as_bytes(), "{}");
            let e = err(&v).unwrap_or_else(|| panic!("{}: tampered keep ({what}) loaded", c.name));
            assert!(e.contains(want), "{}: {what}: {e}", c.name);
        }
    }
    println!("keep: keep files round trip (also through CR LF, BOM, trailing spaces); a changed roster, secret or announcement, a record, a cut file refused");
}

#[test]
fn notices() {
    for c in cases() {
        let (a, _, _) = call("announce", c.plan.as_bytes(), "{}");
        let short = s(&a, "short");
        let notice = s(&a, "notice");
        assert!(notice.contains(&format!("약속 번호: {short}")));
        assert!(notice.contains(&s(fairdraw::jv::get(&a, "announcement").unwrap(), "text")), "the notice carries the announcement");
        let keep = s(&a, "keep");
        let input = format!("{{\"keep\":{},\"beacon_value\":{}}}", fairdraw::jv::string(&keep), fairdraw::jv::string(&c.beacon_value));
        let (d, _, rec) = call("draw", input.as_bytes(), "{}");
        let result_notice = s(&d, "notice");
        assert!(result_notice.ends_with(std::str::from_utf8(&rec).unwrap()), "the record closes the result notice");
        // the whole result notice pasted into the checker
        let (v, _, _) = call("verify", result_notice.as_bytes(), &format!("{{\"published\":\"{short}\"}}"));
        assert!(ok_of(&v) && fairdraw::jv::bool_of(&v, "extracted", false), "{}: {:?}", c.name, failed_checks(&v));
        let lines: Vec<String> = fairdraw::jv::arr_of(&d, "result_lines").iter().filter_map(fairdraw::jv::as_str).collect();
        for l in &lines {
            assert!(result_notice.contains(l.as_str()));
        }
    }
    // wrong inputs, in words
    let (v, _, _) = call("announce", br#"{"title":"","kind":{"name":"pick","count":1},"roster":"a\n","secret":"x"}"#, "{}");
    assert!(err(&v).unwrap().contains("추첨 이름"));
    let (v, _, _) = call("announce", br#"{"title":"t","kind":{"name":"pick","count":5},"roster":"a\nb\n","secret":"0123456789abcdef"}"#, "{}");
    assert!(err(&v).unwrap().contains("당첨 인원"), "{:?}", err(&v));
    let (v, _, _) = call("announce", br#"{"title":"t","kind":{"name":"assign"},"roster":"a\nb\n","secret":"0123456789abcdef"}"#, "{}");
    assert!(err(&v).unwrap().contains("자리 목록"));
    let (v, _, _) = call("announce", br#"{"title":"t","kind":{"name":"pick","count":1},"beacon_format":"numbers","roster":"a\nb\n","secret":"0123456789abcdef"}"#, "{}");
    assert!(err(&v).unwrap().contains("공개 값"));
    let (v, _, _) = call("beacon", "03, 11, 19, 27, 35, 42 + 보너스 07".as_bytes(), "{\"format\":\"numbers\"}");
    assert_eq!((s(&v, "canonical"), fairdraw::jv::get(&v, "numbers").and_then(fairdraw::jv::as_u32)), ("3 11 19 27 35 42 7".into(), Some(7)));
    let (v, _, _) = call("beacon", "없음".as_bytes(), "{\"format\":\"numbers\"}");
    assert!(err(&v).unwrap().contains("숫자가 없어요"));
    println!("notices: announcement notices carry the announcement and its number; whole result notices pasted into the checker verify; wrong plans refused in words");
}

#[test]
fn ops_fuzz() {
    let cases = cases();
    let mut rng = Rng(0x5eed_fa1d);
    let mut inputs: Vec<(&str, Vec<u8>)> = vec![
        ("read", fixture("roster-openpyxl.xlsx")),
        ("read", fixture("roster-cp949.csv")),
        ("read", "1\t김민수\t010-1234-5678\n2\t이서연\t010-2345-6789\n".as_bytes().to_vec()),
        ("list", "김민수\n이서연\n".as_bytes().to_vec()),
        ("beacon", b"3, 11, 19".to_vec()),
    ];
    for c in &cases {
        let (keep, rec, _) = make(c);
        inputs.push(("announce", c.plan.clone().into_bytes()));
        inputs.push(("load", keep.clone().into_bytes()));
        inputs.push(("draw", format!("{{\"keep\":{},\"beacon_value\":{}}}", fairdraw::jv::string(&keep), fairdraw::jv::string(&c.beacon_value)).into_bytes()));
        inputs.push(("verify", rec.into_bytes()));
    }
    let n = 3000;
    for k in 0..n {
        let (op, base) = &inputs[k % inputs.len()];
        let mut b = base.clone();
        for _ in 0..1 + rng.below(4) {
            if b.is_empty() {
                break;
            }
            let i = rng.below(b.len());
            match rng.below(3) {
                0 => b[i] = rng.next() as u8,
                1 => {
                    b.truncate(i);
                }
                _ => b.insert(i, [b'"', b'\\', b'{', b']', b'\n', 0xE0, b'0'][rng.below(7)]),
            }
        }
        let opts = ["{}", "{\"columns\":[9,0]}", "{\"published\":\"zz\"}", "{\"format\":\"text\"}", "{", "[1]"][rng.below(6)];
        let o = fairdraw::run(op, &b, opts.as_bytes());
        jsonguard::parse(o.meta.as_bytes()).unwrap_or_else(|e| panic!("{op}: meta not JSON ({e:?}): {}", o.meta));
    }
    let o = fairdraw::run("nope", b"", b"{}");
    assert!(o.meta.contains("모르는 작업"));
    println!("ops: {n} mutated inputs through every operation, each answered with one JSON object, no panic");
}

/// The cases the Node test replays through WebAssembly.
fn golden_cases() -> Vec<(String, Vec<u8>, String)> {
    let mut g: Vec<(String, Vec<u8>, String)> = vec![
        ("read".into(), fixture("roster-openpyxl.xlsx"), "{\"name\":\"신청자.xlsx\"}".into()),
        ("read".into(), fixture("roster-openpyxl.xlsx"), "{\"columns\":[1,2]}".into()),
        ("read".into(), fixture("roster-cp949.csv"), "{\"name\":\"명단.csv\"}".into()),
        ("read".into(), fixture("roster-dongho.csv"), "{\"name\":\"세대.csv\"}".into()),
        ("read".into(), "이름\r\n김민수 010-1234-5678\r\n이서연\r\n김민수\r\n".as_bytes().to_vec(), "{}".into()),
        ("list".into(), "\u{feff}김민수\r\n  이서연 \r\n\r\n".as_bytes().to_vec(), "{}".into()),
        ("beacon".into(), "03, 11, 19, 27, 35, 42 + 보너스 07".as_bytes().to_vec(), "{\"format\":\"numbers\"}".into()),
        ("beacon".into(), " 0000ABCdef ".as_bytes().to_vec(), "{\"format\":\"text\"}".into()),
        ("beacon".into(), b"none".to_vec(), "{\"format\":\"numbers\"}".into()),
        ("version".into(), Vec::new(), "{}".into()),
        ("announce".into(), b"{not json".to_vec(), "{}".into()),
    ];
    for c in cases() {
        let (keep, rec, fp) = make(&c);
        g.push(("announce".into(), c.plan.clone().into_bytes(), "{}".into()));
        g.push(("load".into(), keep.clone().into_bytes(), "{}".into()));
        g.push((
            "draw".into(),
            format!("{{\"keep\":{},\"beacon_value\":{}}}", fairdraw::jv::string(&keep), fairdraw::jv::string(&c.beacon_value)).into_bytes(),
            "{}".into(),
        ));
        g.push(("verify".into(), rec.clone().into_bytes(), format!("{{\"published\":\"{}\"}}", &fp[..16])));
        let seed_at = line_index(&rec, |l| l.starts_with("seed: "));
        g.push(("verify".into(), with_line(&rec, seed_at, nudge).into_bytes(), format!("{{\"published\":\"{fp}\"}}")));
        g.push(("verify".into(), rec.into_bytes(), "{\"published\":\"0000000000000000\"}".into()));
    }
    g
}

fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::new();
    for ch in data.chunks(3) {
        let n = (ch[0] as u32) << 16 | (*ch.get(1).unwrap_or(&0) as u32) << 8 | *ch.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            if k <= ch.len() {
                o.push(A[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                o.push('=');
            }
        }
    }
    o
}

#[test]
fn golden() {
    let mut out = String::from("[\n");
    let g = golden_cases();
    for (i, (op, input, opts)) in g.iter().enumerate() {
        let o = fairdraw::run(op, input, opts.as_bytes());
        out.push_str(&format!(
            " {{\"op\":{},\"input\":\"{}\",\"opts\":{},\"meta\":{},\"data\":\"{}\"}}{}\n",
            fairdraw::jv::string(op),
            b64(input),
            fairdraw::jv::string(opts),
            fairdraw::jv::string(&o.meta),
            b64(&o.data),
            if i + 1 < g.len() { "," } else { "" }
        ));
    }
    out.push_str("]\n");
    let path = format!("{ROOT}/apps/fairdraw/tests/golden.json");
    if std::env::var("FAIRDRAW_BLESS").is_ok() {
        std::fs::write(&path, &out).unwrap();
    } else {
        let have = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(have == out, "apps/fairdraw/tests/golden.json is stale: run FAIRDRAW_BLESS=1 cargo test -p fairdraw --test gate golden");
    }
    println!("golden: {} answers recorded for the WebAssembly replay", g.len());
}

#[test]
fn perf() {
    let m = 100_000;
    let roster: String = (0..m).map(|i| format!("{}동 {}호 참가자{i}\n", 100 + i % 50, 101 + i / 50)).collect();
    let plan = format!(
        "{{\"title\":\"큰 추첨\",\"kind\":{{\"name\":\"order\"}},\"beacon_format\":\"numbers\",\"beacon\":\"로또\",\"roster\":{},\"secret\":\"5f0c2a7e9b4d1386e2a0c7f4b9d3e518\"}}",
        fairdraw::jv::string(&roster)
    );
    let t = Instant::now();
    let (a, _, _) = call("announce", plan.as_bytes(), "{}");
    assert_eq!(err(&a), None);
    let keep = s(&a, "keep");
    let ta = t.elapsed();
    let input = format!("{{\"keep\":{},\"beacon_value\":\"1 2 3 4 5 6 7\"}}", fairdraw::jv::string(&keep));
    let t = Instant::now();
    let (_, _, rec) = call("draw", input.as_bytes(), "{}");
    let td = t.elapsed();
    let t = Instant::now();
    let (v, _, _) = call("verify", &rec, "{}");
    let tv = t.elapsed();
    assert!(ok_of(&v));
    assert!(ta.as_secs() < 10 && td.as_secs() < 10 && tv.as_secs() < 10);
    println!(
        "perf: {m}-entry roster, full order: announce {:.2} s, draw {:.2} s, verify {:.2} s (record {} bytes)",
        ta.as_secs_f64(),
        td.as_secs_f64(),
        tv.as_secs_f64(),
        rec.len()
    );
}
