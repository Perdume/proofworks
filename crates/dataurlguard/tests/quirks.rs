//! Chromium quirk triggers against the recorded Chromium results: every
//! corpus input on which Chromium's fetch() differs from the WHATWG
//! processor (loads or not, body bytes, type/subtype, first charset) has a
//! quirk, and canonical forms have none.

mod common;
use common::json::{Json, quote};
use dataurlguard::{Quirk, chromium_quirks};

fn load(name: &str) -> Json {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    Json::parse(&std::fs::read_to_string(path).unwrap())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn essence(t: &str) -> String {
    t.split(';').next().unwrap().trim().to_ascii_lowercase()
}

fn charset(t: &str) -> Option<String> {
    t.split(';').skip(1).find_map(|p| {
        let (k, v) = p.split_once('=')?;
        k.trim().eq_ignore_ascii_case("charset").then(|| v.trim().trim_matches('"').to_ascii_lowercase())
    })
}

fn chromium_rows(record: &Json) -> &[Json] {
    record.get("impls").unwrap().arr().iter().find(|i| i.get("name").unwrap().str() == Some("chromium-fetch")).unwrap().get("results").unwrap().arr()
}

#[test]
fn every_chromium_divergence_has_a_quirk() {
    let corpus = load("corpus.json");
    let record = load("oracle-record.json");
    let rows = chromium_rows(&record);
    let (mut diverge, mut flagged, mut flagged_same) = (0, 0, 0);
    let mut by: [usize; 3] = [0; 3];
    let mut missed = Vec::new();
    for (c, row) in corpus.arr().iter().zip(rows) {
        let input = c.str().unwrap();
        let spec = dataurlguard::parse(input);
        let a = row.arr();
        let chrome_ok = a[0] == Json::Num(1.0);
        let differs = match (&spec, chrome_ok) {
            (Err(_), false) => false,
            (Ok(_), false) | (Err(_), true) => true,
            (Ok(d), true) => {
                let t = a[1].str().unwrap_or("");
                a[2].str() != Some(hex(&d.body).as_str())
                    || essence(t) != d.mime_type.essence()
                    || charset(t) != d.mime_type.charset().map(|c| c.to_ascii_lowercase())
            }
        };
        let q = chromium_quirks(input);
        for x in &q {
            by[match x {
                Quirk::TabOrNewline => 0,
                Quirk::Hierarchical => 1,
                Quirk::Charset => 2,
            }] += 1;
        }
        if differs {
            diverge += 1;
            if q.is_empty() {
                missed.push(quote(input));
            }
        }
        if !q.is_empty() {
            flagged += 1;
            flagged_same += !differs as usize;
        }
    }
    println!(
        "quirks: {diverge} Chromium divergences in the corpus, {} without a quirk; {flagged} inputs flagged \
         (tab/newline {}, hierarchical {}, charset {}), {flagged_same} of them read the same in Chromium",
        missed.len(),
        by[0],
        by[1],
        by[2]
    );
    assert!(missed.is_empty(), "divergences without a quirk:\n{}", missed.join("\n"));
}

#[test]
fn canonical_forms_have_no_quirk() {
    for c in load("canon-corpus.json").arr() {
        let s = c.str().unwrap();
        assert!(chromium_quirks(s).is_empty(), "{}", quote(s));
    }
}
