//! Hostile input: files built to hit the slow, deep or large paths of the six models, the
//! strict parser and the formatter. Each runs in linear time on a 1 MiB stack, and the two
//! limits (compose's interpolation depth, and the size of what references fetch) are
//! reported as a load error, not a hang or an allocation of gigabytes.
use std::time::{Duration, Instant};

use dotenv_canon::dialect::{MAX_EXPANSION, TOO_DEEP, TOO_LARGE, is_model_limit};
use dotenv_canon::format::disagreement;
use dotenv_canon::interpolation::{Detail, DotenvError, Interpolator};
use dotenv_canon::{Dialect, Loader, check, format, parse};

const N: usize = 200_000;

fn shapes(n: usize) -> Vec<(&'static str, String)> {
    vec![
        // a recursive comment skipper in godotenv and compose overflowed the stack here
        ("comment lines", "#\n".repeat(n)),
        ("indented comments", "  # c\n".repeat(n)),
        // the npm model's `^\s*` used to re-read the rest of the run from every line
        ("blank lines", "\n".repeat(n)),
        ("space lines", " \t\n".repeat(n)),
        // the compose model's nested substitution took time quadratic in the depth
        ("nested defaults", format!("A={}x{}\n", "${A:-".repeat(n), "}".repeat(n))),
        ("quoted nested defaults", format!("A=\"{}x{}\"\n", "${A:-".repeat(n), "}".repeat(n))),
        ("sequential defaults", format!("A={}\n", "${A:-x}".repeat(n))),
        // the python model used to re-read the rest of the value from every `${` that does not close
        ("unclosed references", format!("A={}\n", "${".repeat(n))),
        ("unclosed defaults", format!("A={}x\n", "${:-".repeat(n))),
        ("unclosed named defaults", format!("A={}x\n", "${A:-".repeat(n))),
        ("references", format!("A={}\n", "$A${A}".repeat(n))),
        ("escapes", format!("A=\"{}\"\n", "\\\\\\n".repeat(n))),
        ("quotes", "\"'`".repeat(n)),
        ("open quotes", "A='x\nB=\"x\nC=`x\n".repeat(n / 3)),
        ("multi-line value", format!("A=\"{}\"\n", "x\n".repeat(n))),
        ("continuations", format!("A=x{}\n", "\\\n".repeat(n))),
        ("exports", "export ".repeat(n)),
        ("keys without =", "KEY\n".repeat(n)),
        ("bindings", "K=v # c\n".repeat(n)),
        // a lone `\r` ends godotenv's value and is a space in its key: with no `=` anywhere,
        // the key scan of every statement used to walk to the end of the file
        ("words between carriage returns", "0\r".repeat(n)),
        ("names between carriage returns", "_a.\r".repeat(n)),
        // godotenv's test for a space after `export` looked for the next space in the file
        ("export without a space", "exportA=1\n".repeat(n)),
        ("export as a key", "export=1\n".repeat(n)),
    ]
}

fn run_all(text: &str) {
    let mut loader = Loader::new();
    for d in Dialect::ALL {
        let _ = loader.load(d, text);
    }
    let _ = check(text);
    let _ = parse(text);
    let _ = format(&mut loader, text, None);
}

#[test]
fn hostile_files_take_linear_time_on_a_small_stack() {
    let mut slowest = (Duration::ZERO, "");
    let total = Instant::now();
    for (name, text) in shapes(N) {
        let t = std::thread::Builder::new()
            .stack_size(1 << 20)
            .spawn(move || {
                let t = Instant::now();
                run_all(&text);
                t.elapsed()
            })
            .unwrap()
            .join()
            .unwrap_or_else(|_| panic!("{name}: panicked or overflowed a 1 MiB stack"));
        // linear: about 0.2 s here; the quadratic paths took minutes at this size
        assert!(t < Duration::from_secs(5), "{name}: {t:?}");
        if t > slowest.0 {
            slowest = (t, name);
        }
    }
    println!(
        "hostile input: {} shapes of {N} repetitions through the six models, check, parse and format \
         on a 1 MiB stack in {:.1} s (slowest: {}, {:.0} ms)",
        shapes(1).len(),
        total.elapsed().as_secs_f64(),
        slowest.1,
        slowest.0.as_secs_f64() * 1e3
    );
}

#[test]
fn compose_interpolation_depth_is_limited() {
    let mut loader = Loader::new();
    let nested = |k: usize| format!("A={}x{}\n", "${A:-".repeat(k), "}".repeat(k));
    let sequential = |k: usize| format!("A={}\n", "${B:-x}".repeat(k));
    // 255 references: modelled, and the same reading as python-dotenv's
    let ok = loader.load(Dialect::Compose, &nested(255));
    assert_eq!((ok.error, ok.vars.get("A").map(String::as_str)), (None, Some("x")));
    let ok = loader.load(Dialect::Compose, &sequential(255));
    assert_eq!((ok.error, ok.vars.get("A").map(|v| v.len())), (None, Some(255)));
    // 256: refused as a load error, instantly, whatever the shape
    for text in [nested(256), sequential(256), nested(N), sequential(N)] {
        let t = Instant::now();
        let l = loader.load(Dialect::Compose, &text);
        assert!(l.vars.is_empty() && l.error.is_some_and(|e| e.contains("too deep")), "{l:?}");
        assert!(t.elapsed() < Duration::from_secs(1));
    }
    assert!(loader.load(Dialect::Compose, &nested(256)).beyond_model());
    assert_eq!(loader.load(Dialect::Compose, &nested(256)).error, Some(TOO_DEEP));
    // Fewer references around a long text cost as much: every level reads the text again
    // and keeps its copy while the levels below it work (255 levels around a megabyte were
    // 8 seconds and 4 GB). What the nested levels read comes out of the file's allowance.
    let around = |k: usize, text: usize| format!("A={}{}{}\n", "${A:-".repeat(k), "x".repeat(text), "}".repeat(k));
    let chained = |k: usize, text: usize| format!("A={}${{B:-{}}}\n", "${B:-x}".repeat(k - 1), "y".repeat(text));
    for (k, text) in [(255, 1 << 20), (255, 1 << 14), (16, 1 << 17), (2, 1 << 20), (2, 4 << 20)] {
        for file in [around(k, text), chained(k, text)] {
            let t = Instant::now();
            let l = loader.load(Dialect::Compose, &file);
            assert_eq!((l.error, l.vars.len()), (Some(TOO_DEEP), 0), "{k} references, {text} bytes");
            assert!(t.elapsed() < Duration::from_secs(1), "{k} references, {text} bytes: {:?}", t.elapsed());
        }
    }
    // within the allowance: 15 levels around 64 KiB read 983,040 bytes again
    let l = loader.load(Dialect::Compose, &around(15, 1 << 16));
    assert_eq!((l.error, l.vars.get("A").map(String::len)), (None, Some(1 << 16)));
    let l = loader.load(Dialect::Compose, &chained(15, 1 << 16));
    assert_eq!((l.error, l.vars.get("A").map(String::len)), (None, Some(14 + (1 << 16))));
    // one level reads nothing again, however long the value
    let l = loader.load(Dialect::Compose, &format!("A={}\n", "x".repeat(4 << 20)));
    assert_eq!((l.error, l.vars.get("A").map(String::len)), (None, Some(4 << 20)));
    // other loaders do not expand nested defaults that way and are not limited
    let python = loader.load(Dialect::Python, &nested(N));
    assert_eq!(python.error, None);
    println!(
        "hostile input: compose models 255 nested or sequential ${{NAME:-...}} references and stops at 256, \
         or when the nested levels have read {MAX_EXPANSION} bytes again (255 levels around a megabyte: \
         under a second), with the load error of a limit of the model"
    );
}

/// The four models that expand references, and the two that do not.
const EXPANDING: [Dialect; 4] = [Dialect::Python, Dialect::Godotenv, Dialect::Compose, Dialect::Dotenvy];
const LITERAL: [Dialect; 2] = [Dialect::Npm, Dialect::Node];

/// A file of `levels` lines after the first, each `times` references to the line before:
/// its last value is `10 * times^levels` bytes long.
fn chain(levels: usize, times: usize) -> String {
    let mut text = String::from("V0=aaaaaaaaaa\n");
    for i in 1..=levels {
        text += &format!("V{i}={}\n", format!("${{V{}}}", i - 1).repeat(times));
    }
    text
}

#[test]
fn what_references_fetch_is_limited() {
    let mut loader = Loader::new();
    let mut checks = 0;

    // Six levels of ten: a megabyte in the last value, 1,111,110 bytes fetched in all. The
    // real loaders go on from there: eight levels (446 bytes of file) are a gigabyte.
    for (levels, times) in [(8, 10), (9, 10), (26, 2), (40, 2), (3, 1000), (2, 100_000)] {
        let text = chain(levels, times);
        for d in EXPANDING {
            let t = Instant::now();
            let l = loader.load(d, &text);
            assert_eq!(
                (l.error, l.vars.len(), l.beyond_model()),
                (Some(TOO_LARGE), 0, true),
                "{} {levels}x{times}",
                d.id()
            );
            assert!(t.elapsed() < Duration::from_secs(1), "{} {levels}x{times}: {:?}", d.id(), t.elapsed());
            checks += 1;
        }
        for d in LITERAL {
            let l = loader.load(d, &text);
            assert_eq!((l.error, l.vars.len(), l.beyond_model()), (None, levels + 1, false), "{}", d.id());
            checks += 1;
        }
        // the strict parser expands nothing; the formatter gives the loaders' disagreement
        let _ = check(&text);
        assert!(format(&mut loader, &text, None).is_err());
    }

    // A load that stopped there is not a reading: the comparison names the limit and
    // compares the loaders that were followed, here the two that expand nothing.
    let d = disagreement(&loader.load_all(&chain(8, 10)), &[]);
    assert_eq!(d.errors.map(|e| e.is_some_and(is_model_limit)), [true, false, false, true, true, true]);
    assert!(d.keys.is_empty() && !d.is_empty());
    let d = disagreement(&loader.load_all(&format!("{}B=\"x\" y\n", chain(8, 10))), &[]);
    assert_eq!(d.keys.len(), 1);
    assert_eq!(d.keys[0].values.clone().map(|v| v.is_some()), [false, true, true, false, false, false]);

    // A smaller chain is modelled like any file: five levels are 100,000 bytes.
    let text = chain(4, 10);
    for d in EXPANDING {
        let l = loader.load(d, &text);
        assert_eq!((l.error, l.vars.get("V4").map(String::len)), (None, Some(100_000)), "{}", d.id());
        checks += 1;
    }

    // The limit is exact: references that fetch MAX_EXPANSION bytes are followed, and one
    // byte more is not.
    let kib = "k".repeat(1024);
    let at_limit = format!("X=y\nA={kib}\nB={}\n", "${A}".repeat(MAX_EXPANSION / 1024));
    let beyond = format!("{at_limit}C=${{X}}\n");
    for d in EXPANDING {
        let l = loader.load(d, &at_limit);
        assert_eq!((l.error, l.vars.get("B").map(String::len)), (None, Some(MAX_EXPANSION)), "{}", d.id());
        let l = loader.load(d, &beyond);
        assert_eq!((l.error, l.vars.len()), (Some(TOO_LARGE), 0), "{}", d.id());
        checks += 2;
    }

    // One long value fetched again and again, with no chain: every line is a megabyte to
    // build, and the same key each time keeps the memory flat, so only the time shows it.
    let long = "v".repeat(1 << 19);
    for reference in ["${V}", "\"${V}\""] {
        let text = format!("V={long}\n{}", format!("X={reference}\n").repeat(100_000));
        for d in EXPANDING {
            let t = Instant::now();
            let l = loader.load(d, &text);
            assert_eq!((l.error, l.vars.len()), (Some(TOO_LARGE), 0), "{} {reference}", d.id());
            assert!(t.elapsed() < Duration::from_secs(1), "{} {reference}: {:?}", d.id(), t.elapsed());
            checks += 1;
        }
    }
    // compose fetches a value to test it, too: `${V:+x}` copies V and adds one byte
    let text = format!("V={long}\n{}", "X=${V:+x}\n".repeat(100_000));
    let t = Instant::now();
    let l = loader.load(Dialect::Compose, &text);
    assert_eq!((l.error, l.vars.len()), (Some(TOO_LARGE), 0));
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    checks += 1;

    println!(
        "hostile input: {checks} loads of files whose references multiply or repeat a value: followed up to \
         {MAX_EXPANSION} bytes fetched, to the byte, and refused beyond as a load error in under a second each"
    );
}

#[test]
fn an_interpolator_can_put_every_call_under_one_allowance() {
    let long = "v".repeat(1000);
    let env = |k: &str| (k == "V").then(|| long.clone());

    // without one, each call has MAX_EXPANSION to itself
    let mut it = Interpolator::new();
    assert_eq!(it.allowance_left(), None);
    for _ in 0..3 * MAX_EXPANSION / 1000 {
        assert_eq!(it.substitute("$V", &env).0.as_deref().map(str::len), Ok(1000));
    }
    assert_eq!(it.substitute("${V:?} ${W:?unset}", &env).0.is_err(), true);
    assert_eq!(it.beyond_model(), None);
    let template = "$V".repeat(MAX_EXPANSION / 1000 + 1);
    assert_eq!(it.substitute(&template, &env).0, Err(Detail::TooLarge));
    assert_eq!(it.beyond_model(), Some(&Detail::TooLarge));
    assert_eq!(it.substitute("$V", &env).0.as_deref().map(str::len), Ok(1000));
    // the first limit is the one remembered
    assert_eq!(it.substitute(&"${V:-x}".repeat(256), &env).0, Err(Detail::TooDeep));
    assert_eq!(it.beyond_model(), Some(&Detail::TooLarge));
    let mut it = Interpolator::new();
    assert_eq!(
        it.parse_dotenv(&format!("A={}\n", "${V:-x}".repeat(256)), &env).0,
        Err(DotenvError::Interpolation(Detail::TooDeep))
    );
    assert_eq!(it.beyond_model(), Some(&Detail::TooDeep));

    // with one, the calls draw on it together, whatever they are
    let mut it = Interpolator::with_allowance(10_000);
    for left in (5000..10_000).rev().step_by(1000) {
        assert_eq!(it.substitute("a ${V} b", &env).0.as_deref().map(str::len), Ok(1004));
        assert_eq!(it.allowance_left(), Some(left - 999));
    }
    // three values fetched, and the three bytes of `alt` read again by a nested call
    let (vars, _) = it.parse_dotenv("A=$V\nB=${V:-d}\nC=${V:+alt}\n", &env);
    assert_eq!(vars.map(|v| v["C"].clone()), Ok("alt".to_string()));
    assert_eq!(it.allowance_left(), Some(1997));
    // a key alone on its line copies the value from the caller's environment
    let (vars, _) = it.parse_dotenv_into("V\n", Default::default(), &env, false);
    assert_eq!(vars.map(|v| v["V"].len()), Ok(1000));
    assert_eq!(it.allowance_left(), Some(997));
    assert_eq!(it.beyond_model(), None);
    let (vars, _) = it.parse_dotenv_into("V\n", Default::default(), &env, false);
    assert_eq!(vars, Err(DotenvError::Interpolation(Detail::TooLarge)));
    assert_eq!(it.beyond_model(), Some(&Detail::TooLarge));
    assert_eq!(it.allowance_left(), Some(0));
    assert_eq!(it.substitute("$V", &env).0, Err(Detail::TooLarge));
    assert_eq!(it.parse_dotenv("A=${V}\n", &env).0, Err(DotenvError::Interpolation(Detail::TooLarge)));
    // what fetches nothing still works
    assert_eq!(it.substitute("$$V and $UNSET", &env).0, Ok("$V and ".to_string()));
    assert_eq!(it.parse_dotenv("A=1\n", &env).0.map(|v| v.len()), Ok(1));

    println!(
        "hostile input: an interpolator with one allowance for all its calls refuses the call that goes \
         beyond it and those after it; without one, every call has {MAX_EXPANSION} bytes"
    );
}
