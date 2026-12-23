//! Broken and hostile answers: every fixture file cut short at many lengths, with bits
//! flipped, random bytes, odd documents and deep nesting, read and written without a panic;
//! odd page options; and a size probe (50,000 records in one answer, 10 pages of 10,000).

mod common;

use apidata::treeflat::Arrays;
use apidata::{Input, Settings, Target, convert, write};

fn files() -> Vec<(String, Vec<u8>)> {
    let mut v = Vec::new();
    for dir in common::scenarios() {
        v.extend(common::inputs(&dir));
    }
    v
}

/// Reads `bytes` every way the page can and writes both kinds of file.
fn everything(name: &str, bytes: &[u8]) -> bool {
    let mut any_ok = false;
    for arrays in [Arrays::Index, Arrays::Join(String::from(" | ")), Arrays::Explode] {
        let s = Settings { arrays, ..Settings::default() };
        let c = convert(&[Input { name, bytes }], &s);
        any_ok |= c.ok;
        for t in [Target::Xlsx, Target::Csv] {
            let o = write(&c, t);
            assert_eq!(o.bytes.is_empty(), c.table.columns.is_empty(), "{name}");
        }
    }
    // a path that is not there, and the whole document
    for path in ["$", "response.body.items.item", "없는.경로"] {
        let s = Settings { path: Some(String::from(path)), ..Settings::default() };
        let _ = write(&convert(&[Input { name, bytes }], &s), Target::Xlsx);
    }
    any_ok
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn cut_and_flipped_answers_do_not_panic() {
    let mut rng = Rng(0x5eed_a91d_a7a0_0001);
    let mut runs = 0;
    for (name, bytes) in files() {
        let n = bytes.len();
        let mut cuts: Vec<usize> = (0..n).step_by((n / 40).max(1)).collect();
        cuts.extend([n.saturating_sub(1), n.saturating_sub(2), n / 2]);
        for c in cuts {
            everything(&name, &bytes[..c]);
            runs += 1;
        }
        for _ in 0..40 {
            let mut b = bytes.clone();
            for _ in 0..1 + rng.next() % 4 {
                let i = (rng.next() as usize) % n;
                b[i] ^= 1 << (rng.next() % 8);
            }
            everything(&name, &b);
            runs += 1;
        }
    }
    for _ in 0..300 {
        let len = (rng.next() % 600) as usize;
        let b: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
        everything("x.json", &b);
        runs += 1;
    }
    assert!(runs > 1000, "{runs}");
}

#[test]
fn odd_documents_do_not_panic() {
    // well formed answers with odd keys and values, and some of them broken on purpose
    const VALUES: [&str; 18] = [
        "007",
        "-0",
        "0.0",
        "1e400",
        "12345678901234567890",
        "null",
        "true",
        "\"\\ud800\"",
        "\"\\u0000x\"",
        "\"a\\nb\"",
        "[]",
        "{}",
        "[1,[2,[3]]]",
        "{\"a\":{\"b\":1}}",
        "\"=SUM(A1)\"",
        "\"  \"",
        "[\"x\",{\"y\":2}]",
        "\"1,234\"",
    ];
    const KEYS: [&str; 7] = ["x", "a.b", "", "x", "tags", "resultCode", "item"];
    const XML_VALUES: [&str; 10] =
        ["007", "1e400", "&amp;&lt;", "<![CDATA[<b>]]>", "&#0;", "&#xD800;", "", "  ", "<x>1</x><x>2</x>", "1,234"];
    const XML_KEYS: [&str; 6] = ["a", "b", "a", "x:y", "item", "resultCode"];
    let mut rng = Rng(0x0ddb_a11c_0ffe_e001);
    let mut ok = 0;
    for k in 0..1500 {
        let mut s = String::new();
        let records = rng.next() % 6;
        if k % 2 == 0 {
            s.push_str("{\"response\":{\"header\":{\"resultCode\":\"00\"},\"body\":{\"items\":{\"item\":[");
            for r in 0..records {
                s.push_str(if r > 0 { ",{" } else { "{" });
                for f in 0..1 + rng.next() % 4 {
                    let key = KEYS[(rng.next() % KEYS.len() as u64) as usize];
                    let value = VALUES[(rng.next() % VALUES.len() as u64) as usize];
                    s.push_str(&format!("{}\"{key}\":{value}", if f > 0 { "," } else { "" }));
                }
                s.push('}');
            }
            s.push_str("]}},\"totalCount\":9}}");
        } else {
            s.push_str("<response><header><resultCode>00</resultCode></header><body><items>");
            for _ in 0..records {
                s.push_str("<item>");
                for _ in 0..1 + rng.next() % 4 {
                    let key = XML_KEYS[(rng.next() % XML_KEYS.len() as u64) as usize];
                    let value = XML_VALUES[(rng.next() % XML_VALUES.len() as u64) as usize];
                    s.push_str(&format!("<{key}>{value}</{key}>"));
                }
                s.push_str("</item>");
            }
            s.push_str("</items><totalCount>9</totalCount></body></response>");
        }
        let mut b = s.into_bytes();
        if rng.next() % 3 == 0 && !b.is_empty() {
            // break it: cut, duplicate or drop a stretch
            let i = (rng.next() as usize) % b.len();
            let j = (i + 1 + (rng.next() as usize) % 8).min(b.len());
            match rng.next() % 3 {
                0 => b.truncate(i),
                1 => {
                    let part = b[i..j].to_vec();
                    b.splice(i..i, part);
                }
                _ => {
                    b.drain(i..j);
                }
            }
        }
        if everything(if k % 2 == 0 { "odd.json" } else { "odd.xml" }, &b) {
            ok += 1;
        }
    }
    eprintln!("robust: {ok} of 1,500 odd documents read as answers");
    assert!(ok > 600, "{ok}");
}

#[test]
fn deep_nesting_is_refused_not_overflowed() {
    let deep_json = "[".repeat(200_000);
    let deep_xml = "<a>".repeat(100_000);
    let deep_obj = "{\"a\":".repeat(100_000);
    for (name, s) in [("deep.json", deep_json), ("deep.xml", deep_xml), ("obj.json", deep_obj)] {
        let c = convert(&[Input { name, bytes: s.as_bytes() }], &Settings::default());
        assert!(!c.ok, "{name}");
        let _ = write(&c, Target::Xlsx);
    }
}

#[test]
fn odd_page_options_do_not_panic() {
    let dir = common::data().join("festivals");
    let ins = common::inputs(&dir);
    let files: Vec<(String, &[u8])> = ins.iter().map(|(n, b)| (n.clone(), b.as_slice())).collect();
    let names: Vec<String> = ins.iter().map(|(n, _)| n.clone()).collect();
    for o in [
        "",
        "null",
        "[]",
        "{",
        "{\"arrays\":5}",
        "{\"arrays\":\"explode\",\"join\":\"\"}",
        "{\"arrays\":\"join\",\"join\":\"\"}",
        "{\"preview_rows\":1e309}",
        "{\"preview_rows\":-1}",
        "{\"preview_rows\":100000000000}",
        "{\"target\":\"pdf\"}",
        "{\"drops\":\"title\"}",
        "{\"drops\":[1,null,\"title\",\"title\"]}",
        "{\"as_text\":[\"fee\",\"fee\",\"없음\"]}",
        "{\"path\":\"\"}",
        "{\"path\":\"$\"}",
        "{\"path\":\"response.....\"}",
        "{\"dry\":true,\"target\":\"csv\"}",
    ] {
        let (meta, _) = apidata::wasm::convert_json(&files, &names, o).unwrap();
        assert!(apidata::json::parse(&meta).is_some(), "{o}: {meta}");
    }
    assert!(apidata::wasm::convert_json(&[], &[], "{}").is_err());
}

fn big_json(records: usize) -> String {
    let mut s = String::from(
        "{\"response\":{\"header\":{\"resultCode\":\"00\",\"resultMsg\":\"NORMAL SERVICE.\"},\"body\":{\"items\":{\"item\":[",
    );
    for r in 0..records {
        if r > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"stdgCd\":\"{:010}\",\"name\":\"측정소{r}\",\"addr\":\"서울특별시 중구 세종대로 {}\",\"pm10\":{},\"pm25\":\"{}\",\"o3\":{}.{:03},\"time\":\"2026-12-{:02} {:02}:00\",\"flag\":{},\"tags\":[\"a{}\",\"b\"],\"note\":null}}",
            1_111_000_000 + r,
            r % 300,
            r % 150,
            r % 80,
            r % 2,
            r % 1000,
            r % 28 + 1,
            r % 24,
            if r % 3 == 0 { "true" } else { "false" },
            r % 7
        ));
    }
    s.push_str(&format!("]}},\"numOfRows\":{records},\"pageNo\":1,\"totalCount\":{records}}}}}}}"));
    s
}

fn big_xml(page: usize, records: usize) -> String {
    let mut s = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><response><header><resultCode>00</resultCode><resultMsg>NORMAL SERVICE.</resultMsg></header><body><items>",
    );
    for r in 0..records {
        let k = page * records + r;
        s.push_str(&format!(
            "<item><dealAmount>{},{:03}</dealAmount><buildYear>{}</buildYear><dealYear>2026</dealYear><aptNm>아파트{}</aptNm><jibun>{}-{}</jibun><sggCd>{:05}</sggCd><excluUseAr>{}.{:02}</excluUseAr><floor>{}</floor></item>",
            k % 90 + 10,
            k % 1000,
            1980 + k % 45,
            k % 500,
            k % 900 + 1,
            k % 30,
            11_110 + k % 20,
            k % 120 + 20,
            k % 100,
            k % 30 + 1
        ));
    }
    s.push_str(&format!(
        "</items><numOfRows>{records}</numOfRows><pageNo>{}</pageNo><totalCount>{}</totalCount></body></response>",
        page + 1,
        records * 10
    ));
    s
}

#[test]
fn fifty_thousand_records_and_ten_pages() {
    let one = big_json(50_000);
    let t0 = std::time::Instant::now();
    let c = convert(&[Input { name: "대기.json", bytes: one.as_bytes() }], &Settings::default());
    let t1 = t0.elapsed();
    let o = write(&c, Target::Xlsx);
    let t2 = t0.elapsed();
    assert!(c.ok);
    assert_eq!(c.table.rows.len(), 50_000);
    assert_eq!(c.table.columns.len(), 11, "{:?}", c.table.columns.iter().map(|x| &x.name).collect::<Vec<_>>());
    let pages: Vec<String> = (0..10).map(|p| big_xml(p, 10_000)).collect();
    let names: Vec<String> = (0..10).map(|p| format!("매매_{p}.xml")).collect();
    let inputs: Vec<Input> = pages.iter().zip(&names).map(|(b, n)| Input { name: n, bytes: b.as_bytes() }).collect();
    let t3 = std::time::Instant::now();
    let c2 = convert(&inputs, &Settings::default());
    let o2 = write(&c2, Target::Csv);
    let t4 = t3.elapsed();
    assert!(c2.ok);
    assert_eq!(c2.table.rows.len(), 100_000);
    eprintln!(
        "apidata: 50,000 records ({} bytes): read {:.0} ms, xlsx {:.0} ms ({} bytes); 10 pages x 10,000: {:.0} ms to csv ({} bytes)",
        one.len(),
        t1.as_secs_f64() * 1e3,
        (t2 - t1).as_secs_f64() * 1e3,
        o.bytes.len(),
        t4.as_secs_f64() * 1e3,
        o2.bytes.len()
    );
    assert!(t2.as_secs() < 20 && t4.as_secs() < 20, "too slow: {t2:?} {t4:?}");
}
