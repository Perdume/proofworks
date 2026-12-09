//! The backend models against the recorded results of the real
//! implementations (tests/data/oracle-record.json, regenerated and compared
//! byte for byte by `make verify-full`). Every corpus input must match:
//! load or not, type string, body bytes (and Python's raw header).

mod common;
use common::json::{Json, quote};
use dataurlguard::models::{Backend, Decoded};

fn load(name: &str) -> Json {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    Json::parse(&std::fs::read_to_string(path).unwrap())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn row(b: Backend, r: &Result<Decoded, &'static str>) -> String {
    match r {
        Err(_) => "[0]".into(),
        Ok(d) => {
            let t = d.type_.as_deref().map(quote).unwrap_or("null".into());
            match (&d.raw_type, b) {
                (Some(raw), Backend::PythonUrllib) => format!("[1, {t}, \"{}\", {}]", hex(&d.body), quote(raw)),
                _ => format!("[1, {t}, \"{}\"]", hex(&d.body)),
            }
        }
    }
}

fn recorded(v: &Json) -> String {
    let a = v.arr();
    if a[0] == Json::Num(0.0) {
        return "[0]".into();
    }
    let t = match &a[1] {
        Json::Null => "null".to_string(),
        Json::Str(s) => quote(s),
        _ => unreachable!(),
    };
    let body = a[2].str().unwrap();
    match a.get(3) {
        Some(Json::Str(raw)) => format!("[1, {t}, \"{body}\", {}]", quote(raw)),
        _ => format!("[1, {t}, \"{body}\"]"),
    }
}

#[test]
fn models_match_recorded_implementations() {
    let corpus = load("corpus.json");
    let record = load("oracle-record.json");
    let inputs: Vec<&str> = corpus.arr().iter().map(|j| j.str().unwrap()).collect();
    let mut failures = Vec::new();
    for b in Backend::ALL {
        let imp = record
            .get("impls")
            .unwrap()
            .arr()
            .iter()
            .find(|i| i.get("name").unwrap().str() == Some(b.name()))
            .unwrap_or_else(|| panic!("{} not in record", b.name()));
        assert_eq!(imp.get("version").unwrap().str(), Some(b.checked_version()), "{} version", b.name());
        let results = imp.get("results").unwrap().arr();
        assert_eq!(results.len(), inputs.len());
        let mut bad = 0;
        for (input, want) in inputs.iter().zip(results) {
            let got = row(b, &b.decode(input));
            let want = recorded(want);
            if got != want {
                bad += 1;
                if bad <= 8 {
                    failures.push(format!("{} {}: model {got} real {want}", b.name(), quote(input)));
                }
            }
        }
        println!("model {:17} {}/{} results equal to {}", b.name(), inputs.len() - bad, inputs.len(), b.checked_version());
        if bad > 8 {
            failures.push(format!("{}: {bad} mismatches in total", b.name()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
