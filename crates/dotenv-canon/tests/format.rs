//! The formatter: every value it spells reads back as itself, every value the grammar can
//! spell it can spell, and formatting keeps what the loaders read and is idempotent.
mod support;

use std::collections::BTreeMap;

use dotenv_canon::format::{FormatError, disagreement, quote};
use dotenv_canon::{Dialect, Loader, format, parse};
use support::corpus::{self, Rng};
use support::files;

const VALUE_SYMBOLS: &[&str] = &["a", " ", "'", "\"", "\\", "$", "{", "}", ":-", "n", "\n", "#", "`", "\t", "="];

fn one(text: &str) -> Option<BTreeMap<String, String>> {
    parse(text).ok().map(|d| d.to_map())
}

/// quote(v), when it succeeds, is a spelling of v.
#[test]
fn every_spelling_reads_back() {
    let (mut n, mut ok) = (0usize, 0usize);
    files::exhaustive(VALUE_SYMBOLS, 5 + files::extra_depth(), "", "", |v| {
        n += 1;
        if let Ok(s) = quote(v) {
            ok += 1;
            let text = format!("A={s}\n");
            let want: BTreeMap<String, String> = [("A".to_string(), v.to_string())].into();
            assert_eq!(one(&text), Some(want), "quote({v:?}) = {s:?} does not read back");
        }
    });
    println!("quote: {n} values, {ok} spelled, every spelling reads back as its value");
}

/// Every value that has some spelling of up to 6 symbols (7 with DOTENV_CANON_DEPTH=1) is
/// one quote() can spell: the formatter loses nothing the grammar could express.
#[test]
fn every_spellable_value_is_spelled() {
    const SPELLING: &[&str] = &["a", " ", "'", "\"", "\\", "$", "{", "}", "n", "\n", "#", "`", "\t", "="];
    let (mut n, mut values) = (0usize, BTreeMap::new());
    files::exhaustive(SPELLING, 6 + files::extra_depth(), "A=", "\n", |text| {
        n += 1;
        if let Some(m) = one(text) {
            let v = m["A"].clone();
            values.entry(v).or_insert_with(|| text.to_string());
        }
    });
    for (v, witness) in &values {
        assert!(quote(v).is_ok(), "{witness:?} spells {v:?}, which quote() rejects: {:?}", quote(v));
    }
    println!("spellings: {n} files, {} distinct spellable values, quote() spells all of them", values.len());
}

fn check_format(loader: &mut Loader, text: &str, st: &mut [usize; 4]) {
    st[0] += 1;
    let loads = loader.load_all(text);
    match format(loader, text, None) {
        Ok(f) => {
            st[1] += 1;
            let want = &loads[0].vars;
            assert_eq!(one(&f.text).as_ref(), Some(want), "format({text:?}) = {:?} changes the variables", f.text);
            let again = format(loader, &f.text, None).expect("formatted output formats");
            assert_eq!(again.text, f.text, "format is not idempotent on {text:?}");
            assert!(again.notes.is_empty(), "notes on formatted output {:?}: {:?}", f.text, again.notes);
            if parse(text).is_ok() {
                st[3] += 1;
            }
        }
        Err(FormatError::Disagree(d)) => {
            st[2] += 1;
            assert!(!d.is_empty());
            assert_eq!(d, disagreement(&loads, &[]));
        }
        Err(FormatError::SelfCheck(e)) => panic!("self-check failed on {text:?}: {e}"),
        Err(_) => {}
    }
    // with an explicit loader, the output reads as that loader's reading
    for (i, d) in Dialect::ALL.into_iter().enumerate() {
        match format(loader, text, Some(d)) {
            Ok(f) => assert_eq!(one(&f.text).as_ref(), Some(&loads[i].vars), "--from {} on {text:?}", d.id()),
            Err(FormatError::SelfCheck(e)) => panic!("self-check failed on {text:?} --from {}: {e}", d.id()),
            Err(_) => {}
        }
    }
}

#[test]
fn formatting_keeps_the_variables_and_is_idempotent() {
    let mut loader = Loader::new();
    let mut st = [0usize; 4];
    let mut rng = Rng(0xf0_4a77);
    for _ in 0..10_000 * (1 + files::extra_depth() * 4) {
        let s = files::sentence(&mut rng);
        check_format(&mut loader, &s, &mut st);
        let m = files::mutate(&s, &mut rng);
        check_format(&mut loader, &m, &mut st);
    }
    for fam in corpus::families() {
        for (i, text) in fam.cases.iter().enumerate() {
            if i % 8 == 0 {
                check_format(&mut loader, text, &mut st);
            }
        }
    }
    println!(
        "format: {} files, {} formatted ({} of them already canonical), {} refused because the loaders disagree",
        st[0], st[1], st[3], st[2]
    );
}

#[test]
fn messy_file_becomes_canonical() {
    let src = "# settings\n\n\n  export DB_HOST = localhost   \nDB_PASS='p@ss w0rd'  # secret\nGREETING=\"hello\\nworld\"\nEMPTY=\nPATHS='a b' # one # two\n\n";
    let mut loader = Loader::new();
    let loads = loader.load_all(src);
    assert!(disagreement(&loads, &[]).is_empty(), "{loads:?}");
    let f = format(&mut loader, src, None).unwrap();
    assert_eq!(
        f.text,
        "# settings\n\nDB_HOST=localhost\nDB_PASS='p@ss w0rd' # secret\nGREETING=\"hello\\nworld\"\nEMPTY=\n# one # two\nPATHS='a b'\n"
    );
}

#[test]
fn disagreement_is_reported_not_guessed() {
    let src = "A=x # c\nB=\"a\\tb\"\n";
    let mut loader = Loader::new();
    match format(&mut loader, src, None) {
        Err(FormatError::Disagree(d)) => {
            assert!(d.keys.iter().any(|s| s.key == "B"), "{d:?}");
        }
        other => panic!("{other:?}"),
    }
    let f = format(&mut loader, src, Some(Dialect::Python)).unwrap();
    assert_eq!(f.text, "A=x # c\nB='a\tb'\n");
}
