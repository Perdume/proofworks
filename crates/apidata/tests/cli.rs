//! The command line writes what the library (and so the web page) writes, and keeps the
//! exit status promises of CLI.md.

mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use apidata::json::{self, Json};
use apidata::{Input, Target};
use common::{expect_json, inputs, opts, scenarios};

struct Run {
    code: i32,
    out: Vec<u8>,
    err: String,
}

impl Run {
    fn text(&self) -> String {
        String::from_utf8(self.out.clone()).unwrap()
    }
}

fn run_in(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Run {
    let mut c = Command::new(env!("CARGO_BIN_EXE_apidata"));
    c.args(args).current_dir(dir).stdout(Stdio::piped()).stderr(Stdio::piped());
    c.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    let mut child = c.spawn().unwrap();
    if let Some(b) = stdin {
        use std::io::Write;
        let mut i = child.stdin.take().unwrap();
        i.write_all(b).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    Run { code: o.status.code().unwrap(), out: o.stdout, err: String::from_utf8(o.stderr).unwrap() }
}

/// A fresh scratch folder for one test.
fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("apidata-cli-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn names(dir: &Path) -> Vec<String> {
    inputs(dir).into_iter().map(|(n, _)| n).collect()
}

fn lib_bytes(dir: &Path, opts: &str) -> (String, Vec<u8>) {
    let ins = inputs(dir);
    let files: Vec<(String, &[u8])> = ins.iter().map(|(n, b)| (n.clone(), b.as_slice())).collect();
    let names: Vec<String> = ins.iter().map(|(n, _)| n.clone()).collect();
    apidata::wasm::convert_json(&files, &names, opts).unwrap()
}

#[test]
fn help_version_and_usage_errors() {
    let here = std::env::temp_dir();
    let r = run_in(&here, &["--help"], None);
    let help = r.text();
    assert_eq!(r.code, 0);
    assert!(help.contains("usage") && help.contains("Exit status") && help.contains("apidata convert"), "{help}");
    let r = run_in(&here, &["-V"], None);
    assert_eq!((r.code, r.text()), (0, String::from("apidata 0.1.0\n")));
    let weather = common::data().join("weather/in/단기예보.json");
    let w = weather.to_str().unwrap();
    for (args, says) in [
        (vec!["convert", "--to", "pdf", w], "--to takes xlsx or csv"),
        (vec!["check", "--drop", "x", w], "--drop is an option of convert"),
        (vec!["check", "-o", "x.xlsx", w], "-o is an option of convert"),
        (vec!["convert", "--explode", "--join", ",", w], "one at a time"),
        (vec!["convert", "--bogus", w], "unknown option"),
        (vec!["convert", "--opts", "[1", w], "--opts is not a JSON object"),
        (vec!["convert", "--path"], "--path needs a value"),
        (vec!["frob", w], "unknown command"),
        (vec!["convert", "없는파일.json"], "cannot read"),
    ] {
        let r = run_in(&here, &args, None);
        assert_eq!(r.code, 2, "{args:?}: {}", r.err);
        assert!(r.err.contains(says), "{args:?}: {}", r.err);
        assert!(r.out.is_empty(), "{args:?}");
    }
}

#[test]
fn convert_writes_the_page_file() {
    let tmp = scratch("convert");
    let mut n = 0;
    for dir in scenarios() {
        let (o, j) = opts(&dir);
        let ins = dir.join("in");
        let files = names(&dir);
        let (meta, want) = lib_bytes(&dir, &o);
        let target = j.get("target").and_then(Json::as_str).unwrap();
        // the page's options, as the page sends them
        let out_a = tmp.join(format!("a.{target}"));
        let mut args = vec!["convert", "--json", "--opts", o.as_str(), "-o", out_a.to_str().unwrap()];
        args.extend(files.iter().map(String::as_str));
        let r = run_in(&ins, &args, None);
        let ok = expect_json(&dir).get("ok").and_then(Json::as_bool).unwrap();
        assert_eq!(r.code, if ok { 0 } else { 1 }, "{dir:?}: {}", r.err);
        assert_eq!(r.text(), format!("{meta}\n"), "{dir:?}");
        assert_eq!(std::fs::read(&out_a).unwrap(), want, "{dir:?}");
        // the same choices as named options
        let out_b = tmp.join(format!("b.{target}"));
        let mut args = vec!["convert", "--to", target, "-o", out_b.to_str().unwrap()];
        let join = j.get("join").and_then(Json::as_str).unwrap_or(";").to_string();
        if j.get("arrays").and_then(Json::as_str) == Some("join") {
            args.extend(["--join", join.as_str()]);
        }
        args.extend(files.iter().map(String::as_str));
        let r = run_in(&ins, &args, None);
        assert_eq!(r.code, if ok { 0 } else { 1 }, "{dir:?}: {}", r.err);
        assert!(r.out.is_empty(), "{dir:?}: the summary goes to standard error");
        assert!(r.err.contains("apidata: ") && r.err.contains(" 씀: "), "{dir:?}: {}", r.err);
        assert_eq!(std::fs::read(&out_b).unwrap(), want, "{dir:?}");
        n += 1;
    }
    std::fs::remove_dir_all(&tmp).ok();
    assert!(n >= 8);
}

#[test]
fn json_summary_and_named_options() {
    let tmp = scratch("json");
    let dir = common::data().join("festivals");
    let ins = dir.join("in");
    let out = tmp.join("행사.xlsx");
    let r = run_in(
        &ins,
        &[
            "convert",
            "--json",
            "--join",
            " | ",
            "--drop",
            "place.addr.zip",
            "--text",
            "fee",
            "-o",
            out.to_str().unwrap(),
            "행사목록.json",
        ],
        None,
    );
    assert_eq!(r.code, 0, "{}", r.err);
    let j = json::parse(r.text().trim_end()).unwrap();
    assert_eq!(j.get("ok").and_then(Json::as_bool), Some(true));
    let input = j.get("input").and_then(Json::as_array).unwrap();
    assert_eq!(input.len(), 1);
    assert_eq!(input[0].as_str(), Some("행사목록.json"));
    assert_eq!(j.get("dropped").and_then(Json::as_array).map(|a| a.len()), Some(1));
    let fee = j
        .get("columns")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .find(|c| c.get("name").and_then(Json::as_str) == Some("fee"))
        .unwrap();
    assert_eq!(fee.get("kind").and_then(Json::as_str), Some("text"));
    assert_eq!(fee.get("forced").and_then(Json::as_bool), Some(true));
    for f in j.get("findings").and_then(Json::as_array).unwrap() {
        assert!(f.get("rule").and_then(Json::as_str).unwrap().starts_with("apidata/"));
    }
    // the same file as the library writes for these settings
    let bytes = std::fs::read(ins.join("행사목록.json")).unwrap();
    let settings = apidata::Settings {
        arrays: apidata::treeflat::Arrays::Join(String::from(" | ")),
        drops: vec![String::from("place.addr.zip")],
        as_text: vec![String::from("fee")],
        ..Default::default()
    };
    let c = apidata::convert(&[Input { name: "행사목록.json", bytes: &bytes }], &settings);
    assert_eq!(std::fs::read(&out).unwrap(), apidata::write(&c, Target::Xlsx).bytes);
    // a column that is not there is a note, not an error
    let r = run_in(&ins, &["convert", "--drop", "없는열", "-o", out.to_str().unwrap(), "행사목록.json"], None);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.err.contains("없는열") && r.err.contains("apidata/unknown-column"), "{}", r.err);
    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn check_reads_each_answer() {
    let dir = common::data().join("page-error");
    let r = run_in(&dir.join("in"), &["check", "--json", "버스도착_1.xml", "버스도착_2.xml"], None);
    assert_eq!(r.code, 1, "{}", r.err);
    let lines: Vec<Json> = r.text().lines().map(|l| json::parse(l).unwrap()).collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0].get("ok").and_then(Json::as_bool), Some(true));
    assert_eq!(lines[0].get("input").and_then(Json::as_str), Some("버스도착_1.xml"));
    assert!(lines[0].get("records").and_then(Json::as_usize).unwrap() > 0);
    assert_eq!(lines[1].get("ok").and_then(Json::as_bool), Some(false));
    let e = lines[1].get("api_error").unwrap();
    assert_eq!(e.get("code").and_then(Json::as_str), Some("23"));
    assert!(e.get("explain").and_then(Json::as_str).unwrap().contains("1초"));
    let rules: Vec<&str> = lines[1]
        .get("findings")
        .and_then(Json::as_array)
        .unwrap()
        .iter()
        .filter_map(|f| f.get("rule").and_then(Json::as_str))
        .collect();
    assert!(rules.contains(&"apidata/api-error"), "{rules:?}");
    // in words: the list, the columns and why a column stays text
    let r = run_in(&common::data().join("apt-pages/in"), &["check", "아파트매매_p1.xml"], None);
    assert_eq!(r.code, 0, "{}", r.err);
    let t = r.text();
    assert!(
        t.contains("형식: XML") && t.contains("목록: response.body.items.item") && t.contains("머리 정보: totalCount"),
        "{t}"
    );
    assert!(t.contains("글자 (") && t.contains("숫자"), "{t}");
    // an EUC-KR answer is decoded
    let r = run_in(&common::data().join("euc-kr/in"), &["check", "측정소별_실시간.xml"], None);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(r.text().contains("apidata/decoded-cp949"), "{}", r.text());
}

#[test]
fn no_table_and_broken_answers() {
    let tmp = scratch("empty");
    let empty = br#"{"response":{"header":{"resultCode":"00","resultMsg":"NORMAL SERVICE."},"body":{"items":"","numOfRows":10,"pageNo":1,"totalCount":0}}}"#;
    std::fs::write(tmp.join("빈결과.json"), empty).unwrap();
    // read fine: the answer simply holds no records
    let r = run_in(&tmp, &["check", "--json", "빈결과.json"], None);
    assert_eq!(r.code, 0, "{}", r.err);
    // nothing to write: exit 1 and no file
    let r = run_in(&tmp, &["convert", "빈결과.json"], None);
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.err.contains("표로 만들 내용이 없어"), "{}", r.err);
    assert!(!tmp.join("빈결과.xlsx").exists());
    // an HTML error page instead of an answer
    std::fs::write(tmp.join("page.json"), "<!DOCTYPE html><html><body>Service Unavailable</body></html>").unwrap();
    let r = run_in(&tmp, &["check", "page.json"], None);
    assert_eq!(r.code, 1, "{}", r.err);
    // a gateway error with a key that is not registered
    let key = b"<OpenAPI_ServiceResponse><cmmMsgHeader><errMsg>SERVICE ERROR</errMsg><returnAuthMsg>SERVICE_KEY_IS_NOT_REGISTERED_ERROR</returnAuthMsg><returnReasonCode>30</returnReasonCode></cmmMsgHeader></OpenAPI_ServiceResponse>";
    std::fs::write(tmp.join("key.xml"), key).unwrap();
    let r = run_in(&tmp, &["check", "key.xml"], None);
    assert_eq!(r.code, 1, "{}", r.err);
    assert!(r.text().contains("API 오류 30"), "{}", r.text());
    std::fs::remove_dir_all(&tmp).ok();
}

#[test]
fn standard_input_output_and_default_names() {
    let tmp = scratch("io");
    let dir = common::data().join("weather");
    let (name, bytes) = inputs(&dir).remove(0);
    // - in, - out
    let r = run_in(&tmp, &["convert", "--to", "csv", "-o", "-"], Some(&bytes));
    assert_eq!(r.code, 0, "{}", r.err);
    let c = apidata::convert(&[Input { name: "-", bytes: &bytes }], &apidata::Settings::default());
    assert_eq!(r.out, apidata::write(&c, Target::Csv).bytes);
    assert!(r.err.contains("표준출력"), "{}", r.err);
    // without -o: the first file's name, in the current folder
    std::fs::write(tmp.join(&name), &bytes).unwrap();
    std::fs::write(tmp.join("둘째.json"), &bytes).unwrap();
    let r = run_in(&tmp, &["convert", &name], None);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(tmp.join("단기예보.xlsx").exists());
    let r = run_in(&tmp, &["convert", "--to", "csv", &name, "둘째.json"], None);
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(tmp.join("단기예보 외 1개.csv").exists());
    // standard input has no name to borrow
    let r = run_in(&tmp, &["convert"], Some(&bytes));
    assert_eq!(r.code, 0, "{}", r.err);
    assert!(tmp.join("공공데이터.xlsx").exists());
    std::fs::remove_dir_all(&tmp).ok();
}
