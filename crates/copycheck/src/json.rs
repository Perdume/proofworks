//! The JSON line of `copycheck --json`, which is also what the page's engine returns.
//!
//! ```text
//! {"input":["1반.zip","안내문.hwp"],"ok":false,
//!  "findings":[{"rule":"copycheck/same-file","severity":"high","message":"…","files":["가.zip/독후감.hwp","나.zip/독후감.hwp"]},
//!              {"rule":"copycheck/shared-passage","severity":"medium","message":"…","a":0,"b":3,"shared_chars":120}, …],
//!  "options":{"k":12,"w":8,"guarantee":19,"min_shared":2,"common":10,"fold_case":true,"fold_width":true,"unicode":"15.1.0"},
//!  "docs":[{"name":"김민수/독후감.hwp","format":"hwp","encoding":null,"chars":2191,"own_chars":2150,"fingerprints":332,
//!           "pictures":1,"unread":null,"warnings":[]}, …],
//!  "skipped":[{"name":"박지아/독후감.jpg","reason":"image","message":"…"}],
//!  "handouts":[{"name":"안내문.hwp","format":"hwp","chars":96,"unread":null}],"handouts_skipped":[],"ignored":2,
//!  "same_files":[["가.zip/독후감.hwp","나.zip/독후감.hwp"]],
//!  "common":[{"chars":43,"files":[0,1,2,4,5,7,8,9,11,12],"at":[0,101],"at16":[0,55],"line":1}],
//!  "pairs":[{"a":0,"b":3,"shared_fingerprints":14,"shared_chars":120,"shared_a":120,"shared_b":120,
//!            "len_a":2150,"len_b":2210,"score_a":0.0558,"score_b":0.0543,"via":null,"also_in":0,
//!            "identical":false,"same_file":false,"longest":120,
//!            "spans":[{"chars":120,"a":[310,668],"b":[5012,5370],"a16":[120,248],"b16":[1801,1929],
//!                      "a_line":4,"b_line":12,"a_norm":[100,220],"b_norm":[1650,1770]}]}, …]}
//! ```
//!
//! `same_files` are the files that are the same byte for byte, compared or not. `common` are
//! the passages that at least `options.common` files share, said once and left out of the pairs;
//! `at`, `at16` and `line` say where the first of the files has the passage.
//! `unread` says in words what of a file could not be read, so was not compared (scanned pages,
//! a photo of the essay, a damaged part); `pictures` counts the pictures in it, whose letters
//! are never read.
//! Offsets are UTF-8 bytes (`a`, `b`) and UTF-16 code units (`a16`, `b16`, for JavaScript
//! strings) into the text that was compared; lines count from 1. With `texts`, a last field
//! `"texts"` holds those texts (the page shows the passages in them).

use crate::{Check, Common, Options, Skipped, common, excerpt};
use simdoc::json::{Offsets, escape};
use std::fmt::Write;

/// `s` as a JSON string literal.
pub fn string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    escape(&mut out, s);
    out
}

fn optional(s: &Option<String>) -> String {
    s.as_deref().map_or(String::from("null"), string)
}

fn pct(x: f64) -> String {
    format!("{:.1}%", x * 100.0)
}

/// What a pair shares, in one sentence.
pub fn pair_message(c: &Check, p: &simdoc::Pair) -> String {
    let (a, b) = (&c.docs[p.a].name, &c.docs[p.b].name);
    let mut m = format!(
        "{a} ↔ {b}: 같은 구간 {}곳, 같은 글자 {}자({a}의 {}, {b}의 {}), 지문 {}개",
        p.spans.len(),
        p.shared_chars,
        pct(p.score_a()),
        pct(p.score_b()),
        p.shared_fingerprints
    );
    if c.same_file(p) {
        m.push_str(". 파일이 통째로 똑같아요");
    } else if c.identical(p) {
        m.push_str(if c.whole(p) {
            ". 글 전체가 같아요"
        } else {
            ". 읽은 글자는 모두 같아요(그림 속 글자는 비교하지 않았어요)"
        });
    } else if let Some(v) = p.via {
        let _ = write!(
            m,
            ". 같은 부분이 모두 {}에도 있고 그 글과 각각 더 많이 겹쳐요(다른 글을 거친 베끼기일 수 있어요)",
            c.docs[v].name
        );
    }
    m
}

/// `10개 파일에 함께 있는 글, 120자: “…”`.
pub fn common_message(c: &Check, p: &Common) -> String {
    let all = if p.files.len() == c.docs.len() { "모든 파일" } else { "파일" };
    format!("{all} {}개에 함께 있는 글, {}자: “{}”", p.files.len(), p.chars, excerpt(c.common_text(p), 60))
}

fn skipped_message(s: &Skipped) -> String {
    format!("{}: {}", s.name, s.error.message_ko())
}

/// One finding per group of files that are the same byte for byte (`copycheck/same-file`), per
/// passage that many files share (`copycheck/common-passage`), per pair
/// (`copycheck/shared-passage`, or `copycheck/shared-via-other` when the shared text came
/// through a third document), per file not read (`copycheck/unreadable`) or read in part
/// (`copycheck/partly-read`), and per excluded file not read (`copycheck/handout-unreadable`:
/// its text was not left out).
pub fn findings(c: &Check) -> Vec<String> {
    let mut out = Vec::new();
    for g in &c.same_files {
        out.push(finding(
            "copycheck/same-file",
            "high",
            &format!("파일이 통째로 똑같아요: {}", g.join(", ")),
            &format!("\"files\":{}", names(g)),
        ));
    }
    for p in &c.common {
        let files: Vec<String> = p.files.iter().map(|&i| c.docs[i].name.clone()).collect();
        out.push(finding(
            "copycheck/common-passage",
            "medium",
            &common_message(c, p),
            &format!("\"files\":{},\"chars\":{}", names(&files), p.chars),
        ));
    }
    for p in &c.pairs {
        let (rule, sev) = if p.via.is_some() && !c.identical(p) {
            ("copycheck/shared-via-other", "low")
        } else {
            ("copycheck/shared-passage", "medium")
        };
        out.push(finding(
            rule,
            sev,
            &pair_message(c, p),
            &format!("\"a\":{},\"b\":{},\"shared_chars\":{}", p.a, p.b, p.shared_chars),
        ));
    }
    for s in &c.skipped {
        out.push(finding(
            "copycheck/unreadable",
            "low",
            &skipped_message(s),
            &format!("\"file\":{},\"reason\":{}", string(&s.name), string(s.error.id())),
        ));
    }
    let files = c.docs.iter().map(|d| (&d.name, &d.unread)).chain(c.handouts.iter().map(|h| (&h.name, &h.unread)));
    for (name, unread) in files {
        if let Some(u) = unread {
            out.push(finding(
                "copycheck/partly-read",
                "low",
                &format!("{name}: {u}"),
                &format!("\"file\":{}", string(name)),
            ));
        }
    }
    for s in &c.handouts_skipped {
        out.push(finding(
            "copycheck/handout-unreadable",
            "medium",
            &format!("{} 이 안내문의 글은 빼지 못했어요.", skipped_message(s)),
            &format!("\"file\":{},\"reason\":{}", string(&s.name), string(s.error.id())),
        ));
    }
    out
}

fn names(list: &[String]) -> String {
    format!("[{}]", list.iter().map(|n| string(n)).collect::<Vec<_>>().join(","))
}

fn finding(rule: &str, severity: &str, message: &str, extra: &str) -> String {
    format!("{{\"rule\":{},\"severity\":{},\"message\":{},{extra}}}", string(rule), string(severity), string(message))
}

fn skipped_list(out: &mut String, list: &[Skipped]) {
    out.push('[');
    for (i, s) in list.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        let _ = write!(
            out,
            "{{\"name\":{},\"reason\":{},\"message\":{}}}",
            string(&s.name),
            string(s.error.id()),
            string(&s.error.message_ko())
        );
    }
    out.push(']');
}

/// The report object (everything after `input`, `ok` and `findings`).
pub fn report(c: &Check, texts: bool) -> String {
    let o = c.corpus.options();
    let mut s = String::new();
    let _ = write!(
        s,
        "{{\"options\":{{\"k\":{},\"w\":{},\"guarantee\":{},\"min_shared\":{},\"common\":{},\"fold_case\":{},\"fold_width\":{},\"unicode\":\"{}\"}},\"docs\":[",
        o.k,
        o.w,
        o.guarantee(),
        c.options.min_shared.max(1),
        common::limit(c.docs.len(), &c.options).map_or(String::from("null"), |n| n.to_string()),
        o.fold_case,
        o.fold_width,
        simdoc::UNICODE_VERSION
    );
    for (i, d) in c.docs.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"name\":{},\"format\":\"{}\",\"encoding\":{},\"chars\":{},\"own_chars\":{},\"fingerprints\":{},\"pictures\":{},\"unread\":{},\"warnings\":[",
            string(&d.name),
            d.format.id(),
            d.encoding.map_or(String::from("null"), string),
            c.corpus.normalized_len(i),
            c.corpus.own_len(i),
            c.corpus.fingerprints(i).len(),
            d.pictures,
            optional(&d.unread)
        );
        for (k, w) in d.warnings.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            s.push_str(&string(w));
        }
        s.push_str("]}");
    }
    s.push_str("],\"skipped\":");
    skipped_list(&mut s, &c.skipped);
    s.push_str(",\"handouts\":[");
    for (i, h) in c.handouts.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"name\":{},\"format\":\"{}\",\"chars\":{},\"unread\":{}}}",
            string(&h.name),
            h.format.id(),
            h.chars,
            optional(&h.unread)
        );
    }
    s.push_str("],\"handouts_skipped\":");
    skipped_list(&mut s, &c.handouts_skipped);
    let same: Vec<String> = c.same_files.iter().map(|g| names(g)).collect();
    let _ = write!(s, ",\"ignored\":{},\"same_files\":[{}],\"common\":[", c.ignored, same.join(","));
    let offs: Vec<Offsets> = (0..c.corpus.len()).map(|i| Offsets::new(c.corpus.text(i))).collect();
    for (n, p) in c.common.iter().enumerate() {
        if n > 0 {
            s.push(',');
        }
        let at = &offs[p.files[0]];
        let ((from, line), (to, _)) = (at.at(p.at.start), at.at(p.at.end));
        let files: Vec<String> = p.files.iter().map(usize::to_string).collect();
        let _ = write!(
            s,
            "{{\"chars\":{},\"files\":[{}],\"at\":[{},{}],\"at16\":[{from},{to}],\"line\":{line}}}",
            p.chars,
            files.join(","),
            p.at.start,
            p.at.end
        );
    }
    s.push_str("],\"pairs\":[");
    for (n, p) in c.pairs.iter().enumerate() {
        if n > 0 {
            s.push(',');
        }
        let _ = write!(
            s,
            "{{\"a\":{},\"b\":{},\"shared_fingerprints\":{},\"shared_chars\":{},\"shared_a\":{},\"shared_b\":{},\"len_a\":{},\"len_b\":{},\"score_a\":{:.4},\"score_b\":{:.4},\"via\":{},\"also_in\":{},\"identical\":{},\"same_file\":{},\"longest\":{},\"spans\":[",
            p.a,
            p.b,
            p.shared_fingerprints,
            p.shared_chars,
            p.shared_a,
            p.shared_b,
            p.len_a,
            p.len_b,
            p.score_a(),
            p.score_b(),
            p.via.map_or(String::from("null"), |v| v.to_string()),
            p.also_in,
            c.identical(p),
            c.same_file(p),
            c.longest(p)
        );
        for (m, sp) in p.spans.iter().enumerate() {
            if m > 0 {
                s.push(',');
            }
            let (oa, ob) = (&offs[p.a], &offs[p.b]);
            let ((a16s, a_line), (a16e, _)) = (oa.at(sp.a.start), oa.at(sp.a.end));
            let ((b16s, b_line), (b16e, _)) = (ob.at(sp.b.start), ob.at(sp.b.end));
            let _ = write!(
                s,
                "{{\"chars\":{},\"a\":[{},{}],\"b\":[{},{}],\"a16\":[{},{}],\"b16\":[{},{}],\"a_line\":{},\"b_line\":{},\"a_norm\":[{},{}],\"b_norm\":[{},{}]}}",
                sp.len(),
                sp.a.start,
                sp.a.end,
                sp.b.start,
                sp.b.end,
                a16s,
                a16e,
                b16s,
                b16e,
                a_line,
                b_line,
                sp.a_norm.start,
                sp.a_norm.end,
                sp.b_norm.start,
                sp.b_norm.end
            );
        }
        s.push_str("]}");
    }
    s.push(']');
    if texts {
        s.push_str(",\"texts\":[");
        for i in 0..c.corpus.len() {
            if i > 0 {
                s.push(',');
            }
            s.push_str(&string(c.corpus.text(i)));
        }
        s.push(']');
    }
    s.push('}');
    s
}

/// The whole line: `input` (the names given), `ok`, `findings`, then [`report`].
pub fn line(c: &Check, inputs: &[String], texts: bool) -> String {
    let mut s = String::new();
    let _ = write!(s, "{{\"input\":{},\"ok\":{},\"findings\":[{}],", names(inputs), c.ok(), findings(c).join(","));
    s.push_str(&report(c, texts)[1..]);
    s
}

/// A number field of a flat JSON object (the page's options), if present and valid.
fn number_field(o: &str, key: &str) -> Option<usize> {
    let at = o.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = o[at..].trim_start().strip_prefix(':')?.trim_start();
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

fn bool_field(o: &str, key: &str) -> Option<bool> {
    let at = o.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = o[at..].trim_start().strip_prefix(':')?.trim_start();
    if rest.starts_with("true") {
        Some(true)
    } else if rest.starts_with("false") {
        Some(false)
    } else {
        None
    }
}

/// The page's options: `{"min_shared": 2, "common": 0, "k": 12, "w": 8, "keep_case": false,
/// "keep_width": false, "texts": true}`; missing or out-of-range fields keep the defaults.
/// Returns the options and whether the texts are wanted.
pub fn parse_options(o: &str) -> (Options, bool) {
    let mut opts = Options::default();
    let ok = |n: usize| (1..=10_000).contains(&n);
    if let Some(n) = number_field(o, "min_shared").filter(|&n| ok(n)) {
        opts.min_shared = n;
    }
    opts.common = number_field(o, "common").filter(|&n| n == 0 || ok(n));
    if let Some(n) = number_field(o, "k").filter(|&n| ok(n)) {
        opts.compare.k = n;
    }
    if let Some(n) = number_field(o, "w").filter(|&n| ok(n)) {
        opts.compare.w = n;
    }
    if let Some(b) = bool_field(o, "keep_case") {
        opts.compare.fold_case = !b;
    }
    if let Some(b) = bool_field(o, "keep_width") {
        opts.compare.fold_width = !b;
    }
    (opts, bool_field(o, "texts").unwrap_or(false))
}
