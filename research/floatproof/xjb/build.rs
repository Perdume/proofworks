//! Compiles every build listed in builds.txt (one xjb source, one set of
//! flags, wrapped by cpp/shim.cpp in its own namespace) into one static
//! library, and writes the Rust table of entry points to OUT_DIR/builds.rs.
use std::fmt::Write;
use std::path::PathBuf;
use std::process::Command;

fn main() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let cxx = std::env::var("CXX").unwrap_or_else(|_| String::from("g++"));
    println!("cargo:rerun-if-changed=builds.txt");
    println!("cargo:rerun-if-changed=cpp/shim.cpp");
    println!("cargo:rerun-if-changed=vendor");
    let list = std::fs::read_to_string(dir.join("builds.txt")).unwrap();
    let mut objs = Vec::new();
    let mut decls = String::new();
    let mut table = String::from("pub static BUILDS: &[Build] = &[\n");
    for line in list
        .lines()
        .filter(|l| !l.trim().is_empty() && !l.starts_with('#'))
    {
        let f: Vec<&str> = line.split_whitespace().collect();
        let (name, src, family, needs, flags) = (f[0], f[1], f[2], f[3], &f[4..]);
        let obj = out.join(format!("{name}.o"));
        let st = Command::new(&cxx)
            .args(["-std=c++20", "-w", "-c"])
            .arg(dir.join("cpp/shim.cpp"))
            .arg(format!("-DXJB_NS={name}"))
            .arg(format!("-DXJB_SRC=\"{}\"", dir.join(src).display()))
            .args(flags)
            .arg("-o")
            .arg(&obj)
            .status()
            .expect("run the C++ compiler (set CXX)");
        assert!(st.success(), "compiling build {name} failed");
        objs.push(obj);
        let _ = writeln!(
            decls,
            "    fn {name}_f64(v: f64, buf: *mut u8) -> *mut u8;\n    fn {name}_f32(v: f32, buf: *mut u8) -> *mut u8;"
        );
        let fam = match family {
            "ftoa" => "Family::Ftoa",
            "json" => "Family::Json",
            "ssr" => "Family::Ssr",
            _ => panic!("family {family}"),
        };
        let _ = writeln!(
            table,
            "    Build {{ name: \"{name}\", family: {fam}, needs: \"{needs}\", flags: \"{}\", f64: {name}_f64, f32: {name}_f32 }},",
            flags.join(" ")
        );
    }
    table.push_str("];\n");
    let lib = out.join("libxjbcpp.a");
    let _ = std::fs::remove_file(&lib);
    let st = Command::new("ar")
        .arg("rcs")
        .arg(&lib)
        .args(&objs)
        .status()
        .expect("run ar");
    assert!(st.success());
    println!("cargo:rustc-link-search=native={}", out.display());
    println!("cargo:rustc-link-lib=static=xjbcpp");
    println!("cargo:rustc-link-lib=dylib=stdc++");
    std::fs::write(
        out.join("builds.rs"),
        format!("unsafe extern \"C\" {{\n{decls}}}\n{table}"),
    )
    .unwrap();
}
