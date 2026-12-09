//! The differential corpus, shared by `tests/differential.rs` (replays the
//! recorded git verdicts) and `examples/oracle.rs` (runs git itself).
//!
//! Every case is a file (or no file) plus one `git config` command. Cases
//! are generated deterministically from (family, index), so the recording
//! only needs one digest per block of cases.
#![allow(dead_code)]

pub mod color;
pub mod inc;
pub mod url;

use gitconfig::Dialect;
use gitconfig::edit::{self, EditError, ValuePattern};
use gitconfig::value::{self, BoolOrInt};

/// The oracle is git 2.43, so the corpus is checked in the 2.44 dialect.
pub const DIALECT: Dialect = Dialect::Git244;

// ---------------------------------------------------------------- PRNG

#[derive(Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(a: u64, b: u64) -> Rng {
        let mut r =
            Rng(a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b.wrapping_add(0xD1B5_4A32_D192_ED03));
        r.next();
        r
    }
    pub fn next(&mut self) -> u64 {
        // splitmix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, pct: usize) -> bool {
        self.below(100) < pct
    }
    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len())]
    }
}

pub fn fnv(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(0x0000_0100_0000_01B3);
    }
}

pub const FNV0: u64 = 0xcbf2_9ce4_8422_2325;

// ---------------------------------------------------------------- cases

#[derive(Clone, Debug)]
pub enum Op {
    /// `git config -f F --list -z`
    List,
    /// `git config -f F [--type T] --get[-all] KEY`
    Get {
        key: Vec<u8>,
        ty: Option<&'static str>,
        all: bool,
    },
    /// `git config -f F [--replace-all|--unset|--unset-all|--add] KEY [VALUE] [--fixed-value PAT]`
    Set {
        mode: SetMode,
        key: Vec<u8>,
        value: Option<Vec<u8>>,
        fixed: Option<Vec<u8>>,
    },
    /// `git config -f F --rename-section OLD NEW`
    Rename { old: Vec<u8>, new: Vec<u8> },
    /// `git config -f F --remove-section NAME`
    Remove { name: Vec<u8> },
    /// `git config -f F [--type T] [-z] --get-urlmatch NAME URL`
    UrlMatch {
        name: Vec<u8>,
        url: Vec<u8>,
        ty: Option<&'static str>,
        nul: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SetMode {
    Set,
    Add,
    ReplaceAll,
    Unset,
    UnsetAll,
}

#[derive(Clone, Debug)]
pub struct Case {
    /// File contents, or `None` for a file that does not exist.
    pub doc: Option<Vec<u8>>,
    pub op: Op,
}

impl Case {
    /// The `git config` arguments after `-f FILE`.
    pub fn git_args(&self) -> Vec<Vec<u8>> {
        let mut a: Vec<Vec<u8>> = Vec::new();
        match &self.op {
            Op::List => {
                a.push(b"--list".to_vec());
                a.push(b"-z".to_vec());
            }
            Op::Get { key, ty, all } => {
                if let Some(t) = ty {
                    a.push(format!("--type={t}").into_bytes());
                }
                a.push(if *all {
                    b"--get-all".to_vec()
                } else {
                    b"--get".to_vec()
                });
                a.push(b"--".to_vec());
                a.push(key.clone());
            }
            Op::Set {
                mode,
                key,
                value,
                fixed,
            } => {
                match mode {
                    SetMode::Set => {}
                    SetMode::Add => a.push(b"--add".to_vec()),
                    SetMode::ReplaceAll => a.push(b"--replace-all".to_vec()),
                    SetMode::Unset => a.push(b"--unset".to_vec()),
                    SetMode::UnsetAll => a.push(b"--unset-all".to_vec()),
                }
                if fixed.is_some() {
                    a.push(b"--fixed-value".to_vec());
                }
                a.push(b"--".to_vec());
                a.push(key.clone());
                if let Some(v) = value {
                    a.push(v.clone());
                }
                if let Some(f) = fixed {
                    a.push(f.clone());
                }
            }
            Op::Rename { old, new } => {
                a.push(b"--rename-section".to_vec());
                a.push(b"--".to_vec());
                a.push(old.clone());
                a.push(new.clone());
            }
            Op::Remove { name } => {
                a.push(b"--remove-section".to_vec());
                a.push(b"--".to_vec());
                a.push(name.clone());
            }
            Op::UrlMatch { name, url, ty, nul } => {
                if let Some(t) = ty {
                    a.push(format!("--type={t}").into_bytes());
                }
                if *nul {
                    a.push(b"-z".to_vec());
                }
                a.push(b"--get-urlmatch".to_vec());
                a.push(b"--".to_vec());
                a.push(name.clone());
                a.push(url.clone());
            }
        }
        a
    }
}

/// What a `git config` run leaves behind. `status` 139 is a segfault.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    pub status: i32,
    pub stdout: Vec<u8>,
    /// The file afterwards (`None`: does not exist).
    pub file: Option<Vec<u8>>,
    /// N from `bad config line N`, if git said that.
    pub bad_line: Option<usize>,
    /// The URL error git died with (`--get-urlmatch` only).
    pub url_err: Option<String>,
}

impl Outcome {
    pub fn digest(&self, h: &mut u64) {
        fnv(h, &self.status.to_le_bytes());
        fnv(h, &[0xff]);
        fnv(h, &self.stdout);
        fnv(h, &[0xfe]);
        match &self.file {
            Some(f) => {
                fnv(h, &(f.len() as u64).to_le_bytes());
                fnv(h, f);
            }
            None => fnv(h, b"<absent>"),
        }
        fnv(h, &[0xfd]);
        fnv(
            h,
            &(self.bad_line.map_or(0, |l| l as u64 + 1)).to_le_bytes(),
        );
        // Only digested when present, so the older families' digests
        // stay as they were.
        if let Some(e) = &self.url_err {
            fnv(h, &[0xfc]);
            fnv(h, e.as_bytes());
        }
    }
}

/// What gitconfig predicts git does for this case.
pub fn predict(case: &Case) -> Outcome {
    let doc = case.doc.as_deref();
    let unchanged = case.doc.clone();
    match &case.op {
        Op::List => {
            let Some(input) = doc else {
                return Outcome {
                    status: 128,
                    stdout: Vec::new(),
                    file: None,
                    bad_line: None,
                    url_err: None,
                };
            };
            let (stdout, res) = gitconfig::list(input, DIALECT, true);
            match res {
                Ok(()) => Outcome {
                    status: 0,
                    stdout,
                    file: unchanged,
                    bad_line: None,
                    url_err: None,
                },
                Err(e) => Outcome {
                    status: 128,
                    stdout,
                    file: unchanged,
                    bad_line: Some(e.line()),
                    url_err: None,
                },
            }
        }
        Op::Get { key, ty, all } => {
            let fail = |status: i32, bad_line| Outcome {
                status,
                stdout: Vec::new(),
                file: unchanged.clone(),
                bad_line,
                url_err: None,
            };
            if gitconfig::Key::parse(key).is_err() {
                return fail(1, None);
            }
            let cfg = match gitconfig::parse_with(doc.unwrap_or_default(), DIALECT) {
                Ok(c) => c,
                Err(e) => {
                    // git formats each match while parsing, so a bad typed
                    // value before the bad line dies first (same status,
                    // different message).
                    let k = gitconfig::Key::parse(key).unwrap();
                    let typed_bad = e
                        .entries_before()
                        .iter()
                        .filter(|x| x.key() == k.as_bytes())
                        .find(|x| format_value(x.value(), *ty).is_none());
                    return fail(
                        128,
                        match typed_bad {
                            Some(x) => type_error_line(*ty, x.line()),
                            None => Some(e.line()),
                        },
                    );
                }
            };
            let mut items = Vec::new();
            for e in cfg.get_all(key) {
                match format_value(e.value(), *ty) {
                    Some(v) => items.push(v),
                    None => return fail(128, type_error_line(*ty, e.line())),
                }
            }
            if items.is_empty() {
                return fail(1, None);
            }
            let mut stdout = Vec::new();
            let n = items.len();
            for (i, it) in items.into_iter().enumerate() {
                if *all || i == n - 1 {
                    stdout.extend_from_slice(&it);
                    stdout.push(b'\n');
                }
            }
            Outcome {
                status: 0,
                stdout,
                file: unchanged,
                bad_line: None,
                url_err: None,
            }
        }
        Op::Set {
            mode,
            key,
            value,
            fixed,
        } => {
            let pattern = match (mode, fixed) {
                (SetMode::Add, _) => ValuePattern::Nothing,
                (_, Some(f)) => ValuePattern::Fixed(f),
                (_, None) => ValuePattern::Any,
            };
            let multi = matches!(mode, SetMode::ReplaceAll | SetMode::UnsetAll);
            let (r, crash) =
                edit::set_multivar_git243(doc, key, value.as_deref(), pattern, multi, DIALECT);
            if crash {
                return Outcome {
                    status: 139,
                    stdout: Vec::new(),
                    file: unchanged,
                    bad_line: None,
                    url_err: None,
                };
            }
            edit_outcome(r, unchanged)
        }
        Op::Rename { old, new } => section_outcome(edit::rename_section(doc, old, new), doc),
        Op::Remove { name } => section_outcome(edit::remove_section(doc, name), doc),
        Op::UrlMatch { name, url, ty, nul } => {
            url::predict_urlmatch(doc, name, url, *ty, *nul, unchanged)
        }
    }
}

/// git rewrites the file before it knows whether any section matched, and
/// commits the rewrite even when it then reports "no such section": a file
/// that did not exist is created empty, and lines holding a NUL byte are
/// cut there (see FINDINGS.md).
fn section_outcome(r: Result<Vec<u8>, EditError>, doc: Option<&[u8]>) -> Outcome {
    let after_failed = match &r {
        Err(EditError::NoSuchSection) => Some(edit::git_rewrite_unmatched(doc.unwrap_or_default())),
        _ => doc.map(<[u8]>::to_vec),
    };
    edit_outcome(r, after_failed)
}

fn edit_outcome(r: Result<Vec<u8>, EditError>, unchanged: Option<Vec<u8>>) -> Outcome {
    match r {
        Ok(out) => Outcome {
            status: 0,
            stdout: Vec::new(),
            file: Some(out),
            bad_line: None,
            url_err: None,
        },
        Err(e) => {
            let bad_line = match &e {
                EditError::BadConfigLine(f) => Some(f.line),
                _ => None,
            };
            Outcome {
                status: e.exit_code(),
                stdout: Vec::new(),
                file: unchanged,
                bad_line,
                url_err: None,
            }
        }
    }
}

/// `format_config` for one value; `None` when git dies on it.
fn format_value(v: Option<&[u8]>, ty: Option<&str>) -> Option<Vec<u8>> {
    let tf = |b: bool| {
        if b {
            b"true".to_vec()
        } else {
            b"false".to_vec()
        }
    };
    match ty {
        None => Some(v.unwrap_or_default().to_vec()),
        Some("bool") => value::boolean(v).ok().map(tf),
        Some("int") => value::int64(Some(v.unwrap_or_default()))
            .ok()
            .map(|n| n.to_string().into_bytes()),
        Some("bool-or-int") => match value::bool_or_int(v) {
            Ok(BoolOrInt::Bool(b)) => Some(tf(b)),
            Ok(BoolOrInt::Int(n)) => Some(n.to_string().into_bytes()),
            Err(_) => None,
        },
        // The oracle is 2.43: no `#rgb`.
        Some("color") => gitconfig::color::parse_before_2_46(v?)
            .ok()
            .map(|c| c.to_ansi()),
        Some(t) => panic!("type {t}"),
    }
}

/// git reports a bad `--type=color` value through the config callback, so
/// it also says `bad config line N` (the entry's line); bool and int errors
/// die with their own message.
fn type_error_line(ty: Option<&str>, line: usize) -> Option<usize> {
    (ty == Some("color")).then_some(line)
}

// ---------------------------------------------------------------- families

/// Hand-written files: the round-5 probe corpus plus the corners of every
/// grammar rule.
pub fn curated() -> Vec<Vec<u8>> {
    let base: &[&[u8]] = &[
        b"[core]\n\tbare = true\n",
        b"[core]\n\tbare\n",
        b"[CORE]\n\tBare = TRUE\n",
        b"[remote \"origin\"]\n\turl = https://x\n",
        b"[remote \"Origin\"]\n\turl = https://x\n",
        b"[core]\n\teditor = vim -f\n",
        b"[core]\n\teditor = \"vim -f\"\n",
        b"[alias]\n\tlg = log --oneline\n",
        b"[core]\n\texcludesfile = ~/.gitignore\n",
        b"[core]\n\tfoo = a\\\n b\n",
        b"[core]\n\tfoo = \"a\\tb\"\n",
        b"[core]\n\tfoo = a ; inline comment\n",
        b"[core]\n\tfoo = a # inline comment\n",
        b"[core]\n\tfoo = \"a ; not comment\"\n",
        b"[core]\n\tfoo = a\n\tfoo = b\n",
        b"[branch.master]\n\tremote = origin\n",
        b"[core]\n\tfoo = \n",
        b"[core]\n\tautocrlf = input\n",
        b"  [core]\n    bare = true\n",
        b"[core] ; comment after section\n\tbare = true\n",
        b"[http \"https://x.com/\"]\n\tsslVerify = false\n",
        b"[core]\n\tfoo = value with spaces\n",
        b"[core]\n\tfoo = tab\there\n",
        b"[core]\n\tfoo = \"unterminated\n",
        b"[core\n\tbare = true\n",
        b"[core]\nbare=true\n",
        b"[core]\n\tnumber = 0x10\n",
        "[user]\n\tname = Zo\u{eb}\n".as_bytes(),
        b"[include]\n\tpath = /dev/null\n",
        b"[core]\n\tfoo = a\\\n",
        // more corners
        b"",
        b"\n\n",
        b"; only a comment",
        b"# comment\n[a]\n",
        b"foo = bar\n",
        b"foo\n[a]\nb\n",
        b"\xef\xbb\xbf[a]\nb = 1\n",
        b"\xef\xbb[a]\nb = 1\n",
        b"\xef[a]\n",
        b"\xef\xbb\xbf\xef\xbb\xbf[a]\n",
        b"[a]\r\nb = 1\r\n",
        b"[a]\rb = 1\n",
        b"[a]\nb = x\ry\n",
        b"[a]\nb = \"x\ry\"\n",
        b"[a]\nb = x\r\n",
        b"[a]\nb = x\\\r\n y\n",
        b"[ \"sub\"]\na = 1\n",
        b"[]\na = 1\n",
        b"[.]\na = 1\n",
        b"[a.]\nb = 1\n",
        b"[a.B.c]\nd = 1\n",
        b"[a \"b\" ]\nc = 1\n",
        b"[a  \t\"b\"]\nc = 1\n",
        b"[a \"b\\\"c\\\\d\\e\"]\nf = 1\n",
        b"[a \"b\nc\"]\nd = 1\n",
        b"[a \"b\\\nc\"]\nd = 1\n",
        b"[a \"b\"c]\nd = 1\n",
        b"[a \"b\"]x\n",
        b"[a]x = 1\n",
        b"[a]]\n",
        b"[a] [b]\nc = 1\n",
        b"[a]\nb ;c\n",
        b"[a]\nb = ;c\n",
        b"[a]\nb\t=\tc\n",
        b"[a]\nb-c = 1\n",
        b"[a]\n1b = 1\n",
        b"[a]\nb_c = 1\n",
        b"[a]\n-b = 1\n",
        b"[a]\nb.c = 1\n",
        b"[a]\nb = \"\"\n",
        b"[a]\nb = \"\" \n",
        b"[a]\nb = a \"\" \n",
        b"[a]\nb = \" \" a \n",
        b"[a]\nb = a  b\n",
        b"[a]\nb = a \t b\n",
        b"[a]\nb = \\n\\t\\b\\\\\\\"\n",
        b"[a]\nb = \\x\n",
        b"[a]\nb = \\\n",
        b"[a]\nb = a\\",
        b"[a]\nb = \"a\\\nb\"\n",
        b"[a]\nb = a\\\n\\\nc\n",
        b"[a]\nb = a ;c\\\nd = 1\n",
        b"[a]\nb = x\0y\n",
        b"[a \"x\0y\"]\nb = 1\n",
        b"[a]\nb = 1\n[\n",
        b"[a]\nb = 1\nc = \"\n",
        b"[a]\n\tb = 1\n\n\n[c]\n\td = 2",
        b"[a]\n\tb\n\tb = \n\tb = x\n",
        b"[a]\n\tB = 1\n[A]\n\tb = 2\n",
        b"[a \"X\"]\n\tb = 1\n[a \"x\"]\n\tb = 2\n[a.X]\n\tb = 3\n",
        b"[a]\n\tx = foo\\\n[b]\n\ty = 1\n",
        b"[a]\n\tb = \"#\" # c\n",
        b"[a]\n\tb = '\"'\n",
        b"[a]\n\tb = \"a\"\"b\"\n",
        b"[a]\n\tb = 1 \\\n",
        b"\t\t\n[a]\n",
        b"[a]\n\x0bb = 1\n",
        b"[a]\nb\x0b= 1\n",
    ];
    base.iter().map(|b| b.to_vec()).collect()
}

/// Bytes the value alphabet is built from: one representative of every
/// class the value grammar distinguishes.
pub const VALUE_ALPHABET: &[u8] = b"a \t\"\\;n\n\r";
/// Header alphabet: letters of both cases, the punctuation the header
/// grammar distinguishes, whitespace.
pub const HEADER_ALPHABET: &[u8] = b"aA. \"\\]\t-";

/// All strings over `alpha` of length `len`, index `i` (base-|alpha| digits).
fn nth_string(alpha: &[u8], len: usize, mut i: usize) -> Vec<u8> {
    let mut s = vec![0u8; len];
    for slot in s.iter_mut().rev() {
        *slot = alpha[i % alpha.len()];
        i /= alpha.len();
    }
    s
}

/// (len, index) enumeration of every string up to `max_len`.
pub fn exhaustive(alpha: &[u8], max_len: usize) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    for len in 0..=max_len {
        let n = alpha.len().pow(len as u32);
        for i in 0..n {
            out.push(nth_string(alpha, len, i));
        }
    }
    out
}

/// Every value up to 5 bytes over [`VALUE_ALPHABET`], in a fixed frame that
/// also shows what the value does to the next line.
pub fn value_doc(v: &[u8]) -> Vec<u8> {
    let mut d = b"[s]\n\tk =".to_vec();
    d.extend_from_slice(v);
    d.extend_from_slice(b"\n\tz = 1\n");
    d
}

/// Every header body up to 4 bytes over [`HEADER_ALPHABET`].
pub fn header_doc(h: &[u8]) -> Vec<u8> {
    let mut d = b"[".to_vec();
    d.extend_from_slice(h);
    d.extend_from_slice(b"\nk = 1\n");
    d
}

const SECTIONS: &[&[u8]] = &[
    b"core", b"Core", b"user", b"remote", b"branch", b"a", b"a-b", b"X1",
];
const SUBS: &[&[u8]] = &[
    b"origin",
    b"Origin",
    b"a b",
    b"x\"y",
    b"x\\y",
    b"",
    b"]",
    b"https://h/",
    b"m.n",
];
const NAMES: &[&[u8]] = &[
    b"bare", b"Bare", b"url", b"name", b"k", b"k-2", b"fetch", b"x",
];
const VALUE_BITS: &[&[u8]] = &[
    b"a",
    b"true",
    b"0",
    b"1k",
    b"-3",
    b"0x1F",
    b"yes",
    b"Off",
    b" ",
    b"  ",
    b"\t",
    b"\"",
    b"\\",
    b"\\\\",
    b"\\n",
    b"\\t",
    b"\\b",
    b"\\\"",
    b";",
    b"#",
    b"x y",
    b"=",
    b"[",
    b"]",
    b"\xc3\xa9",
    b"\r",
    b"\\\n",
    b"\\\r\n",
    b"''",
];

fn gen_header(r: &mut Rng, out: &mut Vec<u8>) -> (Vec<u8>, Option<Vec<u8>>) {
    let lead: &[&[u8]] = &[b"", b"", b"", b"\t", b"  "];
    out.extend_from_slice(r.pick(lead));
    let sec = r.pick(SECTIONS).to_vec();
    out.push(b'[');
    out.extend_from_slice(&sec);
    let sub = match r.below(10) {
        0..=4 => None,
        5..=8 => {
            let s = r.pick(SUBS).to_vec();
            out.extend_from_slice(if r.chance(85) { b" \"" } else { b" \t \"" });
            for &c in &s {
                if c == b'"' || c == b'\\' {
                    out.push(b'\\');
                }
                out.push(c);
            }
            out.extend_from_slice(b"\"");
            Some(s)
        }
        _ => {
            let s = r.pick(&[&b"master"[..], b"Dev", b"x"]).to_vec();
            out.push(b'.');
            out.extend_from_slice(&s);
            Some(s)
        }
    };
    out.push(b']');
    match r.below(12) {
        0 => out.extend_from_slice(b" ; c"),
        1 => out.extend_from_slice(b" # [x]"),
        2 => out.extend_from_slice(b" k = inline"),
        _ => {}
    }
    out.extend_from_slice(if r.chance(90) { b"\n" } else { b"\r\n" });
    (sec, sub)
}

fn gen_value(r: &mut Rng, out: &mut Vec<u8>) {
    let n = r.below(5);
    let mut quoted = false;
    for _ in 0..n {
        if r.chance(12) {
            out.push(b'"');
            quoted = !quoted;
        }
        out.extend_from_slice(r.pick(VALUE_BITS));
    }
    if quoted && r.chance(80) {
        out.push(b'"');
    }
}

fn gen_entry(r: &mut Rng, out: &mut Vec<u8>) {
    let lead: &[&[u8]] = &[b"\t", b"\t", b"    ", b"", b" \t"];
    out.extend_from_slice(r.pick(lead));
    out.extend_from_slice(r.pick(NAMES));
    match r.below(10) {
        0 => {}
        1 => out.extend_from_slice(b"="),
        2 => out.extend_from_slice(b" =\t"),
        _ => out.extend_from_slice(b" = "),
    }
    if out.last() != Some(&b'e') || r.chance(50) {
        gen_value(r, out);
    }
    match r.below(10) {
        0 => out.extend_from_slice(b" ; note"),
        1 => out.extend_from_slice(b" #x"),
        2 => out.extend_from_slice(b"  "),
        _ => {}
    }
    out.extend_from_slice(if r.chance(92) { b"\n" } else { b"\r\n" });
}

/// A random file from the line grammar (headers, entries, comments, blank
/// lines), mostly valid, with occasional junk lines.
pub fn grammar_doc(r: &mut Rng) -> Vec<u8> {
    let mut out = Vec::new();
    if r.chance(3) {
        out.extend_from_slice(b"\xef\xbb\xbf");
    }
    let lines = 1 + r.below(9);
    for li in 0..lines {
        match r.below(20) {
            0..=4 => {
                gen_header(r, &mut out);
            }
            5..=14 => {
                if li == 0 && r.chance(70) {
                    gen_header(r, &mut out);
                }
                gen_entry(r, &mut out);
            }
            15 => out.extend_from_slice(r.pick(&[&b"# comment\n"[..], b"; c [x]\n", b"\t# x\r\n"])),
            16 => out.extend_from_slice(r.pick(&[&b"\n"[..], b"\t\n", b"\r\n"])),
            17 => out.extend_from_slice(r.pick(&[
                &b"[x\n"[..],
                b"=v\n",
                b"k = \"\n",
                b"k = \\q\n",
                b"[a \"b\n",
                b"7 = 1\n",
            ])),
            _ => {
                gen_header(r, &mut out);
                gen_entry(r, &mut out);
            }
        }
    }
    if r.chance(15) && out.last() == Some(&b'\n') {
        out.pop();
    }
    out
}

const MUTATION_BYTES: &[u8] = b"\n\r\t \"\\;#[]=.\0aZ-\x0b";

/// Small byte-level mutations of curated and grammar files.
pub fn mutate(r: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut d = src.to_vec();
    for _ in 0..1 + r.below(3) {
        let pos = if d.is_empty() {
            0
        } else {
            r.below(d.len() + 1)
        };
        match r.below(4) {
            0 => d.insert(pos, *r.pick(MUTATION_BYTES)),
            1 if !d.is_empty() && pos < d.len() => {
                d.remove(pos);
            }
            2 if pos < d.len() => d[pos] = *r.pick(MUTATION_BYTES),
            _ => {
                if pos < d.len() {
                    let c = d[pos];
                    d.insert(pos, c);
                }
            }
        }
    }
    d
}

fn case_variant(r: &mut Rng, s: &[u8]) -> Vec<u8> {
    s.iter()
        .map(|&c| {
            if r.chance(30) {
                c.to_ascii_uppercase()
            } else {
                c
            }
        })
        .collect()
}

/// A key to query or set: usually one from the file (in another case), or
/// a fresh one, sometimes invalid.
fn gen_key(r: &mut Rng, doc: &[u8]) -> Vec<u8> {
    gen_key_p(r, doc, 60)
}

fn gen_key_p(r: &mut Rng, doc: &[u8], from_doc_pct: usize) -> Vec<u8> {
    if r.chance(from_doc_pct) {
        if let Ok(cfg) = gitconfig::parse_with(doc, DIALECT) {
            if !cfg.entries().is_empty() {
                let e = r.pick(cfg.entries()).clone();
                let k = e.key();
                if !k.contains(&b'\n') && !k.contains(&0) && k.contains(&b'.') {
                    // Upper-case section/name parts are still the same key.
                    let first = k.iter().position(|&c| c == b'.').unwrap();
                    let last = k.iter().rposition(|&c| c == b'.').unwrap();
                    let mut out = case_variant(r, &k[..first]);
                    out.extend_from_slice(&k[first..=last]);
                    out.extend_from_slice(&case_variant(r, &k[last + 1..]));
                    return out;
                }
            }
        }
    }
    match r.below(12) {
        0 => b"nosection".to_vec(),
        1 => b"a.".to_vec(),
        2 => b"a.1b".to_vec(),
        3 => b"a b.c".to_vec(),
        4 => b"a.x\ny.c".to_vec(),
        _ => {
            let mut k = r.pick(SECTIONS).to_vec();
            if r.chance(40) {
                k.push(b'.');
                k.extend_from_slice(r.pick(SUBS));
            }
            k.push(b'.');
            k.extend_from_slice(r.pick(NAMES));
            k
        }
    }
}

fn gen_set_value(r: &mut Rng) -> Vec<u8> {
    let bits: &[&[u8]] = &[
        b"v",
        b"true",
        b" ",
        b"\t",
        b"\n",
        b"\r",
        b"\"",
        b"\\",
        b";",
        b"#",
        b"x y",
        b"\xc3\xa9",
        b"\x08",
        b"[s]",
        b"=",
    ];
    let mut v = Vec::new();
    for _ in 0..r.below(4) {
        v.extend_from_slice(r.pick(bits));
    }
    v
}

fn gen_section_name(r: &mut Rng, doc: &[u8]) -> Vec<u8> {
    if r.chance(60) {
        if let Ok(cfg) = gitconfig::parse_with(doc, DIALECT) {
            if !cfg.entries().is_empty() {
                let k = r.pick(cfg.entries()).key().to_vec();
                if let Some(l) = k.iter().rposition(|&c| c == b'.') {
                    let base = &k[..l];
                    if !base.is_empty() && !base.contains(&0) && !base.contains(&b'\n') {
                        return base.to_vec();
                    }
                }
            }
        }
    }
    match r.below(6) {
        0 => b"core".to_vec(),
        1 => b"Core".to_vec(),
        2 => b"remote.origin".to_vec(),
        3 => b"b".to_vec(),
        4 => b"a.b c".to_vec(),
        _ => b"x".to_vec(),
    }
}

fn gen_new_section(r: &mut Rng) -> Vec<u8> {
    r.pick(&[
        &b"renamed"[..],
        b"New",
        b"r.sub",
        b"r.Su b\"q\\",
        b"bad name",
        b"",
        b"-ok",
        b"r.",
    ])
    .to_vec()
}

pub fn gen_doc_for_op(r: &mut Rng) -> Vec<u8> {
    match r.below(10) {
        0 => {
            let c = curated();
            r.pick(&c).clone()
        }
        1 => {
            let c = curated();
            let src = r.pick(&c).clone();
            mutate(r, &src)
        }
        _ => grammar_doc(r),
    }
}

/// `write_canonical` of a file git accepts. The differential test checks
/// that gitconfig lists it exactly like the original, and the recording
/// checks that git does too.
pub fn canonical_doc(r: &mut Rng) -> Vec<u8> {
    canonical_pair(r).1
}

/// (original, canonical form) for [`canonical_doc`].
pub fn canonical_pair(r: &mut Rng) -> (Vec<u8>, Vec<u8>) {
    loop {
        let src = grammar_doc(r);
        let doc = if r.chance(30) { mutate(r, &src) } else { src };
        if let Ok(cfg) = gitconfig::parse_with(&doc, DIALECT) {
            if let Ok(out) = cfg.to_canonical() {
                return (doc, out);
            }
        }
    }
}

pub fn get_case(r: &mut Rng) -> Case {
    let doc = gen_doc_for_edit(r);
    let key = gen_key_p(r, &doc, 85);
    let ty = *r.pick(&[None, Some("bool"), Some("int"), Some("bool-or-int")]);
    Case {
        op: Op::Get {
            key,
            ty,
            all: r.chance(30),
        },
        doc: Some(doc),
    }
}

/// Mostly files git accepts, so that edits get past the parse.
fn gen_doc_for_edit(r: &mut Rng) -> Vec<u8> {
    let mut doc = gen_doc_for_op(r);
    if r.chance(85) {
        for _ in 0..8 {
            if gitconfig::parse_with(&doc, DIALECT).is_ok() {
                break;
            }
            doc = gen_doc_for_op(r);
        }
    }
    doc
}

pub fn edit_case(r: &mut Rng) -> Case {
    let doc = gen_doc_for_edit(r);
    let op = match r.below(10) {
        0..=5 => {
            let mode = *r.pick(&[
                SetMode::Set,
                SetMode::Set,
                SetMode::Add,
                SetMode::ReplaceAll,
                SetMode::Unset,
                SetMode::UnsetAll,
            ]);
            let key = gen_key(r, &doc);
            let value = match mode {
                SetMode::Unset | SetMode::UnsetAll => None,
                _ => Some(gen_set_value(r)),
            };
            let fixed = if mode != SetMode::Add && r.chance(20) {
                // Often an existing value of the key, so it matches.
                let existing = gitconfig::parse_with(&doc, DIALECT).ok().and_then(|c| {
                    let k = String::from_utf8_lossy(&key).into_owned();
                    c.get(&k).and_then(|e| e.value().map(|v| v.to_vec()))
                });
                Some(match existing {
                    Some(v) if r.chance(70) && !v.contains(&0) => v,
                    _ => gen_set_value(r),
                })
            } else {
                None
            };
            Op::Set {
                mode,
                key,
                value,
                fixed,
            }
        }
        6..=7 => Op::Rename {
            old: gen_section_name(r, &doc),
            new: gen_new_section(r),
        },
        _ => Op::Remove {
            name: gen_section_name(r, &doc),
        },
    };
    let doc = if r.chance(4) { None } else { Some(doc) };
    Case { doc, op }
}

/// The gate's families: (name, number of cases, generator).
pub struct Family {
    pub name: &'static str,
    pub len: usize,
    pub make: fn(usize, u64) -> Case,
}

fn list_case(doc: Vec<u8>) -> Case {
    Case {
        doc: Some(doc),
        op: Op::List,
    }
}

/// The families the other-readers corpus is made of (tests/readers.rs,
/// research/gitconfig/thirdparty/readers): all but the `--type=color`
/// ones, whose files are one `[c] k = <value>` entry each and came later.
pub fn reader_families() -> Vec<Family> {
    families()
        .into_iter()
        .filter(|f| !f.name.starts_with("color"))
        .collect()
}

pub fn families() -> Vec<Family> {
    vec![
        Family {
            name: "curated",
            len: curated().len(),
            make: |i, _| list_case(curated().swap_remove(i)),
        },
        Family {
            name: "values<=5",
            len: exhaustive(VALUE_ALPHABET, 5).len(),
            make: |i, _| list_case(value_doc(&exhaustive_nth(VALUE_ALPHABET, 5, i))),
        },
        Family {
            name: "headers<=4",
            len: exhaustive(HEADER_ALPHABET, 4).len(),
            make: |i, _| list_case(header_doc(&exhaustive_nth(HEADER_ALPHABET, 4, i))),
        },
        Family {
            name: "grammar",
            len: 15_000,
            make: |i, s| list_case(grammar_doc(&mut Rng::new(s ^ 1, i as u64))),
        },
        Family {
            name: "mutants",
            len: 10_000,
            make: |i, s| {
                let mut r = Rng::new(s ^ 2, i as u64);
                let src = if r.chance(30) {
                    r.pick(&curated()).clone()
                } else {
                    grammar_doc(&mut r)
                };
                list_case(mutate(&mut r, &src))
            },
        },
        Family {
            name: "canonical",
            len: 5_000,
            make: |i, s| list_case(canonical_doc(&mut Rng::new(s ^ 5, i as u64))),
        },
        Family {
            name: "get",
            len: 6_000,
            make: |i, s| get_case(&mut Rng::new(s ^ 3, i as u64)),
        },
        Family {
            name: "edit",
            len: 20_000,
            make: |i, s| edit_case(&mut Rng::new(s ^ 4, i as u64)),
        },
        Family {
            name: "urlq<=4",
            len: exhaustive(url::URL_ALPHABET, 4).len(),
            make: |i, _| url::query_case(&exhaustive_nth(url::URL_ALPHABET, 4, i)),
        },
        Family {
            name: "urlp<=3",
            len: exhaustive(url::URL_ALPHABET, 3).len() * url::PATTERN_QUERIES.len(),
            make: |i, _| {
                let q = url::PATTERN_QUERIES.len();
                url::pattern_case(&exhaustive_nth(url::URL_ALPHABET, 3, i / q), i % q)
            },
        },
        Family {
            name: "urlmatch",
            len: 12_000,
            make: |i, s| url::random_case(&mut Rng::new(s ^ 6, i as u64)),
        },
        Family {
            name: "colorw<=3",
            len: color::words_len(),
            make: |i, _| color::words_case(i),
        },
        Family {
            name: "colorb<=4",
            len: exhaustive(color::BYTES, 4).len(),
            make: |i, _| color::bytes_case(i),
        },
        Family {
            name: "color",
            len: 8_000,
            make: |i, s| color::random_case(&mut Rng::new(s ^ 7, i as u64)),
        },
    ]
}

/// Index into [`exhaustive`] without building the whole list.
pub fn exhaustive_nth(alpha: &[u8], max_len: usize, mut i: usize) -> Vec<u8> {
    for len in 0..=max_len {
        let n = alpha.len().pow(len as u32);
        if i < n {
            return nth_string(alpha, len, i);
        }
        i -= n;
    }
    panic!("index out of range");
}

pub const RECORD_SEED: u64 = 0x6769_7463_6f6e_6667; // "gitconfg"
pub const BLOCK: usize = 500;

/// Show bytes as a Rust byte string.
pub fn esc(b: &[u8]) -> String {
    let mut s = String::from("b\"");
    for &c in b {
        match c {
            b'\n' => s.push_str("\\n"),
            b'\r' => s.push_str("\\r"),
            b'\t' => s.push_str("\\t"),
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7e => s.push(c as char),
            _ => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s.push('"');
    s
}
