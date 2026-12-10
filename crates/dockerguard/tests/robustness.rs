//! No panic, no stack overflow, linear time.

mod common;

use common::generate as gen_;
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

#[test]
fn mutated_inputs_never_panic() {
    let seeds = common::corpus::seeds();
    let t = Instant::now();
    let mut n = 0u64;
    let mut bytes = 0usize;
    for kind in ["mutate", "heredoc", "mixed", "stages"] {
        for i in 1_000_000..1_075_000u64 {
            let d = gen_::doc(kind, i, &seeds);
            bytes += d.len();
            let rep = dockerguard::lint(&d);
            let _ = dockerguard::dump::canonical(&rep.parsed);
            n += 1;
        }
    }
    let s = t.elapsed().as_secs_f64();
    println!(
        "robustness: {n} generated/mutated documents parsed + linted without a panic ({:.1} MB, {:.0} docs/s)",
        bytes as f64 / 1e6,
        n as f64 / s
    );
}

/// Held by each test that times lint, so that the timing tests do not run at
/// the same time and slow each other down.
static TIMING: Mutex<()> = Mutex::new(());

fn timing() -> MutexGuard<'static, ()> {
    TIMING.lock().unwrap_or_else(|e| e.into_inner())
}

fn time_of(doc: &[u8]) -> f64 {
    let t = Instant::now();
    let rep = dockerguard::lint(doc);
    std::hint::black_box(&rep);
    t.elapsed().as_secs_f64()
}

fn shapes(k: usize) -> Vec<(&'static str, Vec<u8>)> {
    let mut v = Vec::new();
    v.push(("instructions", {
        let mut s = b"FROM a\n".to_vec();
        for i in 0..k {
            s.extend_from_slice(format!("RUN echo {i} && ls -la /tmp\n").as_bytes());
        }
        s
    }));
    v.push(("continuation", {
        let mut s = b"FROM a\nRUN true".to_vec();
        for _ in 0..k {
            s.extend_from_slice(b" \\\n  && echo x # y");
        }
        s.push(b'\n');
        s
    }));
    v.push(("heredoc body", {
        let mut s = b"FROM a\nRUN <<EOF\n".to_vec();
        for _ in 0..k {
            s.extend_from_slice(b"USER 1000 && echo\n");
        }
        s.extend_from_slice(b"EOF\n");
        s
    }));
    v.push(("heredoc words", {
        let mut s = b"FROM a\nRUN true".to_vec();
        for i in 0..k / 4 {
            s.extend_from_slice(format!(" a<<W{i} \\\n").as_bytes());
        }
        s.extend_from_slice(b"\n");
        for i in 0..k / 4 {
            s.extend_from_slice(format!("W{i}\n").as_bytes());
        }
        s
    }));
    v.push(("stages", {
        let mut s = b"FROM a AS s0\n".to_vec();
        for i in 1..k {
            s.extend_from_slice(format!("FROM s{} AS s{i}\nUSER {i}\n", i - 1).as_bytes());
        }
        s
    }));
    v.push(("json", {
        let mut s = b"FROM a\nCMD [".to_vec();
        for i in 0..k {
            s.extend_from_slice(format!("\"a{i}\", \\\n").as_bytes());
        }
        s.extend_from_slice(b"\"z\"]\n");
        s
    }));
    v
}

#[test]
fn time_is_linear() {
    let _timing = timing();
    let small = shapes(20_000);
    let big = shapes(80_000);
    for ((name, a), (_, b)) in small.iter().zip(&big) {
        let ta = (0..3).map(|_| time_of(a)).fold(f64::MAX, f64::min);
        let tb = (0..3).map(|_| time_of(b)).fold(f64::MAX, f64::min);
        let ratio = tb / ta.max(1e-6);
        println!(
            "linear time: {name:14} {:>8} B {:7.2} ms, 4x input {:7.2} ms (x{ratio:.1})",
            a.len(),
            ta * 1e3,
            tb * 1e3
        );
        assert!(ratio < 10.0, "{name}: 4x input took {ratio:.1}x the time");
    }
}

/// `unit(i)` again and again until the document has `bytes` bytes.
fn repeated(head: &str, unit: impl Fn(usize) -> String, tail: &str, bytes: usize) -> Vec<u8> {
    let mut s = head.as_bytes().to_vec();
    let mut i = 0;
    while s.len() + tail.len() < bytes {
        s.extend_from_slice(unit(i).as_bytes());
        i += 1;
    }
    s.extend_from_slice(tail.as_bytes());
    s
}

#[test]
fn twice_the_input_is_under_three_times_the_time() {
    let _timing = timing();
    // What used to take the square of the size (or of size times depth):
    // - a file of FROM lines: each FROM looked for its base among all the
    //   stages before it (80,000 `FROM scratch` lines, 1 MB, took 11 s);
    // - one RUN line with a heredoc per word: every `<<WORD` was compared with
    //   every heredoc (40,000 heredocs, 740 KB, 2.7 s);
    // - 250 nested `${a:-...}` around a long word: the lexer copied the text
    //   inside into every level above (1 MB, 1.5 s).
    //
    // Each is timed on a document and on one twice its size, both far larger
    // than the caches (1 and 2 MiB, several times that once parsed), so that
    // the two runs differ in size alone. Twice the input is twice the time when
    // linear and four times for the square; three times is the limit. The
    // depth of `${` is capped (256), so that shape is also timed at 250 levels
    // against 1 level of the same size: the copying made it about 40 times
    // slower.
    let nested = |depth: usize, n: usize| {
        let head = format!("FROM a\nRUN <<{}", "${a:-".repeat(depth));
        let tail = format!("{}\nx\n", "}".repeat(depth));
        repeated(&head, |_| "xxxxxx\\\n".into(), &tail, n)
    };
    let check = |what: String, a: &[u8], b: &[u8]| {
        let measure = || {
            let ta = (0..3).map(|_| time_of(a)).fold(f64::MAX, f64::min);
            let tb = (0..3).map(|_| time_of(b)).fold(f64::MAX, f64::min);
            (ta, tb)
        };
        // A machine that is busy with the other tests can slow one of the two
        // down: measured again, up to twice, before it counts. The square fails
        // every time.
        let (mut ta, mut tb) = measure();
        for _ in 0..2 {
            if tb / ta.max(1e-4) < 3.0 {
                break;
            }
            (ta, tb) = measure();
        }
        assert!(
            tb / ta.max(1e-4) < 3.0,
            "{what} took {:.1}x the time ({ta:.4} s, {tb:.4} s)",
            tb / ta
        );
        (tb, tb / ta)
    };
    let shapes: [(&str, &dyn Fn(usize) -> Vec<u8>); 5] = [
        ("FROM scratch lines", &|n| {
            repeated("", |_| "FROM scratch\n".into(), "", n)
        }),
        ("FROM chain", &|n| {
            repeated(
                "FROM a AS s0\n",
                |i| format!("FROM s{i} AS s{}\n", i + 1),
                "",
                n,
            )
        }),
        ("FROM the first stage", &|n| {
            repeated(
                "FROM a AS s0\n",
                |i| format!("FROM s0 AS s{}\n", i + 1),
                "",
                n,
            )
        }),
        ("heredocs on one line", &|n| {
            // the bodies take about a third of the file
            let words = repeated(
                "FROM a\nRUN",
                |i| format!(" <<E{i} \\\n"),
                " x\n",
                n * 2 / 3,
            );
            let k = words.iter().filter(|&&b| b == b'<').count() / 2;
            let mut d = words;
            for i in 0..k {
                d.extend_from_slice(format!("E{i}\n").as_bytes());
            }
            d
        }),
        ("250 nested ${a:-...}", &|n| nested(250, n)),
    ];
    let mut report = Vec::new();
    for (name, make) in shapes {
        let (t, r) = check(
            format!("{name}: twice the input"),
            &make(1 << 20),
            &make(2 << 20),
        );
        report.push(format!("{name} {t:.2} s (x{r:.1})"));
    }
    let (t, r) = check(
        "250 nested ${a:-...}: 250 levels against 1".into(),
        &nested(1, 2 << 20),
        &nested(250, 2 << 20),
    );
    println!(
        "linear time: lint of 2 MiB: {} (twice the input costs under 3x); ${{a:-...}} 250 levels deep {t:.2} s, x{r:.1} of 1 level",
        report.join(", ")
    );
}

#[test]
fn deep_nesting_is_stack_safe() {
    let run = |name: &str, doc: Vec<u8>| {
        let r = std::thread::Builder::new()
            .stack_size(512 * 1024)
            .spawn(move || {
                let rep = dockerguard::lint(&doc);
                dockerguard::dump::canonical(&rep.parsed).len()
            });
        assert!(
            r.unwrap().join().is_ok(),
            "{name} overflowed a 512 KiB stack"
        );
    };
    let mut d = b"FROM a\nRUN <<".to_vec();
    for _ in 0..100_000 {
        d.extend_from_slice(b"${a:-");
    }
    d.extend_from_slice(b"\nx\n");
    run("${ nesting", d);
    let mut d = b"FROM a\n".to_vec();
    for _ in 0..100_000 {
        d.extend_from_slice(b"ONBUILD ");
    }
    d.extend_from_slice(b"RUN x\n");
    run("ONBUILD chain", d);
    run(
        "JSON depth",
        [
            b"FROM a\nCMD ".to_vec(),
            vec![b'['; 200_000],
            vec![b']'; 200_000],
            b"\n".to_vec(),
        ]
        .concat(),
    );
    let mut d = b"FROM a AS s0\n".to_vec();
    for i in 1..100_000 {
        d.extend_from_slice(format!("FROM s{} AS s{i}\n", i - 1).as_bytes());
    }
    run("stage chain", d);
    println!("stack safety: 100k-deep ${{...}}, ONBUILD, JSON and stage chains on a 512 KiB stack");
}
