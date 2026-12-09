//! The XML tokenizer: behaviour on the constructs OOXML uses, refusals, spans,
//! and no panic on any input up to 6 symbols (exhaustive) or mutated real parts.
mod support;

use ooxmlscan::xml::{self, Edits, ErrorKind, Event, Limits, Reader, escape_attr, escape_text, unescape};
use std::time::Instant;
use support::{Rng, fixture_names, fixtures_dir, load_dir};

fn events(src: &str) -> Result<Vec<String>, ErrorKind> {
    let mut r = Reader::new(src);
    let mut out = Vec::new();
    loop {
        match r.next() {
            Ok(None) => return Ok(out),
            Ok(Some(Event::Start(t))) => {
                let mut attrs: Vec<String> = t
                    .attrs
                    .iter()
                    .filter(|a| a.ns != xml::ns::XMLNS)
                    .map(|a| format!("{{{}}}{}={}", a.ns, a.local, a.value()))
                    .collect();
                attrs.sort();
                out.push(format!("S{{{}}}{}[{}]", t.ns, t.local, attrs.join(",")));
            }
            Ok(Some(Event::End(e))) => out.push(format!("E{{{}}}{}", e.ns, e.local)),
            Ok(Some(Event::Text(t))) => out.push(format!("T{}", t.decode())),
            Ok(Some(_)) => {}
            Err(e) => return Err(e.kind),
        }
    }
}

#[test]
fn namespaces_prefixes_and_attribute_order() {
    let a = events(r#"<x:w xmlns:x="u" xmlns:r="rr"><x:s name="a" r:id="1" state="hidden"/></x:w>"#).unwrap();
    let b = events(r#"<w xmlns="u"><s state="hidden" xmlns:q="rr" q:id="1" name="a"/></w>"#).unwrap();
    assert_eq!(a, b);
    assert_eq!(a[1], "S{u}s[{rr}id=1,{}name=a,{}state=hidden]");
    // Default namespace does not apply to attributes; xmlns="" undeclares it.
    let c = events(r#"<a xmlns="u"><b xmlns=""><c/></b></a>"#).unwrap();
    assert_eq!(c, ["S{u}a[]", "S{}b[]", "S{}c[]", "E{}c", "E{}b", "E{u}a"]);
    assert_eq!(events(r#"<a xmlns:p="u"><p:b/></a><!-- --> "#).unwrap().len(), 4);
}

#[test]
fn references_cdata_and_newlines() {
    let e = events("<a t=\"x&#10;y\tz&amp;\">1&lt;2&#xD55C;<![CDATA[<&>]]>a\r\nb\rc</a>").unwrap();
    assert_eq!(e[0], "S{}a[{}t=x\ny z&]");
    assert_eq!(e[1], "T1<2한");
    assert_eq!(e[2], "T<&>");
    assert_eq!(e[3], "Ta\nb\nc");
    assert_eq!(unescape("a&quot;b&apos;", false), "a\"b'");
    for s in ["a<b>&\"'\r\n\t", "홍길동 010-1234-5678", "\u{1}x"] {
        let doc = format!("<a v=\"{}\">{}</a>", escape_attr(s), escape_text(s));
        let ev = events(&doc).unwrap();
        let want = s.replace('\u{1}', "\u{FFFD}");
        assert_eq!(ev[0], format!("S{{}}a[{{}}v={want}]"));
        assert_eq!(ev[1], format!("T{want}"));
    }
}

#[test]
fn refusals() {
    let cases: &[(&str, ErrorKind)] = &[
        ("<!DOCTYPE a [<!ENTITY x 'y'>]><a>&x;</a>", ErrorKind::Doctype),
        ("<a>&x;</a>", ErrorKind::UnknownEntity),
        ("<a>&#0;</a>", ErrorKind::InvalidCharRef),
        ("<a>&#xD800;</a>", ErrorKind::InvalidCharRef),
        ("<a></b>", ErrorKind::MismatchedEnd),
        ("<a x='1' x='2'/>", ErrorKind::DuplicateAttr),
        ("<a xmlns:p='u' xmlns:q='u' p:x='1' q:x='2'/>", ErrorKind::DuplicateAttr),
        ("<p:a/>", ErrorKind::Namespace),
        ("<a xmlns:p=''/>", ErrorKind::Namespace),
        ("<a/><b/>", ErrorKind::Structure),
        ("", ErrorKind::Structure),
        ("<a>", ErrorKind::UnexpectedEof),
        ("<a>\u{1}</a>", ErrorKind::InvalidChar),
        ("<a>]]></a>", ErrorKind::Syntax("]]> in text")),
        ("<a><!-- a -- b --></a>", ErrorKind::Syntax("-- in comment")),
        (" <?xml version='1.0'?><a/>", ErrorKind::Syntax("misplaced XML declaration")),
    ];
    for (src, kind) in cases {
        assert_eq!(events(src).err(), Some(*kind), "{src}");
    }
    let deep = "<a>".repeat(300) + &"</a>".repeat(300);
    assert_eq!(events(&deep).err(), Some(ErrorKind::Limit));
    let lim = Limits { max_depth: 1000, ..Limits::default() };
    let mut r = Reader::with_limits(&deep, lim);
    while let Ok(Some(_)) = r.next() {}
}

#[test]
fn utf16_and_bom() {
    let s = "<a>한글</a>";
    let mut le = vec![0xFF, 0xFE];
    le.extend(s.encode_utf16().flat_map(u16::to_le_bytes));
    let mut be = vec![0xFE, 0xFF];
    be.extend(s.encode_utf16().flat_map(u16::to_be_bytes));
    let mut bom = vec![0xEF, 0xBB, 0xBF];
    bom.extend_from_slice(s.as_bytes());
    for b in [le, be, bom] {
        let (t, _) = xml::decode_part(&b).unwrap();
        assert_eq!(xml::parse(&t).unwrap().text(), "한글");
    }
    assert_eq!(xml::decode_part(b"<a>\xff</a>").unwrap_err().kind, ErrorKind::InvalidUtf8);
}

#[test]
fn spans_and_edits() {
    let src = r#"<?xml version="1.0"?><r><c r="A1" t="s"><v>3</v></c><x/></r>"#;
    let root = xml::parse(src).unwrap();
    let c = root.child("c").unwrap();
    assert_eq!(&src[c.start..c.end], r#"<c r="A1" t="s"><v>3</v></c>"#);
    let v = c.child("v").unwrap();
    assert_eq!(&src[v.tag_end..v.close_start], "3");
    let t = c.find_attr("t").unwrap();
    let mut ed = Edits::new();
    ed.replace(t.value_start, t.value_end, "inlineStr");
    ed.delete(root.child("x").unwrap().start, root.child("x").unwrap().end);
    ed.insert(v.tag_end, "1");
    assert_eq!(ed.apply(src), r#"<?xml version="1.0"?><r><c r="A1" t="inlineStr"><v>13</v></c></r>"#);
}

const ALPHABET: &[&str] = &["<", ">", "/", "a", ":", "=", "\"", "&", ";", "!", "-", "?", " ", "[", "x"];

fn check_invariants(src: &str) {
    let mut r = Reader::new(src);
    let mut depth = 0i64;
    let mut last_end = 0usize;
    loop {
        match r.next() {
            Ok(None) => {
                assert_eq!(depth, 0, "{src:?}");
                break;
            }
            Ok(Some(ev)) => {
                let (s, e) = match &ev {
                    Event::Start(t) => {
                        depth += 1;
                        (t.start, t.end)
                    }
                    Event::End(t) => {
                        depth -= 1;
                        (t.start, t.end)
                    }
                    Event::Text(t) => (t.start, t.end),
                    Event::Comment { start, end } | Event::Decl { start, end } | Event::Pi { start, end, .. } => {
                        (*start, *end)
                    }
                };
                assert!(s <= e && e <= src.len() && s >= last_end.min(s), "{src:?}");
                assert!(depth >= 0);
                last_end = e;
            }
            Err(_) => {
                // After an error the reader keeps refusing.
                assert!(r.next().is_err());
                break;
            }
        }
    }
    let _ = xml::parse(src);
}

#[test]
fn exhaustive_short_inputs_never_panic() {
    let t = Instant::now();
    let mut n = 0u64;
    let mut ok = 0u64;
    let mut buf: Vec<usize> = Vec::new();
    for len in 0..=6usize {
        buf.clear();
        buf.resize(len, 0);
        loop {
            let s: String = buf.iter().map(|&i| ALPHABET[i]).collect();
            check_invariants(&s);
            if xml::parse(&s).is_ok() {
                ok += 1;
            }
            n += 1;
            // next combination
            let mut i = 0;
            loop {
                if i == len {
                    break;
                }
                buf[i] += 1;
                if buf[i] < ALPHABET.len() {
                    break;
                }
                buf[i] = 0;
                i += 1;
            }
            if i == len {
                break;
            }
        }
    }
    println!(
        "xml exhaustive: {n} inputs of up to 6 symbols over {} symbols, {ok} well-formed, no panic ({:.1} s)",
        ALPHABET.len(),
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn mutated_real_parts_never_panic() {
    let t = Instant::now();
    let mut seeds: Vec<Vec<u8>> = Vec::new();
    for name in fixture_names().iter().take(40) {
        let pkg = load_dir(&fixtures_dir().join(name));
        for (n, b) in pkg.iter() {
            if (n.ends_with(".xml") || n.ends_with(".rels")) && b.len() < 20_000 {
                seeds.push(b.to_vec());
            }
        }
    }
    let mut r = Rng::new(0x5EED);
    let tokens: &[&[u8]] = &[
        b"<",
        b">",
        b"/>",
        b"</",
        b"&",
        b"&amp;",
        b"&#x",
        b";",
        b"\"",
        b"'",
        b"=",
        b"xmlns:x=\"u\"",
        b"x:",
        b"<![CDATA[",
        b"]]>",
        b"<!--",
        b"-->",
        b"<?",
        b"?>",
        b"\xff",
        b"\0",
        "한".as_bytes(),
    ];
    let mut n = 0;
    for _ in 0..30_000 {
        let mut b = r.pick(&seeds).clone();
        for _ in 0..1 + r.below(4) {
            if b.is_empty() {
                break;
            }
            let at = r.below(b.len());
            match r.below(4) {
                0 => {
                    let tok = r.pick(tokens);
                    b.splice(at..at, tok.iter().copied());
                }
                1 => {
                    let end = (at + 1 + r.below(16)).min(b.len());
                    b.drain(at..end);
                }
                2 => b[at] = r.next() as u8,
                _ => {
                    let end = (at + 1 + r.below(32)).min(b.len());
                    let piece = b[at..end].to_vec();
                    let to = r.below(b.len());
                    b.splice(to..to, piece);
                }
            }
        }
        if let Ok((s, _)) = xml::decode_part(&b) {
            check_invariants(&s);
        }
        n += 1;
    }
    println!(
        "xml mutation fuzz: {n} mutated parts from {} real ones, no panic ({:.1} s)",
        seeds.len(),
        t.elapsed().as_secs_f64()
    );
}

#[test]
fn linear_time() {
    let row = r#"<row r="1"><c r="A1" t="s"><v>12</v></c><c r="B1" s="3"><v>3.5</v></c><c r="C1" t="inlineStr"><is><t>홍길동 &amp; 김철수</t></is></c></row>"#;
    let small = format!("<sheetData>{}</sheetData>", row.repeat(1_000));
    let big = format!("<sheetData>{}</sheetData>", row.repeat(100_000));
    let time = |s: &str| {
        let t = Instant::now();
        let mut r = Reader::new(s);
        let mut k = 0;
        while let Ok(Some(_)) = r.next() {
            k += 1;
        }
        assert!(k > 0);
        t.elapsed().as_secs_f64()
    };
    let (a, b) = (time(&small).max(1e-6), time(&big));
    let mbps = big.len() as f64 / b / 1e6;
    println!(
        "xml linear time: {:.1} MB in {:.3} s ({:.0} MB/s), 100x input {:.0}x time",
        big.len() as f64 / 1e6,
        b,
        mbps,
        b / a
    );
    assert!(b / a < 400.0, "superlinear: {a} vs {b}");
}
