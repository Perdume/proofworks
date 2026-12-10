//! The `secretmask` binary: exit codes, the --check report (recorded in
//! tests/expected/check.txt), masking modes, the map file, restore, errors.
//! Inputs are the app's fixture templates expanded into a temporary folder.
//!
//! `SECRETMASK_RECORD=1 cargo test -p secretmask --test cli` rewrites the record.

use secretmask::json::{self, Json};
use secretmask::samples;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The fixtures, expanded, in a fresh folder; with every (placeholder, value).
fn fixtures(tag: &str) -> (PathBuf, Vec<(String, String)>) {
    let dir = std::env::temp_dir().join(format!("secretmask-cli-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut pairs = Vec::new();
    for e in std::fs::read_dir(root().join("apps/secretmask/tests/fixtures")).unwrap() {
        let p = e.unwrap().path();
        let t = std::fs::read_to_string(&p).unwrap();
        pairs.extend(samples::pairs(&t));
        std::fs::write(dir.join(p.file_name().unwrap()), samples::expand(&t)).unwrap();
    }
    (dir, pairs)
}

fn run(dir: &Path, args: &[&str], stdin: &[u8]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_secretmask"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // a run that fails before it reads its input (a bad map) may close the
    // pipe first: that is its answer, not an error of the test
    if let Err(e) = c.stdin.take().unwrap().write_all(stdin) {
        assert_eq!(e.kind(), std::io::ErrorKind::BrokenPipe, "{e}");
    }
    c.wait_with_output().unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}
fn out(o: &Output) -> String {
    String::from_utf8(o.stdout.clone()).unwrap()
}
fn err(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn golden(file: &str, field: &str) -> String {
    let g = json::parse(
        &std::fs::read_to_string(root().join("apps/secretmask/tests/golden.json")).unwrap(),
    )
    .unwrap();
    let f = g
        .get("fixtures")
        .unwrap()
        .as_arr()
        .unwrap()
        .iter()
        .find(|f| f.get("file").and_then(Json::as_str) == Some(file))
        .unwrap();
    f.get(field).unwrap().as_str().unwrap().to_string()
}

fn no_secret_in(s: &str, pairs: &[(String, String)]) {
    for (ph, v) in pairs {
        // examples and edited values are shown in full by design, never in a report
        assert!(!s.contains(v.as_str()), "{ph} printed in full");
    }
}

#[test]
fn check_report_matches_the_record_and_fails() {
    let (dir, pairs) = fixtures("report");
    let o = run(&dir, &["--check", "."], b"");
    assert_eq!(code(&o), 1, "{}", err(&o));
    let report = out(&o);
    no_secret_in(&report, &pairs);
    assert!(
        err(&o).contains("진짜형 11건, 검증 불가 23건, 예시·변조 14건 → 실패"),
        "{}",
        err(&o)
    );
    let path = root().join("crates/secretmask/tests/expected/check.txt");
    if std::env::var_os("SECRETMASK_RECORD").is_some() {
        std::fs::write(&path, &report).unwrap();
    } else {
        assert_eq!(
            report,
            std::fs::read_to_string(&path).unwrap(),
            "rerun with SECRETMASK_RECORD=1 if intended"
        );
    }
}

#[test]
fn check_fails_only_on_real_form() {
    let (dir, _) = fixtures("fail");
    // documentation examples, placeholders, an edited token, a cut key: shown, passes
    let o = run(&dir, &["--check", "docs.md"], b"");
    assert_eq!(code(&o), 0, "{}{}", out(&o), err(&o));
    assert_eq!(out(&o).lines().count(), 7);
    assert!(
        out(&o).lines().all(|l| l.contains(" 예시·변조 ")),
        "{}",
        out(&o)
    );
    // only unverifiable formats: fail by default, pass with --fail-on valid
    assert_eq!(code(&run(&dir, &["--check", "k8s.yaml"], b"")), 1);
    assert_eq!(
        code(&run(
            &dir,
            &["--check", "--fail-on", "valid", "k8s.yaml"],
            b""
        )),
        0
    );
    assert_eq!(
        code(&run(
            &dir,
            &["--check", "--fail-on", "valid", "deploy.env"],
            b""
        )),
        1
    );
    assert_eq!(
        code(&run(&dir, &["--check", "--fail-on", "any", "docs.md"], b"")),
        1
    );
    // a clean file
    std::fs::write(
        dir.join("clean.txt"),
        "nothing to see: API_TIMEOUT=30, password: required\n",
    )
    .unwrap();
    let o = run(&dir, &["--check", "clean.txt"], b"");
    assert_eq!((code(&o), out(&o).as_str()), (0, ""));
    assert!(err(&o).contains("찾지 못했어요"));
    // standard input
    let env = std::fs::read(dir.join("deploy.env")).unwrap();
    let o = run(&dir, &["--check", "-"], &env);
    assert_eq!(code(&o), 1);
    assert!(
        out(&o).starts_with("-:3:29: 검증 불가 DB 접속 비밀번호 ********"),
        "{}",
        out(&o)
    );
}

#[test]
fn check_json_counts_and_skips_binary_files() {
    let (dir, pairs) = fixtures("json");
    std::fs::write(dir.join("blob.bin"), [0u8, 1, 2, 3, b'g', b'h', b'p', b'_']).unwrap();
    let o = run(&dir, &["--check", "--json", "."], b"");
    assert_eq!(code(&o), 1);
    no_secret_in(&out(&o), &pairs);
    // One JSON line per file with secrets (CLI.md).
    let text = out(&o);
    let files: Vec<Json> = text.lines().map(|l| json::parse(l).unwrap()).collect();
    assert_eq!(files.len(), 7);
    assert!(
        files
            .iter()
            .any(|f| f.get("ok").and_then(Json::as_bool) == Some(false))
    );
    let all: Vec<&Json> = files
        .iter()
        .flat_map(|f| f.get("findings").unwrap().as_arr().unwrap())
        .collect();
    let n = |sev| {
        all.iter()
            .filter(|x| x.get("severity").and_then(Json::as_str) == Some(sev))
            .count()
    };
    assert_eq!((n("high"), n("medium"), n("low")), (11, 23, 14));
    let f0 = files[0].get("findings").unwrap().as_arr().unwrap()[0].clone();
    assert!(
        f0.get("rule")
            .and_then(Json::as_str)
            .unwrap()
            .starts_with("secretmask/")
    );
    assert_eq!(f0.get("line").and_then(Json::as_usize), Some(1));
    assert_eq!(f0.get("kind").and_then(Json::as_str), Some("url_password"));
    assert!(err(&o).contains("이진 파일 1개 건너뜀"), "{}", err(&o));
}

#[test]
fn mask_modes_match_the_page() {
    let (dir, pairs) = fixtures("modes");
    let log = std::fs::read(dir.join("app.log")).unwrap();
    let o = run(&dir, &[], &log);
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert_eq!(
        samples::templatize(&out(&o), &pairs),
        golden("app.log", "partial")
    );
    assert!(
        err(&o).contains("13건을 가렸어요. 예시·변조로 보이는 4건은 그대로 두었어요"),
        "{}",
        err(&o)
    );
    let o = run(&dir, &["--mode", "full", "app.log"], b"");
    assert_eq!(
        samples::templatize(&out(&o), &pairs),
        golden("app.log", "full")
    );
    // --mask-invalid hides the examples too
    let o = run(&dir, &["--mask-invalid", "docs.md"], b"");
    assert!(
        !out(&o).contains("EXAMPLE") && !out(&o).contains("MIIEpAIBAAKCAQEA"),
        "{}",
        out(&o)
    );
    // -o, and a byte order mark kept
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(&log);
    std::fs::write(dir.join("bom.log"), &bom).unwrap();
    let o = run(&dir, &["bom.log", "-o", "safe.log"], b"");
    assert_eq!(code(&o), 0);
    let safe = std::fs::read(dir.join("safe.log")).unwrap();
    assert!(safe.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert_eq!(
        samples::templatize(std::str::from_utf8(&safe[3..]).unwrap(), &pairs),
        golden("app.log", "partial")
    );
}

#[test]
fn token_mode_map_restore_and_continue() {
    let (dir, pairs) = fixtures("token");
    let o = run(
        &dir,
        &["--map", "map.json", "app.log", "-o", "safe.log"],
        b"",
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    assert!(
        err(&o).contains("대응표: map.json (13개, 외부에 보내지 마세요)"),
        "{}",
        err(&o)
    );
    let safe = std::fs::read_to_string(dir.join("safe.log")).unwrap();
    assert_eq!(
        samples::templatize(&safe, &pairs),
        golden("app.log", "token")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("map.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o077, 0, "map readable by others: {mode:o}");
    }
    let o = run(&dir, &["--restore", "map.json", "safe.log"], b"");
    assert_eq!(
        out(&o),
        std::fs::read_to_string(dir.join("app.log")).unwrap()
    );
    assert!(err(&o).contains("13곳을 원래 값으로 되돌렸어요"));
    // a reply from a chat: escaped and spaced tokens restore, unknown ones stay
    let reply = "Rotate \\[GITHUB_TOKEN_1\\] and [SLACK_TOKEN 1]; [GITHUB_TOKEN_9] is not ours.";
    let o = run(&dir, &["--restore", "map.json"], reply.as_bytes());
    let r = out(&o);
    assert!(
        r.starts_with("Rotate ghp_")
            && r.contains(" and xoxb-")
            && r.ends_with("[GITHUB_TOKEN_9] is not ours."),
        "{r}"
    );
    assert!(
        err(&o).contains("2곳을") && err(&o).contains("대응표에 없는 표시 1개"),
        "{}",
        err(&o)
    );
    // the same map continues: a new token gets number 2, a known one keeps 1
    let o = run(&dir, &["--map", "map.json", "deploy.env"], b"");
    assert!(
        out(&o).contains("GITHUB_TOKEN=[GITHUB_TOKEN_2]"),
        "{}",
        out(&o)
    );
    let again = run(&dir, &["--map", "map.json", "app.log"], b"");
    assert_eq!(out(&again), safe);
    let o = run(
        &dir,
        &["--restore", "map.json"],
        (out(&again) + &out(&o)).as_bytes(),
    );
    assert_eq!(code(&o), 0);
    assert!(out(&o).contains(&std::fs::read_to_string(dir.join("deploy.env")).unwrap()));
}

#[test]
fn personal_data_with_pii() {
    let (dir, pairs) = fixtures("pii");
    let o = run(
        &dir,
        &[
            "--pii",
            "--mode",
            "token",
            "--map",
            "m.json",
            "traceback.txt",
        ],
        b"",
    );
    assert_eq!(code(&o), 0, "{}", err(&o));
    let masked = out(&o);
    assert_eq!(
        samples::templatize(&masked, &pairs),
        golden("traceback.txt", "token")
    );
    assert!(
        masked.contains("[이름_1] 과장 ([전화번호_1], [이메일_1])"),
        "{masked}"
    );
    let o = run(&dir, &["--restore", "m.json"], masked.as_bytes());
    assert_eq!(
        out(&o),
        std::fs::read_to_string(dir.join("traceback.txt")).unwrap()
    );
    // without --pii, personal data stays
    assert!(out(&run(&dir, &["traceback.txt"], b"")).contains("010-3456-7890"));
}

#[test]
fn json_mask_output() {
    let (dir, pairs) = fixtures("jsonmask");
    let o = run(&dir, &["--json", "docs.md"], b"");
    let j = json::parse(&out(&o)).unwrap();
    assert_eq!(j.get("masked").and_then(Json::as_usize), Some(0));
    let f = j.get("findings").unwrap().as_arr().unwrap();
    assert_eq!(f.len(), 7);
    assert!(
        f.iter()
            .all(|x| x.get("masked").and_then(Json::as_bool) == Some(false))
    );
    let o = run(&dir, &["--json", "deploy.env"], b"");
    no_secret_in(&out(&o), &pairs);
}

#[test]
fn errors_exit_2() {
    let (dir, _) = fixtures("errors");
    for args in [
        &["--mode", "token", "app.log"][..],
        &["--mode", "nope"],
        &["--frobnicate"],
        &["missing.txt"],
        &["--check"],
        &["--check", "missing-dir"],
        &["--fail-on", "sometimes", "--check", "."],
        &["--map", "m.json", "--mode", "full", "app.log"],
        &["app.log", "deploy.env"],
    ] {
        let o = run(&dir, args, b"");
        assert_eq!(code(&o), 2, "{args:?}: {}", err(&o));
        assert!(err(&o).starts_with("secretmask: "), "{args:?}: {}", err(&o));
    }
    std::fs::write(dir.join("bad.json"), "{\"not\":\"a map\"}").unwrap();
    let o = run(&dir, &["--restore", "bad.json"], b"x");
    assert_eq!(code(&o), 2);
    assert!(err(&o).contains("not a secretmask map"), "{}", err(&o));
    let o = run(&dir, &["--help"], b"");
    assert_eq!(code(&o), 0);
    assert!(out(&o).contains("--check"));
}
