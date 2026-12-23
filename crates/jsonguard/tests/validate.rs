//! `validate`: the strict parser's judgement at any depth, without the call
//! stack. Where `parse` answers, `validate` gives the same answer; where
//! `parse` stops at its depth limit, `validate` answers as a recursive
//! parser without that limit does (`unlimited` below, a second
//! implementation of RFC 8259 kept here as the oracle).

use jsonguard::{nesting, parse, validate, Error, ErrorKind, MAX_DEPTH};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        &items[self.below(items.len())]
    }
}

// ---- the oracle --------------------------------------------------------------

/// RFC 8259 by recursive descent with no limit on depth, written apart from
/// the crate's parser: the same grammar, and an error where the crate's
/// parser reports it (the first byte that cannot continue the document).
struct Unlimited<'a> {
    d: &'a [u8],
    i: usize,
}

fn unlimited(doc: &[u8]) -> Result<(), Error> {
    let mut p = Unlimited { d: doc, i: 0 };
    p.ws();
    p.value()?;
    p.ws();
    if p.i < doc.len() {
        return p.fail(ErrorKind::TrailingData);
    }
    Ok(())
}

impl Unlimited<'_> {
    fn fail(&self, kind: ErrorKind) -> Result<(), Error> {
        Err(Error { kind, pos: self.i })
    }
    fn ws(&mut self) {
        while matches!(self.d.get(self.i), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn at(&self) -> Result<u8, Error> {
        self.d.get(self.i).copied().ok_or(Error { kind: ErrorKind::UnexpectedEnd, pos: self.i })
    }
    fn value(&mut self) -> Result<(), Error> {
        self.ws();
        match self.at()? {
            b'[' => {
                self.i += 1;
                self.ws();
                if self.at()? == b']' {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.value()?;
                    self.ws();
                    match self.at()? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            return Ok(());
                        }
                        _ => return self.fail(ErrorKind::UnexpectedChar),
                    }
                }
            }
            b'{' => {
                self.i += 1;
                self.ws();
                if self.at()? == b'}' {
                    self.i += 1;
                    return Ok(());
                }
                loop {
                    self.ws();
                    if self.at()? != b'"' {
                        return self.fail(ErrorKind::UnexpectedChar);
                    }
                    self.string()?;
                    self.ws();
                    if self.at()? != b':' {
                        return self.fail(ErrorKind::UnexpectedChar);
                    }
                    self.i += 1;
                    self.value()?;
                    self.ws();
                    match self.at()? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            return Ok(());
                        }
                        _ => return self.fail(ErrorKind::UnexpectedChar),
                    }
                }
            }
            b'"' => self.string(),
            b't' | b'f' | b'n' => {
                let word: &[u8] = match self.d[self.i] {
                    b't' => b"true",
                    b'f' => b"false",
                    _ => b"null",
                };
                if !self.d[self.i..].starts_with(word) {
                    return self.fail(ErrorKind::InvalidLiteral);
                }
                self.i += word.len();
                Ok(())
            }
            b'-' | b'0'..=b'9' => self.number(),
            _ => self.fail(ErrorKind::UnexpectedChar),
        }
    }
    fn digits(&mut self) -> usize {
        let start = self.i;
        while self.d.get(self.i).is_some_and(u8::is_ascii_digit) {
            self.i += 1;
        }
        self.i - start
    }
    fn number(&mut self) -> Result<(), Error> {
        if self.d[self.i] == b'-' {
            self.i += 1;
        }
        match self.at()? {
            b'0' => self.i += 1,
            b'1'..=b'9' => {
                self.digits();
            }
            _ => return self.fail(ErrorKind::InvalidNumber),
        }
        if self.d.get(self.i) == Some(&b'.') {
            self.i += 1;
            if self.digits() == 0 {
                return self.fail(ErrorKind::InvalidNumber);
            }
        }
        if matches!(self.d.get(self.i), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.d.get(self.i), Some(b'+' | b'-')) {
                self.i += 1;
            }
            if self.digits() == 0 {
                return self.fail(ErrorKind::InvalidNumber);
            }
        }
        Ok(())
    }
    fn string(&mut self) -> Result<(), Error> {
        self.i += 1;
        loop {
            match self.at()? {
                b'"' => {
                    self.i += 1;
                    return Ok(());
                }
                b'\\' => {
                    self.i += 1;
                    match self.at()? {
                        b'"' | b'\\' | b'/' | b'b' | b'f' | b'n' | b'r' | b't' => self.i += 1,
                        b'u' => {
                            self.i += 1;
                            if self.i + 4 > self.d.len() {
                                return self.fail(ErrorKind::InvalidEscape);
                            }
                            for _ in 0..4 {
                                if !self.d[self.i].is_ascii_hexdigit() {
                                    return self.fail(ErrorKind::InvalidEscape);
                                }
                                self.i += 1;
                            }
                        }
                        _ => return self.fail(ErrorKind::InvalidEscape),
                    }
                }
                0x00..=0x1f => return self.fail(ErrorKind::ControlChar),
                0x20..=0x7f => self.i += 1,
                _ => {
                    // One scalar value in UTF-8, shortest form, no surrogate.
                    let rest = &self.d[self.i..];
                    let len = match rest[0] {
                        0xc2..=0xdf => 2,
                        0xe0..=0xef => 3,
                        0xf0..=0xf4 => 4,
                        _ => 0,
                    };
                    let scalar = (len > 0 && rest.len() >= len).then(|| core::str::from_utf8(&rest[..len]).ok()).flatten();
                    if scalar.is_none() {
                        return self.fail(ErrorKind::InvalidUtf8);
                    }
                    self.i += len;
                }
            }
        }
    }
}

// ---- documents ---------------------------------------------------------------

/// A JSON value of every sort, nested up to `depth` more levels, with
/// whitespace of every sort between tokens.
fn value(rng: &mut Rng, depth: usize, out: &mut Vec<u8>) {
    let ws = |rng: &mut Rng, out: &mut Vec<u8>| {
        if rng.below(3) == 0 {
            out.extend_from_slice(rng.pick(&[&b" "[..], b"\t", b"\n", b"\r\n", b"  "]));
        }
    };
    ws(rng, out);
    let choice = if depth == 0 { 2 + rng.below(4) } else { rng.below(6) };
    match choice {
        0 => {
            out.push(b'[');
            for i in 0..rng.below(4) {
                if i > 0 {
                    out.push(b',');
                }
                value(rng, depth - 1, out);
            }
            ws(rng, out);
            out.push(b']');
        }
        1 => {
            out.push(b'{');
            for i in 0..rng.below(4) {
                if i > 0 {
                    out.push(b',');
                }
                ws(rng, out);
                string(rng, out);
                ws(rng, out);
                out.push(b':');
                value(rng, depth - 1, out);
            }
            ws(rng, out);
            out.push(b'}');
        }
        2 | 3 => string(rng, out),
        4 => out.extend_from_slice(rng.pick(&[&b"true"[..], b"false", b"null"])),
        _ => out.extend_from_slice(rng.pick(&[&b"0"[..], b"-0", b"12", b"-1.5", b"3e8", b"2E-7", b"0.25e+2", b"9007199254740993", b"1e999"])),
    }
    ws(rng, out);
}

fn string(rng: &mut Rng, out: &mut Vec<u8>) {
    out.push(b'"');
    for _ in 0..rng.below(5) {
        out.extend_from_slice(rng.pick(&[&b"a"[..], b"\\n", b"\\\"", b"\\u00e9", b"\\ud83d\\ude00", b"\\ud800", "é".as_bytes(), "한".as_bytes(), "😀".as_bytes(), b" "]));
    }
    out.push(b'"');
}

/// A document `levels` deep: a chain of arrays and objects in turn or at
/// random, a value at the bottom, and values beside the chain on the way.
fn deep(rng: &mut Rng, levels: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut closers = Vec::new();
    for _ in 0..levels {
        if rng.below(2) == 0 {
            out.push(b'[');
            if rng.below(4) == 0 {
                value(rng, 2, &mut out);
                out.push(b',');
            }
            closers.push(b']');
        } else {
            out.extend_from_slice(b"{\"k\" : ");
            closers.push(b'}');
        }
    }
    value(rng, 2, &mut out);
    while let Some(close) = closers.pop() {
        if close == b']' && rng.below(4) == 0 {
            out.push(b',');
            value(rng, 1, &mut out);
        }
        out.push(close);
    }
    out
}

/// One to three edits that break a document, or not, anywhere in it: a byte
/// taken out, put in or replaced, or the end cut off.
fn mutate(rng: &mut Rng, doc: &mut Vec<u8>) {
    const BYTES: &[u8] = b"{}[]\":,0123456789.eE+-tfnul \\/\x00\x1f\x7f\x80\xc3\xa9\xed\xa0\xf0\xff";
    for _ in 0..1 + rng.below(3) {
        if doc.is_empty() {
            doc.push(*rng.pick(BYTES));
            continue;
        }
        let at = rng.below(doc.len());
        match rng.below(4) {
            0 => {
                doc.remove(at);
            }
            1 => doc.insert(at, *rng.pick(BYTES)),
            2 => doc[at] = *rng.pick(BYTES),
            _ => doc.truncate(at),
        }
    }
}

fn shown(doc: &[u8]) -> String {
    let head: String = String::from_utf8_lossy(&doc[..doc.len().min(60)]).into_owned();
    format!("{} bytes: {head:?}...", doc.len())
}

// ---- tests -------------------------------------------------------------------

/// Run on a thread with room for the oracle's recursion (documents here
/// nest at most a few hundred levels).
fn with_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new().stack_size(64 << 20).spawn(f).unwrap().join().unwrap();
}

#[test]
fn agrees_with_parse_and_reads_past_its_limit() {
    with_stack(|| {
        let mut rng = Rng(0x5EED_0F7A_11DA_7E01);
        let (mut same, mut past_the_limit, mut kinds) = (0usize, 0usize, Vec::new());
        for round in 0..150_000 {
            let mut doc = match round % 3 {
                0 => {
                    let mut out = Vec::new();
                    value(&mut rng, 6, &mut out);
                    out
                }
                1 => {
                    let levels = rng.below(3 * MAX_DEPTH);
                    deep(&mut rng, levels)
                }
                _ => {
                    let levels = MAX_DEPTH - 2 + rng.below(5);
                    deep(&mut rng, levels)
                }
            };
            if rng.below(3) != 0 {
                mutate(&mut rng, &mut doc);
            }
            let (strict, checked, oracle) = (parse(&doc).map(|_| ()), validate(&doc), unlimited(&doc));
            assert_eq!(checked, oracle, "validate and the oracle on {}", shown(&doc));
            match strict {
                Err(Error { kind: ErrorKind::DepthLimit, .. }) => {
                    assert!(nesting(&doc) > MAX_DEPTH, "{}", shown(&doc));
                    past_the_limit += 1;
                }
                strict => {
                    assert_eq!(checked, strict, "validate and parse on {}", shown(&doc));
                    same += 1;
                }
            }
            if let Err(error) = checked {
                if !kinds.contains(&error.kind) {
                    kinds.push(error.kind);
                }
            }
        }
        // Every way a document can be wrong came up, and depth never does.
        for kind in [
            ErrorKind::UnexpectedChar,
            ErrorKind::UnexpectedEnd,
            ErrorKind::InvalidNumber,
            ErrorKind::InvalidEscape,
            ErrorKind::ControlChar,
            ErrorKind::InvalidUtf8,
            ErrorKind::TrailingData,
            ErrorKind::InvalidLiteral,
        ] {
            assert!(kinds.contains(&kind), "no document ended in {kind:?}");
        }
        assert!(!kinds.contains(&ErrorKind::DepthLimit));
        assert!(same > 50_000 && past_the_limit > 20_000, "{same} {past_the_limit}");
        println!("strict parser: validate equals parse on {same} documents and a parser without a depth limit on {past_the_limit} that parse stops at {MAX_DEPTH} levels");
    });
}

#[test]
fn random_bytes_never_panic_and_agree_with_the_oracle() {
    with_stack(|| {
        let mut rng = Rng(0xB17E_5EED_0BAD_F00D);
        const ALPHABET: &[u8] = b"{}[]\":,0123456789.eE+-tfnuaNIi \\/\x00\xff";
        for _ in 0..200_000 {
            let len = rng.below(64);
            let doc: Vec<u8> = (0..len).map(|_| if rng.below(2) == 0 { *rng.pick(ALPHABET) } else { rng.next() as u8 }).collect();
            assert_eq!(validate(&doc), unlimited(&doc), "{}", shown(&doc));
            if !matches!(parse(&doc), Err(Error { kind: ErrorKind::DepthLimit, .. })) {
                assert_eq!(validate(&doc), parse(&doc).map(|_| ()), "{}", shown(&doc));
            }
        }
        println!("strict parser: 200000 random inputs, validate never panics and equals the oracle");
    });
}

/// A million levels on a 256 KiB stack: the open arrays and objects are a
/// list, not calls.
#[test]
fn any_depth_on_a_small_stack() {
    const DEEP: usize = 1_000_000;
    let nested = |open: &str, inside: &str, close: &str| [open.repeat(DEEP), inside.to_string(), close.repeat(DEEP)].concat().into_bytes();
    let at = |kind: ErrorKind, pos: usize| Err(Error { kind, pos });
    // (the document, what validate says)
    let cases: Vec<(Vec<u8>, Result<(), Error>)> = vec![
        (nested("[", "", "]"), Ok(())),
        (nested("{\"a\":", "1", "}"), Ok(())),
        (nested(" [ ", "\"x\"", " ] "), Ok(())),
        (nested("[{\"k\":", "null", "}]"), Ok(())),
        (nested("[1,", "[]", "]"), Ok(())),
        // never closed: the end comes where a value or a bracket should
        (nested("[", "", ""), at(ErrorKind::UnexpectedEnd, DEEP)),
        (nested("{\"a\":", "1", ""), at(ErrorKind::UnexpectedEnd, 5 * DEEP + 1)),
        // what is wrong is found where it is, a million levels down
        (nested("[", "01", "]"), at(ErrorKind::UnexpectedChar, DEEP + 1)),
        (nested("[", "tru", "]"), at(ErrorKind::InvalidLiteral, DEEP)),
        (nested("[", "1,", "]"), at(ErrorKind::UnexpectedChar, DEEP + 2)),
        (nested("{\"a\":", "{\"b\" 1}", "}"), at(ErrorKind::UnexpectedChar, 5 * DEEP + 5)),
        // one bracket too many at the end, after a document that is whole
        ([nested("[", "", "]"), b"]".to_vec()].concat(), at(ErrorKind::TrailingData, 2 * DEEP)),
    ];
    let count = cases.len();
    for (doc, _) in &cases {
        assert!(parse(doc).is_err(), "parse stops at {MAX_DEPTH} levels");
    }
    std::thread::Builder::new()
        .stack_size(256 * 1024)
        .spawn(move || {
            for (doc, want) in cases {
                assert_eq!(validate(&doc), want, "{}", shown(&doc));
            }
        })
        .unwrap()
        .join()
        .expect("an answer, not a stack overflow");
    println!("strict parser: {count} documents nested {DEEP} deep validated on a 256 KiB stack");
}

/// At the limit and one past it: `parse` reads the first and refuses the
/// second at the bracket that opens one more; `validate` reads both.
#[test]
fn the_limit_is_parse_s_alone() {
    for (open, close) in [("[", "]"), ("{\"a\":", "}"), (" [ ", " ] ")] {
        for levels in [MAX_DEPTH, MAX_DEPTH + 1, 10 * MAX_DEPTH] {
            let doc = [open.repeat(levels), "1".to_string(), close.repeat(levels)].concat();
            assert_eq!(validate(doc.as_bytes()), Ok(()), "{levels} of {open:?}");
            assert_eq!(parse(doc.as_bytes()).is_ok(), levels <= MAX_DEPTH, "{levels} of {open:?}");
        }
    }
}
