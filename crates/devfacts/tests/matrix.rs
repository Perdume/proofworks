//! `test_matrix` (combinatorial test bundle).
//!
//! Oracles:
//! - every generated table is re-verified here with the covarr library
//!   (`Model::parse` + `Problem::prepare` + `verify_space`), independently of
//!   the tool's own recount, and every row is checked against the
//!   constraints;
//! - check mode is compared with a brute-force count that does not use
//!   covarr at all (enumerate every valid row, collect the coverable t-way
//!   combinations, look each one up in the table);
//! - both modes are compared with the `covarr gen` / `covarr check` command
//!   line on the same models (byte-identical tables, identical counts; rows
//!   that break a constraint do not count toward coverage here, so `missing`
//!   is compared with `covarr check` on the table without them), and
//!   unconstrained tables pass `covarr verify` and covarr's Python
//!   `verify_ca.py` as certificates.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

use covarr::array::{Array, Sym};
use covarr::constraint::UNSET;
use covarr::model::Model;
use covarr::verify::verify_space;
use mcpserve::{Json, json, schema};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn server() -> &'static mcpserve::Server {
    static S: OnceLock<mcpserve::Server> = OnceLock::new();
    S.get_or_init(devfacts::server)
}

fn output_schema() -> &'static Json {
    let tool = server().tools().iter().find(|t| t.name == "test_matrix").expect("test_matrix registered");
    tool.output_schema.as_ref().expect("test_matrix declares an outputSchema")
}

fn call(args: &Json) -> mcpserve::ToolResult {
    server().call("test_matrix", args).expect("tool exists")
}

/// Successful call: checks the result against the output schema and, for
/// generate, re-verifies the table.
fn ok(args: &Json) -> Json {
    let r = call(args);
    assert!(!r.is_error, "unexpected tool error: {}\nargs: {}", r.summary, json::to_string(args));
    let out = r.structured.clone().expect("structured result");
    if let Err(e) = schema::validate(output_schema(), &out) {
        panic!("output breaks its schema: {e}\n{}", json::to_string(&out));
    }
    assert!(!r.summary.is_empty() && !r.summary.contains('\n'), "summary must be one line: {:?}", r.summary);
    if str_of(&out, "mode") == "generate" {
        independent_verify(args, &out);
    }
    out
}

fn ok_str(args: &str) -> Json {
    ok(&json::parse(args).unwrap())
}

/// Tool error: returns the message.
fn err(args: &str) -> String {
    let r = call(&json::parse(args).unwrap());
    assert!(r.is_error, "expected a tool error, got: {}", r.summary);
    assert!(r.structured.is_none());
    r.summary
}

fn str_of<'a>(v: &'a Json, k: &str) -> &'a str {
    json::get(v, k).and_then(json::as_str).unwrap_or_else(|| panic!("missing string {k}"))
}

fn u64_of(v: &Json, k: &str) -> u64 {
    json::get(v, k).and_then(json::as_u64).unwrap_or_else(|| panic!("missing integer {k}"))
}

fn arr_of<'a>(v: &'a Json, k: &str) -> &'a [Json] {
    json::get(v, k).and_then(json::as_array).unwrap_or_else(|| panic!("missing array {k}"))
}

fn cov(v: &Json, k: &str) -> u64 {
    u64_of(json::get(v, "coverage").unwrap(), k)
}

/// Rows of a generate result as strings.
fn rows_of(out: &Json) -> Vec<Vec<String>> {
    arr_of(out, "rows").iter().map(|r| json::as_array(r).unwrap().iter().map(|c| json::as_str(c).unwrap().to_string()).collect()).collect()
}

fn tsv_of(out: &Json) -> String {
    let mut s = arr_of(out, "columns").iter().map(|c| json::as_str(c).unwrap()).collect::<Vec<_>>().join("\t");
    s.push('\n');
    for r in rows_of(out) {
        s.push_str(&r.join("\t"));
        s.push('\n');
    }
    s
}

fn json_str(s: &str) -> String {
    json::to_string(&json::s(s))
}

/// The model text the arguments describe (as the tool would build it).
fn model_text(args: &Json) -> String {
    let mut text = match json::get(args, "model").and_then(json::as_str) {
        Some(t) => format!("{t}\n"),
        None => {
            let mut t = String::new();
            for (name, vals) in json::as_object(json::get(args, "parameters").unwrap()).unwrap() {
                let vs: Vec<String> = json::as_array(vals)
                    .unwrap()
                    .iter()
                    .map(|v| match v {
                        Json::String(s) => s.clone(),
                        other => json::to_string(other),
                    })
                    .collect();
                t.push_str(&format!("{name}: {}\n", vs.join(", ")));
            }
            t
        }
    };
    for c in json::get(args, "constraints").and_then(json::as_array).unwrap_or(&[]) {
        let c = json::as_str(c).unwrap().trim();
        text.push_str(c);
        if !c.ends_with(';') {
            text.push(';');
        }
        text.push('\n');
    }
    text
}

/// Re-verifies a generate result with the covarr library, independently of
/// the tool's recount: every row is valid, existing rows are kept, and
/// `verify_space` finds no required tuple missing.
fn independent_verify(args: &Json, out: &Json) {
    let cs = json::get(args, "case_sensitive").and_then(json::as_bool).unwrap_or(false);
    let m = Model::parse(&model_text(args), ',', cs).expect("model parses");
    let t = json::get(args, "strength").and_then(json::as_u64).unwrap_or(2) as usize;
    let rows = m.parse_rows(&tsv_of(out)).expect("rows parse");
    assert_eq!(rows.len() as u64, u64_of(out, "row_count"));
    let p = m.problem(t);
    let prep = p.prepare().expect("prepare");
    let mut a = Array::new(m.levels());
    for (i, r) in rows.iter().enumerate() {
        assert!(!r.contains(&UNSET), "row {i} incomplete");
        assert!(prep.cons.is_empty() || prep.cons.valid(r), "row {i} breaks a constraint");
        a.push_row(r);
    }
    let rep = verify_space(&a, &prep.space, |g| prep.excluded.is_empty() || !prep.excluded[g as usize]);
    assert_eq!(rep.missing, 0, "verify_space finds missing tuples, e.g. {:?}", rep.example);
    assert_eq!(rep.required, cov(out, "required"));
    assert_eq!(cov(out, "missing"), 0);
    assert_eq!(cov(out, "covered"), rep.required);
    assert_eq!(json::get(out, "verified"), Some(&Json::Bool(true)));
    assert!(rows.len() as u64 >= u64_of(out, "lower_bound"));
    // Existing rows are the first rows, with their given cells unchanged.
    if let Some(existing) = json::get(args, "existing_rows").and_then(json::as_array) {
        let seeds = m.parse_rows(&rows_to_tsv(&m, existing)).unwrap();
        for (i, s) in seeds.iter().enumerate() {
            for (c, &x) in s.iter().enumerate() {
                assert!(x == UNSET || rows[i][c] == x, "existing row {i} not kept at column {c}");
            }
        }
        assert_eq!(u64_of(out, "existing_rows") as usize, existing.len());
        assert_eq!(u64_of(out, "added_rows") as usize, rows.len() - existing.len());
    }
}

/// `existing_rows` objects as a PICT seed table (header of all parameters).
fn rows_to_tsv(m: &Model, rows: &[Json]) -> String {
    let mut s = m.params.iter().map(|p| p.name.as_str()).collect::<Vec<_>>().join("\t");
    s.push('\n');
    for r in rows {
        let cells: Vec<String> = m
            .params
            .iter()
            .map(|p| {
                json::as_object(r)
                    .unwrap()
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case(&p.name))
                    .map(|(_, v)| match v {
                        Json::String(s) => s.clone(),
                        Json::Null => String::new(),
                        other => json::to_string(other),
                    })
                    .unwrap_or_default()
            })
            .collect();
        s.push_str(&cells.join("\t"));
        s.push('\n');
    }
    s
}

/// A TSV test table as `existing_rows` JSON.
fn tsv_to_rows_json(tsv: &str) -> String {
    let mut lines = tsv.lines().filter(|l| !l.trim().is_empty());
    let header: Vec<&str> = lines.next().unwrap().split('\t').collect();
    let rows: Vec<String> = lines
        .map(|l| {
            let cells: Vec<String> = l
                .split('\t')
                .enumerate()
                .filter(|(_, c)| !c.trim().is_empty())
                .map(|(j, c)| format!("{}: {}", json_str(header[j].trim()), json_str(c.trim())))
                .collect();
            format!("{{{}}}", cells.join(", "))
        })
        .collect();
    format!("[{}]", rows.join(", "))
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}

/// The `covarr` release binary, built once (in its own target directory so
/// the nested build never waits on the outer cargo's lock).
fn covarr_bin() -> &'static Path {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let root = repo_root();
        let target = root.join("target").join("devfacts-oracle");
        let st = Command::new(env!("CARGO"))
            .args(["build", "--release", "-q", "-p", "covarr", "--bin", "covarr", "--target-dir"])
            .arg(&target)
            .current_dir(&root)
            .status()
            .expect("run cargo build -p covarr");
        assert!(st.success(), "building covarr failed");
        target.join("release").join("covarr")
    })
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("devfacts-matrix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

// ---------------------------------------------------------------------------
// Models
// ---------------------------------------------------------------------------

/// The disk-partition model from the PICT user guide.
const PICT_DISK: &str = "Type:          Single, Spanned, Striped, Mirror, RAID-5
Size:          10, 100, 500, 1000, 5000, 10000, 40000
Format method: Quick, Slow
File system:   FAT, FAT32, NTFS
Cluster size:  512, 1024, 2048, 4096, 8192, 16384, 32768, 65536
Compression:   On, Off

IF [File system] = \"FAT\"   THEN [Size] <= 4096;
IF [File system] = \"FAT32\" THEN [Size] <= 32000;";

/// The model in covarr's model.rs documentation (aliases, a negative value,
/// a weight, a parameter reference, a sub-model, IN, LIKE, ELSE and a
/// parameter-to-parameter comparison).
const COVARR_DOC: &str = "# comment
Type:   Primary, Logical, Single, Span, Stripe, Mirror, RAID-5
Size:   10, 100, 500, 1000, 5000, 10000, 40000
FS:     FAT, FAT32, NTFS
Name:   Lab | Laboratory, ~Bad, Prod (10)
Copy:   <Size>

{ Type, Size, FS } @ 3

IF [FS] = \"FAT\" THEN [Size] <= 4096;
IF [Type] IN {\"Span\", \"Stripe\"} THEN [FS] <> \"FAT32\" ELSE NOT [Size] > 5000;
[Type] <> [Name];
IF [Name] LIKE \"La*\" THEN [FS] = \"NTFS\";";

fn uniform_model(k: usize, v: usize) -> String {
    (0..k).map(|i| format!("P{i}: {}\n", (0..v).map(|j| format!("v{j}")).collect::<Vec<_>>().join(", "))).collect()
}

fn bench_dir() -> PathBuf {
    repo_root().join("crates/covarr/bench/constrained")
}

fn gen_args(model: &str, t: usize, moves: u64, extra: &str) -> Json {
    json::parse(&format!(
        r#"{{"mode": "generate", "model": {}, "strength": {t}, "budget": {{"moves": {moves}, "seconds": 60}}{extra}}}"#,
        json_str(model)
    ))
    .unwrap()
}

// ---------------------------------------------------------------------------
// Tool definition
// ---------------------------------------------------------------------------

#[test]
fn tool_is_registered_with_schemas_and_hints() {
    let tool = server().tools().iter().find(|t| t.name == "test_matrix").unwrap();
    assert!(tool.annotations.read_only && tool.annotations.idempotent && !tool.annotations.destructive);
    assert!(tool.description.contains("instead of"), "description says what the tool replaces");
    schema::check(output_schema()).unwrap();
    schema::check(&tool.input_schema).unwrap();
}

#[test]
fn tools_call_over_json_rpc_carries_summary_and_structured_content() {
    let mut srv = devfacts::server();
    let req = r#"{"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "test_matrix",
        "arguments": {"mode": "generate", "parameters": {"A": ["a1", "a2"], "B": ["b1", "b2"], "C": ["c1", "c2"]}}}}"#;
    let resp = json::parse(&srv.handle(&req.replace('\n', " ")).expect("a response")).unwrap();
    let result = json::get(&resp, "result").expect("result");
    assert_eq!(json::get(result, "isError"), Some(&Json::Bool(false)));
    let content = arr_of(result, "content");
    assert_eq!(content.len(), 2);
    assert!(str_of(&content[0], "text").starts_with("4 test rows cover all 12 required 2-way value combinations of 3 parameters"));
    let structured = json::get(result, "structuredContent").expect("structuredContent");
    assert!(json::equal(&json::parse(str_of(&content[1], "text")).unwrap(), structured));
    assert_eq!(u64_of(structured, "row_count"), 4);
}

// ---------------------------------------------------------------------------
// generate
// ---------------------------------------------------------------------------

#[test]
fn generate_pict_disk_model() {
    let out = ok(&gen_args(PICT_DISK, 2, 300_000, ""));
    // 8 cluster sizes x 7 sizes = 56 pairs is the largest group.
    assert_eq!(u64_of(&out, "lower_bound"), 56);
    assert_eq!(u64_of(&out, "row_count"), 56);
    assert_eq!(cov(&out, "excluded_by_constraints"), 4);
    assert!(arr_of(&out, "warnings").is_empty());
    let search = json::get(&out, "search").unwrap();
    assert_eq!(json::get(search, "deterministic"), Some(&Json::Bool(true)));
}

#[test]
fn generate_covarr_doc_model_with_submodel_aliases_and_negative_value() {
    let out = ok(&gen_args(COVARR_DOC, 2, 200_000, ""));
    // The {Type, Size, FS} @ 3 sub-model needs every allowed triple.
    let rows = rows_of(&out);
    assert!(rows.len() >= 7 * 7 * 3 - 60, "sub-model triples need many rows, got {}", rows.len());
    // `~Bad` keeps its marker and appears, alone, in some row.
    assert!(rows.iter().any(|r| r[3] == "~Bad"));
    // `Lab | Laboratory` prints its first name only.
    assert!(rows.iter().all(|r| r[3] != "Laboratory"));
    let names: Vec<&str> = arr_of(&out, "columns").iter().map(|c| json::as_str(c).unwrap()).collect();
    assert_eq!(names, ["Type", "Size", "FS", "Name", "Copy"]);
}

#[test]
fn generate_from_parameters_and_constraints() {
    let out = ok_str(
        r#"{"mode": "generate",
            "parameters": {"Browser": ["Chrome", "Firefox", "Safari"], "OS": ["Linux", "macOS", "Windows"], "Locale": ["en", "ko"], "Retries": [0, 1, 3]},
            "constraints": ["IF [Browser] = \"Safari\" THEN [OS] = \"macOS\"", "IF [OS] = \"Linux\" THEN [Retries] > 0;"]}"#,
    );
    assert_eq!(cov(&out, "excluded_by_constraints"), 3);
    let rows = rows_of(&out);
    assert!(rows.iter().all(|r| r[0] != "Safari" || r[1] == "macOS"));
    assert!(rows.iter().all(|r| r[1] != "Linux" || r[3] != "0"));
    // Numbers come back as their JSON text.
    assert!(rows.iter().any(|r| r[3] == "3"));
}

#[test]
fn generate_uniform_strengths_reach_known_sizes() {
    // CA(9; 2, 4, 3) is an orthogonal array; CA(8; 3, 4, 2) is 2^3 and the
    // generator must find both.
    let out = ok(&gen_args(&uniform_model(4, 3), 2, 100_000, ""));
    assert_eq!(u64_of(&out, "row_count"), 9);
    let out = ok(&gen_args(&uniform_model(4, 2), 3, 100_000, ""));
    assert_eq!(u64_of(&out, "row_count"), 8);
    // CAN(2, 13, 3) = 15 (an anchor in covarr's catalog).
    let out = ok(&gen_args(&uniform_model(13, 3), 2, 3_000_000, ""));
    assert_eq!(u64_of(&out, "row_count"), 15);
    let out = ok(&gen_args(&uniform_model(6, 3), 4, 50_000, ""));
    assert_eq!(cov(&out, "required"), 15 * 81);
}

#[test]
fn generate_keeps_existing_rows_and_adds_few() {
    let args = r#"{"mode": "generate",
        "parameters": {"A": ["a1", "a2", "a3"], "B": ["b1", "b2", "b3"], "C": ["c1", "c2"], "D": [true, false]},
        "existing_rows": [{"A": "a1", "B": "b1", "C": "c1", "D": true},
                          {"A": "a2", "B": "b2"},
                          {"a": "A3", "c": null, "D": "false"}]}"#;
    let out = ok_str(args);
    assert_eq!(u64_of(&out, "existing_rows"), 3);
    let rows = rows_of(&out);
    assert_eq!(rows[0], ["a1", "b1", "c1", "true"]);
    assert_eq!(&rows[1][..2], ["a2", "b2"]);
    assert_eq!((rows[2][0].as_str(), rows[2][3].as_str()), ("a3", "false"));
    assert!(rows.len() <= 10, "9 pairs of A x B need 9 rows; got {}", rows.len());
}

#[test]
fn generate_is_deterministic() {
    let args = |seed: u64| {
        json::parse(&format!(
            r#"{{"mode": "generate", "model": {}, "budget": {{"moves": 400000, "seed": {seed}}}}}"#,
            json_str(&uniform_model(10, 3))
        ))
        .unwrap()
    };
    let a = ok(&args(7));
    let b = ok(&args(7));
    assert_eq!(rows_of(&a), rows_of(&b));
    assert_eq!(u64_of(json::get(&a, "search").unwrap(), "seed"), 7);
    let c = ok(&args(8));
    assert_ne!(rows_of(&a), rows_of(&c), "another seed explores differently");
}

#[test]
fn generate_with_a_tiny_time_cap_still_verifies() {
    let out = ok(&json::parse(&format!(
        r#"{{"mode": "generate", "model": {}, "strength": 3, "budget": {{"moves": 200000000, "seconds": 0.2}}}}"#,
        json_str(&uniform_model(20, 4))
    ))
    .unwrap());
    let search = json::get(&out, "search").unwrap();
    assert_eq!(json::get(search, "time_limit_reached"), Some(&Json::Bool(true)));
    assert_eq!(json::get(search, "deterministic"), Some(&Json::Bool(false)));
    assert!(call(&gen_args(&uniform_model(20, 4), 3, 0, "")).summary.contains("required 3-way"));
}

// ---------------------------------------------------------------------------
// check
// ---------------------------------------------------------------------------

#[test]
fn check_reports_missing_invalid_and_incomplete_rows() {
    let out = ok_str(
        r#"{"mode": "check",
            "parameters": {"Browser": ["Chrome", "Firefox", "Safari"], "OS": ["Linux", "macOS", "Windows"], "Locale": ["en", "ko"]},
            "constraints": ["IF [Browser] = \"Safari\" THEN [OS] = \"macOS\";"],
            "existing_rows": [{"Browser": "Chrome", "OS": "Linux", "Locale": "en"},
                              {"Browser": "Safari", "OS": "Linux", "Locale": "ko"},
                              {"Browser": "Firefox"}],
            "limit": 3}"#,
    );
    assert_eq!(json::get(&out, "verified"), Some(&Json::Bool(false)));
    // Only row 0 counts: row 1 cannot run, row 2 is incomplete.
    assert_eq!((cov(&out, "required"), cov(&out, "missing"), cov(&out, "excluded_by_constraints")), (19, 16, 2));
    assert_eq!(arr_of(&out, "missing").len(), 3);
    assert_eq!(json::to_string(&arr_of(&out, "missing")[0]), r#"{"Browser":"Chrome","OS":"macOS"}"#);
    let invalid = arr_of(&out, "invalid_rows");
    assert_eq!(invalid.len(), 1);
    assert_eq!(u64_of(&invalid[0], "index"), 1);
    assert!(json::to_string(&invalid[0]).contains(r#"constraints[0]: IF [Browser] = \"Safari\" THEN [OS] = \"macOS\";"#));
    assert_eq!(json::to_string(&arr_of(&out, "incomplete_rows")[0]), r#"{"index":2,"unset":["OS","Locale"]}"#);
    let groups = arr_of(&out, "missing_by_parameters");
    assert_eq!(json::to_string(&groups[0]), r#"{"parameters":["Browser","OS"],"missing":6,"required":7}"#);
}

#[test]
fn check_passes_a_complete_table() {
    let table = ok(&gen_args(PICT_DISK, 2, 100_000, ""));
    let rows = tsv_to_rows_json(&tsv_of(&table));
    let out = ok(&json::parse(&format!(r#"{{"mode": "check", "model": {}, "existing_rows": {rows}}}"#, json_str(PICT_DISK))).unwrap());
    assert_eq!(json::get(&out, "verified"), Some(&Json::Bool(true)));
    assert_eq!(cov(&out, "missing"), 0);
    assert!(arr_of(&out, "missing").is_empty() && arr_of(&out, "invalid_rows").is_empty());
}

#[test]
fn missing_combinations_feed_back_as_existing_rows() {
    let model = uniform_model(5, 3);
    let check = ok(&json::parse(&format!(
        r#"{{"mode": "check", "model": {}, "existing_rows": [{{"P0": "v0", "P1": "v0", "P2": "v0", "P3": "v0", "P4": "v0"}}], "limit": 1000}}"#,
        json_str(&model)
    ))
    .unwrap());
    let missing = arr_of(&check, "missing");
    assert_eq!(missing.len() as u64, cov(&check, "missing"));
    assert_eq!(cov(&check, "missing"), 10 * 9 - 10);
    // Each missing combination is a partial row: generate keeps them all.
    let rows = json::to_string(&json::arr(missing.to_vec()));
    let out = ok(&json::parse(&format!(r#"{{"mode": "generate", "model": {}, "existing_rows": {rows}}}"#, json_str(&model))).unwrap());
    assert_eq!(u64_of(&out, "existing_rows"), 80);
}

/// Check mode against brute force: enumerate every valid row of small random
/// models, derive the coverable pairs/triples, and count what a random table
/// misses. Shares no code with covarr's tuple index or feasibility search.
#[test]
fn check_matches_brute_force_on_random_models() {
    let mut rng = 0x2545_f491_4f6c_dd1du64;
    let mut next = |n: usize| {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        (rng % n as u64) as usize
    };
    let mut checked = 0;
    for case in 0..150 {
        let k = 2 + next(4);
        let levels: Vec<usize> = (0..k).map(|_| 1 + next(4)).collect();
        let t = 2 + next(2).min(k - 2);
        let mut text: String = levels.iter().enumerate().map(|(i, &v)| format!("P{i}: {}\n", (0..v).map(|j| format!("v{j}")).collect::<Vec<_>>().join(", "))).collect();
        // Random forbidden pairs and implications, as PICT text, with their
        // meaning as closures over symbol rows.
        type Rule = Box<dyn Fn(&[usize]) -> bool>;
        let mut rules: Vec<Rule> = Vec::new();
        for _ in 0..next(4) {
            let (a, b) = (next(k), next(k));
            if a == b {
                continue;
            }
            let (x, y) = (next(levels[a]), next(levels[b]));
            if next(2) == 0 {
                text.push_str(&format!("NOT ([P{a}] = \"v{x}\" AND [P{b}] = \"v{y}\");\n"));
                rules.push(Box::new(move |r: &[usize]| !(r[a] == x && r[b] == y)));
            } else {
                text.push_str(&format!("IF [P{a}] = \"v{x}\" THEN [P{b}] <> \"v{y}\";\n"));
                rules.push(Box::new(move |r: &[usize]| r[a] != x || r[b] != y));
            }
        }
        // All rows and the valid ones.
        let total: usize = levels.iter().product();
        let decode = |mut i: usize| {
            let mut r = vec![0; k];
            for c in (0..k).rev() {
                r[c] = i % levels[c];
                i /= levels[c];
            }
            r
        };
        let valid: Vec<Vec<usize>> = (0..total).map(decode).filter(|r| rules.iter().all(|f| f(r))).collect();
        // A random table: some valid rows, some invalid, some partial.
        let n = next(8);
        let table: Vec<Vec<Option<usize>>> = (0..n)
            .map(|_| {
                let r = decode(next(total));
                r.iter().map(|&x| if next(12) == 0 { None } else { Some(x) }).collect()
            })
            .collect();
        let rows_json: Vec<String> = table
            .iter()
            .map(|r| {
                let cells: Vec<String> = r.iter().enumerate().filter_map(|(c, x)| x.map(|x| format!("\"P{c}\": \"v{x}\""))).collect();
                format!("{{{}}}", cells.join(", "))
            })
            .collect();
        let args = json::parse(&format!(
            r#"{{"mode": "check", "model": {}, "strength": {t}, "existing_rows": [{}], "limit": 1000}}"#,
            json_str(&text),
            rows_json.join(", ")
        ))
        .unwrap();
        let r = call(&args);
        if valid.is_empty() {
            assert!(r.is_error && r.summary.starts_with("no row satisfies the constraints"), "case {case}: {}", r.summary);
            continue;
        }
        assert!(!r.is_error, "case {case}: {}", r.summary);
        let out = r.structured.unwrap();
        schema::validate(output_schema(), &out).unwrap();
        // Brute force.
        let mut subsets = Vec::new();
        let mut stack = vec![(0usize, Vec::new())];
        while let Some((start, cur)) = stack.pop() {
            if cur.len() == t {
                subsets.push(cur);
                continue;
            }
            for c in start..k {
                let mut nxt = cur.clone();
                nxt.push(c);
                stack.push((c + 1, nxt));
            }
        }
        let mut coverable = BTreeSet::new();
        let mut all = 0;
        for s in &subsets {
            all += s.iter().map(|&c| levels[c]).product::<usize>();
            for r in &valid {
                coverable.insert((s.clone(), s.iter().map(|&c| r[c]).collect::<Vec<_>>()));
            }
        }
        let mut covered = BTreeSet::new();
        let mut invalid = Vec::new();
        let mut incomplete = Vec::new();
        for (i, r) in table.iter().enumerate() {
            if r.iter().any(Option::is_none) {
                incomplete.push(i as u64);
                continue;
            }
            let full: Vec<usize> = r.iter().map(|x| x.unwrap()).collect();
            if !rules.iter().all(|f| f(&full)) {
                invalid.push(i as u64);
                continue;
            }
            for s in &subsets {
                covered.insert((s.clone(), s.iter().map(|&c| full[c]).collect::<Vec<_>>()));
            }
        }
        let required = coverable.len() as u64;
        let missing = coverable.difference(&covered).count() as u64;
        assert_eq!(cov(&out, "required"), required, "case {case}\n{text}");
        assert_eq!(cov(&out, "missing"), missing, "case {case}\n{text}");
        assert_eq!(cov(&out, "excluded_by_constraints"), (all - coverable.len()) as u64, "case {case}");
        let got_invalid: Vec<u64> = arr_of(&out, "invalid_rows").iter().map(|r| u64_of(r, "index")).collect();
        let got_incomplete: Vec<u64> = arr_of(&out, "incomplete_rows").iter().map(|r| u64_of(r, "index")).collect();
        assert_eq!(got_invalid, invalid, "case {case}");
        assert_eq!(got_incomplete, incomplete, "case {case}");
        assert_eq!(json::get(&out, "verified"), Some(&Json::Bool(missing == 0 && invalid.is_empty() && incomplete.is_empty())));
        // Every listed missing combination is coverable and not covered.
        let listed: BTreeSet<(Vec<usize>, Vec<usize>)> = arr_of(&out, "missing")
            .iter()
            .map(|m| {
                let pairs = json::as_object(m).unwrap();
                let cols = pairs.iter().map(|(k, _)| k[1..].parse::<usize>().unwrap()).collect();
                let vals = pairs.iter().map(|(_, v)| json::as_str(v).unwrap()[1..].parse::<usize>().unwrap()).collect();
                (cols, vals)
            })
            .collect();
        assert_eq!(listed, coverable.difference(&covered).cloned().collect(), "case {case}");
        // Lower bound: the largest group of required combinations.
        let lb = subsets.iter().map(|s| coverable.iter().filter(|(c, _)| c == s).count()).max().unwrap_or(0);
        assert_eq!(u64_of(&out, "lower_bound"), lb as u64, "case {case}");
        // Generate with the same rows: it keeps them and closes the gaps
        // (re-verified in ok()), or names the first row that no valid row
        // extends.
        let mut g = args.clone();
        if let Json::Object(pairs) = &mut g {
            pairs.retain(|(k, _)| k != "limit");
            pairs[0].1 = json::s("generate");
        }
        let unkeepable = table.iter().position(|r| !valid.iter().any(|v| r.iter().zip(v).all(|(x, y)| x.is_none_or(|x| x == *y))));
        match unkeepable {
            None => {
                ok(&g);
            }
            Some(i) => {
                let r = call(&g);
                assert!(r.is_error && r.summary.starts_with(&format!("existing_rows[{i}] ")), "case {case}: {}", r.summary);
            }
        }
        checked += 1;
    }
    assert!(checked >= 100, "only {checked} satisfiable cases");
    println!("oracle: test_matrix check equals brute-force enumeration of every valid row on {checked} random constrained models (required, missing list, excluded, invalid and incomplete rows, lower bound), and generate keeps those rows and closes the gaps");
}

// ---------------------------------------------------------------------------
// Errors and warnings
// ---------------------------------------------------------------------------

#[test]
fn unsatisfiable_constraints_are_named() {
    let e = err(r#"{"mode": "generate", "parameters": {"A": [1, 2], "B": ["x", "y"]}, "constraints": ["[B] = \"x\"", "[A] = 1", "[A] = 2"]}"#);
    assert_eq!(
        e,
        "no row satisfies the constraints: these 2 contradict each other (removing any one of them makes a row possible): constraints[1]: [A] = 1 | constraints[2]: [A] = 2"
    );
    let e = err(r#"{"mode": "check", "model": "A: 1, 2\nB: x, y\n\nIF [A] = 1 THEN [B] = \"x\";\n[A] = 1;\n[B] = \"y\";", "existing_rows": []}"#);
    assert!(e.contains("these 3 contradict each other"), "{e}");
    assert!(e.contains("model line 4: IF [A] = 1 THEN [B] = \"x\";") && e.contains("model line 6: [B] = \"y\";"), "{e}");
    let e = err(r#"{"mode": "generate", "parameters": {"A": [1, 2]}, "constraints": ["[A] > 5"]}"#);
    assert_eq!(e, "no row satisfies the constraints: constraints[0]: [A] > 5 excludes every row on its own; fix or remove it");
}

#[test]
fn existing_rows_that_cannot_be_kept_are_explained() {
    let base = r#""parameters": {"OS": ["Linux", "macOS"], "Browser": ["Chrome", "Safari"]}, "constraints": ["IF [Browser] = \"Safari\" THEN [OS] = \"macOS\""]"#;
    let e = err(&format!(r#"{{"mode": "generate", {base}, "existing_rows": [{{"OS": "Linux", "Browser": "Chrome"}}, {{"OS": "Linux", "Browser": "Safari"}}]}}"#));
    assert_eq!(e, "existing_rows[1] breaks a constraint: constraints[0]: IF [Browser] = \"Safari\" THEN [OS] = \"macOS\"; fix or drop that row");
    let e = err(
        r#"{"mode": "generate", "parameters": {"A": [1, 2], "B": [1, 2], "C": [1, 2]}, "constraints": ["IF [A] = 1 THEN [C] = 1", "IF [B] = 1 THEN [C] = 2"], "existing_rows": [{"A": 1, "B": 1}]}"#,
    );
    assert!(e.starts_with("existing_rows[0] (A=1, B=1) cannot be completed"), "{e}");
}

#[test]
fn input_mistakes_get_specific_errors() {
    assert!(err(r#"{"mode": "generate"}"#).starts_with("describe the parameters"));
    assert!(err(r#"{"mode": "generate", "model": "A: 1", "parameters": {"A": [1]}}"#).contains("not both"));
    assert!(err(r#"{"mode": "check", "parameters": {"A": [1, 2]}}"#).contains("needs `existing_rows`"));
    assert!(err(r#"{"mode": "generate", "parameters": {}}"#).contains("`parameters` is empty"));
    assert_eq!(err(r#"{"mode": "generate", "parameters": {"A": "x"}}"#), "parameters.A: expected an array of values, got string");
    assert!(err(r#"{"mode": "generate", "parameters": {"A": ["x,y"]}}"#).starts_with("parameters.A[0]: value \"x,y\" contains ','"));
    assert!(err(r#"{"mode": "generate", "parameters": {"A": ["x", "y (2)"]}}"#).contains("`(weight)`"));
    assert!(err(r#"{"mode": "generate", "parameters": {"A: B": ["x"]}}"#).contains("contains ':'"));
    assert!(err(r#"{"mode": "generate", "parameters": {"A": ["x", "X"]}}"#).contains("duplicate value"));
    assert!(!call(&json::parse(r#"{"mode": "generate", "parameters": {"A": ["x", "X"]}, "case_sensitive": true}"#).unwrap()).is_error);
    assert_eq!(
        err(r#"{"mode": "check", "parameters": {"Browser": ["Chrome"]}, "existing_rows": [{}, {"Brwser": "Chrome"}]}"#),
        "existing_rows[1]: unknown parameter \"Brwser\" (parameters: \"Browser\")"
    );
    assert_eq!(
        err(r#"{"mode": "check", "parameters": {"Browser": ["Chrome", "Safari"]}, "existing_rows": [{"Browser": "Safri"}]}"#),
        "existing_rows[0].Browser: unknown value \"Safri\" (values: \"Chrome\", \"Safari\")"
    );
    assert!(err(r#"{"mode": "generate", "model": "A: 1, 2\nB 1, 2"}"#).starts_with("model line 2: expected `Name: value"));
    assert!(err(r#"{"mode": "generate", "parameters": {"A": [1]}, "constraints": ["[A] = 1;", "IF [Z] = 1 THEN [A] = 1;"]}"#).starts_with("constraints[1]: "));
    // Schema errors come from the server, before the handler.
    assert!(err(r#"{"mode": "generate", "parameters": {"A": [1]}, "strength": 5}"#).contains("strength"));
    assert!(err(r#"{"mode": "both", "parameters": {"A": [1]}}"#).contains("mode"));
}

#[test]
fn oversized_models_are_refused_with_a_way_out() {
    let e = err(&format!(r#"{{"mode": "generate", "model": {}, "strength": 4}}"#, json_str(&uniform_model(120, 6))));
    assert!(e.contains("value combinations (limit 20000000)") && e.contains("@ 3"), "{e}");
}

#[test]
fn constraint_mistakes_are_warned_about() {
    // A misspelled value is named where it is written; in a THEN part it
    // removes a value from every row, in an IF part it makes the constraint a
    // no-op.
    let out = ok_str(
        r#"{"mode": "generate", "parameters": {"OS": ["Linux", "macOS"], "Browser": ["Chrome", "Safari"]},
            "constraints": ["IF [OS] = \"Linux\" THEN [Browser] = \"Chorme\"", "IF [OS] = \"MacOS X\" THEN [Browser] = \"Safari\""]}"#,
    );
    let w: Vec<&str> = arr_of(&out, "warnings").iter().map(|w| json::as_str(w).unwrap()).collect();
    assert_eq!(
        w,
        [
            "constraints[0]: \"Chorme\" is not a value of [Browser]",
            "constraints[1]: \"MacOS X\" is not a value of [OS]",
            "OS=Linux can never appear: the constraints exclude it from every row (check the spelling of the values the constraints name)",
            "constraints[1]: IF [OS] = \"MacOS X\" THEN [Browser] = \"Safari\" excludes no row: it holds for every combination (is a value or parameter in its condition misspelled?)",
        ]
    );
    let r = call(&json::parse(
        r#"{"mode": "generate", "parameters": {"OS": ["Linux", "macOS"]}, "constraints": ["[OS] <> \"Linux\""]}"#,
    )
    .unwrap());
    assert!(r.summary.ends_with("Warning: OS=Linux can never appear: the constraints exclude it from every row (check the spelling of the values the constraints name)."), "{}", r.summary);
}

// ---------------------------------------------------------------------------
// Same answers as the covarr command line
// ---------------------------------------------------------------------------

fn cli_gen(model: &str, t: usize, moves: u64, seeds_tsv: Option<&str>) -> String {
    let mpath = scratch(&format!("m-{}.txt", model.len() ^ t << 20 ^ moves as usize));
    std::fs::write(&mpath, model).unwrap();
    let mut cmd = Command::new(covarr_bin());
    cmd.arg("gen").arg(&mpath).args(["-t", &t.to_string(), "--moves", &moves.to_string(), "--group-moves", &moves.to_string(), "--quiet"]);
    if let Some(s) = seeds_tsv {
        let spath = scratch(&format!("s-{}.tsv", s.len()));
        std::fs::write(&spath, s).unwrap();
        cmd.arg("--seeds").arg(spath);
    }
    let out = cmd.output().unwrap();
    assert!(out.status.success(), "covarr gen failed: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn generate_matches_covarr_gen() {
    let mut models: Vec<(String, usize, u64)> = vec![
        (PICT_DISK.into(), 2, 300_000),
        (PICT_DISK.into(), 3, 100_000),
        (COVARR_DOC.into(), 2, 100_000),
        (uniform_model(13, 3), 2, 500_000),
        (uniform_model(8, 2), 3, 300_000),
        (uniform_model(7, 3), 3, 200_000),
    ];
    for f in std::fs::read_dir(bench_dir()).unwrap() {
        let p = f.unwrap().path();
        if p.extension().is_some_and(|e| e == "model") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let t = if name.starts_with("c3") { 3 } else { 2 };
            models.push((std::fs::read_to_string(&p).unwrap(), t, 200_000));
        }
    }
    assert!(models.len() >= 10);
    for (model, t, moves) in &models {
        let out = ok(&gen_args(model, *t, *moves, ""));
        assert_eq!(tsv_of(&out), cli_gen(model, *t, *moves, None), "t={t}\n{model}");
    }
    // With seed rows (partial cells left empty).
    let seeds = "Type\tSize\tFile system\nMirror\t10\tFAT\nRAID-5\t\tNTFS\n";
    let out = ok(&gen_args(PICT_DISK, 2, 200_000, &format!(r#", "existing_rows": {}"#, tsv_to_rows_json(seeds))));
    assert_eq!(tsv_of(&out), cli_gen(PICT_DISK, 2, 200_000, Some(seeds)));
    println!(
        "oracle: test_matrix generate equals `covarr gen` byte for byte on {} models (PICT disk, covarr doc model, uniform t=2..3, covarr's constrained benchmark models) and with seed rows",
        models.len()
    );
}

#[test]
fn unconstrained_tables_pass_covarr_verify_as_certificates() {
    for (k, v, t) in [(13, 3, 2), (8, 2, 3), (6, 3, 3), (5, 2, 4)] {
        let out = ok(&gen_args(&uniform_model(k, v), t, 300_000, ""));
        let mut cert = format!("# devfacts test_matrix\nca {} {t} {k} {v}\n", u64_of(&out, "row_count"));
        for r in rows_of(&out) {
            cert.push_str(&r.iter().map(|c| &c[1..]).collect::<Vec<_>>().join(" "));
            cert.push('\n');
        }
        let path = scratch(&format!("cert-{k}-{v}-{t}.ca"));
        std::fs::write(&path, &cert).unwrap();
        let res = Command::new(covarr_bin()).arg("verify").arg(&path).output().unwrap();
        let text = String::from_utf8_lossy(&res.stdout);
        assert!(res.status.success() && text.starts_with("OK "), "{text}");
        // And the independent Python checker from covarr/tools, when Python is here.
        let py = Command::new("python3").arg(repo_root().join("crates/covarr/tools/verify_ca.py")).arg(&path).output();
        if let Ok(py) = py {
            assert!(py.status.success(), "verify_ca.py: {}{}", String::from_utf8_lossy(&py.stdout), String::from_utf8_lossy(&py.stderr));
        }
    }
    println!("oracle: test_matrix tables for t=2..4 pass `covarr verify` and covarr's independent Python verify_ca.py as certificates");
}

/// `covarr check` prints
/// `<n> rows: <i> violate constraints, <c> incomplete; <m> of <r> required <t>-way tuples missing (lower bound <lb> rows)`.
fn cli_check(model: &str, table: &str, t: usize) -> (BTreeMap<&'static str, u64>, bool) {
    let mpath = scratch(&format!("cm-{}.txt", model.len()));
    let tpath = scratch(&format!("ct-{}-{}.tsv", table.len(), t));
    std::fs::write(&mpath, model).unwrap();
    std::fs::write(&tpath, table).unwrap();
    let out = Command::new(covarr_bin()).arg("check").arg(&mpath).arg(&tpath).args(["-t", &t.to_string()]).output().unwrap();
    let text = String::from_utf8(out.stdout).unwrap();
    let line = text.lines().next().unwrap();
    let nums: Vec<u64> = line.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse().unwrap()).collect();
    // n, invalid, incomplete, missing, required, t, lower bound
    assert_eq!(nums.len(), 7, "{line}");
    let keys = ["rows", "invalid", "incomplete", "missing", "required", "t", "lower_bound"];
    (keys.iter().copied().zip(nums).collect(), out.status.code() == Some(0))
}

#[test]
fn check_matches_covarr_check() {
    let mut cases: Vec<(String, String, usize)> = Vec::new();
    for f in std::fs::read_dir(bench_dir()).unwrap() {
        let p = f.unwrap().path();
        if p.extension().is_some_and(|e| e == "model") {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let t = if name.starts_with("c3") { 3 } else { 2 };
            let model = std::fs::read_to_string(&p).unwrap();
            let table = std::fs::read_to_string(p.with_extension("tsv")).unwrap();
            // The table as given, without its last third, with a row cut short,
            // and at a higher strength.
            let lines: Vec<&str> = table.lines().collect();
            let short = lines[..lines.len() * 2 / 3].join("\n") + "\n";
            let mut cut = lines.clone();
            let partial = cut[1].rsplit_once('\t').unwrap().0.to_string() + "\t";
            cut[1] = &partial;
            let cut = cut.join("\n") + "\n";
            cases.push((model.clone(), table.clone(), t));
            cases.push((model.clone(), short, t));
            cases.push((model.clone(), cut, t));
            cases.push((model, table, t + 1));
        }
    }
    // A table with invalid rows for the PICT disk model.
    let bad = "Type\tSize\tFormat method\tFile system\tCluster size\tCompression\n\
               Single\t40000\tQuick\tFAT\t512\tOn\nMirror\t10\tSlow\tNTFS\t4096\tOff\nRAID-5\t40000\tQuick\tFAT32\t512\tOff\n";
    cases.push((PICT_DISK.into(), bad.into(), 2));
    assert!(cases.len() >= 10);
    for (model, table, t) in &cases {
        let (mut cli, cli_ok) = cli_check(model, table, *t);
        let out = ok(&json::parse(&format!(
            r#"{{"mode": "check", "model": {}, "strength": {t}, "existing_rows": {}}}"#,
            json_str(model),
            tsv_to_rows_json(table)
        ))
        .unwrap());
        let invalid: BTreeSet<u64> = arr_of(&out, "invalid_rows").iter().map(|r| u64_of(r, "index")).collect();
        if !invalid.is_empty() {
            // covarr check counts rows that break a constraint; this tool
            // does not, so compare `missing` with the table without them.
            let mut lines = table.lines().filter(|l| !l.trim().is_empty());
            let mut kept = format!("{}\n", lines.next().unwrap());
            for (i, l) in lines.enumerate() {
                if !invalid.contains(&(i as u64)) {
                    kept.push_str(l);
                    kept.push('\n');
                }
            }
            let (valid_only, _) = cli_check(model, &kept, *t);
            assert_eq!(valid_only["invalid"], 0);
            cli.insert("missing", valid_only["missing"]);
        }
        let ours = BTreeMap::from([
            ("rows", u64_of(&out, "row_count")),
            ("invalid", invalid.len() as u64),
            ("incomplete", arr_of(&out, "incomplete_rows").len() as u64),
            ("missing", cov(&out, "missing")),
            ("required", cov(&out, "required")),
            ("t", u64_of(&out, "strength")),
            ("lower_bound", u64_of(&out, "lower_bound")),
        ]);
        assert_eq!(ours, cli, "t={t}\n{table}");
        assert_eq!(json::get(&out, "verified"), Some(&Json::Bool(cli_ok)));
    }
    println!("oracle: test_matrix check equals `covarr check` on {} tables (covarr's benchmark tables, cut, truncated, at a higher strength, with invalid rows)", cases.len());
}

#[test]
fn rows_are_sym_indices_in_model_order() {
    // Sanity for the helpers above: a full factorial covers everything.
    let model = uniform_model(3, 2);
    let mut rows = Vec::new();
    for x in 0..8usize {
        rows.push(format!(r#"{{"P0": "v{}", "P1": "v{}", "P2": "v{}"}}"#, x >> 2 & 1, x >> 1 & 1, x & 1));
    }
    let out = ok(&json::parse(&format!(r#"{{"mode": "check", "model": {}, "strength": 3, "existing_rows": [{}]}}"#, json_str(&model), rows.join(","))).unwrap());
    assert_eq!((cov(&out, "required"), cov(&out, "missing")), (8, 0));
    let _: Sym = 0;
}
