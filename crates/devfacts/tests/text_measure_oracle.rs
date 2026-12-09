//! text_measure against the real programs: textmeasure's recorded oracle
//! corpora (crates/textmeasure/tests/data, re-derived by `make
//! oracle-drift.textmeasure`) replayed through the tool as a client calls it.
//!
//! - icu_graphemes.txt: Node 22 `Intl.Segmenter` (ICU 78.3) on the 15,000
//!   strings of corpus.txt; the tool's `lengths.graphemes` must equal the
//!   number of clusters, and a `graphemes` cut must end where ICU ends a
//!   cluster.
//! - x_conformance.txt (twitter-text's conformance suite, version 3 cases)
//!   and x_twitter_text.txt (twitter-text 3.1.0 `parseTweet` on
//!   platform_corpus.jsonl): the `x` target's length must equal
//!   `weightedLength` and `fits` must equal `valid`.
//! - sms_calculators.txt: Twilio's sms-segments-calculator 1.3.1: encoding,
//!   units and messages.
//! - legacy_python.txt: CPython 3.13 `cp949` (bytes, or refused); `euc_kr`
//!   refuses exactly where CPython writes an 8-byte make-up sequence or fails.
//! - form_chromium.txt: the bytes Chromium submits from an EUC-KR page.
//! - db_*.txt: what MySQL 8.4.13, PostgreSQL 17.12, SQL Server 2022 and
//!   Oracle 26ai did with 824 texts in each of the 8 column types (6,592
//!   inserts): stored, stored without trailing blanks (and how much), NULL,
//!   or the error code, which must appear in the tool's `error`.

mod common;
use common::*;

fn data(name: &str) -> String {
    let path = format!("{}/../textmeasure/tests/data/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn decode(hex: &str) -> String {
    hex.split_whitespace().map(|h| char::from_u32(u32::from_str_radix(h, 16).unwrap()).unwrap()).collect()
}

/// One line of `json.dumps(s, ensure_ascii=False)`.
fn json_string(line: &str) -> String {
    match mcpserve::json::parse(line) {
        Ok(Json::String(t)) => t,
        other => panic!("not a JSON string: {line:?}: {other:?}"),
    }
}

fn platform_corpus() -> Vec<String> {
    data("platform_corpus.jsonl").lines().map(json_string).collect()
}

thread_local! {
    /// One server per test thread: building it (every tool's schemas) costs
    /// more than a call.
    static SERVER: (mcpserve::Server, Json) = {
        let server = devfacts::server();
        let schema = server.tools().iter().find(|t| t.name == "text_measure").unwrap().output_schema.clone().unwrap();
        (server, schema)
    };
}

/// `tools/call text_measure` (input schema check included); the result must
/// match the output schema.
fn call_tool(args: Json) -> Json {
    SERVER.with(|(server, schema)| {
        let r = server.call("text_measure", &args).unwrap_or_else(|_| panic!("unknown tool"));
        assert!(!r.is_error, "text_measure failed: {}", r.summary);
        let value = r.structured.unwrap();
        if let Err(e) = mcpserve::schema::validate(schema, &value) {
            panic!("result does not match the output schema: {e}");
        }
        value
    })
}

fn measure(text: &str, targets: Json) -> Json {
    call_tool(obj(vec![("text", s(text)), ("targets", targets)]))
}

fn opt_num(v: &Json, key: &str) -> Option<usize> {
    match get(v, key) {
        Some(Json::Number(x)) => Some(*x as usize),
        _ => None,
    }
}

fn opt_bool(v: &Json, key: &str) -> Option<bool> {
    match get(v, key) {
        Some(Json::Bool(x)) => Some(*x),
        _ => None,
    }
}

#[test]
fn graphemes_match_intl_segmenter() {
    let corpus: Vec<String> = data("corpus.txt").lines().map(decode).collect();
    let icu = data("icu_graphemes.txt");
    let icu: Vec<&str> = icu.lines().collect();
    assert_eq!(corpus.len(), icu.len());
    let mut cuts = 0;
    for (i, (text, clusters)) in corpus.iter().zip(&icu).enumerate() {
        let sizes: Vec<usize> = clusters.split_whitespace().map(|x| x.parse().unwrap()).collect();
        // Every 10th string also gets a cut halfway, which must land on an
        // ICU cluster boundary (counted in code points).
        let half = sizes.len() / 2;
        let targets = if i % 10 == 0 && half > 0 {
            arr(vec![obj(vec![("target", s("graphemes")), ("limit", n(half))])])
        } else {
            arr(vec![])
        };
        let r = measure(text, targets);
        let l = get(&r, "lengths").unwrap();
        assert_eq!(num_of(l, "graphemes"), sizes.len(), "{text:?}");
        assert_eq!(num_of(l, "code_points"), sizes.iter().sum::<usize>(), "{text:?}");
        if let Some(t) = arr_of(&r, "targets").first() {
            if let Some(cut @ Json::Object(_)) = get(t, "cut") {
                assert_eq!(num_of(cut, "index"), sizes[..half].iter().sum::<usize>(), "{text:?}");
                cuts += 1;
            }
        }
    }
    println!("oracle: text_measure graphemes equal Intl.Segmenter (ICU 78.3) on {} strings; {cuts} cuts on its cluster boundaries", corpus.len());
}

#[test]
fn x_matches_twitter_text() {
    // The conformance suite's version 3 weighted-length cases.
    let mut conf = 0;
    for line in data("x_conformance.txt").lines() {
        let f: Vec<&str> = line.split('\t').collect();
        if f[0] != "v3" {
            continue;
        }
        let text = decode(f[1]);
        let e: Vec<&str> = f[2].split(' ').collect();
        let r = measure(&text, strings(&["x"]));
        let t = &arr_of(&r, "targets")[0];
        assert_eq!(opt_num(t, "length").map(|v| v.to_string()).as_deref(), Some(e[0]), "{}", f[3]);
        assert_eq!(opt_bool(t, "fits").map(|v| v.to_string()).as_deref(), Some(e[1]), "{}", f[3]);
        conf += 1;
    }
    let texts = platform_corpus();
    let rec = data("x_twitter_text.txt");
    let rec: Vec<&str> = rec.lines().collect();
    assert_eq!(texts.len(), rec.len());
    let (mut valid, mut cut_ok) = (0, 0);
    for (i, (text, line)) in texts.iter().zip(&rec).enumerate() {
        let e: Vec<&str> = line.split(' ').collect();
        let r = measure(text, strings(&["x"]));
        let t = &arr_of(&r, "targets")[0];
        assert_eq!(opt_num(t, "length").map(|v| v.to_string()).as_deref(), Some(e[0]), "{text:?}");
        assert_eq!(opt_bool(t, "fits").map(|v| v.to_string()).as_deref(), Some(e[1]), "{text:?}");
        valid += (e[1] == "true") as usize;
        // Every 20th text over 280 is cut, and the kept start fits by
        // twitter-text's own weighing (its weight is one of the recorded
        // ones whenever the start is itself a corpus text; here it is
        // measured again through the tool).
        if i % 20 == 0 && e[1] == "false" {
            if let Some(cut @ Json::Object(_)) = get(t, "cut") {
                let kept = &text[..num_of(cut, "byte")];
                if !kept.is_empty() {
                    let again = measure(kept, strings(&["x"]));
                    let a = &arr_of(&again, "targets")[0];
                    assert_eq!(opt_bool(a, "fits"), Some(true), "{kept:?}");
                    cut_ok += 1;
                }
            }
        }
    }
    println!(
        "oracle: text_measure x equals twitter-text 3.1.0 on {conf} conformance cases and {} corpus texts ({valid} valid); {cut_ok} cut posts fit",
        texts.len()
    );
}

#[test]
fn sms_matches_twilio_calculator() {
    let texts = platform_corpus();
    let rec = data("sms_calculators.txt");
    let rec: Vec<&str> = rec.lines().collect();
    assert_eq!(texts.len(), rec.len());
    for (text, line) in texts.iter().zip(&rec) {
        // twilio ENC UNITS SEGMENTS SAME_CLUSTERS split-sms ENC UNITS PARTS
        let f: Vec<&str> = line.split(' ').collect();
        let r = measure(text, strings(&["sms"]));
        let t = &arr_of(&r, "targets")[0];
        let d = get(t, "sms").unwrap();
        assert_eq!((str_of(d, "encoding"), num_of(d, "units").to_string().as_str()), (f[1], f[2]), "{text:?}");
        assert_eq!(opt_num(t, "length").unwrap().to_string(), f[3], "{text:?}");
        // GSM-7 exactly when no character is outside GSM.
        assert_eq!(arr_of(d, "non_gsm").is_empty(), f[1] == "GSM-7", "{text:?}");
    }
    println!("oracle: text_measure sms equals sms-segments-calculator 1.3.1 (encoding, units, messages) on {} texts", texts.len());
}

#[test]
fn korean_encodings_match_cpython_and_chromium() {
    let texts = platform_corpus();
    let rec = data("legacy_python.txt");
    let rec: Vec<&str> = rec.lines().collect();
    assert_eq!(texts.len(), rec.len());
    let mut form_at = std::collections::HashMap::new();
    for line in data("form_chromium.txt").lines() {
        let (i, bytes) = line.split_once('\t').unwrap();
        form_at.insert(i.parse::<usize>().unwrap(), bytes.parse::<usize>().unwrap());
    }
    let (mut refused, mut forms) = (0, 0);
    for (i, (text, line)) in texts.iter().zip(&rec).enumerate() {
        let (cp, eu) = line.split_once(' ').unwrap();
        let r = measure(text, strings(&["cp949", "euc_kr"]));
        let t = arr_of(&r, "targets");
        let ours = opt_num(&t[0], "length").map_or("-".to_string(), |v| v.to_string());
        assert_eq!(ours, cp, "cp949 {text:?}");
        assert_eq!(str_of(&t[0], "outcome") == "refused", cp == "-", "cp949 {text:?}");
        // CPython's euc_kr writes a Hangul syllable outside KS X 1001 as 8
        // bytes; the tool (strict KS X 1001) refuses exactly those texts.
        let strict: Option<usize> = text.chars().map(|c| textmeasure::legacy::char_bytes(c, textmeasure::legacy::Legacy::EucKr)).sum();
        let python: Option<usize> = text
            .chars()
            .map(|c| match textmeasure::legacy::char_bytes(c, textmeasure::legacy::Legacy::EucKr) {
                Some(b) => Some(b),
                None if ('\u{AC00}'..='\u{D7A3}').contains(&c) => Some(8),
                None => None,
            })
            .sum();
        assert_eq!(python.map_or("-".to_string(), |v| v.to_string()), eu, "euc_kr model {text:?}");
        assert_eq!(opt_num(&t[1], "length"), strict, "euc_kr {text:?}");
        refused += (strict.is_none()) as usize;
        if let Some(&bytes) = form_at.get(&i) {
            assert_eq!(num_of(&t[0], "form_bytes"), bytes, "form bytes {text:?}");
            forms += 1;
        }
    }
    assert_eq!(forms, 400);
    println!(
        "oracle: text_measure cp949 equals CPython 3.13 on {} texts, euc_kr refuses the {refused} that strict KS X 1001 cannot hold, form_bytes equal Chromium on {forms}",
        texts.len()
    );
}

#[test]
fn columns_match_the_four_databases() {
    let mut inserts = 0;
    let mut by_outcome: std::collections::BTreeMap<String, usize> = Default::default();
    for file in ["db_mysql.txt", "db_postgres.txt", "db_sqlserver.txt", "db_oracle.txt"] {
        for line in data(file).lines() {
            let f: Vec<&str> = line.split('\t').collect();
            let limit: usize = f[0].parse().unwrap();
            let text = decode(f[1]);
            let items: Vec<(&str, &str)> = f[2].split(' ').map(|x| x.split_once(':').unwrap()).collect();
            let targets = arr(items.iter().map(|(c, _)| s(*c)).collect());
            let r = call_tool(obj(vec![("text", s(&text)), ("targets", targets), ("limit", n(limit))]));
            for ((col, result), t) in items.iter().zip(arr_of(&r, "targets")) {
                assert_eq!(str_of(t, "target"), *col);
                let outcome = str_of(t, "outcome");
                let ours = match outcome {
                    "fits" => "stored".to_string(),
                    "trimmed" => format!("kept:{}", num_of(get(t, "stored").unwrap(), "index")),
                    "stored_as_null" => "null".to_string(),
                    "over" | "refused" => {
                        let e = str_of(t, "error");
                        let code = result.strip_prefix("error:").unwrap_or("?").trim_start_matches('-');
                        assert!(e.contains(code), "{col} n={limit} {text:?}: error {e:?} lacks the server's code {code}");
                        // The server's kind of error: too long, or a character
                        // the column cannot hold.
                        assert_eq!(outcome == "refused", matches!(code, "1366" | "22021"), "{col} {text:?} {code}");
                        "error".to_string()
                    }
                    other => panic!("{col} {text:?}: outcome {other}"),
                };
                let theirs = if result.starts_with("error:") { "error" } else { result };
                assert_eq!(ours, theirs, "{col} n={limit} {text:?}");
                assert_eq!(opt_bool(t, "fits"), Some(theirs != "error"));
                *by_outcome.entry(format!("{col} {}", theirs.split(':').next().unwrap())).or_default() += 1;
                inserts += 1;
            }
        }
    }
    assert_eq!(inserts, 824 * 8);
    let summary: Vec<String> = by_outcome.iter().map(|(k, v)| format!("{k} {v}")).collect();
    println!(
        "oracle: text_measure columns equal MySQL 8.4.13, PostgreSQL 17.12, SQL Server 2022 and Oracle 26ai on all {inserts} inserts ({})",
        summary.join(", ")
    );
}
