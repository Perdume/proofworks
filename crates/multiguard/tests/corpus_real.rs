//! Real producers: what multiguard says about forms sent by Chromium (form
//! submission and fetch), curl 8.5, requests, httpx, urllib3, Go's
//! multipart.Writer, Node's fetch, the `form-data` package and Ruby's
//! Net::HTTP (research/multiguard/producers, corpus/real/producers.tsv).
//!
//! The same five logical forms go through every producer (forms.json), plus an
//! unfilled file input from the browser. No producer's framing is rejected;
//! what is rejected is content the parsers read differently, and the rule says
//! which.
mod common;

use multiguard::{Policy, Rule, Target, Targets, diagnose, verify_with};

/// (producer:form, expected first rule under STRICT or "accept").
fn expected(id: &str) -> &'static str {
    let (prod, form) = id.split_once(':').unwrap();
    match form {
        "simple" | "binary" => "accept",
        "unicode" => "F06",   // a Korean filename: busboy decodes it as Latin-1
        "multi" => "N03",     // tags[]: PHP and Rack turn it into an array (and N07: repeated names)
        "emptyfile" => "F01", // an unfilled <input type=file>
        "tricky" => match prod {
            "go" | "ruby" => "D06", // backslash-escaped quote in the filename
            _ => "F07",             // WHATWG %22 (form-data since 4.0.6; 4.0.4 sent the quote bare: D02)
        },
        f => panic!("unknown form {f}"),
    }
}

#[test]
fn real_producers() {
    let real = common::real();
    assert_eq!(real.len(), 52);
    let mut accepted_all = 0;
    for (id, ct, body) in &real {
        let d = diagnose(ct, body);
        let form = d.form.as_ref().map_err(|r| r.rule);
        let got = match verify_with(ct, body, &Policy::STRICT) {
            Ok(_) => "accept",
            Err(r) => r.rule.code(),
        };
        assert_eq!(got, expected(id), "{id}: {:?} findings {:?}", form.as_ref().err(), d.findings);
        if got == "accept" {
            accepted_all += 1;
            let f = form.unwrap();
            assert!(!f.parts.is_empty());
        }
    }
    eprintln!("real corpus: 52 requests from 10 producers, {accepted_all} accepted for every target");
}

/// Without the parsers that cause them, the semantic rejections go away.
#[test]
fn real_producers_with_fewer_targets() {
    // A Go gateway in front of a Starlette (FastAPI) application.
    let go_starlette = Policy::targets(Targets::of(Target::GoReader).with(Target::Starlette));
    for (id, ct, body) in common::real() {
        let r = verify_with(&ct, &body, &go_starlette);
        match id.split(':').nth(1).unwrap() {
            "tricky" if id.starts_with("go:") || id.starts_with("ruby:") => assert!(r.is_err(), "{id}"),
            _ => assert!(r.is_ok(), "{id}: {r:?}"),
        }
    }
    // Korean filenames are fine unless busboy is a target.
    let not_busboy = Targets(Targets::ALL.0 & !Targets::of(Target::Busboy).0);
    for (id, ct, body) in common::real() {
        if id.ends_with(":unicode") {
            assert!(verify_with(&ct, &body, &Policy::targets(not_busboy)).is_ok(), "{id}");
            assert_eq!(verify_with(&ct, &body, &Policy::targets(Targets::of(Target::Busboy))).unwrap_err().rule, Rule::F06NonAscii);
        }
    }
}
