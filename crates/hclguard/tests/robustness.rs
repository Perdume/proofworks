//! No panic, no stack overflow, near-linear time.
//!
//! Everything here runs the whole pipeline a caller can reach: lexing,
//! parsing, the canonical dump, evaluation (`oracle_line`), `lint` and
//! `fix`.

use std::fs;
use std::path::PathBuf;
use std::time::Instant;

fn pipeline(doc: &[u8]) {
    let line = hclguard::canon::oracle_line(doc);
    let findings = hclguard::lint::lint(doc);
    let fixed = hclguard::lint::fix(doc);
    std::hint::black_box((line, findings, fixed));
}

/// Run `f` on a thread with a small stack (the default wasm32 stack is 1 MiB).
fn on_small_stack<F: FnOnce() + Send + 'static>(f: F) {
    std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(f)
        .unwrap()
        .join()
        .expect("panicked or overflowed");
}

const STACK: usize = 512 * 1024;

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn corpus() -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for fam in ["c1500", "regress", "heredoc"] {
        let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(format!("tests/data/{fam}.docs"));
        let raw = fs::read(p).unwrap();
        let mut i = 0;
        while i < raw.len() {
            let n = u32::from_le_bytes(raw[i..i + 4].try_into().unwrap()) as usize;
            out.push(raw[i + 4..i + 4 + n].to_vec());
            i += 4 + n;
        }
    }
    out
}

const SNIPPETS: &[&[u8]] = &[
    b"${",
    b"%{",
    b"}",
    b"~}",
    b"${~",
    b"\"",
    b"<<EOT\n",
    b"<<-EOT\n",
    b"EOT\n",
    b"\n",
    b"(",
    b")",
    b"[",
    b"]",
    b"{",
    b"[*]",
    b".*",
    b"...",
    b"=>",
    b"?",
    b":",
    b"for x in",
    b"if",
    b"endif",
    b"else",
    b"endfor",
    b"1e3",
    b"0.5",
    b"-",
    b"!",
    b"&&",
    b"||",
    b"==",
    b"#",
    b"//",
    b"/*",
    b"*/",
    b"\\",
    b"\\u00e9",
    b"\xcc\x81",
    b"\xff",
    b"\t",
    b"null",
    b"true",
    b",",
    b"=",
    b"::",
];

fn mutate(r: &mut Rng, d: &[u8]) -> Vec<u8> {
    let mut v = d.to_vec();
    for _ in 0..1 + r.below(4) {
        let at = r.below(v.len() + 1);
        match r.below(5) {
            0 if !v.is_empty() => {
                let i = r.below(v.len());
                v[i] = r.next() as u8;
            }
            1 if !v.is_empty() => {
                let end = (at + 1 + r.below(16)).min(v.len());
                v.drain(at.min(end)..end);
            }
            2 if !v.is_empty() => {
                let s = r.below(v.len());
                let e = (s + 1 + r.below(32)).min(v.len());
                let chunk = v[s..e].to_vec();
                v.splice(at..at, chunk);
            }
            _ => {
                let s = SNIPPETS[r.below(SNIPPETS.len())];
                v.splice(at..at, s.iter().copied());
            }
        }
    }
    v
}

#[test]
fn mutated_inputs_never_panic() {
    on_small_stack(|| {
        let docs = corpus();
        let mut r = Rng(0x9e37_79b9_7f4a_7c15);
        let t = Instant::now();
        let (mut n, mut bytes, mut accepted) = (0u64, 0usize, 0u64);
        for round in 0..8 {
            for d in &docs {
                let m = if round == 0 {
                    d.clone()
                } else {
                    mutate(&mut r, d)
                };
                bytes += m.len();
                accepted += hclguard::parser::parse(&m).is_ok() as u64;
                pipeline(&m);
                n += 1;
            }
        }
        let s = t.elapsed().as_secs_f64();
        println!(
            "robustness: {n} corpus and mutated documents through lex/parse/eval/lint/fix without a panic \
             ({accepted} still parse, {:.1} MB, {:.0} docs/s, {} KiB stack)",
            bytes as f64 / 1e6,
            n as f64 / s,
            STACK / 1024
        );
    });
}

/// `(open, leaf, close)` repeated `k` times inside `a = ...`.
fn nest(open: &str, leaf: &str, close: &str, k: usize) -> Vec<u8> {
    format!("a = {}{}{}\n", open.repeat(k), leaf, close.repeat(k)).into_bytes()
}

fn chain(head: &str, op: &str, k: usize) -> Vec<u8> {
    format!("a = {}{}\n", head, op.repeat(k)).into_bytes()
}

fn deep(k: usize) -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("paren", nest("(", "1", ")", k)),
        ("tuple", nest("[", "", "]", k)),
        ("object", nest("{a = ", "1", "}", k)),
        ("call", nest("max(", "1", ")", k)),
        ("not", nest("!", "true", "", k)),
        ("neg", nest("-", "1", "", k)),
        ("cond", nest("true ? 1 : ", "0", "", k)),
        ("for", nest("[for x in ", "[1]", " : x]", k)),
        ("interp", nest("\"${", "1", "}\"", k)),
        (
            "if",
            format!(
                "a = \"{}x{}\"\n",
                "%{if true}".repeat(k),
                "%{endif}".repeat(k)
            )
            .into_bytes(),
        ),
        (
            "tfor",
            format!(
                "a = \"{}x{}\"\n",
                "%{for v in [1]}".repeat(k),
                "%{endfor}".repeat(k)
            )
            .into_bytes(),
        ),
        (
            "block",
            format!("{}{}", "b {\n".repeat(k), "}\n".repeat(k)).into_bytes(),
        ),
        ("add", chain("1", " + 1", k)),
        ("or", chain("true", " || false", k)),
        ("mixed", chain("1", " * 2 - 3 / 4 % 5 + 6", k)),
        ("index", chain("[[1]]", "[0]", k)),
        ("dyn-index", chain("x", "[y]", k)),
        ("splat", chain("x", "[*]", k)),
        ("attr-splat", chain("x.*", ".a", k)),
        ("legacy", chain("x", ".0", k)),
    ]
}

#[test]
fn deep_nesting_on_a_small_stack() {
    on_small_stack(|| {
        let ks = [
            1usize, 2, 50, 100, 126, 127, 128, 129, 130, 200, 255, 256, 257, 500, 510, 511, 512,
            513, 1000, 100_000,
        ];
        let mut limited = 0;
        let mut shapes = 0;
        for &k in &ks {
            for (name, doc) in deep(k) {
                shapes += 1;
                let line = hclguard::canon::oracle_line(&doc);
                if line.contains("\tU\t") {
                    limited += 1;
                    let f = hclguard::lint::lint(&doc);
                    assert_eq!(f.len(), 1, "{name} k={k}");
                    assert_eq!(f[0].rule.id(), "HG100", "{name} k={k}");
                } else {
                    // Literal index steps, legacy `.0` steps and attribute steps
                    // after a splat extend one traversal node instead of nesting.
                    let flat = matches!(name, "index" | "legacy" | "attr-splat");
                    assert!(
                        k <= 1000 || flat,
                        "{name} k={k} parsed past the nesting limits"
                    );
                }
                pipeline(&doc);
            }
        }
        // Everything written by hand stays far below the limits.
        for (name, doc) in deep(100) {
            let line = hclguard::canon::oracle_line(&doc);
            assert!(
                !line.contains("\tU\t"),
                "{name}: 100 levels must be within the limits"
            );
        }
        println!(
            "stack safety: {shapes} nested shapes up to 100,000 levels on a {} KiB stack, \
             no overflow ({limited} past the limits reported as HG100)",
            STACK / 1024
        );
    });
}

fn time_of(doc: &[u8]) -> f64 {
    let mut best = f64::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        pipeline(doc);
        best = best.min(t.elapsed().as_secs_f64());
    }
    best
}

fn wide(k: usize) -> Vec<(&'static str, Vec<u8>)> {
    let attrs: String = (0..k).map(|i| format!("a{i} = {i}\n")).collect();
    let blocks: String = (0..k)
        .map(|i| format!("resource \"t\" \"r{i}\" {{\n  x = \"v{i}\"\n}}\n"))
        .collect();
    let obj: String = (0..k)
        .map(|i| format!("k{} = {i}, ", i % (k / 2 + 1)))
        .collect();
    let tuple: String = (0..k).map(|i| format!("{i}, ")).collect();
    let tmpl: String = (0..k)
        .map(|i| format!("x${{{i}}}y%{{if true}}z%{{endif}}"))
        .collect();
    let heredoc: String = (0..k).map(|i| format!("  line {i} ${{1}}\n")).collect();
    let comments: String = (0..k).map(|i| format!("# comment {i}\n")).collect();
    let paren_nl: String = "\n".repeat(k * 8);
    vec![
        ("attributes", attrs.into_bytes()),
        ("blocks", blocks.into_bytes()),
        ("object", format!("a = {{{obj}}}\n").into_bytes()),
        ("tuple", format!("a = [{tuple}]\n").into_bytes()),
        (
            "for",
            format!("a = {{for i, v in [{tuple}] : v => i...}}\n").into_bytes(),
        ),
        ("template", format!("a = \"{tmpl}\"\n").into_bytes()),
        (
            "heredoc",
            format!("a = <<-EOT\n{heredoc}EOT\n").into_bytes(),
        ),
        ("comments", format!("{comments}a = 1\n").into_bytes()),
        (
            "newlines-in-parens",
            format!("a = ({paren_nl}1{paren_nl})\n").into_bytes(),
        ),
        (
            "string",
            format!("a = \"{}\"\n", "é".repeat(k * 4)).into_bytes(),
        ),
        // Not here: number literals. Like Go's math/big (and so Terraform),
        // reading an n-digit literal takes O(n^2) time (20 ms at 32,000 digits).
        (
            "rejected",
            format!("{}a = = 1\n", "b = 1\n".repeat(k)).into_bytes(),
        ),
    ]
}

#[test]
fn linear_time() {
    on_small_stack(|| {
        let (k1, k2) = (2_000usize, 16_000usize);
        let small = wide(k1);
        let large = wide(k2);
        let mut worst = (0.0f64, "");
        for ((name, a), (_, b)) in small.iter().zip(&large) {
            let (ta, tb) = (time_of(a), time_of(b));
            let ratio = tb / ta.max(1e-6);
            // 8x the input: linear is 8, quadratic would be 64.
            assert!(
                ratio < 24.0,
                "{name}: {:.0} KB in {ta:.4}s, {:.0} KB in {tb:.4}s (x{ratio:.1})",
                a.len() as f64 / 1e3,
                b.len() as f64 / 1e3
            );
            if std::env::var_os("HCLGUARD_TIMES").is_some() {
                println!(
                    "  {name:20} {:>8.0} KB {ta:.4}s  {:>8.0} KB {tb:.4}s  x{ratio:.1}",
                    a.len() as f64 / 1e3,
                    b.len() as f64 / 1e3
                );
            }
            if ratio > worst.0 {
                worst = (ratio, name);
            }
        }
        println!(
            "linear time: {} input shapes at 8x size take at most x{:.1} the time ({})",
            small.len(),
            worst.0,
            worst.1
        );
    });
}

/// `unit` repeated to `n` bytes, between `head` and `tail`.
fn grown(head: &str, unit: &str, tail: &str, n: usize) -> Vec<u8> {
    format!("{head}{}{tail}", unit.repeat(n / unit.len())).into_bytes()
}

/// Attributes or object items `{key} = {value}` for `i` in `0..n`.
fn items(n: usize, sep: &str, item: impl Fn(usize) -> String) -> String {
    (0..n).map(|i| item(i) + sep).collect()
}

#[test]
fn linear_time_at_twice_the_size() {
    // What used to take the square of the size:
    // - `/*` that no `*/` follows, repeated: the scanner looked for the end of
    //   the comment from every `/*` to the end of the input (256 KiB took 4 s
    //   in `lint`); with a line break after each, and without;
    // - a finding on every line, or many on one line: `lint` counted the
    //   line and column of each from the start of the input;
    // - objects: keys written in descending order (each was inserted at the
    //   front of the sorted list), the attributes of two objects matched up
    //   by name (a linear search for every attribute) in a conditional, and
    //   the keys of a `for` expression (a linear search for each);
    // - the elements of two lists of different lengths in a conditional,
    //   unified to one type as cty does it: every type compared with every
    //   other to order them, and with many numbers and one bool, every
    //   number tried as the type of all the others.
    //
    // Each is timed on an input past the CPU caches and on one twice its
    // size, so that the two runs differ in size alone. Twice the input is
    // twice the time for linear work and four times for the square; three
    // times is the limit.
    const KIB: usize = 1 << 10;
    let comments = |unit: &'static str| move |n: usize| grown("", unit, "", n);
    // `lint` lexes the input twice and parses it
    let lint_of = |d: &[u8]| drop(std::hint::black_box(hclguard::lint::lint(d)));
    let eval_of = |d: &[u8]| {
        let body = hclguard::parser::parse(d).expect("parses");
        drop(std::hint::black_box(hclguard::eval::eval_body_attrs(&body)));
    };
    let object = |n: usize| items(n / 16, ", ", |i| format!("k{i:07} = \"\""));
    // (shape, what runs, size of the smaller input, input of about n bytes)
    type Make = Box<dyn Fn(usize) -> Vec<u8>>;
    let shapes: Vec<(&str, &str, &dyn Fn(&[u8]), usize, Make)> = vec![
        ("/* and a line break", "lint", &lint_of, 1024 * KIB, Box::new(comments("/*\n"))),
        ("/* and a space", "lint", &lint_of, 1024 * KIB, Box::new(comments("/* "))),
        (
            "strip markers on one line",
            "lint",
            &lint_of,
            512 * KIB,
            Box::new(|n| grown("a = \"", "${~1~}", "\"\n", n)),
        ),
        (
            "a strip marker on every line",
            "lint",
            &lint_of,
            512 * KIB,
            Box::new(|n| items(n / 20, "\n", |i| format!("a{i:07} = \"${{~1}}\"")).into_bytes()),
        ),
        (
            "object keys in descending order",
            "parse, eval",
            &eval_of,
            512 * KIB,
            Box::new(|n| {
                let k = n / 16;
                format!("a = {{{}}}\n", items(k, ", ", |i| format!("k{:07} = \"\"", k - i))).into_bytes()
            }),
        ),
        (
            "two objects in a conditional",
            "parse, eval",
            &eval_of,
            512 * KIB,
            Box::new(|n| {
                let k = n / 34;
                let a = items(k, ", ", |i| format!("k{i:07} = true"));
                let b = items(k, ", ", |i| format!("k{i:07} = \"\""));
                format!("a = true ? {{{a}}} : {{{b}}}\n").into_bytes()
            }),
        ),
        (
            "a for expression with a key for each element",
            "parse, eval",
            &eval_of,
            256 * KIB,
            Box::new(move |n| format!("a = {{for k, v in {{{}}} : k => v}}\n", object(n)).into_bytes()),
        ),
        (
            "a for expression grouping by key",
            "parse, eval",
            &eval_of,
            256 * KIB,
            Box::new(move |n| format!("a = {{for k, v in {{{}}} : k => v...}}\n", object(n)).into_bytes()),
        ),
        (
            "numbers, strings and bools in a conditional",
            "parse, eval",
            &eval_of,
            256 * KIB,
            Box::new(|n| grown("a = true ? [", "1, \"a\", true, ", "] : [1]\n", n)),
        ),
        (
            "numbers and one bool in a conditional",
            "parse, eval",
            &eval_of,
            256 * KIB,
            Box::new(|n| grown("a = true ? [", "1, ", "true] : [1]\n", n)),
        ),
    ];
    let mut report = Vec::new();
    for (shape, what, f, size, make) in &shapes {
        let (small, large) = (make(*size), make(2 * size));
        let best_of_3 = |d: &[u8]| {
            (0..3)
                .map(|_| {
                    let t = Instant::now();
                    f(d);
                    t.elapsed().as_secs_f64()
                })
                .fold(f64::MAX, f64::min)
        };
        let measure = || (best_of_3(&small), best_of_3(&large));
        // A machine that is busy with the other tests can slow one of the
        // two down: measured again, up to twice, before it counts. The
        // square fails every time.
        let (mut a, mut b) = measure();
        for _ in 0..2 {
            if b / a.max(1e-4) < 3.0 {
                break;
            }
            (a, b) = measure();
        }
        assert!(
            b / a.max(1e-4) < 3.0,
            "{shape} ({what}): twice the input took {:.1}x the time ({a:.4} s, {b:.4} s)",
            b / a
        );
        report.push(format!("{shape} x{:.1} ({} KiB {b:.2} s)", b / a.max(1e-4), 2 * size / KIB));
    }
    println!(
        "linear time: twice the input under 3x the time for {} shapes that took the square: {}",
        shapes.len(),
        report.join(", ")
    );
}
