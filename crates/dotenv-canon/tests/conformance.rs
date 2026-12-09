//! conformance/ is up to date with the grammar and the models, and the hand-written cases
//! get the verdict they were written for.
mod support;

use dotenv_canon::{Loader, parse};
use support::conformance;

#[test]
fn hand_written_cases_get_their_verdict() {
    let mut loader = Loader::new();
    for c in conformance::cases(&mut loader) {
        if let Some(accept) = c.accept {
            assert_eq!(parse(&c.input).is_ok(), accept, "{}: {:?} -> {:?}", c.id, c.input, parse(&c.input));
        }
    }
}

#[test]
fn conformance_files_are_up_to_date() {
    let (jsonl, md) = conformance::render(&mut Loader::new());
    let lines = jsonl.lines().count();
    assert!(
        jsonl == include_str!("../conformance/cases.jsonl") && md == include_str!("../conformance/COMPLIANCE.md"),
        "conformance/ is stale: run `cargo run --release --example conformance`"
    );
    println!("conformance: {lines} cases, files up to date");
}
