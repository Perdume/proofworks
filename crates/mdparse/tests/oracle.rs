//! Differential check against commonmark.js 0.31.2, the reference JavaScript implementation
//! of the same specification, on 5,000 random documents (tests/data/commonmark-oracle.json,
//! made by research/mdparse/oracle/commonmark_oracle.mjs; `make verify-full` regenerates
//! it and requires it to be byte-identical).
//!
//! The implementations differ in one known place: spaces and tabs before a soft line break
//! when the last of them is a tab. cmark (which this crate ports) strips them all;
//! commonmark.js strips only trailing spaces, so it keeps them. Browsers render both the
//! same. Every other output must be identical.
mod common;
use common::*;
use mdparse::{Options, markdown_to_html};

/// Remove each run of spaces and tabs that ends in a tab right before a line feed.
fn strip_tab_runs(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, line) in s.split('\n').enumerate() {
        if i > 0 {
            out.push('\n');
        }
        if line.ends_with('\t') && i + 1 < s.split('\n').count() {
            out.push_str(line.trim_end_matches([' ', '\t']));
        } else {
            out.push_str(line);
        }
    }
    out
}

#[test]
fn commonmark_js_random_documents() {
    let j = json(&read("commonmark-oracle.json"));
    let oracle = j.get("oracle").unwrap().str().to_string();
    let cases = j.get("cases").unwrap().arr();
    let (mut exact, mut tab, mut other) = (0, 0, Vec::new());
    for (i, c) in cases.iter().enumerate() {
        let md = c.get("md").unwrap().str();
        let want = c.get("html").unwrap().str();
        let got = markdown_to_html(md, &Options::commonmark());
        if got == want {
            exact += 1;
        } else if got == strip_tab_runs(want) {
            tab += 1;
        } else {
            if show_failures() {
                eprintln!("{i}: {md:?}\n  want {want:?}\n  got  {got:?}");
            }
            other.push(i);
        }
    }
    println!(
        "oracle: {oracle} on {} random documents: {exact} identical, {tab} differ only by a tab before a soft break, {} other",
        cases.len(),
        other.len()
    );
    assert_eq!((exact, tab, other), (4990, 10, vec![]));
}
