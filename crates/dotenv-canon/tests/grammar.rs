//! The portable grammar is LL(1), its character classes are what the parser uses, and the
//! hand-written parser accepts exactly what the table-driven LL(1) parser accepts, with the
//! same bindings.
mod support;

use dotenv_canon::canon::{
    is_any_space, is_bare_char, is_comment_char, is_control, is_dq_char, is_key_char, is_key_start, is_sq_char,
};
use dotenv_canon::grammar::{
    self, BARE_CHAR, BARE_FIRST, CLASSES, CTEXT, DQ_CHAR, KEY_CHAR, KEY_START, LlParser, SQ_CHAR, class, ll1_conflicts,
};
use dotenv_canon::{check, parse};
use support::corpus::Rng;
use support::files;

#[test]
fn grammar_is_ll1() {
    let conflicts = ll1_conflicts();
    assert!(conflicts.is_empty(), "LL(1) conflicts: {conflicts:?}");
    let entries = grammar::table().len();
    println!(
        "grammar: {} nonterminals, {} classes, predict table {entries} entries, no conflicts",
        grammar::NONTERMINALS.len(),
        CLASSES.len()
    );
}

#[test]
fn classes_partition_the_scalars_and_match_the_parser() {
    let sets: [(&str, u32, fn(char) -> bool); 7] = [
        ("key-start", KEY_START, is_key_start),
        ("key-char", KEY_CHAR, is_key_char),
        ("bare-first", BARE_FIRST, |c| is_bare_char(c) && c != '`'),
        ("bare-char", BARE_CHAR, is_bare_char),
        ("sq-char", SQ_CHAR, is_sq_char),
        ("dq-char", DQ_CHAR, is_dq_char),
        ("ctext", CTEXT, is_comment_char),
    ];
    let mut count = [0usize; 20];
    let mut n = 0;
    for c in (0..=0x10ffffu32).filter_map(char::from_u32) {
        let k = class(c);
        count[k as usize] += 1;
        n += 1;
        for (name, set, pred) in &sets {
            assert_eq!(set & (1 << k as u8) != 0, pred(c), "{name} disagrees on U+{:04X} ({k:?})", c as u32);
        }
        // the classes the side conditions and rules lean on
        if is_control(c) {
            assert!(matches!(
                k,
                grammar::Class::Control | grammar::Class::Lf | grammar::Class::Cr | grammar::Class::Tab
            ));
        }
        if is_any_space(c) && !is_control(c) {
            assert!(matches!(k, grammar::Class::Sp | grammar::Class::LineSep | grammar::Class::OtherSpace));
        }
    }
    assert_eq!(n, 0x110000 - 0x800);
    println!("classes: {n} scalar values in 20 classes; sizes {count:?}");
}

fn both(ll: &LlParser, text: &str) -> (Option<Vec<(String, String)>>, Option<Vec<(String, String)>>) {
    let hand = parse(text).ok().map(|d| d.bindings.into_iter().map(|b| (b.key, b.value)).collect());
    (hand, ll.parse(text))
}

fn agree(ll: &LlParser, text: &str, accepted: &mut usize) {
    let (hand, table) = both(ll, text);
    assert_eq!(hand, table, "parsers disagree on {text:?} (hand {:?})", parse(text));
    if hand.is_some() {
        *accepted += 1;
    }
    // `check` reports the violation `parse` stops at, first
    let first = check(text).first().copied();
    assert_eq!(first, parse(text).err(), "check and parse disagree on {text:?}");
}

#[test]
fn parsers_agree_on_every_short_file() {
    const TOKENS: &[&str] = &[
        "\n", "\r\n", "\r", " ", "\t", "#", "=", "'", "\"", "\\", "$", "`", ".", "_", "n", "A", "1", "\u{2028}",
        "\u{a0}", "\u{1}", "é", "{", "}", "export", ":-", "\u{feff}",
    ];
    let ll = LlParser::new();
    let (mut files, mut accepted) = (0usize, 0usize);
    files::exhaustive(TOKENS, 4 + files::extra_depth(), "", "", |s| {
        files += 1;
        agree(&ll, s, &mut accepted);
    });
    // and after a valid first line, so that the second line is reached
    files::exhaustive(TOKENS, 3 + files::extra_depth(), "A=1\n", "", |s| {
        files += 1;
        agree(&ll, s, &mut accepted);
    });
    println!("short files: {files} files over {} tokens, {accepted} accepted, parsers agree", TOKENS.len());
}

#[test]
fn parsers_agree_on_random_sentences_and_near_misses() {
    let ll = LlParser::new();
    let mut rng = Rng(0xd07e_9a33);
    let n = 40_000 * (1 + files::extra_depth() * 4);
    let (mut files, mut accepted) = (0usize, 0usize);
    for _ in 0..n {
        let s = files::sentence(&mut rng);
        files += 1;
        agree(&ll, &s, &mut accepted);
        let m = files::mutate(&s, &mut rng);
        files += 1;
        agree(&ll, &m, &mut accepted);
    }
    println!("random: {files} files (sentences and near misses), {accepted} accepted, parsers agree");
}

#[test]
fn arbitrary_text_never_panics() {
    let mut loader = dotenv_canon::Loader::new();
    let mut rng = Rng(0xbad_5eed);
    let n = 50_000 * (1 + files::extra_depth() * 4);
    for _ in 0..n {
        let len = rng.below(48);
        let s: String = (0..len).map(|_| files::sample(CLASSES[rng.below(CLASSES.len())], &mut rng)).collect();
        let _ = check(&s);
        let _ = parse(&s);
        let _ = dotenv_canon::format(&mut loader, &s, None);
    }
    println!("robustness: {n} arbitrary files through check, parse, the six models and the formatter, no panic");
}

#[test]
fn parsing_is_linear() {
    use std::time::Instant;
    let line = "KEY_0123456789=value-with.some=chars # and a comment\nQ='quoted value with spaces'\n";
    let mut big = String::new();
    let mut i = 0;
    while big.len() < 4 << 20 {
        big.push_str(&line.replace("KEY_0123456789", &format!("K{i}")).replace("Q=", &format!("Q{i}=")));
        i += 1;
    }
    let t = Instant::now();
    let doc = parse(&big).unwrap();
    let dt = t.elapsed().as_secs_f64();
    // a pathological single line: an unterminated quote 1 MiB long
    let worst = format!("A=\"{}", "x ".repeat(1 << 19));
    let t2 = Instant::now();
    assert!(parse(&worst).is_err());
    let dt2 = t2.elapsed().as_secs_f64();
    let t3 = Instant::now();
    let loads = dotenv_canon::Loader::new().load_all(&big);
    let dt3 = t3.elapsed().as_secs_f64();
    assert!(loads.iter().all(|l| l.vars == doc.to_map()));
    println!(
        "linear time: {} MiB, {} bindings parsed in {:.0} ms ({:.0} MiB/s), read by the six models in {:.0} ms; \
         1 MiB unterminated quote rejected in {:.0} ms",
        big.len() >> 20,
        doc.bindings.len(),
        dt * 1e3,
        (big.len() as f64 / (1 << 20) as f64) / dt,
        dt3 * 1e3,
        dt2 * 1e3
    );
    assert!(dt < 5.0 && dt2 < 2.0 && dt3 < 20.0);
}
