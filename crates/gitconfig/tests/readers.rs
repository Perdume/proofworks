//! Other libraries' readings, as measured by
//! `research/gitconfig/thirdparty/readers` (libgit2, gix-config, dulwich,
//! GitPython, go-git on every file of the differential corpus): every file
//! one of them reads differently from git must get a `lint` finding.

mod common;

use std::collections::HashSet;

use gitconfig::lint::{Hazard, lint};

const RECORD: &str = include_str!("data/readers-divergent.txt");

/// The corpus as the research harness numbers it: every case's file, in
/// family order, without NUL bytes, first occurrence only.
fn corpus() -> Vec<Vec<u8>> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for fam in common::reader_families() {
        for i in 0..fam.len {
            let Some(doc) = (fam.make)(i, 0).doc else {
                continue;
            };
            if doc.contains(&0) || !seen.insert(doc.clone()) {
                continue;
            }
            out.push(doc);
        }
    }
    out
}

fn base64(s: &str) -> Vec<u8> {
    let val = |c: u8| match c {
        b'A'..=b'Z' => c - b'A',
        b'a'..=b'z' => c - b'a' + 26,
        b'0'..=b'9' => c - b'0' + 52,
        b'+' => 62,
        b'/' => 63,
        _ => panic!("bad base64 byte {c}"),
    };
    let s: Vec<u8> = s.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let mut out = Vec::new();
    for q in s.chunks(4) {
        let pad = q.iter().filter(|&&c| c == b'=').count();
        let mut n = 0u32;
        for &c in q {
            n = n << 6 | if c == b'=' { 0 } else { u32::from(val(c)) };
        }
        let b = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&b[..3 - pad]);
    }
    out
}

#[test]
fn recorded_reader_divergences_are_linted() {
    let mut lines = RECORD.lines().filter(|l| !l.starts_with('#'));
    let corpus_line: Vec<&str> = lines.next().unwrap().split(' ').collect();
    let union: usize = lines
        .next()
        .unwrap()
        .strip_prefix("union ")
        .unwrap()
        .parse()
        .unwrap();
    let bits = base64(&lines.collect::<Vec<_>>().join(""));

    let docs = corpus();
    let mut digest: u64 = common::FNV0;
    for d in &docs {
        for &c in (d.len() as u32).to_le_bytes().iter().chain(d.iter()) {
            digest = (digest ^ u64::from(c)).wrapping_mul(0x100_0000_01b3);
        }
    }
    assert_eq!(
        (corpus_line[1].parse::<usize>().unwrap(), corpus_line[2]),
        (docs.len(), format!("{digest:016x}").as_str()),
        "the corpus changed: re-run research/gitconfig/thirdparty/readers/run.sh"
    );
    assert_eq!(bits.len(), docs.len().div_ceil(8));

    let mut flagged = 0;
    let mut rejected = 0;
    let mut silent = Vec::new();
    for (n, doc) in docs.iter().enumerate() {
        if bits[n / 8] >> (n % 8) & 1 == 0 {
            continue;
        }
        match lint(doc) {
            Err(_) => rejected += 1,
            Ok(f) if !f.is_empty() => flagged += 1,
            Ok(_) => silent.push(n),
        }
    }
    assert_eq!(flagged + rejected + silent.len(), union);
    assert!(
        silent.is_empty(),
        "{} files another library reads differently pass lint silently, e.g. {:?}",
        silent.len(),
        String::from_utf8_lossy(&docs[silent[0]])
    );
    let readers: Vec<&str> = RECORD
        .lines()
        .filter_map(|l| l.strip_prefix("# ").filter(|l| l.ends_with(" files")))
        .collect();
    println!(
        "other readers: {union} of {} corpus files read differently by at least one of {}; \
         lint flags all {flagged} that git reads ({rejected} more are files git rejects)",
        docs.len(),
        readers.join(", ")
    );
}

/// Everyday shapes from FINDINGS.md §8, each with the finding that warns
/// about it.
#[test]
fn reader_scenarios() {
    let cases: &[(&[u8], Hazard)] = &[
        (
            b"[alias]\n\tlg = log --graph \\\n\n[user]\n\tname = Ada\n",
            Hazard::ContinuationGap,
        ),
        (
            b"[alias]\n\tst = status \\\n\t# short\n\tco = checkout\n",
            Hazard::ContinuationGap,
        ),
        (b"[alias]\n\tlg = log --graph \\\n", Hazard::ContinuationGap),
        (
            b"[core]\n\tsshCommand = \\\n\t\tssh -i key\n",
            Hazard::LineContinuation,
        ),
        (
            b"[safe]\n\tdirectory = \"C:\\\\work\\\\\" # trusted\n",
            Hazard::BackslashQuote,
        ),
        (b"\xef\xbb\xbf[user]\n\tname = Ada\n", Hazard::ByteOrderMark),
        (b"[remote.origin]\n\turl = x\n", Hazard::DottedSubsection),
        (b"[core]\n\tbare\n", Hazard::Valueless),
        (b"[remote\t\"origin\"]\n\turl = x\n", Hazard::UnusualHeader),
        (b"[user] name = Ada\n", Hazard::HeaderLineVariable),
        (b"[user] # me\n\tname = Ada\n", Hazard::HeaderComment),
        (
            b"[alias]\n\ttodo = grep -n \"TODO\"\n",
            Hazard::QuotedOrEscaped,
        ),
        (b"[a \"b\\\\c\"]\n\tk = 1\n", Hazard::SubsectionEscape),
        (b"[user]\r\tname = Ada\r", Hazard::LoneCarriageReturn),
        (b"[user]\n\tname = Ada\x0b\n", Hazard::ControlWhitespace),
        (b"[user]\n\tname = \xe9\n", Hazard::NotUtf8),
    ];
    for (doc, want) in cases {
        let got: Vec<Hazard> = lint(doc).unwrap().iter().map(|f| f.hazard).collect();
        assert!(
            got.contains(want),
            "{:?}: {got:?}, want {want:?}",
            String::from_utf8_lossy(doc)
        );
    }
    // The everyday forms git and all five libraries read alike stay quiet.
    for doc in [
        &b"[user]\n\tname = Ada Lovelace\n\temail = ada@example.com\n"[..],
        b"[remote \"origin\"]\n\turl = https://example.com/r.git\n\tfetch = +refs/heads/*:refs/remotes/origin/*\n",
        b"[core]\n\tautocrlf = input\n\n[init]\n\tdefaultBranch = main\n",
        b"[user]\r\n\tname = Ada\r\n",
    ] {
        assert_eq!(lint(doc).unwrap(), vec![], "{:?}", String::from_utf8_lossy(doc));
    }
}

const PORTABLE: &str = include_str!("data/readers-portable.txt");

/// `write_portable` on every corpus file git reads: git reads the output
/// back as the same entries (valueless ones as `true`) in both dialects, the
/// output is a fixed point and has no reader finding, and the distinct
/// outputs are exactly the ones the research run fed to the five libraries,
/// which all read every one of them as git does.
#[test]
fn portable_writer() {
    use gitconfig::write::{Portable, write_portable};
    use gitconfig::{Dialect, parse_with};
    let opts = Portable {
        valueless_as_true: true,
    };
    // Findings about editing, URL semantics or generic INI readers, not
    // about how the five libraries read values.
    let harmless = [
        Hazard::QuotedOrEscaped,
        Hazard::SectionScanner,
        Hazard::IgnoredUrlSection,
        Hazard::ControlWhitespace,
        Hazard::LoneCarriageReturn,
        Hazard::PlaintextPassword,
        Hazard::PlaintextSecret,
        // Which TLS library a machine's libcurl has, not how it is read.
        Hazard::SslBackend,
        // What the values mean to git, not how they are read.
        Hazard::BadValue,
        Hazard::IdentValue,
        Hazard::OutOfRange,
        Hazard::MergeAbort,
        Hazard::BadColor,
        Hazard::ShortHexColor,
        Hazard::UnknownGrepColor,
        Hazard::UnknownCondition,
        Hazard::GitdirPattern,
        Hazard::UnknownKey,
        Hazard::ShadowedAlias,
        Hazard::OnbranchPattern,
        Hazard::OptionalPath,
        Hazard::MissingPath,
        Hazard::IgnoredPath,
        Hazard::MissingCommand,
        Hazard::ValuelessCrash,
        Hazard::WrongScope,
        Hazard::RewritesEveryUrl,
        Hazard::ShadowedInsteadOf,
        Hazard::CredentialGlob,
        Hazard::BadAlias,
        Hazard::LiteralProgram,
    ];
    let mut seen = HashSet::new();
    let mut stream = Vec::new();
    let (mut read, mut written) = (0, 0);
    let mut unportable = std::collections::BTreeMap::new();
    for doc in corpus() {
        let Ok(cfg) = parse_with(&doc, Dialect::Git245) else {
            continue;
        };
        read += 1;
        let out = match write_portable(cfg.entries(), opts) {
            Ok(out) => out,
            Err(e) => {
                *unportable.entry(format!("{:?}", e.reason)).or_insert(0) += 1;
                continue;
            }
        };
        written += 1;
        let want: Vec<(Vec<u8>, Vec<u8>)> = cfg
            .entries()
            .iter()
            .map(|e| (e.key().to_vec(), e.value().unwrap_or(b"true").to_vec()))
            .collect();
        for d in [Dialect::Git244, Dialect::Git245] {
            let back = parse_with(&out, d).expect("portable output parses");
            let got: Vec<(Vec<u8>, Vec<u8>)> = back
                .entries()
                .iter()
                .map(|e| (e.key().to_vec(), e.value().expect("no valueless").to_vec()))
                .collect();
            assert_eq!(got, want, "{:?}", String::from_utf8_lossy(&out));
            assert_eq!(write_portable(back.entries(), opts).unwrap(), out);
        }
        for f in lint(&out).unwrap() {
            assert!(
                harmless.contains(&f.hazard),
                "{:?}: {f:?}",
                String::from_utf8_lossy(&out)
            );
        }
        if seen.insert(out.clone()) {
            stream.extend_from_slice(&(out.len() as u32).to_le_bytes());
            stream.extend_from_slice(&out);
        }
    }
    let mut digest: u64 = common::FNV0;
    for &c in &stream {
        digest = (digest ^ u64::from(c)).wrapping_mul(0x100_0000_01b3);
    }
    let mut lines = PORTABLE.lines().filter(|l| !l.starts_with('#'));
    assert_eq!(
        lines.next().unwrap(),
        format!("outputs {} {digest:016x}", seen.len()),
        "write_portable output changed: re-run research/gitconfig/thirdparty/readers/run.sh"
    );
    let mut readers = Vec::new();
    for l in lines {
        let rest = l.strip_prefix("agree ").unwrap();
        let (n, name) = rest.split_once(' ').unwrap();
        assert_eq!(
            n.parse::<usize>().unwrap(),
            seen.len(),
            "{name} misreads some output"
        );
        readers.push(name);
    }
    assert_eq!(readers.len(), 5);
    println!(
        "portable writer: {written} of {read} corpus files git reads written portably; \
         the {} distinct outputs read alike by git and {} (recorded); unportable: {unportable:?}",
        seen.len(),
        readers.join(", ")
    );
}
