//! Write conformance/cases.jsonl and conformance/COMPLIANCE.md.
//!
//!     cargo run --release --example conformance [-- DIR]     (default: conformance/)
#[path = "../tests/support/mod.rs"]
mod support;
use support::conformance;

fn main() {
    let dir =
        std::env::args().nth(1).unwrap_or_else(|| concat!(env!("CARGO_MANIFEST_DIR"), "/conformance").to_string());
    std::fs::create_dir_all(&dir).unwrap();
    let (jsonl, md) = conformance::render(&mut dotenv_canon::Loader::new());
    std::fs::write(format!("{dir}/cases.jsonl"), jsonl).unwrap();
    std::fs::write(format!("{dir}/COMPLIANCE.md"), md).unwrap();
    eprintln!("wrote {dir}/cases.jsonl and {dir}/COMPLIANCE.md");
}
