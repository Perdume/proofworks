//! Oracle test for `shlex`: a differential against Python `shlex.split` /
//! `shlex.quote`.
mod corpus;

use shlex::{join, quote, split, SplitError};

#[test]
fn split_differential() {
    let (mut ok, mut raise) = (0usize, 0usize);
    for &(inp, expected) in corpus::SPLIT {
        match (split(inp), expected) {
            (Ok(got), Some(exp)) => {
                assert_eq!(got, exp, "split of {inp:?}");
                ok += 1;
            }
            (Err(_), None) => raise += 1,
            (got, exp) => panic!("split mismatch for {inp:?}: crate={got:?}, oracle={exp:?}"),
        }
    }
    println!(
        "oracle: {}/{} inputs split identically to Python shlex.split ({ok} ok, {raise} raise), 0 mismatch",
        corpus::SPLIT.len(),
        corpus::SPLIT.len()
    );
}

#[test]
fn quote_differential() {
    for &(inp, expected) in corpus::QUOTE {
        assert_eq!(quote(inp), expected, "quote of {inp:?}");
    }
    println!(
        "oracle: {}/{} inputs quote identically to Python shlex.quote, 0 mismatch",
        corpus::QUOTE.len(),
        corpus::QUOTE.len()
    );
}

#[test]
fn documented() {
    // Quoting and escaping.
    assert_eq!(split(r#"cp "my file" dst"#).unwrap(), ["cp", "my file", "dst"]);
    assert_eq!(split("'a b' c").unwrap(), ["a b", "c"]);
    assert_eq!(split(r"a\ b").unwrap(), ["a b"]);
    assert_eq!(split(r#""a\"b""#).unwrap(), [r#"a"b"#]);
    // In double quotes, a backslash before an ordinary char stays literal.
    assert_eq!(split(r#""a\nb""#).unwrap(), [r"a\nb"]);
    // Empty quotes still make a (possibly empty) word.
    assert_eq!(split(r#"a "" b"#).unwrap(), ["a", "", "b"]);
    // Comments are OFF (like shlex.split's default).
    assert_eq!(split("a #b").unwrap(), ["a", "#b"]);

    // Error paths.
    assert_eq!(split("'unclosed"), Err(SplitError::NoClosingQuote));
    assert_eq!(split(r"end\"), Err(SplitError::NoEscapedChar));

    // quote / join.
    assert_eq!(quote(""), "''");
    assert_eq!(quote("safe.txt"), "safe.txt");
    assert_eq!(quote("a b"), "'a b'");
    assert_eq!(quote("it's"), r#"'it'"'"'s'"#);
    assert_eq!(join(["echo", "a b", "x"]), "echo 'a b' x");

    // Round-trip: split(join(parts)) == parts.
    let parts = ["a b", "it's", "c\"d", "ü", "--x=1"];
    assert_eq!(split(&join(parts)).unwrap(), parts);

    println!("documented: quotes, escapes, empty words, comments-off, errors, quote/join round-trip");
}
