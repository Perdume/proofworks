//! No panic, no stack overflow, linear time.

mod common;

use common::generate as gen_;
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
