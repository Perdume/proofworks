//! Write the generated corpus to disk for the research recorder.
//!
//!     cargo run -q --release -p dotenv-canon --example corpus -- DIR
//!
//! Writes DIR/<family>-<index>.env for every case and DIR/INDEX (one name per line, in
//! record order).
#[path = "../tests/support/corpus.rs"]
mod corpus;

fn main() {
    let dir = std::env::args().nth(1).expect("usage: corpus DIR");
    std::fs::create_dir_all(&dir).unwrap();
    let mut index = String::new();
    for fam in corpus::families() {
        for (i, case) in fam.cases.iter().enumerate() {
            let name = format!("{}-{}.env", fam.name, i);
            std::fs::write(format!("{dir}/{name}"), case).unwrap();
            index.push_str(&name);
            index.push('\n');
        }
    }
    std::fs::write(format!("{dir}/INDEX"), index).unwrap();
}
