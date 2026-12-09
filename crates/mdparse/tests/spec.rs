//! The conformance suites, each compared byte for byte (no HTML normalization).
//!
//! - CommonMark 0.31.2 `spec.json`: 652 examples, `Options::commonmark()`.
//! - GFM `spec.txt` (cmark-gfm 0.29.0.gfm.14): 672 examples, each with the extensions its
//!   header names (`disabled` = task lists), as cmark-gfm's `spec_tests.py` runs them.
//! - cmark-gfm `extensions.txt` (30, every extension on) and `regression.txt` (26).
//!
//! Pass counts are pinned: a change that loses (or gains) an example fails until the pin is
//! updated. `MDPARSE_SHOW=1` prints the failing examples.
mod common;
use common::*;
use mdparse::{Options, markdown_to_html};

fn run(name: &str, examples: &[Example], opts: impl Fn(&Example) -> Options, canon: bool) -> (usize, Vec<usize>) {
    let mut fails = Vec::new();
    for e in examples {
        let o = opts(e);
        let got = markdown_to_html(&e.markdown, &o);
        // cmark-gfm marks crash-only examples with `<IGNORE>`: any output passes.
        let ok = if e.html == "<IGNORE>\n" {
            true
        } else if canon {
            canonical_checkbox(&got) == canonical_checkbox(&e.html)
        } else {
            got == e.html
        };
        if !ok {
            report(name, e, &got);
            fails.push(e.number);
        }
    }
    let pass = examples.len() - fails.len();
    println!(
        "spec: {name} {pass}/{} exact{}",
        examples.len(),
        if fails.is_empty() { String::new() } else { format!(", failing {fails:?}") }
    );
    (pass, fails)
}

#[test]
fn commonmark_0_31_2() {
    let ex = commonmark_examples();
    assert_eq!(ex.len(), 652);
    let (pass, fails) = run("CommonMark 0.31.2", &ex, |_| Options::commonmark(), false);
    assert_eq!((pass, fails), (652, vec![]), "CommonMark pass count changed");
}

#[test]
fn gfm_spec() {
    let ex = spec_txt(&read("gfm-spec.txt"));
    assert_eq!(ex.len(), 672);
    let (pass, fails) = run("GFM spec", &ex, |e| gfm_options(&e.extensions), false);
    assert_eq!((pass, fails), (672, vec![]), "GFM pass count changed");
}

#[test]
fn gfm_extensions() {
    let ex = spec_txt(&read("gfm-extensions.txt"));
    assert_eq!(ex.len(), 30);
    let all: Vec<String> = ["table", "strikethrough", "autolink", "tagfilter", "footnotes", "tasklist"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let (pass, fails) = run("cmark-gfm extensions.txt (checkbox tag canonical)", &ex, |_| gfm_options(&all), true);
    assert_eq!((pass, fails), (30, vec![]), "extensions pass count changed");
}

#[test]
fn gfm_regression() {
    let ex = spec_txt(&read("gfm-regression.txt"));
    assert_eq!(ex.len(), 26);
    let (pass, fails) = run("cmark-gfm regression.txt", &ex, |e| gfm_options(&e.extensions), false);
    assert_eq!((pass, fails), (26, vec![]), "regression pass count changed");
}
