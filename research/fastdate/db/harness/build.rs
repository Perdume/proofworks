// Compiles the upstream excerpts (through ../shim) with the flags each project
// builds with, into one static library. No cc crate: plain compiler calls.
//
//   FASTDATE_DB_DIR     research/fastdate/db (set by build.sh)
//   FASTDATE_DB_UBSAN=1 -fsanitize=undefined, recoverable, the C files with gcc,
//                       and no -fwrapv for PostgreSQL (so overflow that -fwrapv
//                       makes defined is still reported); linked with gcc's libubsan
//   FASTDATE_DB_CXX     compiler for the DuckDB excerpt (default clang++, whose
//                       optimizer turns ExtractYearOffset's 400-year loops into
//                       a closed form; g++ runs them, ~100x slower at the range ends;
//                       with FASTDATE_DB_UBSAN the default is g++)
use std::env;
use std::path::PathBuf;
use std::process::Command;

fn run(cmd: &mut Command) {
    let st = cmd.status().unwrap_or_else(|e| panic!("{cmd:?}: {e}"));
    assert!(st.success(), "{cmd:?} failed");
}

fn main() {
    let dir = PathBuf::from(env::var("FASTDATE_DB_DIR").expect("FASTDATE_DB_DIR"));
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let ubsan = env::var("FASTDATE_DB_UBSAN").map(|v| v == "1").unwrap_or(false);
    let have = |c: &str| Command::new(c).arg("--version").output().map(|o| o.status.success()).unwrap_or(false);
    let cxx = env::var("FASTDATE_DB_CXX").unwrap_or_else(|_| if ubsan || !have("clang++") { "g++".into() } else { "clang++".into() });
    for v in ["FASTDATE_DB_DIR", "FASTDATE_DB_UBSAN", "FASTDATE_DB_CXX"] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    let san: &[&str] = if ubsan { &["-fsanitize=undefined", "-fsanitize-recover=all", "-g"] } else { &[] };
    let pg_wrap: &[&str] = if ubsan { &[] } else { &["-fwrapv"] };
    // The C files are compiled as gnu17, gcc's default when the results were recorded
    // (gcc 13). From gcc 15 the default is C23, where `bool` is a keyword and the
    // MariaDB shim's `typedef char bool` (my_global.h's) does not compile.
    let c = ["-std=gnu17"];
    let units: Vec<(&str, String, Vec<&str>)> = vec![
        ("postgres.c", "gcc".into(), [&c[..], &["-O2", "-fexcess-precision=standard", "-fno-strict-aliasing"], pg_wrap].concat()),
        ("sqlite.c", "gcc".into(), [&c[..], &["-O2"]].concat()),
        ("mariadb.c", "gcc".into(), [&c[..], &["-O2"]].concat()),
        ("duckdb.cpp", cxx.clone(), vec!["-O3", "-DNDEBUG", "-std=c++17"]),
    ];
    let mut objs = vec![];
    for (src, cc, flags) in &units {
        let path = dir.join("shim").join(src);
        println!("cargo:rerun-if-changed={}", path.display());
        let obj = out.join(format!("{src}.o"));
        run(Command::new(cc).args(flags).args(san).args(["-w", "-fPIC", "-c"]).arg(&path).arg("-o").arg(&obj));
        objs.push(obj);
    }
    for f in ["postgres/excerpt.c", "sqlite/excerpt.c", "mariadb/excerpt.c", "duckdb/excerpt.cpp"] {
        println!("cargo:rerun-if-changed={}", dir.join("upstream").join(f).display());
    }
    let lib = out.join("libdbshim.a");
    let _ = std::fs::remove_file(&lib);
    run(Command::new("ar").arg("rcs").arg(&lib).args(&objs));
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=dbshim");
    println!("cargo:rustc-link-lib=dylib=stdc++");
    if ubsan {
        println!("cargo:rustc-link-lib=dylib=ubsan");
    }
    println!("cargo:rustc-env=FASTDATE_DB_BUILD={}", if ubsan { "ubsan (PostgreSQL without -fwrapv)" } else { "release" });
    println!("cargo:rustc-env=FASTDATE_DB_CXX_USED={cxx}");
}
