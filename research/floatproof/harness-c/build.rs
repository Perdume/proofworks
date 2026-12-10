//! Compile c/wrap_yyjson.c and c/wrap_yy.c (which #include the pinned C
//! sources unmodified) into a static library with the system C compiler.
use std::path::Path;
use std::process::Command;

fn main() {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap();
    let out = std::env::var("OUT_DIR").unwrap();
    let cc = std::env::var("CC").unwrap_or_else(|_| String::from("cc"));
    let units = [
        ("c/wrap_yyjson.c", "vendor/yyjson/src", "wrap_yyjson.o"),
        (
            "c/wrap_yy.c",
            "vendor/numconv/vendor/yy_double",
            "wrap_yy.o",
        ),
    ];
    let mut objs = Vec::new();
    for (src, inc, obj) in units {
        let inc = format!("{dir}/{inc}");
        assert!(
            Path::new(&inc).is_dir(),
            "{inc} missing: run ./fetch.sh first"
        );
        let o = format!("{out}/{obj}");
        let ok = Command::new(&cc)
            .args([
                "-O2",
                "-fPIC",
                "-w",
                "-c",
                &format!("{dir}/{src}"),
                "-I",
                &inc,
                "-o",
                &o,
            ])
            .status()
            .expect("run the C compiler")
            .success();
        assert!(ok, "compiling {src} failed");
        objs.push(o);
        println!("cargo:rerun-if-changed={dir}/{src}");
    }
    let lib = format!("{out}/libfpc.a");
    let _ = std::fs::remove_file(&lib);
    assert!(
        Command::new("ar")
            .arg("crs")
            .arg(&lib)
            .args(&objs)
            .status()
            .expect("run ar")
            .success()
    );
    println!("cargo:rustc-link-search=native={out}");
    println!("cargo:rustc-link-lib=static=fpc");
    println!("cargo:rerun-if-changed={dir}/vendor/yyjson/src/yyjson.c");
    println!("cargo:rerun-if-changed={dir}/vendor/numconv/vendor/yy_double/yy_double.c");
}
