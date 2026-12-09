//! The committed sample files (tests/data/demo-*.hwpx, also the files to open
//! in Hangul for the README checklist) are exactly what the writer produces
//! now. `HWPXWRITE_BLESS=1` rewrites them; `make verify-full` re-reads them
//! with python-hwpx and compares with the recorded reading (*.oracle.txt).

use hwpxwrite::*;
use std::path::Path;

#[test]
fn demo_files_are_byte_identical() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let bless = std::env::var_os("HWPXWRITE_BLESS").is_some();
    let mut sizes = Vec::new();
    for name in ["basic", "report", "gongmun"] {
        let bytes = write_hwpx(&demo::demo(), &Options::preset(name).unwrap());
        let path = dir.join(format!("demo-{name}.hwpx"));
        if bless {
            std::fs::write(&path, &bytes).unwrap();
        }
        let committed = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(
            committed == bytes,
            "{} differs from the writer's output (HWPXWRITE_BLESS=1 to accept)",
            path.display()
        );
        sizes.push(format!("{name} {} bytes crc {:08x}", bytes.len(), zip::crc32(&bytes)));
    }
    let json = json::to_json(&demo::demo());
    let jpath = dir.join("demo.json");
    if bless {
        std::fs::write(&jpath, &json).unwrap();
    }
    assert_eq!(std::fs::read_to_string(&jpath).unwrap(), json);
    println!("fixtures: demo-*.hwpx byte-identical ({})", sizes.join(", "));
}

#[test]
fn output_is_deterministic() {
    for seed in 0..50 {
        let d = std::hint::black_box(demo::demo());
        let _ = seed;
        assert_eq!(write_hwpx(&d, &Options::basic()), write_hwpx(&demo::demo(), &Options::basic()));
    }
}
