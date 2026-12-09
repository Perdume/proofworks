//! wheel_compat:
//! - oracle: wheeltags' corpus (research/wheeltags: packaging 26.3 and pip
//!   26.3 on real PyPI wheel names) through the tool as JSON arguments: file
//!   names parsed as packaging parses them; 2,336 real tag strings in every
//!   recorded environment (machines and pip --platform option sets) ranked
//!   as pip ranks them; the wheel `pip install --dry-run` picks.
//! - documented: the traps in the tool description and README.
mod common;

use common::{arr_of, b, bool_of, get, obj, ok, s, str_of, strings, Json};

const FILENAMES: &str = include_str!("../../wheeltags/tests/data/filenames.tsv");
const CHECK: &str = include_str!("../../wheeltags/tests/data/check.tsv");
const PIP_E2E: &str = include_str!("../../wheeltags/tests/data/pip_e2e.tsv");

/// The corpus escapes: `\\` and `\u{X}`.
fn unesc(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('\\') => out.push('\\'),
            Some('u') => {
                assert_eq!(it.next(), Some('{'));
                let hex: String = it.by_ref().take_while(|&c| c != '}').collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap());
            }
            other => panic!("bad escape {other:?} in {s:?}"),
        }
    }
    out
}

fn rows(data: &str) -> Vec<Vec<&str>> {
    data.lines().filter(|l| !l.starts_with('#')).map(|l| l.split('\t').collect()).collect()
}

/// One server for many calls; every 10th result is checked against the
/// output schema (common::call checks them all, at the cost of a server per
/// call).
struct Caller {
    server: mcpserve::Server,
    schema: Json,
    calls: usize,
}

impl Caller {
    fn new() -> Self {
        let server = devfacts::server();
        let schema = server.tools().iter().find(|t| t.name == "wheel_compat").unwrap().output_schema.clone().unwrap();
        Caller { server, schema, calls: 0 }
    }

    fn call(&mut self, args: Json) -> Json {
        let r = self.server.call("wheel_compat", &args).unwrap();
        assert!(!r.is_error, "tool error: {}", r.summary);
        let v = r.structured.unwrap();
        if self.calls % 10 == 0 {
            if let Err(e) = mcpserve::schema::validate(&self.schema, &v) {
                panic!("schema: {e}\n{}", mcpserve::json::to_string(&v));
            }
        }
        self.calls += 1;
        v
    }
}

fn opt_str(v: &Json, key: &str) -> String {
    match get(v, key) {
        Some(Json::String(t)) => t.clone(),
        _ => "-".to_string(),
    }
}

fn num(v: &Json, key: &str) -> Option<usize> {
    match get(v, key) {
        Some(Json::Number(x)) => Some(*x as usize),
        _ => None,
    }
}

/// Machine arguments from a check.tsv / pip.tsv environment row.
fn env_args(kind: &str, python: &str, implementation: &str, abis: &str, platform: &str) -> Vec<(&'static str, Json)> {
    let mut a = Vec::new();
    if kind == "pip" {
        a.push(("pip", b(true)));
        a.push(("platform", strings(&platform.split(',').collect::<Vec<_>>())));
        if implementation != "-" {
            a.push(("implementation", s(implementation)));
        }
    } else {
        a.push(("platform", s(platform)));
        a.push(("implementation", s(implementation)));
    }
    a.push(("python", s(python)));
    if abis != "-" {
        a.push(("abis", strings(&abis.split(',').collect::<Vec<_>>())));
    }
    a
}

#[test]
fn file_names_through_the_tool() {
    let mut c = Caller::new();
    let rows = rows(FILENAMES);
    let mut bad = Vec::new();
    let mut valid = 0;
    for chunk in rows.chunks(1000) {
        let names: Vec<String> = chunk.iter().map(|r| unesc(r[0])).collect();
        let mut args = vec![("python", s("3.12")), ("platform", s("manylinux_2_28_x86_64"))];
        args.push(("wheels", strings(&names.iter().map(String::as_str).collect::<Vec<_>>())));
        let v = c.call(obj(args));
        let results = arr_of(&v, "results");
        assert_eq!(results.len(), chunk.len());
        for (r, got) in chunk.iter().zip(results) {
            let input = unesc(r[0]);
            assert_eq!(str_of(got, "input"), input);
            if input.contains(['/', '\\']) {
                // The tool reads the last path component, the engine the whole string.
                continue;
            }
            match r[1] {
                "ERR" => {
                    if bool_of(got, "valid") {
                        bad.push(format!("{input:?}: tool accepts, packaging rejects ({})", r[2]));
                    } else if str_of(get(got, "error").unwrap(), "kind") != r[2] {
                        bad.push(format!("{input:?}: error kind {:?}, packaging {}", get(got, "error"), r[2]));
                    }
                }
                _ => {
                    if !bool_of(got, "valid") {
                        bad.push(format!("{input:?}: tool rejects {:?}, packaging accepts", get(got, "error")));
                        continue;
                    }
                    valid += 1;
                    let build = match opt_str(got, "build").as_str() {
                        "-" => "-".to_string(),
                        bd => {
                            let digits = bd.len() - bd.trim_start_matches(|c: char| c.is_ascii_digit()).len();
                            format!("{},{}", &bd[..digits], &bd[digits..])
                        }
                    };
                    let mut tags: Vec<String> =
                        arr_of(got, "tags").iter().map(|t| if let Json::String(x) = t { x.clone() } else { panic!() }).collect();
                    tags.sort();
                    let have = [opt_str(got, "name"), opt_str(got, "version"), build, tags.join(",")];
                    let want = [unesc(r[2]), unesc(r[3]), unesc(r[4]), unesc(r[5])];
                    if have != want {
                        bad.push(format!("{input:?}: {have:?} != packaging {want:?}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad[..bad.len().min(20)].join("\n"));
    println!(
        "oracle: wheel_compat file names == packaging 26.3 parse_wheel_filename on {} names ({valid} valid) through the tool",
        rows.len()
    );
}

#[test]
fn every_tag_string_in_every_environment() {
    let mut c = Caller::new();
    let rows = rows(CHECK);
    assert_eq!(rows[0][0], "tags");
    let tag_strings: Vec<&str> = rows[0][1].split(' ').collect();
    let wheels: Vec<String> = tag_strings.iter().map(|t| format!("x-1-{t}.whl")).collect();
    let mut bad = Vec::new();
    let (mut cells, mut installable, mut calls) = (0, 0, 0);
    for r in &rows[1..] {
        let want: Vec<&str> = r[5].split(' ').collect();
        assert_eq!(want.len(), wheels.len());
        for (k, chunk) in wheels.chunks(1000).enumerate() {
            let mut args = env_args(r[0], r[1], r[2], r[3], r[4]);
            args.push(("wheels", strings(&chunk.iter().map(String::as_str).collect::<Vec<_>>())));
            args.push(("top_tags", common::n(0)));
            let v = c.call(obj(args));
            calls += 1;
            for (j, got) in arr_of(&v, "results").iter().enumerate() {
                let i = k * 1000 + j;
                cells += 1;
                let have = match (get(got, "installable"), num(got, "rank")) {
                    (Some(Json::Bool(true)), Some(rank)) => {
                        installable += 1;
                        (rank - 1).to_string()
                    }
                    (Some(Json::Bool(false)), None) => {
                        assert!(!arr_of(got, "reasons").is_empty(), "{}: refused without a reason", wheels[i]);
                        "-".to_string()
                    }
                    other => panic!("{}: {other:?}", wheels[i]),
                };
                if have != want[i] {
                    bad.push(format!("{} {} {} {} {}: tool {have}, pip {}", r[0], r[1], r[2], r[4], tag_strings[i], want[i]));
                }
            }
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad[..bad.len().min(20)].join("\n"));
    println!(
        "oracle: wheel_compat rank == pip 26.3 priority on {} real PyPI tag strings x {} environments ({cells} verdicts, {installable} installable; {calls} calls)",
        tag_strings.len(),
        rows.len() - 1
    );
}

#[test]
fn the_wheel_pip_install_picks() {
    let mut c = Caller::new();
    let rows = rows(PIP_E2E);
    let mut bad = Vec::new();
    for r in &rows {
        let words: Vec<&str> = r[0].split(' ').collect();
        let mut args = vec![("pip", b(true))];
        let mut platforms = Vec::new();
        let mut abis = Vec::new();
        for w in words.chunks(2) {
            match w[0] {
                "--python-version" => args.push(("python", s(w[1]))),
                "--implementation" => args.push(("implementation", s(w[1]))),
                "--abi" => abis.push(w[1]),
                "--platform" => platforms.push(w[1]),
                other => panic!("{other}"),
            }
        }
        args.push(("platform", strings(&platforms)));
        if !abis.is_empty() {
            args.push(("abis", strings(&abis)));
        }
        args.push(("wheels", strings(&r[1].split(' ').collect::<Vec<_>>())));
        let v = c.call(obj(args));
        let projects = arr_of(&v, "projects");
        assert_eq!(projects.len(), 1, "{}", r[0]);
        let got = opt_str(&projects[0], "chosen");
        if got != r[2] {
            bad.push(format!("{} [{}]: tool picks {got}, pip picked {}", r[0], r[1], r[2]));
        }
    }
    assert!(bad.is_empty(), "{} differ:\n{}", bad.len(), bad.join("\n"));
    println!("oracle: wheel_compat chosen == the wheel pip 26.3 install --dry-run picks in {} scenarios", rows.len());
}

// ---------------------------------------------------------------------------
// The documented traps
// ---------------------------------------------------------------------------

fn result<'a>(v: &'a Json, i: usize) -> &'a Json {
    &arr_of(v, "results")[i]
}

fn codes(r: &Json) -> Vec<String> {
    arr_of(r, "reasons").iter().map(|x| str_of(x, "code").to_string()).collect()
}

#[test]
fn documented_traps() {
    // glibc: a manylinux_2_28 wheel needs glibc 2.28; CentOS 7 has 2.17.
    let numpy = [
        "numpy-2.3.0-cp312-cp312-manylinux_2_28_x86_64.whl",
        "numpy-2.3.0-cp312-cp312-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
    ];
    let v = ok("wheel_compat", obj(vec![("wheels", strings(&numpy)), ("python", s("3.12")), ("platform", s("manylinux2014_x86_64"))]));
    assert_eq!(codes(result(&v, 0)), ["glibc_too_old"]);
    assert_eq!(get(result(&v, 1), "installable"), Some(&Json::Bool(true)));
    assert_eq!(str_of(&arr_of(&v, "projects")[0], "chosen"), numpy[1]);

    // pip --platform is literal: manylinux_2_28 does not take a manylinux_2_17 wheel.
    let v = ok(
        "wheel_compat",
        obj(vec![("wheels", strings(&numpy[1..])), ("python", s("3.12")), ("platform", s("manylinux_2_28_x86_64")), ("pip", b(true))]),
    );
    assert!(codes(result(&v, 0)).iter().all(|c| c == "pip_literal"), "{:?}", codes(result(&v, 0)));
    // ... while a real glibc 2.28 machine takes it.
    let v = ok("wheel_compat", obj(vec![("wheels", strings(&numpy[1..])), ("python", s("3.12")), ("platform", s("manylinux_2_28_x86_64"))]));
    assert_eq!(get(result(&v, 0), "installable"), Some(&Json::Bool(true)));

    // abi3 does not install on free-threaded CPython; an arm64 Python skips x86_64 wheels.
    let v = ok(
        "wheel_compat",
        obj(vec![("wheels", strings(&["cryptography-44.0.0-cp39-abi3-macosx_10_9_universal2.whl"])), ("python", s("3.13t")), ("platform", s("macosx_14_0_arm64"))]),
    );
    assert!(codes(result(&v, 0)).contains(&"abi3_free_threaded".to_string()), "{:?}", codes(result(&v, 0)));
    let v = ok(
        "wheel_compat",
        obj(vec![("wheels", strings(&["pkg-1.0-cp312-cp312-macosx_11_0_x86_64.whl"])), ("python", s("3.12")), ("platform", s("macosx_14_0_arm64"))]),
    );
    assert!(codes(result(&v, 0)).contains(&"macos_arch".to_string()), "{:?}", codes(result(&v, 0)));

    // A URL: query and fragment dropped, %2B decoded; a path keeps only its file name.
    let url = "https://download.pytorch.org/whl/cu121/torch-2.5.1%2Bcu121-cp312-cp312-linux_x86_64.whl#sha256=00";
    let v = ok("wheel_compat", obj(vec![("wheels", strings(&[url, "dist/foo-1.0-py3-none-any.whl"])), ("python", s("3.12")), ("platform", s("manylinux_2_28_x86_64"))]));
    assert_eq!(str_of(result(&v, 0), "file"), "torch-2.5.1+cu121-cp312-cp312-linux_x86_64.whl");
    assert_eq!(str_of(result(&v, 0), "version"), "2.5.1+cu121");
    assert_eq!(str_of(result(&v, 1), "file"), "foo-1.0-py3-none-any.whl");
    assert_eq!(get(result(&v, 1), "installable"), Some(&Json::Bool(true)));

    // An invalid name is reported, not an error of the call.
    let v = ok("wheel_compat", obj(vec![("wheels", strings(&["numpy-2.3.0.tar.gz"])), ("python", s("3.12")), ("platform", s("win_amd64"))]));
    assert!(!bool_of(result(&v, 0), "valid"));
    assert_eq!(str_of(get(result(&v, 0), "error").unwrap(), "kind"), "extension");

    // Argument errors name the fix.
    for (args, want) in [
        (vec![("wheels", strings(&numpy[..1])), ("platform", s("manylinux_2_28_x86_64"))], "python is required"),
        (vec![("wheels", strings(&numpy[..1])), ("python", s("3.12")), ("platform", strings(&["win_amd64", "win32"]))], "one platform"),
        (vec![("wheels", strings(&numpy[..1])), ("python", s("3.12")), ("platform", s("win_amd64")), ("host_python", s("3.11"))], "only applies with pip"),
    ] {
        let e = common::err("wheel_compat", obj(args));
        assert!(e.contains(want), "{e}");
    }
    println!("documented: wheel_compat traps (glibc, pip --platform literal, abi3 free-threaded, macOS arch, URLs, invalid names, argument errors)");
}
