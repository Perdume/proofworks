//! Every model against the recorded oracles (research/pathguard): CPython
//! 3.13, Node 22, Go 1.24 (Unix and the toolchain's own Windows source),
//! Java 21 and Rust std, over the same 7,892 inputs.

use pathguard::golang::{self, Goos};
use pathguard::java::UnixPath;
use pathguard::python::{PurePath, ntpath, posixpath};
use pathguard::{decode, node, rust_std};

const B: &str = "/srv/app";
const W: &str = "C:\\srv\\app";

fn b(v: bool) -> String {
    String::from(if v { "T" } else { "F" })
}

struct Table {
    name: &'static str,
    cols: Vec<String>,
    rows: Vec<(String, Vec<String>)>,
}

fn load(name: &'static str, text: &str) -> Table {
    let mut lines = text.lines();
    let header = lines.next().expect("header");
    let cols: Vec<String> = header.trim_start_matches("# ").split('\t').skip(1).map(String::from).collect();
    let rows = lines
        .map(|l| {
            let mut f = l.split('\t');
            let input = f.next().unwrap().to_string();
            let vals: Vec<String> = f.map(String::from).collect();
            assert_eq!(vals.len(), cols.len(), "{name}: bad row {l:?}");
            (input, vals)
        })
        .collect();
    Table { name, cols, rows }
}

fn check(t: &Table, model: impl Fn(&str) -> Vec<String>) -> usize {
    check_with(t, model, |_, o, m| o == m)
}

fn check_with(t: &Table, model: impl Fn(&str) -> Vec<String>, same: impl Fn(&str, &str, &str) -> bool) -> usize {
    let mut bad = vec![0usize; t.cols.len()];
    let mut shown = vec![0usize; t.cols.len()];
    for (input, want) in &t.rows {
        let got = model(input);
        assert_eq!(got.len(), want.len());
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            if !same(&t.cols[k], w, g) {
                bad[k] += 1;
                if shown[k] < 4 {
                    shown[k] += 1;
                    eprintln!("{} {}: input {:?}: oracle {:?}, model {:?}", t.name, t.cols[k], input, w, g);
                }
            }
        }
    }
    for (k, n) in bad.iter().enumerate() {
        if *n > 0 {
            eprintln!("{} {}: {} mismatches", t.name, t.cols[k], n);
        }
    }
    let total: usize = bad.iter().sum();
    println!("oracle: {} {} rows x {} columns, {} mismatches", t.name, t.rows.len(), t.cols.len(), total);
    total
}

fn err<T, E: core::fmt::Debug>(r: Result<T, E>, ok: impl Fn(T) -> String, name: &str) -> String {
    match r {
        Ok(v) => ok(v),
        Err(_) => format!("!{name}"),
    }
}

fn py_row(p: &str) -> Vec<String> {
    let pj = posixpath::join(B, &[p]);
    let nj = ntpath::join(W, &[p]);
    let pp = PurePath::posix(B).join(p);
    let wp = PurePath::windows(W).join(p);
    let (d, r, t) = ntpath::splitroot(p);
    vec![
        pj.clone(),
        posixpath::normpath(p),
        posixpath::normpath(&pj),
        b(posixpath::isabs(p)),
        err(posixpath::commonpath(&[B, &posixpath::normpath(&pj)]), |s| s, "ValueError"),
        pp.to_string(),
        b(pp.is_relative_to(B)),
        nj.clone(),
        ntpath::normpath(p),
        ntpath::normpath(&nj),
        b(ntpath::isabs(p)),
        format!("{d}|{r}|{t}"),
        b(!p.is_empty() && ntpath::isreserved(p)),
        wp.to_string(),
        b(wp.is_relative_to(W)),
        decode::lenient(p),
    ]
}

fn node_row(p: &str) -> Vec<String> {
    let pr = node::posix::resolve("/cwd", &[B, p]);
    let wr = node::win32::resolve("C:\\cwd", &[W, p]);
    vec![
        node::posix::join(&[B, p]),
        node::posix::normalize(p),
        pr.clone(),
        node::posix::relative("/cwd", B, &pr),
        b(node::posix::is_absolute(p)),
        node::win32::join(&[W, p]),
        node::win32::normalize(p),
        wr.clone(),
        node::win32::relative("C:\\cwd", W, &wr),
        b(node::win32::is_absolute(p)),
        err(decode::uri_component(p), |s| s, "URIError"),
    ]
}

fn go_row(p: &str) -> Vec<String> {
    let uj = golang::join(Goos::Unix, &[B, p]);
    let wj = golang::join(Goos::Windows, &[W, p]);
    let rooted = golang::path_clean(&format!("/{p}"));
    let unesc = match decode::go_path_unescape(p) {
        Err(_) => "!err".to_string(),
        Ok(v) => match String::from_utf8(v) {
            Ok(s) => s,
            Err(e) => format!("~hex:{}", e.into_bytes().iter().map(|x| format!("{x:02x}")).collect::<String>()),
        },
    };
    vec![
        uj.clone(),
        golang::clean(Goos::Unix, p),
        b(golang::is_abs(Goos::Unix, p)),
        b(golang::is_local(Goos::Unix, p).expect("unix IsLocal is never version-dependent")),
        err(golang::rel(Goos::Unix, B, &uj), |s| s, "err"),
        golang::join(Goos::Unix, &[B, &rooted]),
        wj.clone(),
        golang::clean(Goos::Windows, p),
        b(golang::is_abs(Goos::Windows, p)),
        match golang::is_local(Goos::Windows, p) {
            Some(v) => b(v),
            None => "?".to_string(),
        },
        golang::volume_name(Goos::Windows, p),
        err(golang::rel(Goos::Windows, W, &wj), |s| s, "err"),
        golang::join(Goos::Windows, &[W, &rooted]),
        unesc,
    ]
}

fn java_row(p: &str) -> Vec<String> {
    let base = UnixPath::of(B).unwrap();
    let mut v = match base.resolve(p) {
        Err(_) => vec!["!InvalidPathException".to_string(); 4],
        Ok(r) => {
            let n = r.normalize();
            vec![r.to_string(), n.to_string(), b(r.starts_with(&base)), b(n.starts_with(&base))]
        }
    };
    v.push(err(decode::java_url_decoder(p), |s| s, "IllegalArgumentException"));
    v
}

fn comps(p: &str) -> String {
    rust_std::components(p)
        .iter()
        .map(|c| match c {
            rust_std::Component::RootDir => "R".to_string(),
            rust_std::Component::CurDir => "C".to_string(),
            rust_std::Component::ParentDir => "P".to_string(),
            rust_std::Component::Normal(s) => format!("N:{s}"),
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn rust_row(p: &str) -> Vec<String> {
    let j = rust_std::join(B, p);
    vec![j.clone(), b(rust_std::starts_with(&j, B)), comps(p), comps(&j)]
}

#[test]
fn oracle() {
    let mut total = 0;
    total += check(&load("python", include_str!("data/py.tsv")), py_row);
    total += check(&load("node", include_str!("data/node.tsv")), node_row);
    // Go asks Windows (syscall.FullPath, stubbed in the probe) whether an
    // element like `NUL.txt` is a device; the probe records "?" whenever it
    // would ask. The model answers "?" only when the result really depends on
    // the answer, and "F" when an earlier element already makes it false.
    total += check_with(&load("go", include_str!("data/go.tsv")), go_row, |col, o, m| {
        o == m || (col == "windows.IsLocal" && o == "?" && m == "F")
    });
    total += check(&load("java", include_str!("data/java.tsv")), java_row);
    total += check(&load("rust", include_str!("data/rust.tsv")), rust_row);
    assert_eq!(total, 0, "models disagree with the recorded oracles");
}
