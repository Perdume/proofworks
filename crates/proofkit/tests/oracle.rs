//! Readings that proofkit derives itself, checked against the real reader.
//!
//! `tests/data/json-accept.tsv` records which of Python's json.loads, Go's
//! json.Unmarshal and Node's JSON.parse accept each of 4,000 documents
//! (`research/proofkit/json-readers/accept.py` writes it). The engine behind
//! the JSON checks knows strict JSON and which numbers Go refuses; that a
//! document is one only Python reads (NaN, Infinity or -Infinity where a
//! value stands) is worked out here, and so is every "nobody reads this".
//! `check json` and `scan` must say about each document what the three do.
//!
//! `tests/data/sh-bare-words.tsv` and `tests/data/sh-split.tsv` record how
//! seven shells read words and lines (`research/proofkit/sh-bare-words` and
//! `research/proofkit/sh-split` write them), for `sh quote` and `sh split`.
//!
//! `tests/data/whatwg-host.tsv` records what Node's URL parser makes of 4,000
//! host strings (`research/proofkit/whatwg-host.mjs` writes it). Whenever
//! `check ip` shows a "WHATWG URL parser" row, the row must say what Node says:
//! the same address, the same host name, or a refusal. The two places where
//! Node 22 is behind the current text of the standards are named in the row
//! itself, and checked here as what the row says about them.

use core::net::IpAddr;
use proofkit::check::check;
use proofkit::json;
use proofkit::report::Verdict;
use proofkit::scan;

const CORPUS: &str = include_str!("data/whatwg-host.tsv");

/// Node's hostname as an address: IPv4 dotted, IPv6 in brackets.
fn address(hostname: &str) -> Option<IpAddr> {
    hostname.strip_prefix('[').and_then(|h| h.strip_suffix(']')).unwrap_or(hostname).parse().ok()
}

#[test]
fn the_url_parser_row_is_what_node_reads() {
    let (mut rows, mut addresses, mut names, mut stale_names, mut refusals) = (0, 0, 0, 0, 0);
    for line in CORPUS.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [host, plain, bracketed] = fields[..] else { panic!("malformed corpus line {line:?}") };
        let report = check("ip", host.as_bytes()).expect("ip takes any bytes");
        let Some(row) = report.readings.iter().find(|r| r.reader.starts_with("WHATWG")) else { continue };
        // An IPv6 address stands in a URL in brackets; everything else as it is.
        let node = if host.contains(':') { bracketed } else { plain };
        // Node 22 predates the 2026 rule that an ASCII domain is only
        // lowercased: it still validates xn-- labels. The row says so, and
        // Node must then refuse exactly those names.
        let (result, stale) = match row.result.split_once("; parsers that still validate xn-- labels") {
            Some((result, _)) => (result, true),
            None => (row.result.as_str(), false),
        };
        match result {
            _ if stale => {
                assert!(result.starts_with("a host name"), "{host:?}: {result:?}");
                assert_eq!(node, "ERR", "{host:?}: the row says Node 22 rejects it");
                stale_names += 1;
            }
            "a host name" => {
                assert_eq!(node, host.to_ascii_lowercase(), "{host:?}");
                names += 1;
            }
            result if result.starts_with("a host name (") => {
                assert_eq!(format!("a host name ({node})"), result, "{host:?}");
                names += 1;
            }
            result if result.starts_with("reads ") => {
                let reads: IpAddr = result["reads ".len()..].parse().expect("an address");
                assert_eq!(address(node), Some(reads), "{host:?}: Node says {node:?}");
                addresses += 1;
            }
            // A rule UTS #46 gained after Node 22's parser was written: the
            // row only promises that nobody reads an address here.
            result if result.ends_with("; older parsers may accept it") => {
                assert_eq!(address(node), None, "{host:?}: Node reads the address {node:?}");
                refusals += 1;
            }
            result => {
                assert!(result.starts_with("rejects ("), "{host:?}: unexpected row {result:?}");
                assert_eq!(node, "ERR", "{host:?}: proofkit rejects, Node reads {node:?}");
                refusals += 1;
            }
        }
        rows += 1;
    }
    assert!(addresses > 300 && names > 300 && refusals > 300 && stale_names > 10, "the corpus no longer exercises the row: {addresses} addresses, {names} names, {stale_names} xn-- names, {refusals} refusals");
    println!("oracle: {rows} host strings: the WHATWG row equals Node's URL parser ({addresses} addresses, {names} names, {stale_names} names only Node 22 refuses, {refusals} refusals)");
}

const JSON_ACCEPT: &str = include_str!("data/json-accept.tsv");

#[test]
fn json_is_accepted_by_whom_the_reports_say() {
    let (mut all, mut python_only, mut go_refuses, mut none) = (0, 0, 0, 0);
    for line in JSON_ACCEPT.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [hex, python, go, node] = fields[..] else { panic!("malformed corpus line {line:?}") };
        let doc: Vec<u8> = (0..hex.len() / 2).map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("hex")).collect();
        let shown = String::from_utf8_lossy(&doc).into_owned();
        // (Python, Go, Node)
        let accepts = (python == "1", go == "1", node == "1");

        // The value check. Go refuses a number beyond the range of a float64
        // that Python and Node read as infinity: the engine's overflow rule.
        let report = check("json", &doc).expect("json takes any bytes");
        let has = |rule: &str| report.findings.iter().any(|f| f.rule == rule);
        // The corpus gave Python and Node the text, where a byte order mark
        // is one more character and nobody reads the document. These rules
        // are about the readers that are given the bytes.
        let decoded_first = |rule: &str| rule == "json/byte-order-mark" || rule == "json/utf16-or-utf32";
        let says = match report.verdict {
            Verdict::Rejected => (false, false, false),
            Verdict::Consistent => (true, true, true),
            Verdict::Divergent if report.findings.iter().any(|f| decoded_first(&f.rule)) => (false, false, false),
            Verdict::Divergent if has("json/nan-infinity-literal") => (true, false, false),
            Verdict::Divergent => (true, !has("json/overflow"), true),
            Verdict::NotChecked => panic!("{shown:?}: not checked, and the corpus has nothing the engine cannot read"),
        };
        assert_eq!(says, accepts, "check json {shown:?}: {} ({:?}), and (Python, Go, Node) accept {accepts:?}", report.verdict.label(), report.findings.iter().map(|f| f.rule.as_str()).collect::<Vec<_>>());

        // The file check says the same of a file with these bytes. A file
        // with comments or trailing commas is one a JSONC reader takes and
        // none of the three does.
        let findings = scan::scan("json", &doc, false).expect("a known kind");
        let found = |rule: &str| findings.iter().any(|f| f.rule == rule);
        assert!(!found("json/not-checked"), "scan {shown:?}: not checked");
        let says = if found("json/invalid") || found("json/not-strict") || findings.iter().any(|f| decoded_first(&f.rule)) {
            (false, false, false)
        } else if found("json/nan-infinity-literal") {
            (true, false, false)
        } else {
            (true, !found("json/overflow"), true)
        };
        assert_eq!(says, accepts, "scan {shown:?}: {:?}, and (Python, Go, Node) accept {accepts:?}", findings.iter().map(|f| f.rule.as_str()).collect::<Vec<_>>());

        match accepts {
            (true, true, true) => all += 1,
            (true, false, false) => python_only += 1,
            (true, false, true) => go_refuses += 1,
            (false, false, false) => none += 1,
            other => panic!("{shown:?}: (Python, Go, Node) accept {other:?}, a difference the checks have no words for"),
        }
    }
    assert!(all > 500 && python_only > 500 && go_refuses > 100 && none > 1500, "the corpus no longer exercises the checks: {all} read by all, {python_only} by Python only, {go_refuses} refused by Go, {none} refused by all");
    println!("oracle: {} JSON documents: check json and scan say who accepts each as Python, Go and Node do ({all} read by all three, {python_only} by Python only, {go_refuses} refused by Go alone, {none} refused by all three)", all + python_only + go_refuses + none);
}

const SH_BARE_WORDS: &str = include_str!("data/sh-bare-words.tsv");

/// `tests/data/sh-bare-words.tsv` records, for 9,729 words made only of
/// characters that need no quoting, which of seven shells read the bare word
/// differently from the quoted one: as an argument, and as the name of the
/// command. `sh quote` must put quotes around exactly those, in exactly that
/// place, and around a first word that starts with `-` or `+`.
#[test]
fn sh_quote_quotes_the_bare_words_shells_misread_and_no_others() {
    let (mut words, mut anywhere, mut first_only, mut aliases, mut options) = (0, 0, 0, 0, 0);
    for line in SH_BARE_WORDS.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [word, as_argument, as_command] = fields[..] else { panic!("malformed corpus line {line:?}") };
        // `mksh(alias)`: the word is an alias that shell defines by itself.
        // Quotes would switch the alias off, and sh quote leaves it alone.
        let by_alias = as_command.split(',').filter(|shell| shell.ends_with("(alias)")).count();
        let (misread_as_argument, misread_as_command) = (as_argument != "-", as_command != "-" && by_alias < as_command.split(',').count());
        aliases += usize::from(by_alias > 0 && !misread_as_command);
        let argument = proofkit::shell::join(&["printf".to_string(), word.to_string()]).expect("no NUL in it");
        let command = proofkit::shell::join(&[word.to_string(), "x".to_string()]).expect("no NUL in it");
        let quoted_as_argument = match argument.strip_prefix("printf ") {
            Some(bare) if bare == word => false,
            Some(quoted) if quoted == format!("'{word}'") => true,
            _ => panic!("{word:?} as an argument became {argument:?}"),
        };
        let quoted_as_command = match command.strip_suffix(" x") {
            Some(bare) if bare == word => false,
            Some(quoted) if quoted == format!("'{word}'") => true,
            _ => panic!("{word:?} as the command became {command:?}"),
        };
        assert_eq!(proofkit::shell::quote(word), Ok(if quoted_as_argument { format!("'{word}'") } else { word.to_string() }));
        // Whatever is misread as an argument is misread as the command too.
        assert!(misread_as_command || !misread_as_argument, "{word:?}");
        if word == "=" {
            // The one word quoted although no shell minds: every word that
            // starts with `=` is, and zsh leaves only this one alone.
            assert!(quoted_as_argument && quoted_as_command && !misread_as_command);
            continue;
        }
        assert_eq!(quoted_as_argument, misread_as_argument, "{word:?} as an argument: read differently by {as_argument}");
        // The file is about a line of a script. The same line as the argument
        // of `sh -c` is an option to the shell when it starts with - or +.
        let option = word.starts_with(['-', '+']);
        assert_eq!(quoted_as_command, misread_as_command || option, "{word:?} as the command: read differently by {as_command}");
        options += usize::from(option);
        words += 1;
        anywhere += usize::from(misread_as_argument);
        first_only += usize::from(misread_as_command && !misread_as_argument);
    }
    assert!(words > 9000 && anywhere > 300 && first_only > 1400 && aliases > 10 && options > 400, "the corpus no longer exercises sh quote: {words} words, {anywhere} misread anywhere, {first_only} only as the command, {aliases} aliases, {options} options");
    println!(
        "oracle: {words} words of harmless characters: sh quote quotes exactly those that dash, bash, zsh, ksh93, mksh, busybox sh or yash misread ({anywhere} anywhere on the line, {first_only} only as the first word) and the {options} that start with - or + as the first word, and leaves {aliases} names of aliases to the shell that defines them"
    );
}

const SH_SPLIT: &str = include_str!("data/sh-split.tsv");

/// `tests/data/sh-split.tsv` records into which commands, and which words,
/// seven shells split a line, for the lines they all read alike. `sh split`
/// must find the same, and refuse the lines that they refuse.
#[test]
fn sh_split_finds_the_commands_and_words_shells_find() {
    let (mut split, mut several, mut refused) = (0, 0, 0);
    for row in SH_SPLIT.lines().filter(|row| !row.starts_with('#')) {
        let (line, recorded) = row.split_once('\t').unwrap_or_else(|| panic!("malformed corpus line {row:?}"));
        let line = json::parse(line).as_ref().and_then(json::as_str).expect("a JSON string").to_string();
        let words = |words: &json::Json| -> Vec<String> { json::as_array(words).expect("an array").iter().map(|word| json::as_str(word).expect("a word").to_string()).collect() };
        let recorded: Option<Vec<Vec<String>>> = json::as_array(&json::parse(recorded).expect("JSON")).map(|commands| commands.iter().map(words).collect());
        assert_eq!(proofkit::shell::commands(&line).ok(), recorded, "{line:?}");
        match recorded {
            None => refused += 1,
            Some(commands) => {
                assert_eq!(proofkit::shell::split(&line), Ok(commands.concat()), "{line:?}");
                split += 1;
                several += usize::from(commands.len() > 1);
            }
        }
    }
    assert!(split > 1500 && several > 300 && refused > 500, "the corpus no longer exercises sh split: {split} lines split, {several} of them into more than one command, {refused} refused");
    println!("oracle: {} lines of quotes, backslashes, blanks and line breaks: sh split finds the commands and words that dash, bash, zsh, ksh93, mksh, busybox sh and yash find ({split} lines, {several} with more than one command) and refuses the {refused} that they refuse", split + refused);
}
