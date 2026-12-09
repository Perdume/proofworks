//! Deterministic generator of multipart/form-data requests for the oracle
//! record (research/multiguard/oracles/run.py) and its replay
//! (tests/soundness.rs). Shared by `examples/corpus.rs` through `#[path]`.
//!
//! Two sets:
//!   x  bounded-exhaustive: every single variant of every dimension, applied to
//!      three base bodies (a field, a file, both) under two boundaries;
//!   r  random: several parts, names drawn from a small pool (duplicates), and
//!      a few random variants each, from a splitmix64 stream seeded by index.
//!
//! In every byte string `{B}` stands for the boundary and `{D}` for `--` + boundary.
#![allow(dead_code)]

/// One part: header lines (without line ending) and data.
#[derive(Clone, Debug)]
pub struct PartSpec {
    pub headers: Vec<Vec<u8>>,
    pub data: Vec<u8>,
}

/// One request.
#[derive(Clone, Debug)]
pub struct Spec {
    pub ct: Vec<u8>,
    pub boundary: Vec<u8>,
    pub preamble: Vec<u8>,
    pub first_suffix: Vec<u8>,
    pub inner_suffix: Vec<u8>,
    /// Line break after a boundary line.
    pub nl: Vec<u8>,
    /// Line break before an inner / closing boundary (end of the previous part's data).
    pub dnl: Vec<u8>,
    /// Line break after each part header line, and the blank line after them.
    pub hnl: Vec<u8>,
    pub blank: Vec<u8>,
    pub parts: Vec<PartSpec>,
    pub close: Vec<u8>,
    pub epilogue: Vec<u8>,
}

pub const BOUNDARIES: [&[u8]; 2] = [b"X", b"----WebKitFormBoundaryq4Zx2Vb9"];

fn sub(s: &[u8], b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(b"{B}") {
            out.extend_from_slice(b);
            i += 3;
        } else if s[i..].starts_with(b"{D}") {
            out.extend_from_slice(b"--");
            out.extend_from_slice(b);
            i += 3;
        } else if s[i..].starts_with(b"{L}") {
            // the boundary with its letters' case flipped
            out.extend_from_slice(b"--");
            out.extend(b.iter().map(|c| if c.is_ascii_lowercase() { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }));
            i += 3;
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

impl Spec {
    pub fn render(&self) -> (Vec<u8>, Vec<u8>) {
        let b = &self.boundary;
        let s = |x: &[u8]| sub(x, b);
        let mut o = s(&self.preamble);
        o.extend_from_slice(b"--");
        o.extend_from_slice(b);
        if self.parts.is_empty() {
            o.extend(s(&self.close));
            o.extend(s(&self.epilogue));
            return (s(&self.ct), o);
        }
        o.extend(s(&self.first_suffix));
        o.extend(s(&self.nl));
        for (i, p) in self.parts.iter().enumerate() {
            if i > 0 {
                o.extend(s(&self.dnl));
                o.extend_from_slice(b"--");
                o.extend_from_slice(b);
                o.extend(s(&self.inner_suffix));
                o.extend(s(&self.nl));
            }
            for h in &p.headers {
                o.extend(s(h));
                o.extend(s(&self.hnl));
            }
            o.extend(s(&self.blank));
            o.extend(s(&p.data));
        }
        o.extend(s(&self.dnl));
        o.extend_from_slice(b"--");
        o.extend_from_slice(b);
        o.extend(s(&self.close));
        o.extend(s(&self.epilogue));
        (s(&self.ct), o)
    }
}

pub fn cd(name: Option<&[u8]>, filename: Option<&[u8]>) -> Vec<u8> {
    let mut v = b"Content-Disposition: form-data".to_vec();
    if let Some(n) = name {
        v.extend_from_slice(b"; name=\"");
        v.extend_from_slice(n);
        v.push(b'"');
    }
    if let Some(f) = filename {
        v.extend_from_slice(b"; filename=\"");
        v.extend_from_slice(f);
        v.push(b'"');
    }
    v
}

pub fn field(name: &[u8], data: &[u8]) -> PartSpec {
    PartSpec { headers: vec![cd(Some(name), None)], data: data.to_vec() }
}

pub fn file(name: &[u8], filename: &[u8], ct: Option<&[u8]>, data: &[u8]) -> PartSpec {
    let mut headers = vec![cd(Some(name), Some(filename))];
    if let Some(t) = ct {
        let mut h = b"Content-Type: ".to_vec();
        h.extend_from_slice(t);
        headers.push(h);
    }
    PartSpec { headers, data: data.to_vec() }
}

pub fn base(kind: usize, boundary: &[u8]) -> Spec {
    let parts = match kind {
        0 => vec![field(b"f", b"v")],
        1 => vec![file(b"f", b"a.txt", Some(b"text/plain"), b"hello")],
        _ => vec![field(b"f", b"v"), file(b"g", b"b.bin", Some(b"application/octet-stream"), b"\x00\x01data")],
    };
    Spec {
        ct: b"multipart/form-data; boundary={B}".to_vec(),
        boundary: boundary.to_vec(),
        preamble: vec![],
        first_suffix: vec![],
        inner_suffix: vec![],
        nl: b"\r\n".to_vec(),
        dnl: b"\r\n".to_vec(),
        hnl: b"\r\n".to_vec(),
        blank: b"\r\n".to_vec(),
        parts,
        close: b"--".to_vec(),
        epilogue: b"\r\n".to_vec(),
    }
}

// ------------------------------------------------------------------ variants

pub const CTS: &[&[u8]] = &[
    b"multipart/form-data;boundary={B}",
    b"multipart/form-data;  boundary={B}",
    b"multipart/form-data;\tboundary={B}",
    b"multipart/form-data ; boundary={B}",
    b"multipart/form-data; boundary=\"{B}\"",
    b"multipart/form-data; boundary={B}; charset=utf-8",
    b"multipart/form-data; charset=UTF-8; boundary={B}",
    b"multipart/form-data; charset=\"utf-8\"; boundary={B}",
    b"multipart/form-data; charset=latin1; boundary={B}",
    b"multipart/form-data; charset=utf-16; boundary={B}",
    b"MULTIPART/FORM-DATA; BOUNDARY={B}",
    b"Multipart/Form-Data; boundary={B}",
    b"multipart/form-data; BOUNDARY={B}",
    b"multipart/form-data; Boundary={B}",
    b"multipart/form-data; boundary={B}; boundary=Y",
    b"multipart/form-data; boundary=Y; boundary={B}",
    b"multipart/form-data; boundary= {B}",
    b"multipart/form-data; boundary={B} ",
    b"multipart/form-data; boundary =\"{B}\"",
    b"multipart/form-data; boundary=\"{B} \"",
    b"multipart/mixed; boundary={B}",
    b"multipart/related; boundary={B}",
    b"multipart/form-data",
    b"multipart/form-data; boundary=",
    b"multipart/form-data; boundary=\"\"",
    b"multipart/form-data; boundary={B}; x=y",
    b"multipart/form-data; x=y; boundary={B}",
    b"multipart/form-data; x=\"a;boundary=Y\"; boundary={B}",
    b"multipart/form-data; x=\"; boundary={B}\"; boundary=Y",
    b" multipart/form-data; boundary={B}",
    b"multipart/form-data; boundary={B};",
    b"multipart/form-data, boundary={B}",
    b"multipart/form-data boundary={B}",
    b"multipart/form-data; boundary=\"{B}",
    b"multipart/form-data; boundary={B}\"",
    b"multipart/form-data; boundary={B}, text/plain",
    b"multipart/form-data;;boundary={B}",
    b"multipart/form-data; boundary*=UTF-8''{B}",
    b"form-data; boundary={B}",
];

/// Boundaries (the request Content-Type quotes them when they are not tokens).
pub const BOUNDARY_VARIANTS: &[&[u8]] = &[
    b"a'b",
    b"a+b",
    b"a.b",
    b"a_b",
    b"a-b",
    b"0",
    b"a=b",
    b"a b",
    b"a:b",
    b"a/b",
    b"a?b",
    b"(ab)",
    b"a,b",
    b"a\"b",
    b"a\\b",
    b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    b"\xc3\xa9",
    b"-",
    b"--",
    b"a--",
    b"--a",
    b"a\tb",
    b"json",
    b"xJsOnx",
    b"octet-stream",
    b"urlencoded",
];

pub const PREAMBLES: &[&[u8]] =
    &[b"\r\n", b"junk\r\n", b"junk", b"{D}x\r\n", b" ", b"\r\n\r\n", b"\n", b"{D}\r\nContent-Disposition: form-data; name=\"pre\"\r\n\r\np\r\n"];
pub const FIRST_SUFFIXES: &[&[u8]] = &[b" ", b"\t", b"  ", b"x", b"-", b" \t", b"\x00"];
pub const INNER_SUFFIXES: &[&[u8]] = &[b" ", b"\t", b"x", b"-"];
pub const NLS: &[&[u8]] = &[b"\n", b"\r", b"\n\r", b"\r\r\n"];
pub const DNLS: &[&[u8]] = &[b"\n", b"\r", b""];
pub const HNLS: &[&[u8]] = &[b"\n", b"\r"];
pub const BLANKS: &[&[u8]] = &[b"\n", b"\r", b"\r\n\r\n", b" \r\n", b""];
pub const CLOSES: &[&[u8]] = &[b"", b"-", b"----", b"-- ", b"--x", b"--\t", b"\r\n"];
pub const EPILOGUES: &[&[u8]] = &[
    b"",
    b"\r\n\r\n",
    b" ",
    b"\t\r\n",
    b"x",
    b"\r\nx",
    b"\n",
    b"\r",
    b"\r\n{D}\r\nContent-Disposition: form-data; name=\"s\"\r\n\r\nsmuggled\r\n{D}--\r\n",
    b"\r\n{D}--\r\n",
    b"{D}--",
];

/// Whole Content-Disposition values for the part (`{N}` = the part's name).
pub const CD_VALUES: &[&[u8]] = &[
    b"Form-Data; name=\"{N}\"",
    b"FORM-DATA; name=\"{N}\"",
    b"attachment; name=\"{N}\"",
    b"inline; name=\"{N}\"",
    b"file; name=\"{N}\"",
    b"; name=\"{N}\"",
    b"name=\"{N}\"",
    b"form-data ; name=\"{N}\"",
    b"form-data;name=\"{N}\"",
    b"form-data;  name=\"{N}\"",
    b"form-data;\tname=\"{N}\"",
    b"form-data; name = \"{N}\"",
    b"form-data; name= \"{N}\"",
    b"form-data; name =\"{N}\"",
    b"form-data; name=\"{N}\";",
    b"form-data; name=\"{N}\" ",
    b"form-data; name=\"{N}\";;",
    b"form-data; name={N}",
    b"form-data; name='{N}'",
    b"form-data; NAME=\"{N}\"",
    b"form-data; Name=\"{N}\"",
    b"form-data; name=\"{N}\"; foo=\"bar\"",
    b"form-data; foo=\"bar\"; name=\"{N}\"",
    b"form-data; name=\"{N}\"; size=3",
    b"form-data; name=\"{N}\"; creation-date=\"Wed, 12 Feb 1997 16:29:51 -0500\"",
    b"form-data; name*=UTF-8''{N}",
    b"form-data; name=\"{N}\"; name*=UTF-8''g",
    b"form-data; name=\"{N}\"; name=\"g\"",
    b"form-data; name=\"g\"; name=\"{N}\"",
    b"form-data; name=\"{N}\"; name=\"{N}\"",
    b"form-data; name=\"{N}\"x",
    b"form-data; name=\"{N}",
    b"form-data; name=\"{N}\"; filename=\"a.txt\"; filename=\"b.txt\"",
    b"form-data; filename=\"a.txt\"; name=\"{N}\"",
    b"form-data; name=\"{N}\"; FILENAME=\"a.txt\"",
    b"form-data; name=\"{N}\"; filename=a.txt",
    b"form-data; name=\"{N}\"; filename*=UTF-8''b.txt",
    b"form-data; name=\"{N}\"; filename=\"a.txt\"; filename*=UTF-8''b.txt",
    b"form-data; name=\"{N}\"; filename*=UTF-8''%2e%2e%2fx",
    b"form-data; name=\"{N}\"; filename*=\"UTF-8''b.txt\"",
    b"form-data; name=\"{N}\"; filename=\"\"",
    b"form-data",
    b"form-data; name=\"{N}\"; filename",
    b"form-data; name=\"{N}\"; filename=",
    b"form-data; name=\"{N}\";filename=\"a.txt\"",
    b"form-data; name=\"{N}\"; filename=\"a.txt\"; creation-date=\"x\"",
    b"form-data; name=\"{N}\"; filename=\"a.txt\" ",
    b"form-data; name=\"\"; filename=\"a.txt\"",
    b"form-data; filename=\"a.txt\"",
    b"form-data; name=\"{N}\"; name*=\"g\"",
    b"form-data; name=\"{N}\"; filename=\"a\" \"b\"",
];

pub const NAMES: &[&[u8]] = &[
    b"",
    b"a b",
    b" a",
    b"a ",
    b"a\t",
    b"\ta",
    b"a.b",
    b"a[]",
    b"a[b]",
    b"a]",
    b"[a",
    b"a[",
    b"a%22b",
    b"a%0Ab",
    b"a%0db",
    b"a%41",
    b"a%2F",
    b"a%",
    b"a%%",
    b"a\x00b",
    b"a\x01b",
    b"a\x7fb",
    b"\xc3\xa9",
    b"\xe9",
    b"\xed\x95\x9c\xea\xb8\x80",
    b"a;b",
    b"a=b",
    b"a&amp;b",
    b"a\\b",
    b"a\\\"b",
    b"a'b",
    b"a/b",
    b"a,b",
    b"_charset_",
    b"a\xe2\x80\x8bb",
    b"a\xc2\xa0b",
    b"a+b",
    b"a\xc2\x85b",
    b"{D}",
    b"a{D}b",
];

pub const FILENAMES: &[&[u8]] = &[
    b"",
    b"../a.txt",
    b"/a.txt",
    b"a/b.txt",
    b"a/",
    b"/",
    b"..\\a.txt",
    b"a\\b.txt",
    b".",
    b"..",
    b"...",
    b"a&amp;.txt",
    b"a&lt;.txt",
    b"a&#47;b",
    b"..&#x2f;b",
    b"&amp",
    b"Tom & Jerry.txt",
    b"a%22.txt",
    b"a%0A.txt",
    b"a%2e%2e%2fb",
    b"a%41.txt",
    b"%2e%2e/x",
    b"\xc3\xa9.txt",
    b"\xe9.txt",
    b"\xed\x95\x9c\xea\xb8\x80.txt",
    b"\xe6\x97\xa5\xe6\x9c\xac.txt",
    b"a\x00.txt",
    b"a\x01.txt",
    b"a\x7f.txt",
    b"a\t.txt",
    b" a.txt",
    b"a.txt ",
    b"a.txt.",
    b"a\xc2\xa0.txt",
    b"a\xe2\x80\x8b.txt",
    b"a\xef\xbb\xbf.txt",
    b"a\xee\x80\x80.txt",
    b"a\xe3\x80\x80.txt",
    b"a\xcd\xb8.txt",
    b"C:a.txt",
    b"C:\\a.txt",
    b"a:b",
    b"con.txt",
    b"a;b.txt",
    b"a'b.txt",
    b"a\\\"b.txt",
    b"a b.txt",
    b"\xe2\x88\x95x",
    b"a..txt",
    b"-a.txt",
    b"a*b.txt",
    b"a<b.txt",
    b"{D}",
    b"a{D}.txt",
];

pub const PART_CTS: &[Option<&[u8]>] = &[
    None,
    Some(b"image/png"),
    Some(b"IMAGE/PNG"),
    Some(b"image/png; charset=x"),
    Some(b"text/plain;charset=utf-8"),
    Some(b"text/plain; charset=\"utf-8\""),
    Some(b""),
    Some(b"x"),
    Some(b"image/png, text/html"),
    Some(b"image/png;"),
    Some(b"image/png charset=x"),
    Some(b"application/octet-stream"),
    Some(b"multipart/mixed; boundary=Y"),
    Some(b"text/html"),
    Some(b"image/png "),
    Some(b"image/*"),
    Some(b"text/plain; charset=latin1"),
    Some(b"text/plain; charset=utf-16"),
    Some(b"image/png; name=\"a;b\""),
];

pub const DATAS: &[&[u8]] = &[
    b"",
    b"a\r\nb",
    b"\r\n",
    b"\r\n\r\n",
    b"x{D}",
    b"{D}",
    b"x{D}y",
    b"x\r\n{D}y",
    b"x\r\n{D} ",
    b"x\r\n{D}\t",
    b"x\r\n{D}--",
    b"x\r\n{D}-",
    b"x\n{D}\n",
    b"x\r{D}",
    b"\n{D}",
    b"x\r\n{L}\r\n",
    b"x{L}y",
    b"\xff\xfe",
    b"\xc3\xa9",
    b"\x00\x01",
    b"a=3Db",
    b"aGVsbG8=",
    b"-",
    b"--",
    b"\r",
    b"\n",
    b"x\r\n--",
    b"x\r\n-{D}",
    b"x\r\n{D}\r\nContent-Disposition: form-data; name=\"s\"\r\n\r\nsmuggled",
    b"x{D}\r\nContent-Disposition: form-data; name=\"s\"\r\n\r\nsmuggled",
    b"x{D}\r\nContent-Disposition: form-data; name=\"s\"; filename=\"s.php\"\r\nContent-Type: text/plain\r\n\r\n<?php",
    b"x\r\n{D}--\r\n",
    b"\xef\xbb\xbfv",
    b"a\xc0\xafb",
];

/// Extra header lines appended after the part's own (or the special
/// actions: duplicate Content-Disposition, fold, case).
pub const EXTRA_HEADERS: &[&[u8]] = &[
    b"X-A: b",
    b"Content-Length: 1",
    b"Content-Length: 99",
    b"Content-Transfer-Encoding: binary",
    b"Content-Transfer-Encoding: 8bit",
    b"Content-Transfer-Encoding: 7bit",
    b"Content-Transfer-Encoding: base64",
    b"Content-Transfer-Encoding: quoted-printable",
    b"Content-ID: <a@b>",
    b"X-A:",
    b"X-A : b",
    b"x-a: b",
    b"garbage",
    b": b",
    b"Content-Type: text/plain",
    b"Content-Type: application/octet-stream",
    b"Content-Type: image/png",
    b"Content-Language: en",
    b"Content-Disposition: form-data; name=\"g\"",
    b"Content-Disposition: form-data; name=\"f\"",
    b"Content-Disposition: form-data; name=\"f\"; filename=\"evil.php\"",
    b"Content-Type: text/html",
    b"X-A: a\x00b",
    b"X-A: a\x01b",
    b"X-A: a\x7fb",
    b"X-A: \xc3\xa9",
    b"X-A: a\tb",
    b" folded",
    b"\tfolded",
    b"X-A: {D}",
];

#[derive(Clone, Copy, Debug)]
pub enum Mut {
    Ct(usize),
    Boundary(usize),
    Preamble(usize),
    FirstSuffix(usize),
    InnerSuffix(usize),
    Nl(usize),
    Dnl(usize),
    Hnl(usize),
    Blank(usize),
    Close(usize),
    Epilogue(usize),
    CdValue(usize),
    Name(usize),
    Filename(usize),
    PartCt(usize),
    Data(usize),
    Extra(usize),
    Prepend(usize),
    CdNameCase(usize),
    CdColon(usize),
    CtNameCase(usize),
    Fold(usize),
    NoCd,
    DupName,
    DupNameFile,
    ZeroParts,
    ManyParts,
}

pub const CD_NAME_CASES: &[&[u8]] = &[b"content-disposition", b"CONTENT-DISPOSITION", b"Content-disposition", b"content-Disposition"];
pub const CD_COLONS: &[&[u8]] = &[b":", b":  ", b":\t", b" :", b"\t:", b": \t"];
pub const CT_NAME_CASES: &[&[u8]] = &[b"content-type", b"CONTENT-TYPE", b"Content-type"];
pub const FOLDS: &[&[u8]] = &[b";\r\n name=", b";\r\n\tname=", b";\n name="];

pub fn all_muts() -> Vec<Mut> {
    let mut v = Vec::new();
    v.extend((0..CTS.len()).map(Mut::Ct));
    v.extend((0..BOUNDARY_VARIANTS.len()).map(Mut::Boundary));
    v.extend((0..PREAMBLES.len()).map(Mut::Preamble));
    v.extend((0..FIRST_SUFFIXES.len()).map(Mut::FirstSuffix));
    v.extend((0..INNER_SUFFIXES.len()).map(Mut::InnerSuffix));
    v.extend((0..NLS.len()).map(Mut::Nl));
    v.extend((0..DNLS.len()).map(Mut::Dnl));
    v.extend((0..HNLS.len()).map(Mut::Hnl));
    v.extend((0..BLANKS.len()).map(Mut::Blank));
    v.extend((0..CLOSES.len()).map(Mut::Close));
    v.extend((0..EPILOGUES.len()).map(Mut::Epilogue));
    v.extend((0..CD_VALUES.len()).map(Mut::CdValue));
    v.extend((0..NAMES.len()).map(Mut::Name));
    v.extend((0..FILENAMES.len()).map(Mut::Filename));
    v.extend((0..PART_CTS.len()).map(Mut::PartCt));
    v.extend((0..DATAS.len()).map(Mut::Data));
    v.extend((0..EXTRA_HEADERS.len()).map(Mut::Extra));
    v.extend((0..EXTRA_HEADERS.len()).map(Mut::Prepend));
    v.extend((0..CD_NAME_CASES.len()).map(Mut::CdNameCase));
    v.extend((0..CD_COLONS.len()).map(Mut::CdColon));
    v.extend((0..CT_NAME_CASES.len()).map(Mut::CtNameCase));
    v.extend((0..FOLDS.len()).map(Mut::Fold));
    v.extend([Mut::NoCd, Mut::DupName, Mut::DupNameFile, Mut::ZeroParts, Mut::ManyParts]);
    v
}

fn needs_quotes(b: &[u8]) -> bool {
    !b.iter().all(|c| c.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(c))
}

fn replace(h: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < h.len() {
        if h[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(h[i]);
            i += 1;
        }
    }
    out
}

/// The `name` of a part's first Content-Disposition (for {N} substitution).
fn part_name(p: &PartSpec) -> Vec<u8> {
    for h in &p.headers {
        if let Some(i) = find(h, b"name=\"") {
            let rest = &h[i + 6..];
            let e = rest.iter().position(|&c| c == b'"').unwrap_or(rest.len());
            return rest[..e].to_vec();
        }
    }
    b"f".to_vec()
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// Applies `m` to part `pi` (part-level mutations) or to the request.
pub fn apply(s: &mut Spec, m: Mut, pi: usize) {
    let pi = pi.min(s.parts.len().saturating_sub(1));
    match m {
        Mut::Ct(i) => s.ct = CTS[i].to_vec(),
        Mut::Boundary(i) => {
            let b = BOUNDARY_VARIANTS[i];
            s.boundary = b.to_vec();
            if needs_quotes(b) {
                let mut ct = b"multipart/form-data; boundary=\"".to_vec();
                ct.extend(b.iter().flat_map(|&c| if c == b'"' || c == b'\\' { vec![b'\\', c] } else { vec![c] }));
                ct.push(b'"');
                s.ct = ct;
            }
        }
        Mut::Preamble(i) => s.preamble = PREAMBLES[i].to_vec(),
        Mut::FirstSuffix(i) => s.first_suffix = FIRST_SUFFIXES[i].to_vec(),
        Mut::InnerSuffix(i) => s.inner_suffix = INNER_SUFFIXES[i].to_vec(),
        Mut::Nl(i) => s.nl = NLS[i].to_vec(),
        Mut::Dnl(i) => s.dnl = DNLS[i].to_vec(),
        Mut::Hnl(i) => s.hnl = HNLS[i].to_vec(),
        Mut::Blank(i) => s.blank = BLANKS[i].to_vec(),
        Mut::Close(i) => s.close = CLOSES[i].to_vec(),
        Mut::Epilogue(i) => s.epilogue = EPILOGUES[i].to_vec(),
        Mut::ZeroParts => s.parts.clear(),
        Mut::ManyParts => {
            for k in 0..5u8 {
                s.parts.push(field(&[b'm', b'0' + k], &[b'v', b'0' + k]));
            }
        }
        _ if s.parts.is_empty() => {}
        Mut::CdValue(_) | Mut::Name(_) | Mut::Filename(_) | Mut::CdNameCase(_) | Mut::CdColon(_) | Mut::Fold(_)
            if s.parts[pi].headers.first().is_none_or(|h| !h.starts_with(b"Content-Disposition: ")) => {}
        Mut::CdValue(i) => {
            let p = &mut s.parts[pi];
            let n = part_name(p);
            let mut h = b"Content-Disposition: ".to_vec();
            h.extend(replace(CD_VALUES[i], b"{N}", &n));
            p.headers[0] = h;
        }
        Mut::Name(i) => {
            let p = &mut s.parts[pi];
            let n = part_name(p);
            let mut from = b"name=\"".to_vec();
            from.extend_from_slice(&n);
            from.push(b'"');
            let mut to = b"name=\"".to_vec();
            to.extend_from_slice(NAMES[i]);
            to.push(b'"');
            // only the name parameter, not filename=
            let h = &p.headers[0];
            if let Some(k) = find(h, b"; name=\"") {
                let mut nh = h[..k + 2].to_vec();
                nh.extend(replace(&h[k + 2..], &from, &to));
                p.headers[0] = nh;
            }
        }
        Mut::Filename(i) => {
            let p = &mut s.parts[pi];
            let n = part_name(p);
            let ct = if p.headers.len() > 1 { None } else { Some(&b"text/plain"[..]) };
            p.headers[0] = cd(Some(&n), Some(FILENAMES[i]));
            if let Some(t) = ct {
                let mut h = b"Content-Type: ".to_vec();
                h.extend_from_slice(t);
                p.headers.push(h);
            }
        }
        Mut::PartCt(i) => {
            let p = &mut s.parts[pi];
            p.headers.retain(|h| !h.starts_with(b"Content-Type:"));
            if let Some(t) = PART_CTS[i] {
                let mut h = b"Content-Type: ".to_vec();
                h.extend_from_slice(t);
                p.headers.push(h);
            }
        }
        Mut::Data(i) => s.parts[pi].data = DATAS[i].to_vec(),
        Mut::Extra(i) => s.parts[pi].headers.push(EXTRA_HEADERS[i].to_vec()),
        Mut::Prepend(i) => s.parts[pi].headers.insert(0, EXTRA_HEADERS[i].to_vec()),
        Mut::CdNameCase(i) => {
            let h = &mut s.parts[pi].headers[0];
            *h = replace(h, b"Content-Disposition", CD_NAME_CASES[i]);
        }
        Mut::CdColon(i) => {
            let h = &mut s.parts[pi].headers[0];
            *h = replace(h, b"Content-Disposition: ", &[b"Content-Disposition", CD_COLONS[i]].concat());
        }
        Mut::CtNameCase(i) => {
            let p = &mut s.parts[pi];
            if !p.headers.iter().any(|h| h.starts_with(b"Content-Type:")) {
                p.headers.push(b"Content-Type: text/plain".to_vec());
            }
            for h in p.headers.iter_mut() {
                if h.starts_with(b"Content-Type:") {
                    *h = replace(h, b"Content-Type", CT_NAME_CASES[i]);
                }
            }
        }
        Mut::Fold(i) => {
            let h = &mut s.parts[pi].headers[0];
            *h = replace(h, b"; name=", FOLDS[i]);
        }
        Mut::NoCd => s.parts[pi].headers.retain(|h| !h.starts_with(b"Content-Disposition")),
        Mut::DupName => {
            let n = part_name(&s.parts[pi]);
            s.parts.push(field(&n, b"second"));
        }
        Mut::DupNameFile => {
            let n = part_name(&s.parts[pi]);
            s.parts.push(file(&n, b"second.txt", Some(b"text/plain"), b"second"));
        }
    }
}

/// The bounded-exhaustive set, in a fixed order.
pub fn x_set() -> Vec<Spec> {
    let mut out = Vec::new();
    for b in BOUNDARIES {
        for kind in 0..3 {
            out.push(base(kind, b));
            for m in all_muts() {
                let mut s = base(kind, b);
                apply(&mut s, m, 0);
                out.push(s);
            }
        }
    }
    // name x filename, and filename x part content type, on a file part
    for n in 0..NAMES.len() {
        for f in 0..FILENAMES.len() {
            let mut s = base(1, BOUNDARIES[1]);
            apply(&mut s, Mut::Filename(f), 0);
            apply(&mut s, Mut::Name(n), 0);
            out.push(s);
        }
    }
    for f in 0..FILENAMES.len() {
        for t in 0..PART_CTS.len() {
            let mut s = base(1, BOUNDARIES[1]);
            apply(&mut s, Mut::Filename(f), 0);
            apply(&mut s, Mut::PartCt(t), 0);
            out.push(s);
        }
    }
    // field data x field content type (values, charset, kind)
    for d in 0..DATAS.len() {
        for t in 0..PART_CTS.len() {
            let mut s = base(0, BOUNDARIES[1]);
            apply(&mut s, Mut::Data(d), 0);
            apply(&mut s, Mut::PartCt(t), 0);
            out.push(s);
        }
    }
    out
}

pub struct Rng(pub u64);
impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    pub fn chance(&mut self, num: u64, den: u64) -> bool {
        self.next() % den < num
    }
}

const POOL: &[&[u8]] = &[b"f", b"g", b"h", b"file", b"upload", b"f"];

/// Random request number `i` of the r set.
pub fn r_case(i: u64) -> Spec {
    let mut r = Rng(i.wrapping_mul(0x2545f4914f6cdd1d) ^ 0x5bd1e995);
    let b: &[u8] = BOUNDARIES[r.below(2)];
    let mut s = base(0, b);
    s.parts.clear();
    let n = [1, 1, 1, 2, 2, 2, 3, 3, 4, 0][r.below(10)];
    for k in 0..n {
        let name = if r.chance(85, 100) { POOL[r.below(POOL.len())].to_vec() } else { NAMES[r.below(NAMES.len())].to_vec() };
        let data: Vec<u8> = if r.chance(75, 100) { vec![b'v', b'0' + k as u8] } else { DATAS[r.below(DATAS.len())].to_vec() };
        if r.chance(1, 2) {
            let fname: &[u8] = if r.chance(70, 100) { b"a.txt" } else { FILENAMES[r.below(FILENAMES.len())] };
            let ct = if r.chance(75, 100) { Some(&b"image/png"[..]) } else { PART_CTS[r.below(PART_CTS.len())] };
            s.parts.push(file(&name, fname, ct, &data));
        } else {
            let mut p = field(&name, &data);
            if r.chance(5, 100) {
                p.headers.push(b"Content-Type: text/plain".to_vec());
            }
            s.parts.push(p);
        }
    }
    let muts = all_muts();
    let k = [0, 1, 1, 1, 2, 2, 3][r.below(7)];
    for _ in 0..k {
        let m = muts[r.below(muts.len())];
        let pi = r.below(s.parts.len().max(1));
        apply(&mut s, m, pi);
    }
    s
}

/// FNV-1a 64 of content-type, a NUL, and the body, 12 hex digits: the case id in records.
pub fn case_id(ct: &[u8], body: &[u8]) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for &c in ct.iter().chain([0u8].iter()).chain(body) {
        h ^= c as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:012x}", h >> 16)
}

/// Random request number `i` of the c set: well-formed bodies the way real
/// producers write them (producer-style boundaries, unique names, files with
/// a Content-Type, fields without one), with data full of near misses of the
/// delimiter (`\r\n-`, `\r\n--`, prefixes of `--` + boundary) and sizes that
/// cross the parsers' read buffers (Go 4 KiB, PHP 5 KiB, Django and Werkzeug 64 KiB).
pub fn c_case(i: u64) -> Spec {
    const ALNUM: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    const HEX: &[u8] = b"0123456789abcdef";
    let mut r = Rng(i.wrapping_mul(0x9e3779b97f4a7c15) ^ 0xc0ffee);
    let pick = |r: &mut Rng, set: &[u8], n: usize| -> Vec<u8> { (0..n).map(|_| set[r.below(set.len())]).collect() };
    let boundary: Vec<u8> = match r.below(7) {
        0 => [&b"----WebKitFormBoundary"[..], &pick(&mut r, ALNUM, 16)].concat(),
        1 => [&b"----geckoformboundary"[..], &pick(&mut r, HEX, 32)].concat(),
        2 => [&b"------------------------"[..], &pick(&mut r, ALNUM, 22)].concat(),
        3 => pick(&mut r, HEX, 60),
        4 => pick(&mut r, HEX, 32),
        5 => [&b"----formdata-undici-0"[..], &pick(&mut r, b"0123456789", 11)].concat(),
        _ => {
            let n = 1 + r.below(70);
            let mut b = pick(&mut r, b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789'+_.-", n);
            if b.iter().all(|&c| c == b'-') {
                b[0] = b'a';
            }
            b
        }
    };
    let mut s = base(0, &boundary);
    s.parts.clear();
    if r.chance(1, 4) {
        s.epilogue = vec![];
    }
    let n = 1 + r.below(8);
    let mut names: Vec<Vec<u8>> = Vec::new();
    for _ in 0..n {
        let name = loop {
            let mut nm = pick(&mut r, b"abcdefghijklmnopqrstuvwxyz", 1);
            let len = r.below(16);
            nm.extend(pick(&mut r, b"abcdefghijklmnopqrstuvwxyz0123456789_-", len));
            if !names.contains(&nm) {
                break nm;
            }
        };
        names.push(name.clone());
        let size = match r.below(20) {
            0 => 4000 + r.below(66_000),
            1..=5 => 64 + r.below(4200),
            _ => r.below(64),
        };
        let is_file = r.chance(1, 2);
        let mut data = Vec::with_capacity(size);
        while data.len() < size {
            match r.below(12) {
                0 => data.extend_from_slice(b"\r\n"),
                1 => data.extend_from_slice(b"\r\n-"),
                2 => data.extend_from_slice(b"\r\n--"),
                3 => {
                    let k = r.below(boundary.len());
                    data.extend_from_slice(b"\r\n--");
                    data.extend_from_slice(&boundary[..k]);
                }
                4 => {
                    let k = r.below(boundary.len());
                    data.extend_from_slice(b"--");
                    data.extend_from_slice(&boundary[..k]);
                }
                5 => data.push(b'-'),
                6 if is_file => data.push(r.next() as u8),
                6 => data.extend_from_slice("한글 😀".as_bytes()),
                _ => {
                    let k = 1 + r.below(8);
                    data.extend(pick(&mut r, if is_file { b"\x00\x01\r\n\xff abcXYZ-" } else { b"abc XYZ-019\r\n" }, k))
                }
            }
        }
        data.truncate(size);
        if !is_file {
            if let Err(e) = std::str::from_utf8(&data) {
                data.truncate(e.valid_up_to());
            }
        }
        // keep the bodies well formed: no boundary inside the data, no CR at the end of data
        // followed by a delimiter line ambiguity (CR LF is the delimiter's own).
        while find(&data, &boundary).is_some() {
            let k = find(&data, &boundary).unwrap();
            data[k] = b'#';
        }
        if is_file {
            let ext = [&b".txt"[..], b".png", b".bin", b".jpg", b".json"][r.below(5)];
            let k = 1 + r.below(12);
            let fname = [pick(&mut r, b"abcdefghijklmnopqrstuvwxyz0123456789_-", k), ext.to_vec()].concat();
            let ct: &[u8] = [
                &b"image/png"[..],
                b"application/octet-stream",
                b"image/jpeg",
                b"application/json",
                b"text/plain",
                b"text/plain; charset=utf-8",
                b"application/pdf",
            ][r.below(7)];
            s.parts.push(file(&name, &fname, Some(ct), &data));
        } else {
            s.parts.push(field(&name, &data));
        }
    }
    s
}
