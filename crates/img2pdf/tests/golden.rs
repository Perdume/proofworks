//! The cases in apps/img2pdf/tests/golden.json, built natively, equal
//! apps/img2pdf/tests/expected/<name>.pdf byte for byte (the page's
//! WebAssembly engine is held to the same files by tests/dist.test.js, and
//! research/img2pdf/oracle.py checks them with pypdf and poppler).
//! `IMG2PDF_BLESS=1 cargo test -p img2pdf --test golden` rewrites them.
use std::path::PathBuf;

use img2pdf::json::{self, Json};

fn app() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../apps/img2pdf/tests")
}

fn golden() -> Json {
    json::parse(&std::fs::read_to_string(app().join("golden.json")).unwrap()).unwrap()
}

/// The `build` options and input of a case, as the app sends them.
pub fn case_input(case: &Json) -> (Vec<u8>, String) {
    let files = case.get("files").unwrap().as_arr().unwrap();
    let turns = case.get("turns").unwrap().as_arr().unwrap();
    let mut input = Vec::new();
    let mut images = Vec::new();
    for (f, t) in files.iter().zip(turns) {
        let d = std::fs::read(app().join("fixtures").join(f.as_str().unwrap())).unwrap();
        images.push(format!(
            "{{\"len\":{},\"turns\":{}}}",
            d.len(),
            t.as_usize().unwrap()
        ));
        input.extend_from_slice(&d);
    }
    let o = case.get("opts").unwrap();
    let opts = format!(
        "{{\"paper\":\"{}\",\"margin_mm\":{},\"fit\":\"{}\",\"orient\":\"{}\",\"images\":[{}]}}",
        o.get("paper").unwrap().as_str().unwrap(),
        o.get("margin_mm").unwrap().as_f64().unwrap(),
        o.get("fit").unwrap().as_str().unwrap(),
        o.get("orient").unwrap().as_str().unwrap(),
        images.join(",")
    );
    (input, opts)
}

#[test]
fn cases_match_expected_pdfs() {
    let g = golden();
    let bless = std::env::var_os("IMG2PDF_BLESS").is_some();
    let mut n = 0;
    for case in g.get("cases").unwrap().as_arr().unwrap() {
        let name = case.get("name").unwrap().as_str().unwrap();
        let (input, opts) = case_input(case);
        let out = img2pdf::run("build", &input, opts.as_bytes());
        assert!(!out.meta.contains("\"error\""), "{name}: {}", out.meta);
        let path = app().join("expected").join(format!("{name}.pdf"));
        if bless {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &out.data).unwrap();
        }
        let want = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            out.data == want,
            "{name}: the PDF differs from {}",
            path.display()
        );
        n += 1;
    }
    assert_eq!(n, 6);
}

#[test]
fn refused_files_say_why() {
    let g = golden();
    for r in g.get("refused").unwrap().as_arr().unwrap() {
        let f = r.get("file").unwrap().as_str().unwrap();
        let d = std::fs::read(app().join("fixtures").join(f)).unwrap();
        let i = img2pdf::inspect(&d);
        assert!(!i.direct, "{f}");
        assert_eq!(i.reason, r.get("reason").unwrap().as_str(), "{f}");
        let opts = format!("{{\"images\":[{{\"len\":{}}}]}}", d.len());
        let out = img2pdf::run("build", &d, opts.as_bytes());
        assert!(
            out.data.is_empty() && out.meta.contains("\"error\""),
            "{f}: {}",
            out.meta
        );
    }
}
