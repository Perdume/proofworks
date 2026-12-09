//! Hostile input: files built to hit the slow or deep paths of the six models, the strict
//! parser and the formatter. Each runs in linear time on a 1 MiB stack, and the one limit
//! (compose's interpolation depth) is reported as a load error, not a hang.
use std::time::{Duration, Instant};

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
    // other loaders do not expand nested defaults that way and are not limited
    let python = loader.load(Dialect::Python, &nested(N));
    assert_eq!(python.error, None);
    println!(
        "hostile input: compose models 255 nested or sequential ${{NAME:-...}} references and refuses 256 \
         or more as a load error"
    );
}
