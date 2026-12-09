//! Robustness: parsing and resolution never panic, `remove_dot_segments` is an
//! idempotent projection that leaves no complete `.`/`..` segment, and a round
//! trip of parse→recompose is the identity.
use uriref::{parse, remove_dot_segments, resolve};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn recompose(s: &str) -> String {
    let p = parse(s);
    let mut out = String::new();
    if let Some(x) = p.scheme {
        out.push_str(x);
        out.push(':');
    }
    if let Some(a) = p.authority {
        out.push_str("//");
        out.push_str(a);
    }
    out.push_str(p.path);
    if let Some(q) = p.query {
        out.push('?');
        out.push_str(q);
    }
    if let Some(f) = p.fragment {
        out.push('#');
        out.push_str(f);
    }
    out
}

#[test]
fn never_panics_and_dot_segments_is_a_fixed_point() {
    let mut rng = Rng(0x3986_0041_C0FFEE);
    let soup: &[u8] = b"abcABC012/.:?#@;=&%~-_ ";
    let n = 2_000_000u64;
    for _ in 0..n {
        let len = rng.below(20) as usize;
        let s: String = (0..len)
            .map(|_| soup[rng.below(soup.len() as u64) as usize] as char)
            .collect();

        // parse -> recompose is the identity (purely syntactic split).
        assert_eq!(recompose(&s), s, "parse/recompose {s:?}");

        // remove_dot_segments is idempotent and leaves no "."/".." segment.
        let d = remove_dot_segments(&s);
        assert_eq!(remove_dot_segments(&d), d, "idempotent {s:?} -> {d:?}");
        for seg in d.split('/') {
            assert!(seg != "." && seg != "..", "{d:?} still has a dot segment");
        }

        // resolving against an absolute base never panics and yields a URI with
        // a scheme.
        if let Some(r) = resolve("http://h/a/b", &s) {
            assert!(r.starts_with("http:") || parse(&r).scheme.is_some());
        }
    }
    println!("robustness: {n} random texts, parse/recompose identity, remove_dot_segments idempotent and dot-segment-free, resolve no panic");
}

#[test]
fn absolute_reference_is_returned_normalized() {
    // A reference that is already an absolute URI with authority resolves to
    // itself with dot segments removed, regardless of base.
    let mut rng = Rng(0xABCDEF_0041);
    let n = 200_000u64;
    for _ in 0..n {
        let segs = ["a", "b", ".", "..", "c"];
        let k = 1 + rng.below(5) as usize;
        let mut path = String::new();
        for _ in 0..k {
            path.push('/');
            path.push_str(segs[rng.below(segs.len() as u64) as usize]);
        }
        let abs = format!("http://ex{}", path);
        let got = resolve("https://other/x/y", &abs).unwrap();
        let want = format!("http://ex{}", remove_dot_segments(&path));
        assert_eq!(got, want, "absolute ref {abs:?}");
    }
    println!("robustness: {n} absolute-with-authority references resolve to themselves (dot-normalized)");
}

/// The Python and Go join models never panic on hostile pairs (brackets,
/// escapes, controls, non-ASCII, the characters NFKC turns into delimiters),
/// and an error always names the argument that could not be parsed.
#[test]
fn join_models_never_panic() {
    let mut rng = Rng(0x5EED_0F10_1015);
    let soup: &[&str] = &[
        "a", "B", "1", "/", "//", ".", "..", ":", "?", "#", "@", "[", "]", "%", "%2", "%41", "%25", "%zz", "\\", " ",
        "\t", "\n", "\u{0}", "\u{7f}", "é", "\u{2100}", "\u{FF0F}", "v1.", "::1", "1.2.3.4", "http:", "x:", ";", "*",
    ];
    let n = 300_000u64;
    let mut errors = (0u64, 0u64);
    for _ in 0..n {
        let pick = |rng: &mut Rng| -> String {
            (0..rng.below(9)).map(|_| soup[rng.below(soup.len() as u64) as usize]).collect()
        };
        let base = format!("{}{}", ["http://", "foo:", "file:///", "", "s3://"][rng.below(5) as usize], pick(&mut rng));
        let r = pick(&mut rng);
        if let Err(e) = uriref::python::urljoin(&base, &r) {
            errors.0 += 1;
            if e.in_base {
                assert!(uriref::python::urlparse(&base, "").is_err(), "{base:?}");
            }
        }
        if let Err(e) = uriref::go::resolve_reference(&base, &r) {
            errors.1 += 1;
            assert_eq!(e.in_base, uriref::go::parse(&base).is_err(), "{base:?} {r:?}");
        }
    }
    println!("robustness: {n} hostile pairs through the python and go join models without a panic ({} / {} errors)", errors.0, errors.1);
}
