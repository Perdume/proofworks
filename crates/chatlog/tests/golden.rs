//! The synthetic exports in apps/chatlog/tests/fixtures against their expected
//! tables, the evidence documents (original hash, line numbers, doubt notes,
//! masking, no outside resources), and the results recorded in
//! apps/chatlog/tests/golden.json (the Node test runs the page's WebAssembly
//! engine against the same file).
//!
//! `UPDATE_GOLDEN=1 cargo test -p chatlog --test golden` rewrites golden.json.
use chatlog::json::{self, Json};
use chatlog::{
    ExportOptions, Filter, Kind, Loaded, MaskOptions, Masker, evidence_html, evidence_xlsx, load, parse_date, run, select, sha256,
    table_tsv, words,
};
use std::fmt::Write as _;
use std::path::PathBuf;

fn app() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/chatlog/tests")
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(app().join("fixtures").join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

/// (input, expected table, format, encoding)
const FILES: &[(&str, &str, &str, &str)] = &[
    ("pc-ko.txt", "pc-ko.expected.tsv", "pc-ko", "utf-8-bom"),
    ("android-ko.txt", "android-ko.expected.tsv", "android-ko", "utf-8"),
    ("ios-ko.txt", "ios-ko.expected.tsv", "ios-ko", "utf-8"),
    ("pc-ko-cp949.txt", "pc-ko-cp949.expected.tsv", "pc-ko", "cp949"),
    ("android-ko.zip", "android-ko.zip.expected.tsv", "android-ko", "utf-8"),
    ("pc-en.txt", "pc-en.expected.tsv", "pc-en", "utf-8"),
    ("pc.csv", "pc.csv.expected.tsv", "csv", "utf-8-bom"),
];

const NOW: &str = "2026-12-09 22:00:00 (UTC+09:00)";

/// (case name, file, options) recorded in golden.json.
const CASES: &[(&str, &str, &str)] = &[
    ("pc-ko", "pc-ko.txt", "{}"),
    ("pc-ko-person-day-context", "pc-ko.txt", r#"{"people":["김민수"],"from":"2024-03-02","to":"2024-03-02","context":1}"#),
    ("pc-ko-words", "pc-ko.txt", r#"{"q":"회비 \"입금 부탁\""}"#),
    ("pc-ko-doubt", "pc-ko.txt", r#"{"doubt":true}"#),
    ("pc-ko-masked", "pc-ko.txt", r#"{"mask":{"people":["김민수","정하늘"],"pii":true}}"#),
    ("android-ko", "android-ko.txt", "{}"),
    ("android-ko-media", "android-ko.txt", r#"{"kinds":["photo","video","voice"]}"#),
    ("ios-ko-masked", "ios-ko.txt", r#"{"mask":{"people":["송민호 아빠"],"pii":true}}"#),
    ("pc-ko-cp949", "pc-ko-cp949.txt", "{}"),
    ("android-ko-zip", "android-ko.zip", "{}"),
    ("pc-en", "pc-en.txt", "{}"),
    ("pc-en-masked", "pc-en.txt", r#"{"mask":{"people":["Jun","Mina Park"],"pii":true}}"#),
    ("csv", "pc.csv", "{}"),
    ("csv-masked", "pc.csv", r#"{"mask":{"people":["서준 (총무)"]},"q":"당번"}"#),
    ("not-chat", "not-chat.txt", "{}"),
];

fn with_now(opts: &str, file: &str) -> String {
    let mut o = String::from(opts.strip_suffix('}').expect("options are an object"));
    if o.len() > 1 {
        o.push(',');
    }
    let _ = write!(o, "\"now\":\"{NOW}\",\"name\":\"{file}\"}}");
    o
}

fn loaded(file: &str) -> Loaded {
    load(&fixture(file), file).unwrap_or_else(|p| panic!("{file}: {p:?}"))
}

fn export(mask: MaskOptions) -> ExportOptions {
    ExportOptions { filter: Filter::default(), mask, now: NOW.into() }
}

/// Every text cell of every sheet of an .xlsx, one per line, with the sheet
/// name first.
fn xlsx_text(xlsx: &[u8]) -> Vec<(String, Vec<Vec<String>>)> {
    let ar = zipkit::read::Archive::open(xlsx).expect("zip");
    let mut parts = Vec::new();
    for e in &ar.entries {
        let name = String::from_utf8_lossy(&e.name).to_string();
        parts.push((name, ar.extract(xlsx, e, 1 << 30).expect("extract")));
    }
    let refs: Vec<(&str, &[u8])> = parts.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
    let sheets = ooxml::reader::read(&refs).expect("xlsx reads back");
    sheets
        .into_iter()
        .map(|s| {
            let rows = s
                .rows
                .into_iter()
                .map(|r| {
                    r.into_iter()
                        .map(|c| match c {
                            ooxml::reader::Cell::Text(t) | ooxml::reader::Cell::Number(t) => t,
                            _ => String::new(),
                        })
                        .collect()
                })
                .collect();
            (s.name, rows)
        })
        .collect()
}

fn all_text(sheets: &[(String, Vec<Vec<String>>)]) -> String {
    let mut s = String::new();
    for (n, rows) in sheets {
        s.push_str(n);
        s.push('\n');
        for r in rows {
            s.push_str(&r.join("\t"));
            s.push('\n');
        }
    }
    s
}

#[test]
fn tables_match_expected() {
    for (file, want, format, enc) in FILES {
        let l = loaded(file);
        assert_eq!((l.chat.format.id(), l.encoding()), (*format, *enc), "{file}");
        let got = table_tsv(&l, &select(&l, &Filter::default()), &Masker::new(&MaskOptions::default(), &[]));
        let want = String::from_utf8(fixture(want)).unwrap();
        assert_eq!(got, want, "{file}");
    }
}

#[test]
fn files_that_are_not_chats() {
    assert_eq!(load(&fixture("not-chat.txt"), "").unwrap_err().code, "not_chat");
    assert_eq!(load(b"", "").unwrap_err().code, "empty");
    assert_eq!(load(b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0", "").unwrap_err().code, "zip");
    let r = run("query", b"", b"{}");
    assert!(r.meta.contains("\"error\":\"no_file\""), "{}", r.meta);
    let r = run("nope", b"x", b"{}");
    assert!(r.meta.contains("\"error\":\"input\""), "{}", r.meta);
    let r = run("load", &fixture("pc-ko.txt"), b"{\"from\":");
    assert!(r.meta.contains("\"error\":\"input\""), "{}", r.meta);
}

#[test]
fn evidence_carries_the_original_hash() {
    for (file, ..) in FILES {
        let bytes = fixture(file);
        let hex = sha256::hex(&sha256::digest(&bytes));
        let l = loaded(file);
        let sel = select(&l, &Filter::default());
        let html = String::from_utf8(evidence_html(&l, &sel, &export(MaskOptions::default()))).unwrap();
        assert!(html.contains(&hex), "{file}: html lacks {hex}");
        assert!(html.contains(NOW), "{file}: html lacks the time it was made");
        let sheets = xlsx_text(&evidence_xlsx(&l, &sel, &export(MaskOptions::default())));
        let names: Vec<&str> = sheets.iter().map(|s| s.0.as_str()).collect();
        assert_eq!(names, ["대화", "정보", "사람별", "날짜별"], "{file}");
        let info = all_text(&sheets[1..2]);
        assert!(info.contains(&hex) && info.contains(NOW), "{file}: 정보 sheet lacks hash or time");
        // every message, with its original line numbers
        let rows = &sheets[0].1;
        assert_eq!(rows.len() - 1, l.chat.messages.len(), "{file}");
        for (r, m) in rows[1..].iter().zip(&l.chat.messages) {
            assert_eq!((r[0].as_str(), r[1].as_str()), (m.line_no.to_string().as_str(), m.last_line.to_string().as_str()));
        }
        if let Some((_, _, inner)) = &l.inner {
            assert!(html.contains(&sha256::hex(inner)), "{file}: html lacks the inner file hash");
        }
    }
}

#[test]
fn doubtful_messages_are_flagged_with_the_line_to_check() {
    let l = loaded("pc-ko.txt");
    let sel = select(&l, &Filter::default());
    let html = String::from_utf8(evidence_html(&l, &sel, &export(MaskOptions::default()))).unwrap();
    assert!(html.contains("원본 파일 22번째 줄을 확인하세요"));
    assert!(html.contains("<tr class=\"doubt\">"));
    assert!(html.contains("⚠ 표시한 1건은 메시지 안에 붙여 넣은 다른 대화일 수도 있어요"));
    assert!(html.contains("법적 효력이나 증거 능력은 판단하지 않아요"));
    assert!(html.contains("원본 파일도 함께 보관하세요"));
    let sheets = xlsx_text(&evidence_xlsx(&l, &sel, &export(MaskOptions::default())));
    let row = sheets[0].1.iter().find(|r| r[0] == "22").expect("line 22");
    assert!(row[7].contains("원본 파일 22번째 줄을 확인하세요"), "{row:?}");
    assert!(sheets[0].1.iter().filter(|r| r.len() > 7 && !r[7].is_empty()).count() == 2, "header + one doubtful row");
    // android: three reasons in plain words
    let l = loaded("android-ko.txt");
    let html = String::from_utf8(evidence_html(&l, &select(&l, &Filter::default()), &export(MaskOptions::default()))).unwrap();
    assert!(html.contains("시각이 앞뒤 메시지 순서와 맞지 않아요; 줄 안의 날짜가 날짜 줄과 달라요; 그때까지 나온 적 없는 이름이에요"));
}

/// Hangul three-syllable names also hide their given name.
fn traces(name: &str) -> Vec<String> {
    let mut v = vec![name.to_string()];
    let base = chatlog::mask::base_name(name);
    for form in [name, base] {
        let cs: Vec<char> = form.chars().collect();
        if cs.len() >= 2 {
            v.push(form.to_string());
        }
        if cs.len() == 3 && cs.iter().all(|c| ('\u{AC00}'..='\u{D7A3}').contains(c)) {
            v.push(cs[1..].iter().collect());
        }
        if form.contains(' ') && form.is_ascii() {
            v.extend(form.split(' ').map(String::from));
        }
    }
    v
}

/// `doc` has `t`; a trace in Latin letters only as a whole word (`Jun`, not
/// `June`).
fn has(doc: &str, t: &str) -> bool {
    if !t.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return doc.contains(t);
    }
    doc.match_indices(t).any(|(i, _)| {
        let b = doc.as_bytes();
        (i == 0 || !b[i - 1].is_ascii_alphanumeric()) && b.get(i + t.len()).is_none_or(|c| !c.is_ascii_alphanumeric())
    })
}

#[test]
fn masking_leaves_no_names() {
    for (file, ..) in FILES {
        let l = loaded(file);
        let people = l.names();
        let mask = MaskOptions { people: people.clone(), given: true, pii: true };
        let sel = select(&l, &Filter::default());
        let mut l2 = l.clone();
        l2.name = format!("KakaoTalk_{}_대화.txt", people[0]);
        let html = String::from_utf8(evidence_html(&l2, &sel, &export(mask.clone()))).unwrap();
        let xlsx = all_text(&xlsx_text(&evidence_xlsx(&l2, &sel, &export(mask.clone()))));
        let tsv = table_tsv(&l, &sel, &Masker::new(&mask, &people));
        let mut opts = String::from("{\"mask\":{\"people\":[");
        for (i, p) in people.iter().enumerate() {
            if i > 0 {
                opts.push(',');
            }
            json::push_str(&mut opts, p);
        }
        opts.push_str("],\"pii\":true}}");
        run("load", &fixture(file), b"{}");
        let q = run("query", b"", opts.as_bytes()).meta;
        let shown = json::parse(&q).unwrap();
        let shown = format!("{:?}", shown.get("shown").expect("shown"));
        for p in &people {
            for t in traces(p) {
                for (what, doc) in [("html", &html), ("xlsx", &xlsx), ("tsv", &tsv), ("query", &shown)] {
                    assert!(!has(doc, &t), "{file}: '{t}' left in the {what}");
                }
            }
        }
        for number in ["2345-6789", "9876-5432", "123456-78-901234", "3456-7890", "5555-1234"] {
            for (what, doc) in [("html", &html), ("xlsx", &xlsx), ("tsv", &tsv)] {
                assert!(!doc.contains(number), "{file}: {number} left in the {what}");
            }
        }
        assert!(html.contains("[이름_1]") && html.contains("이 문서는 일부 이름과 개인정보를 가렸어요"), "{file}");
    }
    // hiding one person keeps the others
    let l = loaded("pc-ko.txt");
    let mask = MaskOptions { people: vec!["김민수".into()], given: true, pii: false };
    let html = String::from_utf8(evidence_html(&l, &select(&l, &Filter::default()), &export(mask))).unwrap();
    assert!(!html.contains("김민수") && !html.contains("민수 님"));
    assert!(html.contains("[이름_1] 님") && html.contains("박[총무]") && html.contains("정하늘") && html.contains("이: 서연"));
    assert!(html.contains("010-2345-6789"), "numbers stay when only names are hidden");
}

#[test]
fn filters() {
    let l = loaded("pc-ko.txt");
    let lines = |f: &Filter| -> Vec<u32> { select(&l, f).rows.iter().map(|(i, _)| l.chat.messages[*i].line_no).collect() };
    let f = Filter { people: vec!["김민수".into()], ..Filter::default() };
    assert_eq!(lines(&f), [7, 13, 19, 21, 23]);
    let f = Filter { from: parse_date("2024-03-02"), ..Filter::default() };
    assert_eq!(lines(&f)[0], 16);
    let f = Filter { to: parse_date("2024-03-01"), ..Filter::default() };
    assert_eq!(*lines(&f).last().unwrap(), 14);
    let f = Filter { words: words("회비 \"입금 부탁\""), ..Filter::default() };
    assert_eq!(lines(&f), [9, 22]);
    let f = Filter { words: words("PDF"), ..Filter::default() };
    assert_eq!(lines(&f), [18], "ASCII ignores case");
    let f = Filter { kinds: vec![Kind::System], ..Filter::default() };
    assert_eq!(lines(&f), [6, 24]);
    let f = Filter { doubt_only: true, context: 1, ..Filter::default() };
    let sel = select(&l, &f);
    let rows: Vec<(u32, bool)> = sel.rows.iter().map(|(i, c)| (l.chat.messages[*i].line_no, *c)).collect();
    assert_eq!(rows, [(21, true), (22, false), (23, true)]);
    assert_eq!((sel.hits.len(), sel.context()), (1, 2));
    // the system lines go when a sender is chosen, and the filter is in the header
    let f = Filter { people: vec!["정하늘".into()], ..Filter::default() };
    assert_eq!(lines(&f), [14, 18]);
    let html =
        String::from_utf8(evidence_html(&l, &select(&l, &f), &ExportOptions { filter: f, ..export(MaskOptions::default()) })).unwrap();
    assert!(html.contains("보낸 사람: 정하늘"));
}

fn b64_decode(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        _ => 63,
    };
    let mut out = Vec::new();
    let b: Vec<u8> = s.bytes().filter(|&c| c != b'=').collect();
    for c in b.chunks(4) {
        let mut n = 0u32;
        for (i, x) in c.iter().enumerate() {
            n |= (val(*x) as u32) << (18 - 6 * i);
        }
        out.extend_from_slice(&n.to_be_bytes()[1..c.len()]);
    }
    out
}

#[test]
fn html_is_self_contained() {
    for (file, ..) in FILES {
        let l = loaded(file);
        let html = String::from_utf8(evidence_html(&l, &select(&l, &Filter::default()), &export(MaskOptions::default()))).unwrap();
        for bad in ["http:", "https:", "src=", "url(", "<script", "<link", "@import", "<img", "<iframe"] {
            assert!(!html.contains(bad), "{file}: evidence html contains {bad}");
        }
        assert!(html.contains("default-src 'none'"));
        // the CSP lets exactly the document's own style element apply
        let style = &html[html.find("<style>").unwrap() + 7..html.find("</style>").unwrap()];
        let h = sha256::digest(style.as_bytes());
        let csp = &html[html.find("'sha256-").unwrap() + 8..];
        let csp = &csp[..csp.find('\'').unwrap()];
        assert_eq!(b64_decode(csp), h, "{file}: CSP style hash");
    }
    // message text is escaped, never markup
    let chat = "--------------- 2024년 1월 1일 월요일 ---------------\n[가] [오전 9:00] <script>alert(1)</script> & \"q\"\n";
    let l = load(chat.as_bytes(), "<b>.txt").unwrap();
    let html = String::from_utf8(evidence_html(&l, &select(&l, &Filter::default()), &export(MaskOptions::default()))).unwrap();
    assert!(!html.contains("<script>") && !html.contains("<b>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;q&quot;"));
}

#[test]
fn damaged_inputs_never_panic() {
    let mut seed = 0x9e3779b97f4a7c15u64;
    let mut rnd = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    let bases: Vec<Vec<u8>> = FILES.iter().map(|f| fixture(f.0)).collect();
    for k in 0..600 {
        let mut b = bases[k % bases.len()].clone();
        match rnd() % 4 {
            0 => b.truncate((rnd() as usize) % (b.len() + 1)),
            1 => {
                for _ in 0..1 + rnd() % 8 {
                    let i = (rnd() as usize) % b.len().max(1);
                    if i < b.len() {
                        b[i] = rnd() as u8;
                    }
                }
            }
            2 => {
                let i = (rnd() as usize) % (b.len() + 1);
                let chunk: Vec<u8> = (0..rnd() % 40).map(|_| rnd() as u8).collect();
                b.splice(i..i, chunk);
            }
            _ => b = (0..rnd() % 300).map(|_| rnd() as u8).collect(),
        }
        for op in ["load", "query", "html", "xlsx"] {
            let o = run(op, &b, r#"{"q":"a","context":2,"mask":{"people":["a","김민수"],"pii":true}}"#.as_bytes());
            assert!(o.meta.starts_with('{') && json::parse(&o.meta).is_ok(), "{op}: {}", o.meta);
        }
    }
}

fn record() -> String {
    let mut g = String::from("{\n\"now\": \"");
    g.push_str(NOW);
    g.push_str("\",\n\"cases\": [\n");
    for (i, (name, file, opts)) in CASES.iter().enumerate() {
        let bytes = fixture(file);
        let o = with_now(opts, file);
        let load = run("load", &bytes, o.as_bytes());
        let query = run("query", b"", o.as_bytes());
        let html = run("html", b"", o.as_bytes());
        let xlsx = run("xlsx", b"", o.as_bytes());
        let _ = write!(
            g,
            "{{\"name\":\"{name}\",\"file\":\"{file}\",\"opts\":{o},\"sha256\":\"{}\",\n \"html\":{{\"bytes\":{},\"sha256\":\"{}\"}},\"xlsx\":{{\"bytes\":{},\"sha256\":\"{}\"}},\n \"load\":{},\n \"query\":{}}}{}\n",
            sha256::hex(&sha256::digest(&bytes)),
            html.data.len(),
            sha256::hex(&sha256::digest(&html.data)),
            xlsx.data.len(),
            sha256::hex(&sha256::digest(&xlsx.data)),
            load.meta,
            query.meta,
            if i + 1 < CASES.len() { "," } else { "" }
        );
    }
    g.push_str("]\n}\n");
    g
}

#[test]
fn golden() {
    let path = app().join("golden.json");
    let got = record();
    assert!(json::parse(&got).is_ok(), "golden.json would not parse");
    if std::env::var_os("UPDATE_GOLDEN").is_some() {
        std::fs::write(&path, &got).unwrap();
        return;
    }
    let want = std::fs::read_to_string(&path).expect("golden.json missing: UPDATE_GOLDEN=1 cargo test -p chatlog --test golden");
    if got != want {
        let (g, w): (Vec<&str>, Vec<&str>) = (got.lines().collect(), want.lines().collect());
        let first = g.iter().zip(&w).position(|(a, b)| a != b).unwrap_or(g.len().min(w.len()));
        panic!(
            "golden.json differs at line {} (UPDATE_GOLDEN=1 to rewrite if intended)\n got: {}\nwant: {}",
            first + 1,
            g.get(first).unwrap_or(&""),
            w.get(first).unwrap_or(&"")
        );
    }
    // the recorded documents are what the library makes directly
    let v = json::parse(&want).unwrap();
    let first = &v.get("cases").and_then(Json::as_arr).unwrap()[0];
    assert_eq!(first.get("name").and_then(Json::as_str), Some("pc-ko"));
}
