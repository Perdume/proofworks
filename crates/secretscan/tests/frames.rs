//! A verdict of Invalid does not hide a secret, and a key is the same key in
//! whatever lines it is written.
//!
//! - A secret that begins inside something Invalid (a key block that does not
//!   parse, the shape of a JWT that does not decode, a name that starts like
//!   a token's prefix) is found with the span, kind and verdict it has alone.
//! - An END line closes the nearest BEGIN line before it: a BEGIN line named
//!   in a sentence, or left from a copy that was cut off, does not take the
//!   key after it as its own body.
//! - A key in the added lines of a diff, in quoted mail, behind the time of a
//!   log or a line number is checked as the key it is.
//! - The partial preview of a key block is written, not copied from it.
mod common;
use common::*;
use secretscan::{
    Finding, Kind, Map, MaskOptions, Mode, Options, Verdict, mask, mask_opts, partial, scan,
};

fn found(doc: &str) -> Vec<Finding> {
    scan(doc, &Options::default())
}

fn brief(f: &[Finding]) -> Vec<(std::ops::Range<usize>, Kind, Verdict, &'static str)> {
    f.iter()
        .map(|x| (x.span.clone(), x.kind, x.verdict, x.code))
        .collect()
}

/// Seven texts that are Invalid findings on their own, with `inner` where a
/// secret can stand: the text and where `inner` starts in it.
fn framed(frame: usize, inner: &str, line: &str) -> (String, usize) {
    let (before, after) = match frame {
        // a key block whose body is no base64
        0 => (
            "-----BEGIN RSA PRIVATE KEY-----\n<your key here>\n".to_string(),
            "\n-----END RSA PRIVATE KEY-----\n".to_string(),
        ),
        // a key block of header lines only
        1 => (
            "-----BEGIN OPENSSH PRIVATE KEY-----\nComment: ".to_string(),
            "\n-----END OPENSSH PRIVATE KEY-----\n".to_string(),
        ),
        // base64 lines around it
        2 => (
            format!("-----BEGIN PRIVATE KEY-----\n{line}\n"),
            format!("\n{line}\n-----END PRIVATE KEY-----\n"),
        ),
        // a name that starts like a PyPI token, and its value
        3 => ("pypi-upload-token=".to_string(), "\n".to_string()),
        // a path that does
        4 => (
            "https://mirror.example.com/pypi-simple-index/".to_string(),
            "\n".to_string(),
        ),
        // a placeholder in the form of a Slack token
        5 => ("xoxb-placeholder-".to_string(), "\n".to_string()),
        // the shape of a JWT whose payload is no JSON
        _ => ("eyJhbGciOiJIUzI1NiJ9.".to_string(), ".c2ln\n".to_string()),
    };
    (format!("{before}{inner}{after}"), before.len())
}

const FRAMES: usize = 7;

#[test]
fn a_secret_inside_an_invalid_finding_is_found() {
    let mut r = Rng::new(20_261_210);
    let line = b64(&r.bytes(48), false, true);
    // each frame alone: something the scan calls Invalid, and nothing else
    for frame in 0..FRAMES {
        // after a name that ends in `token`, words as long as these would be its value
        let words = if frame == 3 {
            "none"
        } else {
            "harmless-words-in-its-place"
        };
        let (doc, _) = framed(frame, words, &line);
        let f = found(&doc);
        assert!(
            !f.is_empty() && f.iter().all(|x| x.verdict == Verdict::Invalid),
            "frame {frame} alone: {:?}",
            brief(&f)
        );
    }
    let rsa_keys: Vec<Rsa> = [512, 768, 1024].iter().map(|&b| rsa(&mut r, b)).collect();
    let dsa_keys: Vec<Dsa> = vec![dsa(&mut r)];
    let (mut checked, mut frames_hit) = (0usize, [0usize; FRAMES]);
    let check = |doc: &str, at: usize, sec: &Secret, frame: usize, hit: &mut [usize; FRAMES]| {
        let f = found(doc);
        let span = at..at + sec.text.len();
        assert!(
            f.iter()
                .any(|x| x.span == span && x.kind == sec.kind && x.verdict == sec.verdict),
            "{} in frame {frame}: expected {:?}/{:?} at {span:?}\n got {:?}\n doc: {doc}",
            sec.name,
            sec.kind,
            sec.verdict,
            brief(&f)
        );
        hit[frame] += 1;
    };
    // every token format in every frame it can stand in
    for name in FORMATS {
        let multiline = name == "pgp";
        // formats whose own characters go on into the rest of a JWT shape
        let dotted = matches!(
            name,
            "jwt" | "ghs-jwt" | "sendgrid" | "gitlab" | "slack-webhook"
        );
        for round in 0..40 {
            let frame = round % FRAMES;
            if (multiline && !matches!(frame, 0 | 2)) || (dotted && frame == 6) {
                continue;
            }
            let sec = format_secret(&mut r, name);
            let (doc, at) = framed(frame, &sec.text, &line);
            check(&doc, at, &sec, frame, &mut frames_hit);
            checked += 1;
        }
    }
    // every kind of key inside the two key block frames: an END line that
    // belongs to the key inside closes that key, not the frame
    for i in 0..160 {
        let sec = key_secret(&mut r, i, &rsa_keys, &dsa_keys);
        let frame = if i % 2 == 0 { 0 } else { 2 };
        let (doc, at) = framed(frame, &sec.text, &line);
        check(&doc, at, &sec, frame, &mut frames_hit);
        checked += 1;
    }
    // passwords and assigned secrets inside the key block frames
    for i in 0..600 {
        let (piece, span, kind) = context_secret(&mut r);
        let frame = [0, 2][i % 2];
        let (doc, at) = framed(frame, &piece, &line);
        let f = found(&doc);
        let want = at + span.start..at + span.end;
        assert!(
            f.iter()
                .any(|x| x.span == want && x.kind == kind && x.verdict == Verdict::Unverifiable),
            "{kind:?} in frame {frame}: {:?}\n doc: {doc}",
            brief(&f)
        );
        checked += 1;
    }
    assert!(frames_hit.iter().all(|&n| n >= 100), "{frames_hit:?}");

    // a PyPI token as the value of a name that starts like one
    for _ in 0..200 {
        let token = pypi_token(&mut r);
        for before in [
            "pypi-token=",
            "--pypi-token=",
            "pypi-upload-token=",
            "url/pypi-simple/",
        ] {
            let doc = format!("{before}{token}\n");
            let f = found(&doc);
            assert_eq!(
                brief(&f),
                [(
                    before.len()..before.len() + token.len(),
                    Kind::Pypi,
                    Verdict::Unverifiable,
                    "macaroon"
                )],
                "{doc}"
            );
            let m = mask(&doc, &f, Mode::Full);
            assert_eq!(m.text, format!("{before}[PYPI_TOKEN]\n"));
        }
        checked += 4;
    }
    // more starts in the form of a PyPI token than are checked in full: the
    // next one is hidden, not passed unchecked
    let decoys = "pypi-AgEIcHlwaS5vcmc-".repeat(12);
    let token = pypi_token(&mut r);
    let doc = format!("{decoys}{token}\n");
    let f = found(&doc);
    assert!(
        f.iter()
            .any(|x| x.verdict != Verdict::Invalid && x.span.end == doc.len() - 1),
        "{:?}",
        brief(&f)
    );
    assert!(!mask(&doc, &f, Mode::Partial).text.contains(&token[20..]));

    // what the rule leaves as it was: an example under a name is the same
    // string, and stays Invalid
    let example = loop {
        let t = format!("ghp_{}", r.from(ALNUM, 36));
        if found(&t)[0].code == "crc32-mismatch" {
            break t;
        }
    };
    // a header and a payload without a signature, as documentation cuts them
    let unsigned = concat!(
        "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
        ".",
        "eyJzdWIiOiIxMjM0NTY3ODkwIn0",
        "."
    );
    let block = "-----BEGIN PRIVATE KEY-----\\nMIIEvQIBADANBgkqhkiG9w0BAQEFAASC...\\n-----END PRIVATE KEY-----\\n";
    let kept = [
        format!("export GITHUB_TOKEN={example}"),
        format!("GITHUB_TOKEN: \"{example}\""),
        format!("curl -H \"Authorization: Bearer {example}\" https://api.github.com/user"),
        format!("git clone https://user:{example}@github.com/o/r.git"),
        format!("token = {unsigned}"),
        format!("\"private_key\": \"{block}\","),
        "pypi-token=your-token-here".to_string(),
        "The file starts with -----BEGIN PRIVATE KEY----- and ends with -----END PRIVATE KEY-----."
            .to_string(),
    ];
    for doc in &kept {
        let f = found(doc);
        assert!(
            f.len() == 1 && f[0].verdict == Verdict::Invalid,
            "{doc}: {:?}",
            brief(&f)
        );
        assert_eq!(&mask(doc, &f, Mode::Partial).text, doc);
    }
    println!(
        "frames: {checked} secrets inside {FRAMES} kinds of Invalid finding (key blocks that do not parse, names and paths that start like a PyPI token, a placeholder, a JWT shape) found with the span, kind and verdict they have alone; {} examples under a name stay Invalid",
        kept.len()
    );
}

/// The label of the BEGIN line a key block starts with.
fn label_of(block: &str) -> &str {
    let rest = &block["-----BEGIN ".len()..];
    &rest[..rest.find("-----").unwrap()]
}

#[test]
fn an_end_line_closes_the_nearest_begin_line() {
    let mut r = Rng::new(31);
    let rsa_keys: Vec<Rsa> = [512, 768, 1024, 2048]
        .iter()
        .map(|&b| rsa(&mut r, b))
        .collect();
    let dsa_keys: Vec<Dsa> = vec![dsa(&mut r)];
    let mut n = 0;
    for i in 0..400 {
        let sec = key_secret(&mut r, i, &rsa_keys, &dsa_keys);
        let label = label_of(&sec.text).to_string();
        let begin = format!("-----BEGIN {label}-----");
        let other = if label == "EC PRIVATE KEY" {
            "RSA PRIVATE KEY"
        } else {
            "EC PRIVATE KEY"
        };
        let first_line = sec
            .text
            .replace("\\n", "\n")
            .lines()
            .nth(1)
            .unwrap()
            .to_string();
        // what stands before the key, and what the scan says of it
        let befores: [(String, Option<(Verdict, &str)>); 6] = [
            // a sentence that names the line
            (
                format!("The file starts with {begin} and holds the key.\n\n"),
                Some((Verdict::Invalid, "empty")),
            ),
            // the line alone, twice
            (
                format!("{begin}\n\n{begin}\n...\n"),
                Some((Verdict::Invalid, "empty")),
            ),
            // a copy that was cut off after its first line
            (format!("{begin}\n{first_line}\n[...]\n\n"), None),
            // the BEGIN line of another type of key
            (
                format!("-----BEGIN {other}-----\n(not shown)\n"),
                Some((Verdict::Invalid, "empty")),
            ),
            // the same, glued to the key's own BEGIN line
            (begin.clone(), Some((Verdict::Invalid, "empty"))),
            // a whole example block before it
            (
                format!("{begin}\n...\n-----END {label}-----\n"),
                Some((Verdict::Invalid, "base64")),
            ),
        ];
        for (before, mention) in &befores {
            let doc = format!("{before}{}\n", sec.text);
            let f = found(&doc);
            let span = before.len()..before.len() + sec.text.len();
            let key = f.iter().find(|x| x.span == span);
            assert!(
                key.is_some_and(|x| x.kind == Kind::PrivateKey && x.verdict == sec.verdict),
                "{}: {:?}\n doc: {doc}",
                sec.name,
                brief(&f)
            );
            // nothing of the text before the key is a secret but a first line that was copied
            for x in f.iter().filter(|x| x.span.end <= span.start) {
                match mention {
                    Some((verdict, code)) => {
                        assert_eq!((x.verdict, x.code), (*verdict, *code), "{doc}")
                    }
                    None => {
                        // a single line of a short key can be too little to count
                        assert!(
                            (x.verdict, x.code) == (Verdict::Unverifiable, "truncated")
                                || (x.verdict, x.code) == (Verdict::Invalid, "empty"),
                            "{:?}",
                            brief(&f)
                        );
                    }
                }
            }
            // and the key is gone from the masked text
            let m = mask(&doc, &f, Mode::Partial);
            let body: Vec<&str> = sec
                .text
                .split(['\n'])
                .filter(|l| l.len() >= 40 && !l.contains("-----"))
                .collect();
            for l in &body {
                let occurrences = doc.matches(l).count();
                // the cut-off copy holds the key's first line once more, and that copy is hidden too
                assert!(
                    !m.text.contains(l) || occurrences == 0,
                    "{l} left in {}",
                    m.text
                );
            }
            n += 1;
        }
    }
    println!(
        "pairing: {n} keys after a BEGIN line that is not theirs (named in a sentence, alone, from a cut-off copy, of another type, glued, a whole example block) found and hidden as the keys they are"
    );
}

/// What can stand before every line of a text: the name and the text for line `n`.
fn decorations() -> Vec<(&'static str, Box<dyn Fn(usize) -> String>)> {
    vec![
        ("added lines of a diff", Box::new(|_| "+".to_string())),
        ("removed lines of a diff", Box::new(|_| "-".to_string())),
        ("quoted mail", Box::new(|_| "> ".to_string())),
        ("quoted twice", Box::new(|_| "> > ".to_string())),
        ("a shell comment", Box::new(|_| "# ".to_string())),
        ("a line comment", Box::new(|_| "// ".to_string())),
        ("a block comment", Box::new(|_| " * ".to_string())),
        ("a table cell", Box::new(|_| "| ".to_string())),
        ("an indented block", Box::new(|_| "    ".to_string())),
        ("a log level", Box::new(|_| "12:00:01 INFO ".to_string())),
        (
            "a time that changes",
            Box::new(|n| {
                format!(
                    "2026-12-09T14:30:{:02}.{:07}Z ",
                    n % 60,
                    n * 7919 % 10_000_000
                )
            }),
        ),
        ("line numbers", Box::new(|n| format!("{}: ", n + 1))),
        (
            "line numbers that grow a digit",
            Box::new(|n| format!("{}: ", n + 95)),
        ),
        ("grep -n", Box::new(|n| format!("deploy/id_key:{}:", n + 7))),
        ("cat -n", Box::new(|n| format!("{:>6}\t", n + 1))),
        (
            "git blame",
            Box::new(|n| format!("^3f2c1ab (Dana 2026-12-09 14:30:00 +0900 {:>3}) ", n + 1)),
        ),
        (
            "syslog",
            Box::new(|n| format!("Dec  9 14:30:{:02} host app[{}]: ", n % 60, 4000 + n)),
        ),
    ]
}

fn decorate(text: &str, deco: &dyn Fn(usize) -> String, line_end: &str) -> (String, usize) {
    let mut out = String::new();
    let mut first = 0;
    for (n, line) in text.split('\n').enumerate() {
        let d = deco(n);
        if n == 0 {
            first = d.len();
        } else {
            out.push_str(line_end);
        }
        out.push_str(&d);
        out.push_str(line);
    }
    (out, first)
}

#[test]
fn a_key_in_decorated_lines_is_the_same_key() {
    let mut r = Rng::new(47);
    let rsa_keys: Vec<Rsa> = [512, 768, 1024, 2048]
        .iter()
        .map(|&b| rsa(&mut r, b))
        .collect();
    let dsa_keys: Vec<Dsa> = vec![dsa(&mut r)];
    let decos = decorations();
    let (mut n, mut valid) = (0, 0);
    let mut keys = Vec::new();
    for i in 0..64 {
        let sec = key_secret(&mut r, i, &rsa_keys, &dsa_keys);
        if !sec.text.contains("\\n") {
            keys.push(sec);
        }
    }
    keys.push(format_secret(&mut r, "pgp"));
    assert!(keys.len() > 30);
    for sec in &keys {
        let plain = found(&sec.text);
        assert_eq!(plain.len(), 1);
        for (name, deco) in &decos {
            for line_end in ["\n", "\r\n"] {
                let (doc, first) = decorate(&sec.text, deco.as_ref(), line_end);
                let doc = format!("{doc}{line_end}");
                let f = found(&doc);
                // the key, from its BEGIN line to the end of its END line, as it is alone
                let end = doc.rfind("-----").unwrap() + 5;
                assert_eq!(
                    brief(&f),
                    [(first..end, Kind::PrivateKey, sec.verdict, plain[0].code)],
                    "{} in {name}",
                    sec.name
                );
                // and nothing of it stays
                let m = mask(&doc, &f, Mode::Partial);
                for l in sec
                    .text
                    .lines()
                    .filter(|l| l.len() >= 40 && !l.contains("-----"))
                {
                    assert!(!m.text.contains(l), "{name}: {l} left");
                }
                n += 1;
                valid += (sec.verdict == Verdict::Valid) as usize;
            }
        }
        // text before the BEGIN line alone is no decoration of the key
        let doc = format!("id_key: {}\n", sec.text);
        assert_eq!(
            brief(&found(&doc)),
            [(
                8..8 + sec.text.len(),
                Kind::PrivateKey,
                sec.verdict,
                plain[0].code
            )]
        );
        // a quote marker on some lines and not on others: no key is made of that
        let lines: Vec<&str> = sec.text.lines().collect();
        let torn: String = lines
            .iter()
            .enumerate()
            .map(|(k, l)| {
                if k == lines.len() / 2 {
                    format!("{l}\n")
                } else {
                    format!("> {l}\n")
                }
            })
            .collect();
        let f = found(&torn);
        assert!(
            f.iter().all(|x| x.verdict == Verdict::Invalid),
            "{:?}",
            brief(&f)
        );
        // one character of a decorated key changed: never Valid
        if sec.verdict == Verdict::Valid && sec.name != "pgp" {
            let (doc, _) = decorate(&sec.text, &|_| "+".to_string(), "\n");
            let mut bytes = doc.into_bytes();
            let at = bytes.len() / 2;
            let at = (at..bytes.len())
                .find(|&k| bytes[k].is_ascii_alphanumeric())
                .unwrap();
            bytes[at] = if bytes[at] == b'A' { b'B' } else { b'A' };
            let doc = String::from_utf8(bytes).unwrap();
            assert!(found(&doc).iter().all(|x| x.verdict != Verdict::Valid));
        }
    }
    // a cut-off key in decorated lines is hidden as far as it goes
    let sec = &keys[0];
    let cut: String = sec
        .text
        .lines()
        .take(4)
        .map(|l| format!("> {l}\n"))
        .collect();
    let f = found(&cut);
    assert_eq!(f.len(), 1);
    assert_eq!(
        (f[0].verdict, f[0].code),
        (Verdict::Unverifiable, "truncated")
    );
    let m = mask(&cut, &f, Mode::Partial);
    for l in sec.text.lines().skip(1).take(3) {
        assert!(!m.text.contains(l));
    }
    println!(
        "decorated: {n} keys ({valid} with their arithmetic checked) behind {} kinds of line start (diff, quote, comment, log time, line number, grep, blame, syslog), with LF and CRLF, checked as the keys they are",
        decos.len()
    );
}

/// What a log tool puts before each line, and the program's own words that
/// stand before the BEGIN line on the first one.
fn log_tools() -> Vec<(&'static str, &'static str, Box<dyn Fn(usize) -> String>)> {
    vec![
        (
            "docker compose logs",
            "Loaded key: ",
            Box::new(|_| "web-1  | ".to_string()),
        ),
        (
            "kubectl logs --prefix",
            "key=",
            Box::new(|_| "[pod/app-7d9f8b6c5-x2x7q/app] ".to_string()),
        ),
        (
            "journalctl",
            "Loaded key: ",
            Box::new(|n| format!("Dec 09 12:00:{:02} host app[4000]: ", n % 60)),
        ),
        (
            "a time and a level",
            "dumping key=",
            Box::new(|n| format!("12:00:{:02} INFO ", n % 60)),
        ),
        (
            "container runtime log files",
            "key: ",
            Box::new(|n| format!("2026-12-09T14:30:00.{:09}Z stdout F ", n * 104_729)),
        ),
        (
            "a time on the lines after the first only",
            "",
            Box::new(|n| format!("12:00:{:02} ", n % 60)),
        ),
    ]
}

#[test]
fn a_key_behind_the_name_a_log_tool_gives_each_line() {
    let mut r = Rng::new(59);
    let rsa_keys: Vec<Rsa> = [512, 768, 1024, 2048]
        .iter()
        .map(|&b| rsa(&mut r, b))
        .collect();
    let dsa_keys: Vec<Dsa> = vec![dsa(&mut r)];
    let tools = log_tools();
    let (mut n, mut valid, mut cut) = (0, 0, 0);
    for i in 0..64 {
        let sec = key_secret(&mut r, i, &rsa_keys, &dsa_keys);
        if sec.text.contains("\\n") {
            continue;
        }
        let plain = found(&sec.text);
        let lines: Vec<&str> = sec.text.lines().collect();
        for (name, words, tool) in &tools {
            let bare_first = *name == "a time on the lines after the first only";
            for line_end in ["\n", "\r\n"] {
                // the whole key
                let mut doc = String::new();
                let mut first = 0;
                for (k, l) in lines.iter().enumerate() {
                    if k == 0 {
                        if !bare_first {
                            doc.push_str(&tool(k));
                        }
                        doc.push_str(words);
                        first = doc.len();
                    } else {
                        doc.push_str(&tool(k));
                    }
                    doc.push_str(l);
                    doc.push_str(line_end);
                }
                let f = found(&doc);
                let end = doc.rfind("-----").unwrap() + 5;
                assert_eq!(
                    brief(&f),
                    [(first..end, Kind::PrivateKey, sec.verdict, plain[0].code)],
                    "{} in {name}",
                    sec.name
                );
                let m = mask(&doc, &f, Mode::Partial);
                for l in lines
                    .iter()
                    .filter(|l| l.len() >= 40 && !l.contains("-----"))
                {
                    assert!(!m.text.contains(l), "{name}: {l} left");
                }
                n += 1;
                valid += (sec.verdict == Verdict::Valid) as usize;

                // the same lines, cut off before the END line: hidden as far as they go
                // (after its third line of data, when it has that many before the END line)
                let data = |l: &str| l.len() >= 16 && !l.contains(':') && !l.contains("-----");
                let Some(last) = (1..lines.len() - 1).filter(|&k| data(lines[k])).nth(2) else {
                    continue;
                };
                if bare_first {
                    continue;
                }
                let at = doc.match_indices(line_end).nth(last).unwrap().0;
                let part = &doc[..at + line_end.len()];
                let f = found(part);
                assert_eq!(
                    brief(&f),
                    [(
                        first..at,
                        Kind::PrivateKey,
                        Verdict::Unverifiable,
                        "truncated"
                    )],
                    "{} cut off in {name}",
                    sec.name
                );
                let m = mask(part, &f, Mode::Partial);
                for l in lines[1..=last].iter().filter(|l| data(l)) {
                    assert!(!m.text.contains(l), "{name}: {l} left");
                }
                cut += 1;
            }
        }
        // a line of another program between the lines of the key: no key is made of that
        let mut doc = format!("web-1  | Loaded key: {}\n", lines[0]);
        for (k, l) in lines.iter().enumerate().skip(1) {
            if k == lines.len() / 2 {
                doc.push_str("db-1   | checkpoint complete\n");
            }
            doc.push_str(&format!("web-1  | {l}\n"));
        }
        let f = found(&doc);
        assert!(
            f.iter().all(|x| x.verdict == Verdict::Invalid),
            "{:?}",
            brief(&f)
        );
    }
    assert!(n > 300 && cut > 200, "{n} {cut}");
    println!(
        "collected: {n} keys ({valid} with their arithmetic checked) behind {} kinds of line start a log tool adds (docker compose, kubectl, journalctl, a time and a level, container runtime files), with the program's own words before the BEGIN line, checked as the keys they are; {cut} cut off before the END line hidden as far as they go",
        tools.len()
    );
}

const LABELS: [&str; 7] = [
    "RSA PRIVATE KEY",
    "PRIVATE KEY",
    "EC PRIVATE KEY",
    "DSA PRIVATE KEY",
    "ENCRYPTED PRIVATE KEY",
    "OPENSSH PRIVATE KEY",
    "PGP PRIVATE KEY BLOCK",
];

/// Every preview a key block can get: a label from a fixed list, eight stars,
/// the END line when the block has one, with a line break or a literal `\n`.
fn previews() -> Vec<String> {
    let mut all = Vec::new();
    for label in LABELS {
        for sep in ["\n", "\\n"] {
            all.push(format!("-----BEGIN {label}-----{sep}********"));
            all.push(format!(
                "-----BEGIN {label}-----{sep}********{sep}-----END {label}-----"
            ));
        }
    }
    all
}

#[test]
fn the_preview_of_a_key_copies_nothing_from_it() {
    let mut r = Rng::new(53);
    let allowed = previews();
    let line = |r: &mut Rng| b64(&r.bytes(48), false, true);
    let (l1, l2) = (line(&mut r), line(&mut r));
    let begin = "-----BEGIN RSA PRIVATE KEY-----";
    let end = "-----END RSA PRIVATE KEY-----";
    // layouts that a preview cut out of the block by its line ends would get wrong
    let other = "-----END EC PRIVATE KEY-----";
    let cases = [
        // a header line with the words of another END line, in a block without its end
        (
            format!("{begin}\nComment: see {other} below\n{l1}\n{l2}\n"),
            format!("{begin}\n********"),
        ),
        (
            format!(
                "{begin}\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-128-CBC,{other}\n\n{l1}\n{l2}\n"
            ),
            format!("{begin}\n********"),
        ),
        // CRLF after the BEGIN line, and a later line that ends in dashes and LF
        (
            format!("{begin}\r\nNote: {l1} -----\n{l2}\n{l2}\n"),
            format!("{begin}\n********"),
        ),
        // the same in a block that has its end
        (
            format!("{begin}\r\nNote: {l1} -----\n{l2}\r\n{end}"),
            format!("{begin}\n********\n{end}"),
        ),
        // literal \n
        (
            format!("{begin}\\n{l1}\\n{l2}\\n{end}"),
            format!("{begin}\\n********\\n{end}"),
        ),
        // a label the scan has no check for is named by its family
        (
            format!("-----BEGIN ANY PRIVATE KEY-----\n{l1}\n{l2}\n-----END ANY PRIVATE KEY-----"),
            "-----BEGIN PRIVATE KEY-----\n********\n-----END PRIVATE KEY-----".to_string(),
        ),
    ];
    for (doc, want) in &cases {
        let f = found(doc);
        assert!(
            f.len() == 1 && f[0].kind == Kind::PrivateKey && f[0].span.start == 0,
            "{doc}: {:?}",
            brief(&f)
        );
        assert_eq!(&partial(f[0].kind, &doc[f[0].span.clone()]), want, "{doc}");
        let m = mask_opts(
            doc,
            &f,
            &MaskOptions {
                mode: Mode::Partial,
                mask_invalid: true,
            },
            &Map::default(),
        );
        assert!(!m.text.contains(&l1) && !m.text.contains(&l2), "{}", m.text);
    }
    // random blocks of every layout: BEGIN lines, three kinds of line end,
    // header lines with dashes and END words, base64 lines, END lines that
    // match or not
    let (mut blocks, mut texts) = (0usize, 0usize);
    for _ in 0..60_000 {
        let mut doc = String::new();
        let mut body: Vec<String> = Vec::new();
        for _ in 0..r.range(1, 3) {
            let label = if r.chance(0.15) {
                "ANY PRIVATE KEY"
            } else {
                r.pick(&LABELS)
            };
            let nl = r.pick(&["\n", "\n", "\r\n", "\\n"]);
            if r.chance(0.3) {
                doc.push_str(r.pick(&["+", "> ", "12:00:01 ", "key = \"", "x"]));
            }
            doc.push_str(&format!("-----BEGIN {label}-----{nl}"));
            for _ in 0..r.range(0, 6) {
                let nl = if r.chance(0.8) {
                    nl
                } else {
                    r.pick(&["\n", "\r\n", "\\n"])
                };
                match r.below(9) {
                    0 => doc.push_str(&format!(
                        "Comment: {} -----END {label}-----{nl}",
                        r.from(ALNUM, 12)
                    )),
                    1 => doc.push_str(&format!("Note: {} -----{nl}", line(&mut r))),
                    2 => doc.push_str(&format!("Proc-Type: 4,ENCRYPTED{nl}")),
                    3 => doc.push_str(nl),
                    4 => doc.push_str(&format!(
                        "{}: {}{nl}",
                        r.from(ALNUM, 5),
                        crc_token(&mut r, "ghp_")
                    )),
                    _ => {
                        let l = line(&mut r);
                        doc.push_str(&format!("{l}{nl}"));
                        body.push(l);
                    }
                }
            }
            match r.below(4) {
                0 => {}
                1 => doc.push_str(&format!("-----END {}-----{nl}", r.pick(&LABELS))),
                _ => doc.push_str(&format!("-----END {label}-----{nl}")),
            }
        }
        let f = found(&doc);
        let m = mask_opts(
            &doc,
            &f,
            &MaskOptions {
                mode: Mode::Partial,
                mask_invalid: true,
            },
            &Map::default(),
        );
        assert_eq!(m.spans.len(), f.len());
        for (x, span) in f.iter().zip(&m.spans) {
            if x.kind != Kind::PrivateKey {
                continue;
            }
            let value = &doc[x.span.clone()];
            let shown = partial(x.kind, value);
            assert!(allowed.contains(&shown), "{shown:?} for {value:?}");
            assert_eq!(&m.text[span.clone()], shown);
            blocks += 1;
            // no base64 line of the block is in what stands for it
            for l in body.iter().filter(|l| value.contains(l.as_str())) {
                assert!(!shown.contains(l.as_str()));
            }
        }
        texts += 1;
    }
    assert!(blocks > 40_000, "{blocks}");
    println!(
        "preview: {blocks} key blocks in {texts} texts of mixed line ends, header lines with dashes and END words: every partial preview is one of {} written texts (BEGIN line of a known label, eight stars, END line when the block has one)",
        allowed.len()
    );
}
