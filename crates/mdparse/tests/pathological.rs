//! Inputs that make naive Markdown parsers quadratic or overflow the stack: every case of
//! cmark's and cmark-gfm's `pathological_tests.py` (at cmark-gfm's larger sizes), plus the
//! extensions added here (math, CJK-friendly emphasis, footnotes, wide tables, autolinks)
//! and 100,000-deep nesting. Each case must give the expected output, and at 4 times the
//! size the time per input byte must stay under 2.5 times what it was (linear is 1x;
//! quadratic would be 4x) unless the larger run finishes in under 100 ms anyway (timer and
//! allocator noise dominate there).
use mdparse::{Event, Options, markdown_to_html, parse, to_html};
use std::time::{Duration, Instant};

fn rep(s: &str, n: usize) -> String {
    s.repeat(n)
}

fn time(f: impl Fn() -> String) -> (Duration, String) {
    let mut best = Duration::MAX;
    let mut out = String::new();
    for _ in 0..3 {
        let t = Instant::now();
        out = f();
        best = best.min(t.elapsed());
    }
    (best, out)
}

/// Run `make(n)` at n and 4n; check the output at n, and that the time per input byte stays
/// flat (some cases, like nested lists, grow quadratically in n but linearly in bytes).
fn case(name: &str, opts: &Options, n: usize, make: impl Fn(usize) -> String, check: impl Fn(&str, usize) -> bool) {
    let (a, b) = (make(n), make(4 * n));
    let (t1, out) = time(|| markdown_to_html(&a, opts));
    assert!(check(&out, n), "{name}: unexpected output (first 300 bytes): {:?}", &out[..out.len().min(300)]);
    let (t4, _) = time(|| markdown_to_html(&b, opts));
    let per_byte = (t4.as_secs_f64() / b.len() as f64) / (t1.as_secs_f64().max(1e-5) / a.len() as f64);
    println!(
        "pathological: {name:<48} {:>8} bytes {:>7.1} ms, x{:.0} bytes {:>7.1} ms (per byte x{per_byte:.1})",
        a.len(),
        t1.as_secs_f64() * 1e3,
        b.len() as f64 / a.len() as f64,
        t4.as_secs_f64() * 1e3
    );
    assert!(t4 < Duration::from_secs(2), "{name}: {t4:?} at 4n");
    assert!(per_byte < 2.5 || t4 < Duration::from_millis(100), "{name}: time per byte grew x{per_byte:.1}");
}

fn p(s: &str) -> String {
    format!("<p>{s}</p>\n")
}

#[test]
fn cmark_cases() {
    let cm = Options::commonmark();
    case(
        "nested strong emph",
        &cm,
        16250,
        |n| rep("*a **a ", n) + "b" + &rep(" a** a*", n),
        |o, n| o == p(&(rep("<em>a <strong>a ", n) + "b" + &rep(" a</strong> a</em>", n))),
    );
    case("many emph closers with no openers", &cm, 16250, |n| rep("a_ ", n), |o, n| o == p(rep("a_ ", n).trim_end()));
    case("many emph openers with no closers", &cm, 16250, |n| rep("_a ", n), |o, n| o == p(rep("_a ", n).trim_end()));
    case("many link closers with no openers", &cm, 16250, |n| rep("a]", n), |o, n| o == p(&rep("a]", n)));
    case("many link openers with no closers", &cm, 16250, |n| rep("[a", n), |o, n| o == p(&rep("[a", n)));
    case("mismatched openers and closers", &cm, 12500, |n| rep("*a_ ", n), |o, n| o == p(rep("*a_ ", n).trim_end()));
    case(
        "issue #389",
        &cm,
        10000,
        |n| rep("*a ", n) + &rep("_a*_ ", n),
        |o, n| o == p((rep("<em>a ", n) + &rep("_a</em>_ ", n)).trim_end()),
    );
    case(
        "openers and closers multiple of 3",
        &cm,
        12500,
        |n| "a**b".to_string() + &rep("c* ", n),
        |o, n| o == p(("a**b".to_string() + &rep("c* ", n)).trim_end()),
    );
    case("link openers and emph closers", &cm, 12500, |n| rep("[ a_", n), |o, n| o == p(&rep("[ a_", n)));
    case("pattern [ (]( repeated", &cm, 20000, |n| rep("[ (](", n), |o, n| o == p(&rep("[ (](", n)));
    case("pattern ![[]() repeated", &cm, 40000, |n| rep("![[]()", n), |o, n| o == p(&rep("![<a href=\"\"></a>", n)));
    assert_eq!(markdown_to_html("**x [a*b**c*](d)", &cm), p("**x <a href=\"d\">a<em>b**c</em></a>"));
    case(
        "nested brackets",
        &cm,
        12500,
        |n| rep("[", n) + "a" + &rep("]", n),
        |o, n| o == p(&(rep("[", n) + "a" + &rep("]", n))),
    );
    case(
        "nested block quotes",
        &cm,
        12500,
        |n| rep("> ", n) + "a",
        |o, n| o == rep("<blockquote>\n", n) + "<p>a</p>\n" + &rep("</blockquote>\n", n),
    );
    case(
        "deeply nested lists",
        &cm,
        250,
        |n| (0..n).map(|x| "  ".repeat(x) + "* a\n").collect(),
        |o, n| {
            o == "<ul>\n".to_string()
                + &rep("<li>a\n<ul>\n", n - 1)
                + "<li>a</li>\n</ul>\n"
                + &rep("</li>\n</ul>\n", n - 1)
        },
    );
    assert_eq!(markdown_to_html("abc\u{0}de\u{0}", &cm), p("abc\u{FFFD}de\u{FFFD}"));
    case(
        "backticks",
        &cm,
        1250,
        |n| (1..n).map(|x| "e".to_string() + &"`".repeat(x)).collect(),
        |o, _| o.starts_with("<p>") && o[3..o.len() - 5].bytes().all(|b| b == b'e' || b == b'`'),
    );
    case("unclosed links A", &cm, 15000, |n| rep("[a](<b", n), |o, n| o == p(&rep("[a](&lt;b", n)));
    case("unclosed links B", &cm, 15000, |n| rep("[a](b", n), |o, n| o == p(&rep("[a](b", n)));
    case(
        "unclosed <!--",
        &cm,
        75000,
        |n| "</".to_string() + &rep("<!--", n),
        |o, n| o == p(&("&lt;/".to_string() + &rep("&lt;!--", n))),
    );
    case(
        "empty lines in deeply nested lists",
        &cm,
        7500,
        |n| rep("- ", n) + "x" + &rep("\n", n),
        |o, _| o.starts_with("<ul>\n<li>\n<ul>") && o.contains("<li>x</li>"),
    );
    case(
        "empty lines in deeply nested lists in blockquote",
        &cm,
        7500,
        |n| "> ".to_string() + &rep("- ", n) + "x\n" + &rep(">\n", n),
        |o, _| o.starts_with("<blockquote>\n<ul>") && o.contains("<li>x</li>"),
    );
    case(
        "emph in deep blockquote",
        &cm,
        25000,
        |n| rep(">", n) + &rep("a*", n),
        |o, n| o.starts_with(&rep("<blockquote>\n", n)) && o.contains("<p>a<em>a</em>a<em>a</em>"),
    );
    case(
        "nested inlines",
        &cm,
        10000,
        |n| rep("*", n) + "a" + &rep("*", n),
        |o, n| o == p(&(rep("<strong>", n / 2) + "a" + &rep("</strong>", n / 2))),
    );
    case(
        "many references",
        &cm,
        10000,
        |n| (0..n).map(|i| format!("[{i}]: u\n")).collect::<String>() + &rep("[0] ", n),
        |o, _| o.starts_with("<p><a href=\"u\">0</a> <a href=\"u\">0</a>"),
    );
    case(
        "reference used many times",
        &cm,
        20000,
        |n| "[a]: /url\n\n".to_string() + &rep("[a] [b] ", n),
        |o, n| o == p(rep("<a href=\"/url\">a</a> [b] ", n).trim_end()),
    );
}

#[test]
fn gfm_cases() {
    let gfm = Options::gfm();
    case(
        "tables",
        &gfm,
        7500,
        |n| rep("aaa\rbbb\n-\x0B\n", n),
        |o, n| {
            o == "<p>aaa</p>\n<table>\n<thead>\n<tr>\n<th>bbb</th>\n</tr>\n</thead>\n<tbody>\n".to_string()
                + &rep("<tr>\n<td>aaa</td>\n</tr>\n<tr>\n<td>bbb</td>\n</tr>\n<tr>\n<td>-\x0B</td>\n</tr>\n", n - 1)
                + "</tbody>\n</table>\n"
        },
    );
    case(
        "wide table, short rows (cells padded)",
        &gfm,
        500,
        |n| rep("|a", n) + "|\n" + &rep("|-", n) + "|\n" + &rep("x\n", n),
        |o, _| o.starts_with("<table>"),
    );
    case("many strikethrough openers", &gfm, 20000, |n| rep("~~a ", n), |o, n| o == p(rep("~~a ", n).trim_end()));
    case(
        "nested strikethrough and emph",
        &gfm,
        10000,
        |n| rep("~~*a ", n) + &rep("b*~~ ", n),
        |o, _| o.contains("<del>"),
    );
    // cmark-gfm links the "www" of "www." (check_domain accepts it, autolink_delim then drops the dot).
    // At the very end "www." is too short for check_domain, so the last one stays text.
    case(
        "many www.",
        &gfm,
        20000,
        |n| rep("www. ", n),
        |o, n| o == p(&(rep("<a href=\"http://www\">www</a>. ", n - 1) + "www.")),
    );
    case("many www without dot", &gfm, 20000, |n| rep("www ", n), |o, n| o == p(rep("www ", n).trim_end()));
    case(
        "many bare URLs",
        &gfm,
        10000,
        |n| rep("http://a.b ", n),
        |o, n| o == p(rep("<a href=\"http://a.b\">http://a.b</a> ", n).trim_end()),
    );
    case("many @ without domain", &gfm, 20000, |n| rep("a@", n), |o, n| o == p(&rep("a@", n)));
    case(
        "email chain",
        &gfm,
        10000,
        |n| rep("a.b@c.d ", n),
        |o, n| o == p(rep("<a href=\"mailto:a.b@c.d\">a.b@c.d</a> ", n).trim_end()),
    );
    case("emails glued by @", &gfm, 10000, |n| rep("a@b.c@", n), |o, _| o.starts_with("<p>a@b.c@"));
    case(
        "task list items",
        &gfm,
        10000,
        |n| rep("- [ ] a\n", n),
        |o, n| o == "<ul>\n".to_string() + &rep("<li><input disabled=\"\" type=\"checkbox\"> a</li>\n", n) + "</ul>\n",
    );
}

#[test]
fn ai_extension_cases() {
    let ai = Options::ai();
    case("many $ openers", &ai, 20000, |n| rep("$a ", n), |o, n| o == p(rep("$a ", n).trim_end()));
    case(
        "unclosed $$ then many $",
        &ai,
        20000,
        |n| "$$".to_string() + &rep("a $ ", n),
        |o, n| o == p(("$$".to_string() + &rep("a $ ", n)).trim_end()),
    );
    case(
        "many $$ spans",
        &ai,
        20000,
        |n| rep("$$a$$ ", n),
        |o, n| o == p(rep("<span class=\"math display\">\\[a\\]</span> ", n).trim_end()),
    );
    case("many \\( openers", &ai, 20000, |n| rep("\\(a ", n), |o, n| o == p(rep("(a ", n).trim_end()));
    case("many \\[ openers", &ai, 20000, |n| rep("\\[a ", n), |o, n| o == p(rep("[a ", n).trim_end()));
    case("many inline math spans", &ai, 20000, |n| rep("$x$ ", n), |o, _| o.contains("math inline"));
    case("CJK emphasis chain", &ai, 10000, |n| rep("**\"가\"**나", n), |o, _| o.contains("<strong>"));
    case("CJK emphasis openers only", &ai, 20000, |n| rep("**가 ", n), |o, n| o == p(rep("**가 ", n).trim_end()));
    case(
        "CJK emphasis mixed punctuation",
        &ai,
        10000,
        |n| rep("가**\"나", n),
        |o, _| o.contains("<strong>&quot;나가</strong>"),
    );
    case(
        "many footnote references",
        &ai,
        10000,
        |n| rep("a[^1] ", n) + "\n\n[^1]: note\n",
        |o, _| o.contains("fnref-1-2"),
    );
    case(
        "many footnote definitions",
        &ai,
        5000,
        |n| {
            (0..n).map(|i| format!("x[^{i}]\n")).collect::<String>()
                + "\n"
                + &(0..n).map(|i| format!("[^{i}]: d{i}\n")).collect::<String>()
        },
        |o, _| o.contains("<section class=\"footnotes\""),
    );
    case("unresolved footnote references", &ai, 20000, |n| rep("[^a] ", n), |o, n| o == p(rep("[^a] ", n).trim_end()));
    case("bare links cut before Korean", &ai, 20000, |n| rep("(www.a.b에", n), |o, _| o.contains("http://www.a.b\""));
    case("url cut before Korean", &ai, 20000, |n| rep("http://ab에", n), |o, _| o.contains("http://ab\""));
    case(
        "bare link then many )",
        &ai,
        20000,
        |n| "www.a.b".to_string() + &rep(")", n) + "에",
        |o, _| o.contains("http://www.a.b\""),
    );
    case("many single tildes", &ai, 20000, |n| rep("1~2 ", n), |o, n| o == p(rep("1~2 ", n).trim_end()));
}

#[test]
fn deep_nesting_does_not_overflow() {
    // 100,000 levels: parse, walk, render, JSON and drop, on the default test thread stack.
    let cm = Options::commonmark();
    let n = 100_000;
    let doc = parse(&(rep(">", n) + " a"), &cm);
    assert_eq!(doc.depth(), n + 2);
    let html = to_html(&doc, &cm);
    assert!(html.starts_with("<blockquote>\n<blockquote>") && html.ends_with("</blockquote>\n"));
    assert_eq!(mdparse::to_json(&doc).matches("block_quote").count(), n);
    drop(doc);
    let doc = parse(&(rep("- ", n) + "x"), &cm);
    assert!(doc.depth() > n);
    assert_eq!(doc.walk().filter(|e| matches!(e, Event::Enter(_))).count(), doc.len());
    let doc = parse(&(rep("*a ", n) + &rep(" a*", n)), &cm);
    assert!(doc.depth() > n);
    let doc = parse(&(rep("[", n) + "a" + &rep("](u)", n)), &cm);
    assert!(to_html(&doc, &cm).contains("<a href=\"u\">"));
}
