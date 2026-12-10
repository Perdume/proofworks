//! Random inputs (non-ASCII, astral, NUL, stray `%`, device names) through
//! every model, every check and both landing models: no panic, and the
//! same answer twice.

use pathguard::golang::{self, Goos};
use pathguard::idiom::{catalog, default_ctx};
use pathguard::java::UnixPath;
use pathguard::python::{PurePath, ntpath, posixpath};
use pathguard::{api, decode, land, node, rust_std};

const PIECES: &[&str] = &[
    "/", "\\", ".", "..", ":", "C:", "c:", "D:", "?", "%", "%2e", "%5c", "%2f", "%c0", "%e2%80", "%+f", "+", "x",
    "app", "app2", " ", "NUL", "com1", "CONIN$", "é", "İ", "\u{212a}", "ẞ", "ﬀ", "𝒳", "\u{0}", "\t", "¹", "ı", "ſ",
    "$", "UNC", "//", "\\\\",
];

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn input(&mut self) -> String {
        let n = (self.next() % 12) as usize;
        (0..n).map(|_| PIECES[(self.next() % PIECES.len() as u64) as usize]).collect()
    }
}

fn everything(a: &str, p: &str) -> String {
    let mut out = Vec::new();
    out.push(posixpath::join(a, &[p]));
    out.push(posixpath::normpath(p));
    out.push(format!("{:?}", posixpath::commonpath(&[a, p])));
    out.push(ntpath::join(a, &[p]));
    out.push(ntpath::normpath(p));
    out.push(format!("{:?}{}{}", ntpath::splitroot(p), ntpath::isabs(p), !p.is_empty() && ntpath::isreserved(p)));
    let pp = PurePath::posix(a).join(p);
    let wp = PurePath::windows(a).join(p);
    out.push(format!("{pp}{}{wp}{}", pp.is_relative_to(p), wp.is_relative_to(p)));
    out.push(node::posix::join(&[a, p]));
    out.push(node::posix::normalize(p));
    out.push(node::posix::resolve("/cwd", &[a, p]));
    out.push(node::posix::relative("/cwd", a, p));
    out.push(node::win32::join(&[a, p]));
    out.push(node::win32::normalize(p));
    out.push(node::win32::resolve("C:\\cwd", &[a, p]));
    out.push(node::win32::relative("C:\\cwd", a, p));
    for os in [Goos::Unix, Goos::Windows] {
        out.push(golang::join(os, &[a, p]));
        out.push(golang::clean(os, p));
        out.push(format!("{}{:?}{}", golang::is_abs(os, p), golang::is_local(os, p), golang::volume_name(os, p)));
        out.push(format!("{:?}", golang::rel(os, a, p)));
    }
    if let (Ok(b), Ok(_)) = (UnixPath::of(a), UnixPath::of(p)) {
        let r = b.resolve(p).unwrap();
        out.push(format!("{r}{}{}", r.normalize(), r.starts_with(&b)));
    }
    out.push(format!("{:?}{}", rust_std::components(p), rust_std::starts_with(p, a)));
    out.push(decode::lenient(p));
    out.push(format!(
        "{:?}{:?}{:?}",
        decode::uri_component(p),
        decode::go_path_unescape(p),
        decode::java_url_decoder(p)
    ));
    out.push(land::posix("/cwd", p).to_string());
    out.push(land::windows("C:\\cwd", p).to_string());
    out.join("\u{1}")
}

#[test]
fn random_inputs() {
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    let n = 40_000;
    for _ in 0..n {
        let a = rng.input();
        let p = rng.input();
        assert_eq!(everything(&a, &p), everything(&a, &p));
        for i in catalog() {
            let ctx = default_ctx(i.os);
            let v = i.verdict(ctx, &p);
            assert_eq!(v.status, i.verdict(ctx, &p).status);
        }
        let _ = api::posix("/srv/app", "/cwd", &p);
        let _ = api::windows("C:\\srv\\app", "C:\\cwd", &p);
    }
    println!(
        "robustness: {n} random (base, input) pairs through every model, {} checks and both OS models",
        catalog().len()
    );
}
