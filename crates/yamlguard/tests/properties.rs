//! Properties checked on every suite input, every recorded differential
//! mutant, and seeded random mutants of them (deterministic;
//! `YAMLGUARD_MUTANTS` sets the count, default 300000).
//!
//! For every input d:
//!   P1  nothing panics, and the parser stops after its first error.
//!   P2  accepted streams are well formed: STREAM-START, then documents of
//!       DOC-START, exactly one node, DOC-END, then STREAM-END; collections
//!       balance and a mapping holds key/value pairs.
//!   P3  every mark (event spans and errors) lies on a character boundary
//!       inside the input, with the line and column that index has; spans
//!       start before they end and event starts never go backwards.
//!   P4  load(d) succeeds exactly when the events do, unless an alias names
//!       an unknown anchor; one Document per DOC-START and one Node per node
//!       event.
//!   P5  the nesting limit is exact: with max_depth = the deepest nesting the
//!       stream still parses, with one less it fails with ErrorKind::Limit.
//!   P6  JSON conversion never panics and its output is JSON; the indented
//!       and compact forms hold the same value.
//!   P7  the same text in UTF-16 and UTF-32 (with a byte order mark) gives
//!       the same events or the same rejection; random byte damage never
//!       panics.

mod common;

use common::{J, cases, parse_json_stream, suite_dir};
use yamlguard::{Error, ErrorKind, Event, EventKind, Limits, Mark, Parser, load, parse_events_bytes, to_json, to_test_events};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

fn corpus() -> Vec<String> {
    let mut out = Vec::new();
    for c in cases() {
        out.push(std::fs::read_to_string(suite_dir().join(&c).join("in.yaml")).unwrap());
    }
    let diff = std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/differential.tsv")).unwrap();
    for l in diff.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit())) {
        if let [J::Str(s)] = &parse_json_stream(l.split('\t').nth(1).unwrap())[..] {
            out.push(s.clone());
        }
    }
    out
}

/// Pieces that matter to the YAML grammar, inserted by the mutator.
const TOKENS: &[&str] = &[
    " ",
    "  ",
    "\n",
    "\t",
    "- ",
    "-",
    ": ",
    ":",
    "? ",
    "?",
    "[",
    "]",
    "{",
    "}",
    ", ",
    ",",
    "#",
    " #c",
    "&a ",
    "*a",
    "&b ",
    "*b",
    "!",
    "!!str ",
    "!t ",
    "!<tag:x> ",
    "|",
    "|-",
    "|+2",
    ">",
    ">-",
    "'",
    "''",
    "\"",
    "\\",
    "\\n",
    "\\x41",
    "...",
    "---",
    "--- ",
    "\n---\n",
    "\n...\n",
    "%YAML 1.2\n",
    "%TAG !t! tag:x,1:\n",
    "\r\n",
    "\r",
    "\u{FEFF}",
    "\u{85}",
    "\u{2028}",
    "é",
    "a",
    "key",
    "0x1F",
    ".inf",
    "~",
    "null",
];

fn mutate(r: &mut Rng, base: &[Vec<char>]) -> String {
    let mut d = base[r.below(base.len())].clone();
    for _ in 0..1 + r.below(4) {
        let at = r.below(d.len() + 1);
        match r.below(8) {
            0 | 1 => {
                let t = TOKENS[r.below(TOKENS.len())];
                d.splice(at..at, t.chars());
            }
            2 => {
                let n = (1 + r.below(8)).min(d.len() - at.min(d.len()));
                d.drain(at..at + n);
            }
            3 => {
                if at < d.len() {
                    let t: Vec<char> = TOKENS[r.below(TOKENS.len())].chars().collect();
                    d.splice(at..at + 1, t);
                }
            }
            4 | 5 => {
                // shift one line's indentation
                let start = d[..at].iter().rposition(|&c| c == '\n').map_or(0, |p| p + 1);
                if r.below(2) == 0 {
                    d.splice(start..start, std::iter::repeat_n(' ', 1 + r.below(3)));
                } else if d.get(start) == Some(&' ') {
                    d.remove(start);
                }
            }
            6 => {
                // duplicate a line
                let start = d[..at].iter().rposition(|&c| c == '\n').map_or(0, |p| p + 1);
                let end = d[at..].iter().position(|&c| c == '\n').map_or(d.len(), |p| at + p + 1);
                let line: Vec<char> = d[start..end].to_vec();
                d.splice(start..start, line);
            }
            _ => {
                // splice in a piece of another input
                let o = &base[r.below(base.len())];
                let s = r.below(o.len() + 1);
                let n = r.below(40).min(o.len() - s);
                d.splice(at..at, o[s..s + n].iter().copied());
            }
        }
    }
    d.truncate(4000);
    d.into_iter().collect()
}

#[derive(Default)]
struct Stats {
    inputs: usize,
    accepted: usize,
    json: usize,
    depth_checked: usize,
    encodings: usize,
    damaged: usize,
}

/// The mark a character index should have: lines end at LF, CRLF, CR (YAML
/// 1.2 has only these breaks); a byte order mark at the start of a line takes
/// no column.
fn expected_mark(text: &str, index: usize) -> Mark {
    let (mut line, mut column) = (0, 0);
    let mut it = text[..index].chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\r' if it.peek() == Some(&'\n') => {}
            '\n' | '\r' => {
                line += 1;
                column = 0;
            }
            '\u{FEFF}' if column == 0 => {}
            _ => column += 1,
        }
    }
    Mark { index, line, column }
}

fn check_mark(d: &str, m: Mark, what: &str) -> Result<(), String> {
    if m.index > d.len() || !d.is_char_boundary(m.index) {
        return Err(format!("P3: {what} index {} not a character boundary of {} bytes", m.index, d.len()));
    }
    let e = expected_mark(d, m.index);
    if (e.line, e.column) != (m.line, m.column) {
        return Err(format!("P3: {what} at byte {} says {}:{}, the text says {}:{}", m.index, m.line, m.column, e.line, e.column));
    }
    Ok(())
}

/// P2: the event grammar. Returns the deepest collection nesting.
fn well_formed(ev: &[Event]) -> Result<usize, String> {
    use EventKind::*;
    let bad = |i: usize, m: &str| Err(format!("P2: event {i} ({:?}): {m}", ev.get(i).map(|e| &e.kind)));
    if !matches!(ev.first().map(|e| &e.kind), Some(StreamStart)) || !matches!(ev.last().map(|e| &e.kind), Some(StreamEnd)) {
        return bad(0, "stream not framed by STREAM-START/STREAM-END");
    }
    // stack of open collections: (is_mapping, children so far)
    let mut stack: Vec<(bool, usize)> = Vec::new();
    let (mut in_doc, mut doc_nodes, mut deepest) = (false, 0usize, 0usize);
    for (i, e) in ev.iter().enumerate().take(ev.len() - 1).skip(1) {
        let node = matches!(e.kind, Scalar { .. } | Alias { .. } | SequenceStart { .. } | MappingStart { .. });
        if node {
            if !in_doc {
                return bad(i, "node outside a document");
            }
            match stack.last_mut() {
                Some(top) => top.1 += 1,
                None => doc_nodes += 1,
            }
            if stack.is_empty() && doc_nodes > 1 {
                return bad(i, "second root node");
            }
        }
        match &e.kind {
            StreamStart | StreamEnd => return bad(i, "stream event inside the stream"),
            DocumentStart { .. } => {
                if in_doc {
                    return bad(i, "document inside a document");
                }
                (in_doc, doc_nodes) = (true, 0);
            }
            DocumentEnd { .. } => {
                if !in_doc || !stack.is_empty() || doc_nodes != 1 {
                    return bad(i, "document end without exactly one closed root");
                }
                in_doc = false;
            }
            SequenceStart { .. } | MappingStart { .. } => {
                stack.push((matches!(e.kind, MappingStart { .. }), 0));
                deepest = deepest.max(stack.len());
            }
            SequenceEnd | MappingEnd => match stack.pop() {
                Some((m, n)) if m == matches!(e.kind, MappingEnd) && (!m || n % 2 == 0) => {}
                _ => return bad(i, "unbalanced collection end"),
            },
            Scalar { .. } | Alias { .. } => {}
        }
    }
    if in_doc {
        return bad(ev.len() - 1, "stream ends inside a document");
    }
    Ok(deepest)
}

fn node_events(ev: &[Event]) -> usize {
    ev.iter()
        .filter(|e| matches!(e.kind, EventKind::Scalar { .. } | EventKind::Alias { .. } | EventKind::SequenceStart { .. } | EventKind::MappingStart { .. }))
        .count()
}

fn events_with(d: &str, limits: &Limits) -> Result<Vec<Event>, Error> {
    Parser::with_limits(d, limits)?.collect()
}

/// `d` in UTF-16 and UTF-32, both byte orders, each behind a byte order
/// mark (which takes the place of a byte order mark `d` starts with).
fn encodings(d: &str) -> [Vec<u8>; 4] {
    let d = d.strip_prefix('\u{FEFF}').unwrap_or(d);
    let mut s16le = vec![0xFF, 0xFE];
    let mut s16be = vec![0xFE, 0xFF];
    for u in d.encode_utf16() {
        s16le.extend(u.to_le_bytes());
        s16be.extend(u.to_be_bytes());
    }
    let mut s32le = vec![0xFF, 0xFE, 0, 0];
    let mut s32be = vec![0, 0, 0xFE, 0xFF];
    for c in d.chars() {
        s32le.extend((c as u32).to_le_bytes());
        s32be.extend((c as u32).to_be_bytes());
    }
    [s16le, s16be, s32le, s32be]
}

fn check(d: &str, r: &mut Rng, st: &mut Stats) -> Result<(), String> {
    st.inputs += 1;
    // P1: the iterator is fused after an error
    let mut p = match Parser::new(d) {
        Ok(p) => p,
        Err(e) => return check_mark(d, e.mark, "error").map(|_| ()),
    };
    let mut events = Vec::new();
    let mut err = None;
    for ev in p.by_ref() {
        match ev {
            Ok(e) => events.push(e),
            Err(e) => {
                err = Some(e);
                break;
            }
        }
    }
    if err.is_some() && p.next().is_some() {
        return Err("P1: the parser went on after an error".into());
    }
    if let Some(e) = &err {
        check_mark(d, e.mark, "error")?;
    }
    let mut last = 0;
    for e in &events {
        check_mark(d, e.start, "event start")?;
        check_mark(d, e.end, "event end")?;
        if e.start.index > e.end.index || e.start.index < last {
            return Err(format!("P3: span {}..{} after {last} ({:?})", e.start.index, e.end.index, e.kind));
        }
        last = e.start.index;
    }

    // P4
    let loaded = load(d);
    if let Some(e) = err {
        if loaded.is_ok() {
            return Err(format!("P4: events fail ({e}) but load succeeds"));
        }
        return Ok(());
    }
    st.accepted += 1;
    let deepest = well_formed(&events)?;
    let docs = match loaded {
        Ok(docs) => docs,
        Err(e) if e.kind == ErrorKind::UnknownAnchor => return Ok(()),
        Err(e) => return Err(format!("P4: events succeed but load fails: {e}")),
    };
    let starts = events.iter().filter(|e| matches!(e.kind, EventKind::DocumentStart { .. })).count();
    let nodes: usize = docs.iter().map(|x| x.nodes.len()).sum();
    if docs.len() != starts || nodes != node_events(&events) {
        return Err(format!("P4: {} documents / {nodes} nodes for {starts} DOC-START / {} node events", docs.len(), node_events(&events)));
    }

    // P5 (on a sample: two more parses)
    if deepest > 0 && r.below(4) == 0 {
        st.depth_checked += 1;
        let at = Limits { max_depth: deepest, ..Limits::default() };
        if let Err(e) = events_with(d, &at) {
            return Err(format!("P5: fails with max_depth = its depth {deepest}: {e}"));
        }
        match events_with(d, &Limits { max_depth: deepest - 1, ..Limits::default() }) {
            Err(e) if e.kind == ErrorKind::Limit => {}
            other => return Err(format!("P5: max_depth {} gives {:?}, expected a limit error", deepest - 1, other.map(|v| v.len()))),
        }
    }

    // P6
    if let Ok(compact) = to_json(d, 0, &Limits::default()) {
        st.json += 1;
        let pretty = to_json(d, 2, &Limits::default()).map_err(|e| format!("P6: pretty conversion fails: {e}"))?;
        for (c, p) in compact.iter().zip(&pretty) {
            let (jc, jp) = (parse_json_stream(c), parse_json_stream(p));
            if jc.len() != 1 || jc != jp {
                return Err(format!("P6: compact {c:?} and indented {p:?} differ or are not one JSON value"));
            }
        }
    }

    // P7 (on a sample)
    if r.below(8) == 0 {
        st.encodings += 1;
        let want = to_test_events(&events);
        for b in encodings(d) {
            match parse_events_bytes(&b) {
                Ok(ev) if to_test_events(&ev) == want => {}
                other => return Err(format!("P7: re-encoded input gives {:?}", other.map(|e| to_test_events(&e)))),
            }
        }
        let mut b = d.as_bytes().to_vec();
        if !b.is_empty() {
            for _ in 0..1 + r.below(3) {
                let i = r.below(b.len());
                b[i] = r.next() as u8;
            }
            st.damaged += 1;
            let _ = parse_events_bytes(&b);
        }
    }
    Ok(())
}

#[test]
fn properties_hold_on_corpus_and_mutants() {
    let n: usize = std::env::var("YAMLGUARD_MUTANTS").ok().and_then(|v| v.parse().ok()).unwrap_or(300_000);
    let base = corpus();
    let chars: Vec<Vec<char>> = base.iter().map(|s| s.chars().collect()).collect();
    let mut r = Rng(0x9E37_79B9_7F4A_7C15);
    let mut st = Stats::default();
    let mut bad = Vec::new();
    for d in &base {
        if let Err(m) = check(d, &mut r, &mut st) {
            bad.push(format!("{m}: {d:?}"));
        }
    }
    for _ in 0..n {
        let d = mutate(&mut r, &chars);
        if let Err(m) = check(&d, &mut r, &mut st) {
            bad.push(format!("{m}: {d:?}"));
        }
    }
    println!(
        "properties: {} inputs ({} corpus + {n} mutants), {} accepted, {} converted to JSON, {} depth limits, {} re-encoded, {} damaged; {} violations",
        st.inputs,
        base.len(),
        st.accepted,
        st.json,
        st.depth_checked,
        st.encodings,
        st.damaged,
        bad.len()
    );
    for b in bad.iter().take(20) {
        eprintln!("{b}");
    }
    assert!(bad.is_empty());
}
