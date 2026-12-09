//! The divergence table in README.md is computed from the oracle record;
//! this test recomputes it and fails if README.md is out of date.

mod common;
use common::json::Json;

fn load(name: &str) -> Json {
    let path = format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    Json::parse(&std::fs::read_to_string(path).unwrap())
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn essence(t: Option<&str>) -> Option<String> {
    let e = t?.split(';').next().unwrap().trim().to_ascii_lowercase();
    (!e.is_empty()).then_some(e)
}

pub fn table() -> String {
    let corpus = load("corpus.json");
    let record = load("oracle-record.json");
    let inputs: Vec<&str> = corpus.arr().iter().map(|j| j.str().unwrap()).collect();
    let spec: Vec<_> = inputs.iter().map(|i| dataurlguard::parse(i).ok()).collect();
    let loads = spec.iter().filter(|d| d.is_some()).count();
    let mut out = format!(
        "| implementation | version | loads | browser loads, it rejects | it loads, browser rejects | other body bytes | other type/subtype | reads like the browser |\n\
         |---|---|---:|---:|---:|---:|---:|---:|\n\
         | **dataurlguard** (WHATWG) | 0.1.0 | {loads} | | | | | {n} |\n",
        n = inputs.len()
    );
    for imp in record.get("impls").unwrap().arr() {
        let name = imp.get("name").unwrap().str().unwrap();
        let version = imp.get("version").unwrap().str().unwrap();
        let rows = imp.get("results").unwrap().arr();
        let (mut ok, mut only_b, mut only_i, mut body, mut typ, mut same) = (0, 0, 0, 0, 0, 0);
        for (d, row) in spec.iter().zip(rows) {
            let a = row.arr();
            let it = a[0] == Json::Num(1.0);
            ok += it as usize;
            match (d, it) {
                (None, false) => same += 1,
                (Some(_), false) => only_b += 1,
                (None, true) => only_i += 1,
                (Some(d), true) => {
                    let b = a[2].str() != Some(hex(&d.body).as_str());
                    let t = essence(a[1].str()).as_deref() != Some(d.mime_type.essence().as_str());
                    body += b as usize;
                    typ += t as usize;
                    same += (!b && !t) as usize;
                }
            }
        }
        out.push_str(&format!("| {name} | {version} | {ok} | {only_b} | {only_i} | {body} | {typ} | {same} |\n"));
    }
    out
}

/// Inputs shown in README.md, with what each implementation reads.
const EXAMPLES: &[&str] = &[
    "data:text/html; base64,PGI+",
    "data:; base64,WA",
    "data:,X#X",
    "data:,a+b",
    "data:/,AAA/../,BBB",
    "data://text/html,x",
    "data:,a\tb",
    "data:text/html;base64,PGI-",
];
const COLUMNS: &[(&str, &str)] = &[
    ("chromium-fetch", "Chromium"),
    ("python-urllib", "Python urllib"),
    ("php-data-wrapper", "PHP"),
    ("axios", "axios"),
    ("node-fetch", "node-fetch"),
    ("rust-data-url", "Rust data-url"),
    ("bun-fetch", "Bun"),
];

fn shown(b: &[u8]) -> String {
    let s: String = b.iter().flat_map(|&c| std::ascii::escape_default(c)).map(char::from).collect();
    format!("`{}`", s.replace('|', "\\|"))
}

pub fn examples() -> String {
    let corpus = load("corpus.json");
    let record = load("oracle-record.json");
    let inputs: Vec<&str> = corpus.arr().iter().map(|j| j.str().unwrap()).collect();
    let mut out = String::from("| data: URL | browsers (WHATWG) |");
    for (_, title) in COLUMNS {
        out.push_str(&format!(" {title} |"));
    }
    out.push_str("\n|---|---|");
    out.push_str(&"---|".repeat(COLUMNS.len()));
    out.push('\n');
    for e in EXAMPLES {
        let i = inputs.iter().position(|x| x == e).unwrap_or_else(|| panic!("{e:?} not in corpus"));
        let d = dataurlguard::parse(e).ok();
        let input = e.replace('\t', "\\t");
        match &d {
            Some(d) => out.push_str(&format!("| `{input}` | {} {} |", shown(&d.body), d.mime_type.essence())),
            None => out.push_str(&format!("| `{input}` | rejects |")),
        }
        for (name, _) in COLUMNS {
            let imp = record.get("impls").unwrap().arr().iter().find(|x| x.get("name").unwrap().str() == Some(name)).unwrap();
            let a = imp.get("results").unwrap().arr()[i].arr();
            if a[0] != Json::Num(1.0) {
                out.push_str(" rejects |");
                continue;
            }
            let hexs = a[2].str().unwrap();
            let body: Vec<u8> = (0..hexs.len()).step_by(2).map(|k| u8::from_str_radix(&hexs[k..k + 2], 16).unwrap()).collect();
            let mark = |s: String, differs: bool| if differs { format!("**{s}**") } else { s };
            let e2 = essence(a[1].str());
            let type_cell = match &e2 {
                Some(t) => t.clone(),
                None => "(no type)".into(),
            };
            let (body_differs, type_differs) = match &d {
                Some(d) => (body != d.body, e2.as_deref() != Some(d.mime_type.essence().as_str())),
                None => (true, true),
            };
            out.push_str(&format!(" {} {} |", mark(shown(&body), body_differs), mark(type_cell, type_differs)));
        }
        out.push('\n');
    }
    out
}

fn block<'a>(readme: &'a str, name: &str) -> &'a str {
    let open = format!("<!-- {name}:start -->\n");
    let start = readme.find(&open).expect("marker") + open.len();
    let end = readme.find(&format!("<!-- {name}:end -->")).expect("marker");
    &readme[start..end]
}

#[test]
fn readme_examples_are_current() {
    let t = examples();
    let readme = std::fs::read_to_string(format!("{}/README.md", env!("CARGO_MANIFEST_DIR"))).unwrap();
    assert!(block(&readme, "examples") == t, "README.md examples are stale; expected:\n{t}");
}

#[test]
fn readme_table_is_current() {
    let t = table();
    let readme = std::fs::read_to_string(format!("{}/README.md", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let start = readme.find("<!-- matrix:start -->\n").expect("marker") + "<!-- matrix:start -->\n".len();
    let end = readme.find("<!-- matrix:end -->").expect("marker");
    println!("matrix: {} implementations x {} corpus inputs", t.lines().count() - 3, load("corpus.json").arr().len());
    assert!(readme[start..end] == t, "README.md table is stale; expected:\n{t}");
}
