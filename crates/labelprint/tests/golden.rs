//! apps/labelprint/tests/golden.json: what the native engine answers for the fixtures and a
//! few pasted lists under many options (metadata text, and the printout's length and
//! SHA-256). The Node test (apps/labelprint/tests/dist.test.js) runs the same cases through
//! the WebAssembly engine of the committed pages and requires the same answers.
//!
//! `LABELPRINT_BLESS=1 cargo test -p labelprint --test golden` rewrites the file.

mod common;
use common::*;

const CASES: &[(&str, &str, &str, &str)] = &[
    ("version", "version", "text:", "{}"),
    ("templates", "templates", "text:", "{}"),
    ("read xlsx", "read", "fixture:주소록.xlsx", "{\"name\":\"주소록.xlsx\"}"),
    ("read xls (BIFF8)", "read", "fixture:주소록.xls", "{\"name\":\"주소록.xls\"}"),
    ("read cp949 csv", "read", "fixture:학부모-cp949.csv", "{\"name\":\"학부모-cp949.csv\"}"),
    ("read utf-16 paste", "read", "fixture:붙여넣기-utf16.txt", "{\"name\":\"붙여넣기-utf16.txt\"}"),
    ("read html xls", "read", "fixture:은행-html.xls", "{\"name\":\"은행-html.xls\"}"),
    ("read 2003 xml", "read", "fixture:거래처-2003.xls", "{\"name\":\"거래처-2003.xls\"}"),
    ("read chosen columns", "read", "fixture:주소록.xlsx", "{\"name\":\"주소록.xlsx\",\"map\":{\"address\":5,\"name\":3}}"),
    ("layout a4-14 boxes", "layout", "fixture:주소록.xlsx", "{\"name\":\"주소록.xlsx\",\"template\":\"a4-14\",\"boxes\":true}"),
    (
        "layout a4-24 start, 님, bottom, sorted",
        "layout",
        "fixture:주소록.xls",
        "{\"name\":\"주소록.xls\",\"template\":\"a4-24\",\"start\":5,\"honorific\":\"님\",\"postcode\":\"bottom\",\"sort\":\"postcode\",\"skip_duplicates\":true}",
    ),
    ("layout a4-65 guides", "layout", "fixture:학부모-cp949.csv", "{\"name\":\"학부모-cp949.csv\",\"template\":\"a4-65\",\"guides\":true,\"boxes\":true}"),
    ("document a4-21 copies", "document", "fixture:학부모-cp949.csv", "{\"name\":\"학부모-cp949.csv\",\"template\":\"a4-21\",\"copies\":2,\"title\":\"가정통신문 라벨\"}"),
    (
        "document small envelopes",
        "document",
        "fixture:붙여넣기-utf16.txt",
        "{\"name\":\"붙여넣기-utf16.txt\",\"template\":\"env-small\",\"sender\":\"서울특별시 중구 세종대로 110\\n서울시청 총무과\",\"offset_x\":1,\"offset_y\":-1}",
    ),
    ("layout large envelopes", "layout", "fixture:은행-html.xls", "{\"name\":\"은행-html.xls\",\"template\":\"env-large\",\"boxes\":true,\"max_pt\":16}"),
    (
        "layout measured grid",
        "layout",
        "text:김민준\t06234\t서울특별시 강남구 테헤란로 123\n이서연\t48058\t부산광역시 해운대구 센텀중앙로 79\n",
        "{\"template\":\"custom\",\"custom\":{\"cols\":2,\"rows\":4,\"cell_w\":95,\"cell_h\":60,\"top\":20,\"left\":8,\"pitch_x\":99,\"pitch_y\":65},\"boxes\":true}",
    ),
    ("refusal", "read", "text:%PDF-1.4", "{\"name\":\"a.pdf\"}"),
    ("bad options", "layout", "fixture:주소록.xlsx", "{\"template\":\"custom\",\"custom\":{\"cols\":9,\"rows\":9,\"cell_w\":50,\"cell_h\":50,\"top\":0,\"left\":0,\"pitch_x\":50,\"pitch_y\":50}}"),
];

fn input(spec: &str) -> Vec<u8> {
    match spec.split_once(':') {
        Some(("fixture", f)) => fixture(f),
        Some(("text", t)) => t.as_bytes().to_vec(),
        _ => panic!("{spec}"),
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn golden() {
    let mut out = String::from("[\n");
    for (i, (name, op, spec, opts)) in CASES.iter().enumerate() {
        let o = labelprint::run(op, &input(spec), opts.as_bytes());
        out.push_str(&format!(
            "{{\"case\":{},\"op\":{},\"input\":{},\"opts\":{},\"meta\":{},\"len\":{},\"sha256\":\"{}\"}}{}\n",
            labelprint::jv::string(name),
            labelprint::jv::string(op),
            labelprint::jv::string(spec),
            labelprint::jv::string(opts),
            labelprint::jv::string(&o.meta),
            o.data.len(),
            hex(&drawproof::sha256(&o.data)),
            if i + 1 < CASES.len() { "," } else { "" }
        ));
    }
    out.push_str("]\n");
    let path = format!("{ROOT}/apps/labelprint/tests/golden.json");
    if std::env::var_os("LABELPRINT_BLESS").is_some() {
        std::fs::write(&path, &out).unwrap();
        eprintln!("golden: wrote {} cases", CASES.len());
        return;
    }
    let have = std::fs::read_to_string(&path).unwrap_or_default();
    if have != out {
        let a: Vec<&str> = have.lines().collect();
        let b: Vec<&str> = out.lines().collect();
        let first = a.iter().zip(&b).position(|(x, y)| x != y).unwrap_or(a.len().min(b.len()));
        panic!("golden.json differs from the engine at line {} (LABELPRINT_BLESS=1 rewrites it):\n- {}\n+ {}", first + 1, a.get(first).unwrap_or(&""), b.get(first).unwrap_or(&""));
    }
    eprintln!("golden: {} cases the same", CASES.len());
}
