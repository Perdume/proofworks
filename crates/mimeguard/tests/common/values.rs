//! Structured and mutated `Content-Type` values, shared by the corpus
//! example and the fuzz tests.
#![allow(dead_code)]

use super::Rng;

pub const LEAD: &[&[u8]] =
    &[b"", b"", b"", b" ", b"\t", b"  ", b"\x0b", b"\x0c", b"\xa0", b"\xc2\xa0", b"\xe2\x80\xa8", b"\r", b"\n", b"\x00", b"\x1c", b"\xc2\x85"];
pub const TYPE: &[&[u8]] = &[
    b"text",
    b"text",
    b"text",
    b"TEXT",
    b"Text",
    b"application",
    b"image",
    b"multipart",
    b"x",
    b"*",
    b"t{",
    b"{",
    b"",
    b"te xt",
    b"t\"",
    b"te(xt",
    b"\xc4\xb0mage",
    b"text\x0b",
    b"t\xe9xt",
];
pub const SLASH: &[&[u8]] = &[b"/", b"/", b"/", b"/", b"", b"//", b" /", b"/ "];
pub const SUBTYPE: &[&[u8]] = &[
    b"html",
    b"html",
    b"html",
    b"HTML",
    b"plain",
    b"*",
    b"svg+xml",
    b"javascript",
    b"form-data",
    b"x",
    b"",
    b"ht ml",
    b"html\x0b",
    b"}",
    b"mar\xe2\x84\xaadown",
    b"html,text/plain",
    b"html, text/plain",
    b"html\xa0",
    b"h\"tml",
    b"html(",
    b"html\xc2\xa0",
];
pub const SEP: &[&[u8]] = &[b";", b";", b";", b"; ", b" ;", b";\t", b";;", b"", b",", b";\x0b", b" ; ", b";\xc2\xa0", b"\x0c;"];
pub const NAME: &[&[u8]] = &[
    b"charset",
    b"charset",
    b"charset",
    b"CHARSET",
    b"Charset",
    b"x",
    b"boundary",
    b"charset*",
    b"charset*0",
    b"charset*0*",
    b"charset*1",
    b"charset*00",
    b"",
    b" charset",
    b"charset ",
    b"char set",
    b"charset\x0b",
    b"c{",
    b"x*",
    b"*",
    b"test",
];
pub const EQ: &[&[u8]] = &[b"=", b"=", b"=", b"=", b" =", b"= ", b"", b"==", b"\t="];
pub const VALUE: &[&[u8]] = &[
    b"gbk",
    b"gbk",
    b"GBK",
    b"utf-8",
    b"UTF-8",
    b"\"gbk\"",
    b"\"g;bk\"",
    b"\"g,bk\"",
    b"\"g\\\"bk\"",
    b"\"gbk\\\\\"",
    b"\"g\\bk\"",
    b"\"\"",
    b"",
    b"\"gbk",
    b"(",
    b"gbk(",
    b"utf-8''gbk",
    b"us-ascii''utf%2D7",
    b"''gbk",
    b"x-unknown''gbk",
    b"UTF-8'en'%67bk",
    b"\"utf-8''gbk\"",
    b"g bk",
    b"gbk ",
    b"<gbk>",
    b"\"<gbk>\"",
    b"g\xe9k",
    b"\"g\xe9k\"",
    b"\"a=b\"",
    b"windows-1255",
    b"utf-7",
    b"\"\\gbk\"",
    b"\"gbk\" x",
    b"gbk\x00",
    b"\" gbk \"",
    b"\"g\tbk\"",
    b"{gbk}",
    b"\"g\rbk\"",
    b"\"gbk\\",
    b"x\"y\"",
];
pub const TRAIL: &[&[u8]] = &[b"", b"", b"", b"", b";", b" ", b"\t", b" ;", b"\"", b"\\", b";;", b"\x0b", b"\xc2\xa0"];

pub const MUT_BYTES: &[&[u8]] = &[
    b"\x00",
    b"\x09",
    b"\x0a",
    b"\x0b",
    b"\x0c",
    b"\x0d",
    b"\x1c",
    b"\x1f",
    b" ",
    b"\"",
    b"'",
    b"(",
    b")",
    b"*",
    b",",
    b"/",
    b";",
    b"=",
    b"\\",
    b"{",
    b"}",
    b"\x7f",
    b"\x80",
    b"\x85",
    b"\xa0",
    b"\xc2",
    b"\xe2",
    b"\xff",
    b"\xc2\xa0",
    b"\xc2\x85",
    b"\xe2\x80\xa8",
    b"\xe3\x80\x80",
    b"\xc4\xb0",
    b"\xe2\x84\xaa",
    b"%",
    b"%2",
    b"A",
    b"k",
];

pub fn structured(r: &mut Rng) -> Vec<u8> {
    let mut v = Vec::new();
    v.extend_from_slice(r.pick(LEAD));
    v.extend_from_slice(r.pick(TYPE));
    v.extend_from_slice(r.pick(SLASH));
    v.extend_from_slice(r.pick(SUBTYPE));
    let n = *r.pick(&[0usize, 1, 1, 1, 2, 2, 3]);
    for _ in 0..n {
        v.extend_from_slice(r.pick(SEP));
        v.extend_from_slice(r.pick(NAME));
        v.extend_from_slice(r.pick(EQ));
        v.extend_from_slice(r.pick(VALUE));
    }
    v.extend_from_slice(r.pick(TRAIL));
    v
}

pub fn rfc2231() -> Vec<Vec<u8>> {
    let names: &[&[&[u8]]] = &[&[b"charset*"], &[b"CHARSET*"], &[b"charset*0*"], &[b"charset*0*", b"charset*1"], &[b"charset*0", b"charset*1*"]];
    let codecs: &[&[u8]] = &[b"utf-8", b"UTF-8", b"utf8", b"us-ascii", b"ascii", b"latin-1", b"ISO-8859-1", b"", b"x-unknown", b"bogus", b"utf 8", b"US_ASCII"];
    let langs: &[&[u8]] = &[b"", b"en"];
    let values: &[&[u8]] = &[b"gbk", b"%67bk", b"%E9", b"utf%2D7", b"%zz", b"g%", b"%C3%A9"];
    let plains: &[(&[u8], &[u8])] = &[(b"", b""), (b";charset=utf-8", b""), (b"", b";charset=utf-8")];
    let mut out = Vec::new();
    for ns in names {
        for c in codecs {
            for l in langs {
                for val in values {
                    for (before, after) in plains {
                        let mut v = b"text/html".to_vec();
                        v.extend_from_slice(before);
                        for (i, n) in ns.iter().enumerate() {
                            v.push(b';');
                            v.extend_from_slice(n);
                            v.push(b'=');
                            if i == 0 && n.ends_with(b"*") {
                                v.extend_from_slice(c);
                                v.push(b'\'');
                                v.extend_from_slice(l);
                                v.push(b'\'');
                            }
                            v.extend_from_slice(val);
                        }
                        v.extend_from_slice(after);
                        out.push(v);
                    }
                }
            }
        }
    }
    out
}

pub fn mutate(r: &mut Rng, src: &[u8]) -> Vec<u8> {
    let mut v = src.to_vec();
    for _ in 0..1 + r.below(3) {
        let at = if v.is_empty() { 0 } else { r.below(v.len() + 1) };
        match r.below(3) {
            0 => {
                let ins = r.pick(MUT_BYTES);
                v.splice(at..at, ins.iter().copied());
            }
            1 if at < v.len() => {
                v.remove(at);
            }
            _ if at < v.len() => {
                let ins = r.pick(MUT_BYTES);
                v.splice(at..at + 1, ins.iter().copied());
            }
            _ => v.extend_from_slice(r.pick(MUT_BYTES)),
        }
    }
    v
}
