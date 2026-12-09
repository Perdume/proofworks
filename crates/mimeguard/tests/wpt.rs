//! WHATWG conformance against the unmodified web-platform-tests data:
//! `mimesniff/mime-types/resources/{mime-types,generated-mime-types}.json`
//! and `fetch/content-type/resources/content-types.json`.

mod common;
use common::*;
use mimeguard::{fetch, groups};

#[test]
fn wpt_parse_string_and_bytes() {
    let cases = wpt_parse_cases();
    let (mut ok, mut bytes_ok, mut bytes_n, mut failures) = (0, 0, 0, 0);
    for (input, output, _) in &cases {
        let got = mimeguard::parse(input).map(|m| m.to_string());
        assert_eq!(&got, output, "parse({input:?})");
        ok += 1;
        if output.is_none() {
            failures += 1;
        }
        // "Parse a MIME type from bytes" on the isomorphic encoding.
        if let Some(b) = latin1(input) {
            bytes_n += 1;
            let got = mimeguard::parse_bytes(&b).map(|m| m.to_string());
            assert_eq!(&got, output, "parse_bytes({input:?})");
            let ser = mimeguard::parse_bytes(&b).map(|m| m.to_bytes());
            assert_eq!(ser, output.as_deref().map(|o| latin1(o).unwrap()), "to_bytes({input:?})");
            bytes_ok += 1;
        }
    }
    println!("WPT mime-types: {ok}/{} serializations match (string), {bytes_ok}/{bytes_n} (bytes); {failures} expected failures", cases.len());
    assert_eq!(cases.len(), 958);
}

#[test]
fn wpt_serialization_is_a_fixpoint() {
    for (input, _, _) in wpt_parse_cases() {
        if let Some(m) = mimeguard::parse(&input) {
            let s = m.to_string();
            let again = mimeguard::parse(&s).expect("serialization parses");
            assert_eq!(again, m, "{input:?}");
            assert_eq!(again.to_string(), s);
        }
    }
}

#[test]
fn wpt_encoding_and_minimized() {
    let (mut enc_n, mut min_n) = (0, 0);
    for e in load("mime-types.json").as_arr() {
        let Some(input) = e.get("input").and_then(Json::as_str) else { continue };
        let m = mimeguard::parse(input);
        if let Some(expect) = e.get("encoding") {
            let got = fetch::legacy_extract_encoding(m.as_ref()).map(|e| e.name());
            assert_eq!(got, expect.as_str(), "encoding of {input:?}");
            enc_n += 1;
        }
        if let Some(expect) = e.get("minimizedMIMEType").and_then(Json::as_str) {
            // The suite treats text/html as the one supported essence.
            let got = m.as_ref().map(|m| groups::minimize(m, |m| m.is("text/html"))).unwrap_or_default();
            assert_eq!(got, expect, "minimized {input:?}");
            min_n += 1;
        }
    }
    println!("WPT mime-types: {enc_n} encodings, {min_n} minimized MIME types match");
}

#[test]
fn wpt_fetch_extract() {
    let cases = load("content-types.json");
    let mut n = 0;
    for e in cases.as_arr() {
        let values: Vec<Vec<u8>> = e.get("contentType").unwrap().as_arr().iter().map(|v| latin1(v.as_str().unwrap()).unwrap()).collect();
        let refs: Vec<&[u8]> = values.iter().map(|v| v.as_slice()).collect();
        let m = fetch::extract_mime_type(&refs);
        let expect = e.get("mimeType").and_then(Json::as_str);
        assert_eq!(m.as_ref().map(|m| m.to_string()).as_deref(), expect, "{values:?}");
        let enc = fetch::legacy_extract_encoding(m.as_ref()).map(|e| e.name());
        assert_eq!(enc, e.get("encoding").and_then(Json::as_str), "encoding {values:?}");
        let doc = e.get("documentContentType").and_then(Json::as_str);
        assert_eq!(m.as_ref().map(|m| m.essence()).as_deref(), doc, "document type {values:?}");
        n += 1;
    }
    println!("WPT fetch content-types: {n}/{n} header lists extract as specified");
}

#[test]
fn encoding_table_matches_the_standard() {
    let spec = load("encodings.json");
    let mut labels = 0;
    let mut names = Vec::new();
    for g in spec.as_arr() {
        for enc in g.get("encodings").unwrap().as_arr() {
            let name = enc.get("name").and_then(Json::as_str).unwrap();
            names.push(name.to_string());
            for l in enc.get("labels").unwrap().as_arr() {
                let l = l.as_str().unwrap();
                labels += 1;
                assert_eq!(mimeguard::encoding::from_label(l).map(|e| e.name()), Some(name), "label {l}");
                assert_eq!(mimeguard::encoding::from_label(&format!(" \t{}\n\x0c", l.to_ascii_uppercase())).map(|e| e.name()), Some(name));
            }
        }
    }
    let ours: Vec<String> = mimeguard::Encoding::ALL.iter().map(|e| e.name().to_string()).collect();
    assert_eq!(ours, names, "encoding list (regenerate with research/mimeguard/gen_encoding_table.py)");
    assert_eq!(labels, 228);
    let total: usize = mimeguard::Encoding::ALL.iter().map(|e| e.labels().count()).sum();
    assert_eq!(total, labels, "label table size");
    for bad in ["", " ", "utf-9", "gbk\u{0}", "\u{b}utf-8", "utf-8\u{a0}", "unicode-1-1-utf-8x"] {
        assert_eq!(mimeguard::encoding::from_label(bad), None, "{bad:?}");
    }
    println!("Encoding Standard: {labels} labels of {} encodings resolve", names.len());
}
