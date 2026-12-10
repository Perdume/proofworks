//! Comments and groups nested deep.
//!
//! - The two models of Python's `parseaddr` give CPython's answers up to
//!   `python::MAX_NESTING` levels (tests/data/nesting-record.tsv, written by
//!   research/emailguard/oracles/nesting.py with the real library), and say
//!   "unmodeled" beyond: there CPython raises RecursionError at a depth that
//!   depends on its recursion limit.
//! - The RFC 5322 judgments read comments nested to any depth.
//! - No input makes any part of the crate use more stack than another: every
//!   judgment, model and scan answers for 200,000 repetitions of each character
//!   that opens something, on a thread with 256 KiB of stack.
use emailguard::models::{Model, Reading, python};
use emailguard::{desync, hazards, html, rfc5321, rfc5322};

const RECORD: &str = include_str!("data/nesting-record.tsv");

fn rows(kind: &'static str) -> impl Iterator<Item = Vec<&'static str>> {
    RECORD
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| l.split('\t').collect::<Vec<_>>())
        .filter(move |f| f[0] == kind)
}

fn measured(kind: &'static str, what: &str) -> usize {
    let row = rows(kind).find(|f| f[1] == what).unwrap_or_else(|| panic!("no {kind} row for {what}"));
    row[2].parse().unwrap()
}

#[test]
fn python_models_give_cpythons_answers_on_nested_comments_and_groups() {
    let want = |a: &str| if a == "R" { Reading::Reject } else { Reading::Accept(a[1..].to_string()) };
    let (mut addresses, mut deepest) = (0, 0);
    for f in rows("answer") {
        let (input, strict, legacy) = (f[1], f[2], f[3]);
        assert_eq!(Model::Python.read(input), want(strict), "parseaddr({input:?})");
        assert_eq!(Model::PythonLegacy.read(input), want(legacy), "parseaddr({input:?}, strict=False)");
        addresses += 1;
        deepest = deepest.max(input.bytes().take_while(|&b| b == b'(').count());
    }
    assert!(addresses >= 200, "{addresses} answers in the record");
    assert_eq!(deepest, python::MAX_NESTING, "the record goes as deep as the model does");
    println!(
        "nesting: the 2 Python models == CPython on {addresses} addresses with comments and groups nested up to {deepest} deep or up to 500 in a row"
    );
}

/// The numbers in the documentation of `python::MAX_NESTING` are the ones
/// measured with CPython.
#[test]
fn the_documented_recursion_figures_are_the_measured_ones() {
    assert_eq!(measured("raises", "comments"), 497);
    assert_eq!(measured("raises", "groups"), 992);
    assert_eq!(measured("frames", "plain"), 9);
    let most = rows("frames").filter(|f| f[1] != "plain").map(|f| f[2].parse::<usize>().unwrap()).max().unwrap();
    assert_eq!(most, 300);
    // What the model answers, CPython answers too: its limits are further out.
    assert!(python::MAX_NESTING < measured("raises", "comments") && python::MAX_NESTING < measured("raises", "groups"));
    for model in [Model::Python, Model::PythonLegacy] {
        let scope = model.scope().expect("the Python models have a scope");
        assert!(scope.contains(&format!("{} deep", python::MAX_NESTING)), "{scope}");
    }
}

#[test]
fn deeper_than_the_python_models_go_is_unmodeled() {
    let max = python::MAX_NESTING;
    let comments = |d: usize| format!("{}{}a@b.c", "(".repeat(d), ")".repeat(d));
    let groups = |d: usize| format!("{}a@b.c", "a:".repeat(d));
    let accept = Reading::Accept("a@b.c".into());
    for model in [Model::Python, Model::PythonLegacy] {
        assert_eq!(model.read(&comments(max)), accept);
        assert_eq!(model.read(&groups(max)), accept);
        for beyond in [max + 1, max + 2, 497, 992, 100_000] {
            assert_eq!(model.read(&comments(beyond)), Reading::Unmodeled, "{model:?}, {beyond} comments");
            assert_eq!(model.read(&groups(beyond)), Reading::Unmodeled, "{model:?}, {beyond} groups");
        }
        // Wherever the parser meets a comment.
        for (before, after) in
            [("a", "@b.c"), ("a@b", ".c"), ("<", "a@b.c>"), ("N ", " <a@b.c>"), ("a@b.c ", ""), ("g:", "a@b.c;")]
        {
            let at = |d: usize| format!("{before}{}{}{after}", "(".repeat(d), ")".repeat(d));
            assert!(matches!(model.read(&at(max)), Reading::Accept(_)), "{model:?} {before:?}");
            assert_eq!(model.read(&at(max + 1)), Reading::Unmodeled, "{model:?} {before:?}");
        }
        // Counted as they nest, not as they come: any number in a row.
        assert_eq!(model.read(&format!("{}a@b.c", "(c)".repeat(5 * max))), accept);
        assert_eq!(model.read(&format!("{}a@b.c", "((c))".repeat(5 * max))), accept);
        assert_eq!(model.read(&format!("g:a@b.c;{}", "(c)".repeat(5 * max))), accept);
    }
    // Parentheses that do not pair up never reach the strict parser (it
    // refuses them first, as CPython does); the one before the fix goes in.
    let open = format!("{}a@b.c", "(".repeat(max + 1));
    assert_eq!(Model::Python.read(&open), Reading::Reject);
    assert_eq!(Model::PythonLegacy.read(&open), Reading::Unmodeled);
    assert_eq!(python::parseaddr(&open), Ok(None));
    assert_eq!(python::parseaddr_legacy(&open), Err(python::TooDeep));

    // desync says which models it left out, and judges by the others.
    let analysis = desync::analyze(&comments(max + 1));
    assert_eq!(analysis.unmodeled(), [Model::Python, Model::PythonLegacy]);
    assert!(desync::analyze(&comments(max)).unmodeled().is_empty());
    assert!(
        analysis.views.iter().all(|v| v.reading != Reading::Unmodeled || (v.local.is_none() && v.stable.is_none()))
    );
    assert_eq!(analysis.verdict(), desync::Verdict::Agree, "Go and Jakarta Mail read a@b.c, the validators refuse");
}

/// A parser's own answer can be outside its model when it is read again:
/// then nothing is known about the second reading, and nothing is claimed.
#[test]
fn a_returned_address_outside_the_model_is_not_called_unstable() {
    // Before the fix, parseaddr hands back the words of a display name when
    // there is no address: here, the 101 parentheses that were in quotes.
    let quoted = format!("\"{}\"", "(".repeat(python::MAX_NESTING + 1));
    let analysis = desync::analyze(&quoted);
    let view = analysis.views.iter().find(|v| v.model == Model::PythonLegacy).unwrap();
    assert_eq!(view.reading, Reading::Accept("(".repeat(python::MAX_NESTING + 1)));
    assert_eq!(view.stable, None);
    assert!(!analysis.unstable().contains(&Model::PythonLegacy));
    // One level less is inside the model: read again, it is no address.
    let quoted = format!("\"{}\"", "(".repeat(python::MAX_NESTING));
    let analysis = desync::analyze(&quoted);
    let view = analysis.views.iter().find(|v| v.model == Model::PythonLegacy).unwrap();
    assert_eq!(view.stable, Some(false));
}

/// An address that a model of Python's parser leaves out is never one without
/// a hazard: whoever reads only the hazards is told too.
#[test]
fn what_the_python_models_leave_out_has_a_hazard() {
    // Deep runs of what opens a comment or a group, in every place a parser
    // may be when it meets them: after a quote, an escape, a bracket, a line
    // break, a route, a display name.
    let before = [
        "",
        "a",
        "a@b",
        "\"",
        "\"x\"",
        "\\",
        "\\\"",
        "[",
        "[x]",
        "<",
        "<@r:",
        "N ",
        "a,",
        "\r",
        "\"\r",
        "\n",
        "(c)",
        "a:",
        ";",
        "é",
        "=?utf-8?q?x?= ",
    ];
    let runs = ["(", "((", "(a", "( ", "(\\(", ":", "a:", " :", "g:(", "(:", ":(", "<:", ",:", "[:", "\":"];
    let after = ["", "a@b.c", ")", "\"", "]", ";", ">", "\r\n"];
    let (mut left_out, mut inputs) = (0, 0);
    for b in before {
        for run in runs {
            let closing: String = run.chars().rev().filter(|&c| c == '(').map(|_| ')').collect();
            for a in after {
                for times in [python::MAX_NESTING, python::MAX_NESTING + 1, 3 * python::MAX_NESTING] {
                    let open = format!("{b}{}{a}", run.repeat(times));
                    let closed = format!("{b}{}{}{a}", run.repeat(times), closing.repeat(times));
                    for input in [open, closed] {
                        inputs += 1;
                        if [Model::Python, Model::PythonLegacy].iter().all(|m| m.read(&input) != Reading::Unmodeled) {
                            continue;
                        }
                        left_out += 1;
                        let worst = hazards::scan(&input).iter().map(|h| h.kind.severity()).max();
                        assert!(worst >= Some(hazards::Severity::Medium), "{input:?}: hazards {worst:?}");
                    }
                }
            }
        }
    }
    assert!(left_out > 2_000 && left_out < inputs, "{left_out} of {inputs}");
    println!(
        "nesting: {left_out} of {inputs} generated addresses are outside the Python models; each has a hazard of medium or high severity"
    );
}

#[test]
fn rfc5322_reads_comments_nested_to_any_depth() {
    use rfc5322::{ErrorKind, Options};
    let all = Options { obsolete: true, utf8: true };
    for depth in [1, 2, 100, 101, 10_000, 300_000] {
        let (open, close) = ("(".repeat(depth), ")".repeat(depth));
        for options in [Options::default(), all] {
            let address =
                rfc5322::parse_addr_spec(&format!("pete{open}his account{close}@silly.test"), options).unwrap();
            assert_eq!((address.local.as_str(), address.cfws), ("pete", true), "{depth}");
            let mailbox =
                rfc5322::parse_mailbox(&format!("Pete {open}{close} <pete@silly.test{open}\\){close}>"), options)
                    .unwrap();
            assert_eq!(
                (mailbox.display_name.as_deref(), mailbox.addr.local.as_str()),
                (Some("Pete"), "pete"),
                "{depth}"
            );
        }
        // The error is where it was when comments were read by recursion: at
        // the innermost comment left open, or at the character no comment holds.
        let unclosed = format!("a{open}x{}@b.c", ")".repeat(depth - 1));
        let error = rfc5322::parse_addr_spec(&unclosed, Options::default()).unwrap_err();
        assert_eq!((error.kind, error.at), (ErrorKind::UnterminatedComment, 1), "{depth}");
        let unclosed = format!("a{open}@b.c");
        let error = rfc5322::parse_addr_spec(&unclosed, Options::default()).unwrap_err();
        assert_eq!((error.kind, error.at), (ErrorKind::UnterminatedComment, depth), "{depth}");
        let control = format!("a{open}\u{1}{close}@b.c");
        let error = rfc5322::parse_addr_spec(&control, Options::default()).unwrap_err();
        assert_eq!((error.kind, error.at), (ErrorKind::Char, 1 + depth), "{depth}");
        assert!(rfc5322::parse_addr_spec(&control, all).is_ok(), "obs-ctext");
    }
}

/// Everything the crate offers, on one input.
fn everything(s: &str) -> usize {
    let mut answers = 0;
    for options in
        [rfc5321::Options::default(), rfc5321::Options { smtputf8: true, unregistered_tags: true, no_limits: true }]
    {
        answers += usize::from(rfc5321::parse_mailbox(s, options).is_ok());
    }
    for options in [rfc5322::Options::default(), rfc5322::Options { obsolete: true, utf8: true }] {
        answers += usize::from(rfc5322::parse_addr_spec(s, options).is_ok());
        answers += usize::from(rfc5322::parse_mailbox(s, options).is_ok());
    }
    answers += usize::from(html::is_valid_email(s)) + html::sanitize(s).len().min(1);
    answers += hazards::scan(s).len().min(1);
    for model in Model::ALL {
        answers += usize::from(model.read(s) != Reading::Unmodeled);
    }
    let analysis = desync::analyze(s);
    answers + analysis.views.len() + analysis.mailboxes().len() + analysis.unstable().len()
}

#[test]
fn no_input_takes_more_stack_than_another() {
    const STACK: usize = 256 * 1024;
    const TIMES: usize = 200_000;
    let units = [
        "(", ":", "a:", "<", "[", "\"", "\\", ",", ";", "@", ".", "(a", "<@a,", "@a:", "=?", "a ", "(\"", "(\\", "[(",
        "((", ":<", ":(", "<:", ":;", " :", ",:", "()", "(a)", "g:;", "\r\n ", "%", "!",
    ];
    let mut inputs = 0;
    for unit in units {
        let close: String = unit
            .chars()
            .rev()
            .map(|c| match c {
                '(' => ')',
                '[' => ']',
                '<' => '>',
                ':' => ';',
                c => c,
            })
            .collect();
        let (run, closed) = (unit.repeat(TIMES), close.repeat(TIMES));
        for input in [
            run.clone(),
            format!("{run}a@b.c"),
            format!("{run}{closed}a@b.c"),
            format!("a@b.c{run}"),
            format!("<{run}a@b.c>"),
        ] {
            let worker = std::thread::Builder::new().stack_size(STACK).spawn(move || everything(&input)).unwrap();
            assert!(worker.join().expect("an answer, not a panic") > 0, "{unit:?}");
            inputs += 1;
        }
    }
    println!(
        "nesting: {inputs} inputs of {TIMES} repetitions (comments, groups, brackets, quotes, routes): every judgment, model and scan answers on a {} KiB stack",
        STACK / 1024
    );
}
