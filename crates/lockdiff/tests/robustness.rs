//! Hostile and large input: lockdiff returns an error or a report, never
//! panics, and scales linearly.

use std::fmt::Write as _;
use std::time::Instant;

const DATA: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

fn fixtures() -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for set in ["npm", "signals"] {
        for e in std::fs::read_dir(format!("{DATA}/{set}")).unwrap() {
            let p = e.unwrap().path();
            if p.extension().is_some_and(|x| x == "json") {
                out.push((p.display().to_string(), std::fs::read(&p).unwrap()));
            }
        }
    }
    out.sort();
    out
}

const TOKENS: &[&[u8]] = &[
    b"\"",
    b"{",
    b"}",
    b"[",
    b"]",
    b",",
    b":",
    b"null",
    b"true",
    b"0",
    b"-1e999",
    b"\"\\u0000\"",
    b"\"node_modules/\"",
    b"\"link\":true",
    b"\"resolved\":\"file:..\"",
    b"\"version\":\"\"",
    b"\"lockfileVersion\":2",
    b"\"dependencies\":{}",
    b"<<<<<<< HEAD\n",
    b"\xef\xbb\xbf",
    b"\xff",
    b"\"bundleDependencies\":true",
    b"\"workspaces\":[\"**\"]",
    b"\"inBundle\":true",
];

/// String contents that keep the JSON valid but stress the reader.
const STRINGS: &[&str] = &[
    "",
    "*",
    "^1",
    "1.0.0",
    "0.0.0-0",
    "9007199254740992.0.0",
    "file:..",
    "file:../../../etc",
    "node_modules/a",
    "node_modules/@s/a/node_modules/a",
    "a/node_modules/b",
    "../x",
    "git+ssh://git@github.com/a/b.git#c",
    "github:a/b",
    "https://registry.npmjs.org@evil.example/a/-/a-1.0.0.tgz",
    "http://x/a.tgz",
    "npm:a@^1",
    "npm:@s/a",
    "sha512-",
    "sha1-x sha512-y",
    "true",
    "link",
    "\\u0000",
    "\\ud800",
    "%2f",
    "@",
    "@s/",
    "/",
];

fn mutate(rng: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut v = src.to_vec();
    for _ in 0..1 + rng.below(4) {
        if v.is_empty() {
            v.extend_from_slice(b"{}");
        }
        let i = rng.below(v.len());
        if rng.below(2) == 0 {
            // replace one string's contents: the JSON stays valid
            let quotes: Vec<usize> = v
                .iter()
                .enumerate()
                .filter(|(_, b)| **b == b'"')
                .map(|(k, _)| k)
                .collect();
            if quotes.len() >= 2 {
                let q = rng.below(quotes.len() - 1);
                let (a, b) = (quotes[q], quotes[q + 1]);
                let t = STRINGS[rng.below(STRINGS.len())].as_bytes();
                v.splice(a + 1..b, t.iter().copied());
                continue;
            }
        }
        match rng.below(5) {
            0 => v[i] = rng.next() as u8,
            1 => {
                let n = rng.below(64).min(v.len() - i);
                v.drain(i..i + n);
            }
            2 => {
                let t = TOKENS[rng.below(TOKENS.len())];
                v.splice(i..i, t.iter().copied());
            }
            3 => {
                // duplicate a slice: repeated keys, repeated entries
                let n = rng.below(400).min(v.len() - i);
                let s: Vec<u8> = v[i..i + n].to_vec();
                let j = rng.below(v.len());
                v.splice(j..j, s);
            }
            _ => v.truncate(i),
        }
    }
    v
}

#[test]
fn mutated_lockfiles_never_panic() {
    let fx = fixtures();
    let base: Vec<lockdiff::Lockfile> = fx
        .iter()
        .map(|(_, b)| lockdiff::parse_named("package-lock.json", b).unwrap())
        .collect();
    let seed = std::env::var("LOCKDIFF_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x10cd_1ff0_2026_1209u64);
    let rounds = std::env::var("LOCKDIFF_FUZZ_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(240);
    let mut rng = Rng(seed);
    let (mut ok, mut err) = (0, 0);
    for round in 0..rounds {
        for (k, (name, bytes)) in fx.iter().enumerate() {
            let m = mutate(&mut rng, bytes);
            match lockdiff::parse_named("package-lock.json", &m) {
                Ok(lock) => {
                    ok += 1;
                    let r = lockdiff::diff(&base[k], &lock);
                    let _ = lockdiff::render::text(&r, 5);
                    let j =
                        lockdiff::render::json(&r, 0, ["a", "b"], Some(lockdiff::Severity::High));
                    assert!(
                        !j.contains('\n'),
                        "{name} round {round}: JSON output spans lines"
                    );
                    let back = lockdiff::diff(&lock, &base[k]);
                    let _ = lockdiff::render::text(&back, 0);
                    let _ = lockdiff::range_mismatches(&lock);
                }
                Err(e) => {
                    err += 1;
                    assert!(!e.message.is_empty());
                    assert!(
                        e.offset.is_none_or(|o| o <= m.len() + 3),
                        "{name}: offset {:?} past the end",
                        e.offset
                    );
                }
            }
        }
    }
    println!("mutations: {ok} parsed and diffed, {err} rejected, no panic");
    assert!(
        ok * 10 > rounds * fx.len() && err * 10 > rounds * fx.len(),
        "{ok} ok / {err} err: the mutator is not exercising both paths"
    );
}

#[test]
fn deep_json_is_an_error_not_a_crash() {
    for open in [
        &b"["[..],
        b"{\"a\":",
        b"{\"lockfileVersion\":1,\"dependencies\":{\"a\":{\"dependencies\":",
    ] {
        let mut v = Vec::new();
        for _ in 0..200_000 {
            v.extend_from_slice(open);
        }
        assert!(lockdiff::parse_named("package-lock.json", &v).is_err());
    }
}

/// A v1 tree nested as deep as the JSON depth limit allows, and a v3 lockfile
/// with a 400-level node_modules chain.
#[test]
fn deep_trees_are_read() {
    let mut s = String::from("{\"lockfileVersion\":1,\"dependencies\":");
    let depth = 60;
    for i in 0..depth {
        write!(
            s,
            "{{\"p{i}\":{{\"version\":\"1.0.{i}\",\"requires\":{{\"p{}\":\"*\"}},\"dependencies\":",
            i + 1
        )
        .unwrap();
    }
    s.push_str("{}");
    for _ in 0..depth {
        s.push_str("}}");
    }
    s.push('}');
    let lock = lockdiff::parse_named("package-lock.json", s.as_bytes()).unwrap();
    assert_eq!(lock.packages.len(), depth);

    let mut s =
        String::from("{\"lockfileVersion\":3,\"packages\":{\"\":{\"dependencies\":{\"a\":\"*\"}}");
    let mut loc = String::new();
    let levels = 400;
    for i in 0..levels {
        if !loc.is_empty() {
            loc.push('/');
        }
        loc.push_str("node_modules/a");
        write!(
            s,
            ",\"{loc}\":{{\"version\":\"{i}.0.0\",\"dependencies\":{{\"a\":\"*\",\"b\":\"*\"}}}}"
        )
        .unwrap();
    }
    s.push_str(",\"node_modules/b\":{\"version\":\"1.0.0\"}}}");
    let t = Instant::now();
    let lock = lockdiff::parse_named("package-lock.json", s.as_bytes()).unwrap();
    assert_eq!(lock.packages.len(), levels + 1);
    let r = lockdiff::diff(&lock, &lock);
    assert!(r.changes.is_empty());
    println!("400-level chain read and diffed in {:?}", t.elapsed());
}

/// A synthetic v3 lockfile shaped like a large monorepo: `n` packages, 1 in 8
/// nested under another, 4 dependencies each, registry tarballs.
fn synthetic(n: usize, bump: usize) -> String {
    let mut s = String::from(
        "{\"name\":\"big\",\"lockfileVersion\":3,\"requires\":true,\"packages\":{\"\":{\"name\":\"big\",\"dependencies\":{",
    );
    for i in 0..50.min(n) {
        if i > 0 {
            s.push(',');
        }
        write!(s, "\"pkg-{i}\":\"^1.0.0\"").unwrap();
    }
    s.push_str("}}");
    for i in 0..n {
        let loc = if i % 8 == 7 {
            format!("node_modules/pkg-{}/node_modules/pkg-{i}", i - 1)
        } else {
            format!("node_modules/pkg-{i}")
        };
        let minor = if i < bump { 1 } else { 0 };
        write!(
            s,
            ",\"{loc}\":{{\"version\":\"1.{minor}.{}\",\"resolved\":\"https://registry.npmjs.org/pkg-{i}/-/pkg-{i}-1.{minor}.{}.tgz\",\"integrity\":\"sha512-{i:0>20}{minor}\",\"dependencies\":{{",
            i % 10,
            i % 10
        )
        .unwrap();
        for d in 1..=4 {
            if d > 1 {
                s.push(',');
            }
            write!(s, "\"pkg-{}\":\"^1.0.0\"", (i * 7 + d * 13) % n).unwrap();
        }
        s.push_str("}}");
    }
    s.push_str("}}");
    s
}

fn time_diff(n: usize) -> (f64, usize) {
    let (a, b) = (synthetic(n, 0), synthetic(n, n / 10));
    let t = Instant::now();
    let la = lockdiff::parse_named("package-lock.json", a.as_bytes()).unwrap();
    let lb = lockdiff::parse_named("package-lock.json", b.as_bytes()).unwrap();
    let r = lockdiff::diff(&la, &lb);
    let _ = lockdiff::render::json(&r, 0, ["a", "b"], Some(lockdiff::Severity::High));
    (t.elapsed().as_secs_f64(), r.changes.len())
}

#[test]
fn scales_linearly() {
    let _ = time_diff(1000); // warm up
    let (small, c1) = time_diff(4_000);
    let (large, c2) = time_diff(16_000);
    assert_eq!((c1, c2), (400, 1600));
    let ratio = large / small;
    println!(
        "4k packages: {:.1} ms, 16k packages: {:.1} ms (x{ratio:.1} for 4x the input; {:.0} packages/s)",
        small * 1e3,
        large * 1e3,
        32_000.0 / large
    );
    // linear is ~4x; quadratic would be ~16x. Ratio, not absolute time, so a
    // slow CI runner does not fail the gate (GAPS.md G19).
    assert!(ratio < 9.0, "16k/4k time ratio {ratio:.1}: superlinear");
}

/// A root that bundles a package everything depends on makes the
/// bundled-dependency search long. lockdiff searches exactly up to a step
/// budget, then says so in a note.
#[test]
fn bundle_search_is_bounded() {
    let bundle = |n| {
        synthetic(n, 0).replacen(
            "\"name\":\"big\",\"dependencies\"",
            "\"name\":\"big\",\"bundleDependencies\":[\"pkg-0\"],\"dependencies\"",
            1,
        )
    };
    let small = lockdiff::parse_named("package-lock.json", bundle(2_000).as_bytes()).unwrap();
    assert!(small.notes.is_empty(), "{:?}", small.notes);
    assert_eq!(small.packages.iter().filter(|p| p.bundled).count(), 2_000);
    let t = Instant::now();
    let big = lockdiff::parse_named("package-lock.json", bundle(16_000).as_bytes()).unwrap();
    println!(
        "16k packages under a bundling root: {:?}, notes {:?}",
        t.elapsed(),
        big.notes
    );
    assert!(
        big.notes
            .iter()
            .any(|n| n.contains("bundled-dependency membership")),
        "{:?}",
        big.notes
    );
    let r = lockdiff::diff(&small, &big);
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("after: bundled-dependency")),
        "{:?}",
        r.notes
    );
}

// --- Cargo, Python and Go -----------------------------------------------------

/// Pieces of TOML, requirements-file and go.mod/go.sum syntax.
const TEXT_TOKENS: &[&[u8]] = &[
    b"\"",
    b"'",
    b"=",
    b"{",
    b"}",
    b"[",
    b"]",
    b"[[package]]\n",
    b",",
    b"\n",
    b"\r\n",
    b"\\\n",
    b"#",
    b" ",
    b"\t",
    b"version = 1\n",
    b"version = \"\"\n",
    b"source = { git = \"https://h/r?rev=x#y\" }\n",
    b"source = \"git+https://h/r#y\"\n",
    b"dependencies = [\"a 1.0.0 (registry+x)\"]\n",
    b"--hash=sha256:",
    b"-r other.txt\n",
    b"-e .\n",
    b"--index-url http://h/\n",
    b"a @ https://h/a-1.0-py3-none-any.whl\n",
    b"require (\n",
    b")\n",
    b"replace a => ./b\n",
    b"replace a v1.0.0 => b v1.2.3\n",
    b"//",
    b"/*",
    b"// indirect",
    b"`",
    b"h1:",
    b"/go.mod",
    "\u{3000}".as_bytes(),
    b"\xef\xbb\xbf",
    b"\xff",
    b"<<<<<<< HEAD\n",
];

fn text_mutate(rng: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut v = src.to_vec();
    for _ in 0..1 + rng.below(4) {
        if v.is_empty() {
            v.push(b'\n');
        }
        let i = rng.below(v.len());
        match rng.below(6) {
            0 => v[i] = rng.next() as u8,
            1 => {
                let n = rng.below(64).min(v.len() - i);
                v.drain(i..i + n);
            }
            2 | 3 => {
                let t = TEXT_TOKENS[rng.below(TEXT_TOKENS.len())];
                v.splice(i..i, t.iter().copied());
            }
            4 => {
                let n = rng.below(400).min(v.len() - i);
                let s: Vec<u8> = v[i..i + n].to_vec();
                let j = rng.below(v.len());
                v.splice(j..j, s);
            }
            _ => v.truncate(i),
        }
    }
    v
}

fn format_fixtures() -> Vec<(String, lockdiff::Format, Vec<u8>)> {
    let mut out = Vec::new();
    for set in ["cargo", "python", "go"] {
        for e in std::fs::read_dir(format!("{DATA}/{set}")).unwrap() {
            let p = e.unwrap().path();
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let f = match name.split('-').next().unwrap() {
                "cargo" => lockdiff::Format::Cargo,
                "uv" => lockdiff::Format::Uv,
                "poetry" => lockdiff::Format::Poetry,
                "pdm" => lockdiff::Format::Pdm,
                "pip" => lockdiff::Format::Pip,
                "gomod" => lockdiff::Format::GoMod,
                "gosum" => lockdiff::Format::GoSum,
                _ => continue,
            };
            out.push((name, f, std::fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

#[test]
fn mutated_cargo_python_go_files_never_panic() {
    let fx = format_fixtures();
    assert!(fx.len() >= 17, "{} fixtures", fx.len());
    let base: Vec<lockdiff::Lockfile> = fx
        .iter()
        .map(|(n, f, b)| lockdiff::parse(*f, b).unwrap_or_else(|e| panic!("{n}: {e}")))
        .collect();
    let seed = std::env::var("LOCKDIFF_FUZZ_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0x10cd_1ff0_2026_1209u64);
    let rounds = std::env::var("LOCKDIFF_FUZZ_ROUNDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(240);
    let mut rng = Rng(seed ^ 0x5eed);
    let (mut ok, mut err) = (0, 0);
    for round in 0..rounds {
        for (k, (name, format, bytes)) in fx.iter().enumerate() {
            let m = text_mutate(&mut rng, bytes);
            match lockdiff::parse(*format, &m) {
                Ok(lock) => {
                    ok += 1;
                    let r = lockdiff::diff(&base[k], &lock);
                    let _ = lockdiff::render::text(&r, 5);
                    let j =
                        lockdiff::render::json(&r, 0, ["a", "b"], Some(lockdiff::Severity::High));
                    assert!(
                        !j.contains('\n'),
                        "{name} round {round}: JSON output spans lines"
                    );
                    let back = lockdiff::diff(&lock, &base[k]);
                    let _ = lockdiff::render::text(&back, 0);
                }
                Err(e) => {
                    err += 1;
                    assert!(!e.message.is_empty());
                    assert!(
                        e.offset.is_none_or(|o| o <= m.len() + 3),
                        "{name}: offset {:?} past the end",
                        e.offset
                    );
                }
            }
            // whatever detection picks must not panic either
            let _ = lockdiff::parse_named("x", &m);
        }
    }
    println!("mutations (Cargo, Python, Go): {ok} parsed and diffed, {err} rejected, no panic");
    assert!(
        ok * 10 > rounds * fx.len() && err * 10 > rounds * fx.len(),
        "{ok} ok / {err} err: the mutator is not exercising both paths"
    );
}

#[test]
fn deep_toml_and_go_mod_are_errors_not_crashes() {
    let deep = |open: &str, n: usize| -> Vec<u8> {
        let mut s = String::from("version = 4\nx = ");
        for _ in 0..n {
            s.push_str(open);
        }
        s.into_bytes()
    };
    for f in [
        lockdiff::Format::Cargo,
        lockdiff::Format::Uv,
        lockdiff::Format::Poetry,
        lockdiff::Format::Pdm,
    ] {
        for open in ["[", "{a="] {
            let r = lockdiff::parse(f, &deep(open, 200_000));
            assert!(r.is_err(), "{f:?} {open}");
        }
    }
    // go.mod has no nesting; a 200k-line require block is just long
    let mut m = String::from("module m\n\nrequire (\n");
    for i in 0..200_000 {
        let _ = writeln!(m, "\tex.com/p{i} v1.0.{i}");
    }
    m.push_str(")\n");
    let l = lockdiff::parse(lockdiff::Format::GoMod, m.as_bytes()).unwrap();
    assert_eq!(l.packages.len(), 200_000);
}

fn synthetic_cargo(n: usize, bump: usize) -> String {
    let mut s = String::from(
        "version = 4\n\n[[package]]\nname = \"root\"\nversion = \"0.1.0\"\ndependencies = [\n",
    );
    for i in 0..n {
        let _ = writeln!(s, " \"p{i}\",");
    }
    s.push_str("]\n");
    for i in 0..n {
        let patch = if i < bump { 1 } else { 0 };
        let _ = write!(
            s,
            "\n[[package]]\nname = \"p{i}\"\nversion = \"1.0.{patch}\"\nsource = \"registry+https://github.com/rust-lang/crates.io-index\"\nchecksum = \"{i:064x}\"\n"
        );
    }
    s
}

fn synthetic_pip(n: usize, bump: usize) -> String {
    let mut s = String::new();
    for i in 0..n {
        let patch = if i < bump { 1 } else { 0 };
        let _ = write!(
            s,
            "p{i}==1.0.{patch} \\\n    --hash=sha256:{i:064x} \\\n    --hash=sha256:{:064x}\n    # via -r requirements.in\n",
            i + 1
        );
    }
    s
}

fn synthetic_gosum(n: usize, bump: usize) -> String {
    let mut s = String::new();
    for i in 0..n {
        let patch = if i < bump { 1 } else { 0 };
        let _ = writeln!(s, "ex.com/p{i} v1.0.{patch} h1:{i:043x}=");
        let _ = writeln!(s, "ex.com/p{i} v1.0.{patch}/go.mod h1:{:043x}=", i + 7);
    }
    s
}

#[test]
fn cargo_python_go_scale_linearly() {
    type Gen = fn(usize, usize) -> String;
    let cases: [(&str, lockdiff::Format, Gen); 3] = [
        ("Cargo.lock", lockdiff::Format::Cargo, synthetic_cargo),
        ("requirements.txt", lockdiff::Format::Pip, synthetic_pip),
        ("go.sum", lockdiff::Format::GoSum, synthetic_gosum),
    ];
    for (name, f, gen_) in cases {
        // best of three: one scheduler hiccup in a 20 ms run must not read
        // as superlinear time
        let time = |n: usize| {
            let (a, b) = (gen_(n, 0), gen_(n, n / 10));
            let mut best = f64::INFINITY;
            let mut changes = 0;
            for _ in 0..3 {
                let t = Instant::now();
                let la = lockdiff::parse(f, a.as_bytes()).unwrap();
                let lb = lockdiff::parse(f, b.as_bytes()).unwrap();
                let r = lockdiff::diff(&la, &lb);
                let _ = lockdiff::render::json(&r, 0, ["a", "b"], None);
                best = best.min(t.elapsed().as_secs_f64());
                changes = r.changes.len();
            }
            (best, changes)
        };
        let _ = time(1000);
        let (small, c1) = time(4_000);
        let (large, c2) = time(16_000);
        assert_eq!((c1, c2), (400, 1600), "{name}");
        let ratio = large / small;
        println!(
            "{name} 4k: {:.1} ms, 16k: {:.1} ms (x{ratio:.1})",
            small * 1e3,
            large * 1e3
        );
        assert!(
            ratio < 9.0,
            "{name}: 16k/4k time ratio {ratio:.1}: superlinear"
        );
    }
}
