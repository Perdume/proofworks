//! The command-line tool: list, cat, extract, pack, rewrite.

mod common;
use common::*;
use std::process::{Command, Stdio};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_cfbkit"))
}

fn data(name: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

#[test]
fn cli() {
    let dir = std::env::temp_dir().join(format!("cfbkit-cli-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let xls = data("lo-sheet.xls");

    // list (the default command), text and JSON.
    let o = bin().arg(&xls).output().unwrap();
    assert!(o.status.success());
    let text = String::from_utf8(o.stdout).unwrap();
    assert!(text.contains("31598\tWorkbook\n") && text.contains("\t\\x05SummaryInformation\n"), "{text}");
    let o = bin().args(["list", "--json"]).arg(&xls).arg(data("py-v4.cfb")).output().unwrap();
    let lines = String::from_utf8(o.stdout).unwrap();
    let mut it = lines.lines();
    let a = it.next().unwrap();
    assert!(a.contains("\"ok\":true,\"findings\":[],\"version\":3,\"sector_size\":512"), "{a}");
    assert!(a.contains("{\"path\":\"\\u0005SummaryInformation\",\"size\":200}"), "{a}");
    let b = it.next().unwrap();
    assert!(b.contains("\"version\":4,\"sector_size\":4096") && b.contains("\"Storage Only\"]"), "{b}");

    // Standard input.
    let o = bin().arg("list").stdin(Stdio::from(std::fs::File::open(&xls).unwrap())).output().unwrap();
    assert_eq!(String::from_utf8(o.stdout).unwrap(), text);

    // Not a compound file, and a damaged stream.
    let junk = dir.join("junk.bin");
    std::fs::write(&junk, b"hello").unwrap();
    let o = bin().arg(&junk).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stderr).unwrap().contains("not a compound file"));
    let o = bin().args(["--json"]).arg(&junk).output().unwrap();
    assert!(
        String::from_utf8(o.stdout).unwrap().contains("\"ok\":false,\"findings\":[],\"error\":\"not a compound file")
    );
    let mut bad = cfbkit::write(&[("A", vec![1u8; 5000]), ("B", vec![2u8; 5000])]).unwrap();
    let m = Map::of(&bad);
    let start_a = u32at(&bad, m.dir_entry(m.id_of(&bad, "A")) + 116);
    let ob = m.dir_entry(m.id_of(&bad, "B")) + 116;
    set32(&mut bad, ob, start_a);
    let badf = dir.join("bad.cfb");
    std::fs::write(&badf, &bad).unwrap();
    let o = bin().arg(&badf).output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stdout).unwrap().contains("5000\tA\t(손상: "));
    let o = bin().args(["--json"]).arg(&badf).output().unwrap();
    let j = String::from_utf8(o.stdout).unwrap();
    assert!(
        j.contains("\"ok\":false") && j.contains("\"rule\":\"cfbkit/damaged-stream\",\"severity\":\"high\""),
        "{j}"
    );
    assert_eq!(bin().args(["cat"]).arg(&badf).arg("A").output().unwrap().status.code(), Some(1));
    assert_eq!(bin().args(["rewrite"]).arg(&badf).arg(dir.join("x")).output().unwrap().status.code(), Some(1));

    // cat with an escaped name.
    let o = bin().arg("cat").arg(&xls).arg("\\x05SummaryInformation").output().unwrap();
    assert!(o.status.success());
    let bytes = std::fs::read(&xls).unwrap();
    let cfb = cfbkit::Cfb::open(&bytes).unwrap();
    assert_eq!(o.stdout, cfb.read("\u{5}SummaryInformation").unwrap());
    assert_eq!(bin().arg("cat").arg(&xls).arg("Nope").output().unwrap().status.code(), Some(1));

    // extract then pack gives a file with the same map; for cfbkit's own output, the same bytes.
    let enc = data("py-v3.cfb");
    let out = dir.join("ex");
    assert!(bin().arg("extract").arg(&enc).arg(&out).status().unwrap().success());
    assert!(
        out.join("%06DataSpaces").join("TransformInfo").join("StrongEncryptionTransform").join("%06Primary").is_file()
    );
    assert!(out.join("Storage Only").is_dir(), "empty storage kept as a folder");
    let packed = dir.join("packed.cfb");
    assert!(bin().arg("pack").arg(&out).arg(&packed).status().unwrap().success());
    let a = std::fs::read(&packed).unwrap();
    let orig = std::fs::read(&enc).unwrap();
    assert_eq!(listing(&cfbkit::Cfb::open(&a).unwrap()), listing(&cfbkit::Cfb::open(&orig).unwrap()));
    assert_eq!(a, cfbkit::rewrite(&orig).unwrap(), "no metadata in py-v3.cfb: pack(extract(x)) == rewrite(x)");

    // rewrite: the library's bytes, to a file or standard output.
    let o = bin().arg("rewrite").arg(&xls).arg("-").output().unwrap();
    assert_eq!(o.stdout, cfbkit::rewrite(&bytes).unwrap());

    // Usage errors.
    assert_eq!(bin().args(["cat"]).arg(&xls).output().unwrap().status.code(), Some(2));
    assert_eq!(bin().args(["cat", "--json"]).arg(&xls).arg("x").output().unwrap().status.code(), Some(2));
    assert_eq!(bin().arg(dir.join("missing.xls")).output().unwrap().status.code(), Some(2));
    assert_eq!(
        bin().args(["pack"]).arg(dir.join("missing")).arg(dir.join("o")).output().unwrap().status.code(),
        Some(2)
    );
    let _ = std::fs::remove_dir_all(&dir);
    println!("cli: list (text, JSON, stdin, damaged, not CFB), cat, extract/pack round trip, rewrite, usage errors");
}
