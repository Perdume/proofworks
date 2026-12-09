//! `textmeasure`: count text the way each program counts it.

use std::io::{IsTerminal, Read, Write};
use std::process::exit;
use std::time::Instant;

use textmeasure::{Finding, Kind, Options, Unit, compat, fit, graphemes, measure, scan, width};

const NAME: &str = "textmeasure";
const VERSION: &str = env!("CARGO_PKG_VERSION");

const USAGE: &str = "\
textmeasure: count text the way each program counts it (Unicode 17.0)

usage:
  textmeasure [count] [OPTIONS] [TEXT...]
      Length of each TEXT in every unit: UTF-8 bytes (Rust/Go len, MySQL
      LENGTH), UTF-16 code units (JavaScript .length, HTML maxlength, Java,
      C#), code points (Python len, PostgreSQL char_length), grapheme clusters
      (what a reader counts), terminal cells. With --unit U --max N, exit 1 if
      a TEXT is longer than N in U.
  textmeasure graphemes [OPTIONS] [TEXT...]
      Each grapheme cluster of TEXT with its code points, offsets and width.
  textmeasure scan [OPTIONS] [TEXT...]
      Characters a reader cannot see or that change what they see: bidi
      controls, tag characters (and the ASCII they hide), variation selectors,
      zero-width and other invisible characters, controls, unusual spaces,
      private use, noncharacters, unassigned. Emoji parts are not reported.
      Exit 1 if anything is found.
  textmeasure fit --unit U --max N [OPTIONS] [TEXT...]
      The longest start of TEXT at most N long in U, cut between grapheme
      clusters (never inside an emoji, accent or Hangul syllable). Prints the
      kept text. Exit 1 if TEXT had to be cut.

input: each TEXT argument is one text, exactly as given. Without TEXT, -f FILE
(repeatable, '-' for stdin) or standard input is one text, line breaks
included ('echo' adds one; use printf '%s' or an argument), unless --lines
makes every non-blank line a text.

options:
  -f, --file FILE     read a text from FILE ('-' = standard input)
  --lines             one text per line of the files or standard input
  --unit U            utf8, utf16, code_points, graphemes or width
                      (aliases: bytes, js, chars, python, cells)
  --max N             the limit for --unit
  --ambiguous-wide    East Asian Ambiguous characters (①, ★, °, Greek,
                      Cyrillic, box drawing) take two cells, as in CJK
                      terminals and fonts
  --json              one JSON object per text, one line each
  -h, --help          this help
  -V, --version       version

exit status: 0 ok, 1 over the limit (count), something found (scan) or cut
(fit), 2 usage or I/O error

maintainer commands (see crates/textmeasure/Makefile):
  textmeasure conformance GraphemeBreakTest.txt
  textmeasure selftest CORPUS ICU WCWIDTH   compare with recorded oracle output
  textmeasure bench [--quick] [--min-rate MB_PER_S]
";

fn usage_error(msg: impl std::fmt::Display) -> ! {
    eprintln!("{NAME}: {msg}");
    eprintln!("Try '{NAME} --help'.");
    exit(2)
}

fn fatal(msg: impl std::fmt::Display) -> ! {
    eprintln!("{NAME}: {msg}");
    exit(2)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Cmd {
    Count,
    Graphemes,
    Scan,
    Fit,
}

struct Args {
    cmd: Cmd,
    texts: Vec<String>,
    files: Vec<String>,
    lines: bool,
    unit: Option<Unit>,
    max: Option<usize>,
    opts: Options,
    json: bool,
}

fn parse(argv: Vec<String>) -> Args {
    let mut it = argv.into_iter().peekable();
    let cmd = match it.peek().map(String::as_str) {
        Some("count") => Cmd::Count,
        Some("graphemes") => Cmd::Graphemes,
        Some("scan") => Cmd::Scan,
        Some("fit") => Cmd::Fit,
        _ => Cmd::Count,
    };
    if matches!(it.peek().map(String::as_str), Some("count" | "graphemes" | "scan" | "fit")) {
        it.next();
    }
    let mut a = Args {
        cmd,
        texts: Vec::new(),
        files: Vec::new(),
        lines: false,
        unit: None,
        max: None,
        opts: Options::default(),
        json: false,
    };
    while let Some(arg) = it.next() {
        let mut value =
            |name: &str| it.next().unwrap_or_else(|| usage_error(format_args!("option '{name}' needs a value")));
        match arg.as_str() {
            "--" => {
                a.texts.extend(it.by_ref());
                break;
            }
            "-f" | "--file" => a.files.push(value(&arg)),
            "--lines" => a.lines = true,
            "--json" => a.json = true,
            "--ambiguous-wide" => a.opts.ambiguous_wide = true,
            "--unit" => {
                let v = value("--unit");
                a.unit = Some(Unit::from_name(&v).unwrap_or_else(|| {
                    usage_error(format_args!("unknown unit '{v}' (utf8, utf16, code_points, graphemes, width)"))
                }));
            }
            "--max" => {
                let v = value("--max");
                a.max = Some(
                    v.parse().unwrap_or_else(|_| usage_error(format_args!("--max needs a whole number, not '{v}'"))),
                );
            }
            s if s.starts_with('-') && s.len() > 1 => usage_error(format_args!("unknown option '{s}'")),
            _ => a.texts.push(arg),
        }
    }
    match (a.cmd, a.unit, a.max) {
        (Cmd::Fit, None, _) | (Cmd::Fit, _, None) => usage_error("fit needs --unit U and --max N"),
        (_, Some(_), None) => usage_error("--unit needs --max N"),
        (_, None, Some(_)) => usage_error("--max needs --unit U"),
        (Cmd::Graphemes | Cmd::Scan, Some(_), _) => usage_error("--unit and --max go with count or fit"),
        _ => {}
    }
    if !a.texts.is_empty() && !a.files.is_empty() {
        usage_error("give TEXT arguments or -f FILE, not both");
    }
    if a.lines && !a.texts.is_empty() {
        usage_error("--lines splits files or standard input, not TEXT arguments");
    }
    a
}

/// (label for JSON `input`, text)
fn inputs(a: &Args) -> Vec<(String, String)> {
    if !a.texts.is_empty() {
        return a.texts.iter().map(|t| (t.clone(), t.clone())).collect();
    }
    let mut sources: Vec<(String, Vec<u8>)> = Vec::new();
    let files = if a.files.is_empty() { vec!["-".to_string()] } else { a.files.clone() };
    for f in files {
        let bytes = if f == "-" {
            if std::io::stdin().is_terminal() {
                eprint!("{USAGE}");
                exit(2);
            }
            let mut v = Vec::new();
            std::io::stdin()
                .lock()
                .read_to_end(&mut v)
                .unwrap_or_else(|e| fatal(format_args!("cannot read standard input: {e}")));
            v
        } else {
            std::fs::read(&f).unwrap_or_else(|e| fatal(format_args!("{f}: {e}")))
        };
        sources.push((f, bytes));
    }
    let mut out = Vec::new();
    for (name, bytes) in sources {
        let text = match String::from_utf8(bytes) {
            Ok(t) => t,
            Err(e) => {
                let label = if name == "-" { "standard input" } else { &name };
                fatal(format_args!(
                    "{label} is not UTF-8 (first invalid byte at offset {})",
                    e.utf8_error().valid_up_to()
                ))
            }
        };
        if a.lines {
            for line in text.lines() {
                let line = line.strip_suffix('\r').unwrap_or(line);
                if !line.trim().is_empty() {
                    out.push((line.to_string(), line.to_string()));
                }
            }
        } else {
            let label = if a.files.is_empty() { text.clone() } else { name };
            out.push((label, text));
        }
    }
    out
}

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\u{2028}' => o.push_str("\\u2028"),
            '\u{2029}' => o.push_str("\\u2029"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// The text quoted for a terminal, with the characters `scan` reports and
/// controls shown as \u{...} escapes.
fn shown(s: &str) -> String {
    let hidden: Vec<usize> = scan(s).iter().filter(|f| f.kind != Kind::Space).map(|f| f.byte).collect();
    let mut o = String::from("\"");
    for (i, c) in s.char_indices() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if hidden.binary_search(&i).is_ok() => o.push_str(&format!("\\u{{{:X}}}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// `s` padded with spaces to `cells` terminal cells (measured by this crate).
fn pad(s: &str, cells: usize, opts: &Options) -> String {
    let w = textmeasure::width_ignoring_controls(s, opts);
    format!("{s}{}", " ".repeat(cells.saturating_sub(w)))
}

fn u_plus(c: char) -> String {
    format!("U+{:04X}", c as u32)
}

fn finding_message(f: &Finding) -> String {
    let what = match f.kind {
        Kind::Bidi => "bidi control: reorders the text around it",
        Kind::Tag => "tag character: invisible ASCII",
        Kind::VariationSelector => "variation selector outside an emoji",
        Kind::Invisible => "invisible character",
        Kind::Control => "control character",
        Kind::Space => "space other than U+0020",
        Kind::PrivateUse => "private use: no standard glyph",
        Kind::Noncharacter => "noncharacter",
        Kind::Unassigned => "unassigned in Unicode 17.0",
    };
    match textmeasure::name(f.ch) {
        Some(n) => format!("{} {n}: {what}", u_plus(f.ch)),
        None => format!("{}: {what}", u_plus(f.ch)),
    }
}

fn severity(k: Kind) -> &'static str {
    match k {
        Kind::Bidi | Kind::Tag => "high",
        Kind::Invisible | Kind::Control | Kind::VariationSelector => "medium",
        _ => "low",
    }
}

fn finding_json(f: &Finding) -> String {
    format!(
        "{{\"rule\":{},\"severity\":\"{}\",\"message\":{},\"code_point\":\"{}\",\"index\":{},\"utf16\":{},\"byte\":{}}}",
        json_str(&format!("{NAME}/{}", f.kind.name().replace('_', "-"))),
        severity(f.kind),
        json_str(&finding_message(f)),
        u_plus(f.ch),
        f.index,
        f.utf16,
        f.byte
    )
}

fn opt_num(v: Option<usize>) -> String {
    v.map_or("null".to_string(), |n| n.to_string())
}

fn cmd_count(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let m = measure(text, &a.opts);
    let hidden = scan(text);
    let limit = a.unit.zip(a.max);
    let over = limit.and_then(|(u, max)| {
        let v = m.get(u);
        match v {
            Some(v) if v <= max => None,
            _ => Some((u, max, v)),
        }
    });
    if a.json {
        let mut s = format!(
            "{{\"input\":{},\"ok\":{},\"utf8\":{},\"utf16\":{},\"code_points\":{},\"graphemes\":{},\"width\":{},\"width_ignoring_controls\":{},\"line_breaks\":{},\"hidden\":{}",
            json_str(label),
            over.is_none(),
            m.utf8,
            m.utf16,
            m.code_points,
            m.graphemes,
            opt_num(m.width),
            m.width_ignoring_controls,
            m.line_breaks,
            hidden.len()
        );
        if let Some((u, max)) = limit {
            s.push_str(&format!(",\"limit\":{{\"unit\":\"{}\",\"max\":{max}}}", u.name()));
        }
        s.push_str(",\"findings\":[");
        if let Some((u, max, v)) = over {
            let msg = match v {
                Some(v) => format!("{} {v} is over {max} by {}", u.name(), v - max),
                None => format!("{} cannot be measured (control characters)", u.name()),
            };
            s.push_str(&format!(
                "{{\"rule\":\"{NAME}/over-limit\",\"severity\":\"high\",\"message\":{},\"unit\":\"{}\",\"max\":{max},\"length\":{}}}",
                json_str(&msg),
                u.name(),
                opt_num(v)
            ));
        }
        s.push_str("]}");
        let _ = writeln!(out, "{s}");
    } else {
        let mut lines = vec![
            format!("text         {}", shown(text)),
            format!("utf8         {:<5} bytes (Rust/Go len, MySQL LENGTH, Content-Length)", m.utf8),
            format!("utf16        {:<5} code units (JavaScript .length, HTML maxlength, Java, C#)", m.utf16),
            format!("code_points  {:<5} (Python len, PostgreSQL char_length, MySQL CHAR_LENGTH)", m.code_points),
            format!("graphemes    {:<5} characters as a reader sees them", m.graphemes),
        ];
        lines.push(match m.width {
            Some(w) => format!("width        {w:<5} terminal cells"),
            None => {
                format!("width        -     has control characters; {} cells without them", m.width_ignoring_controls)
            }
        });
        if m.line_breaks > 0 {
            lines.push(format!("line_breaks  {:<5} (a browser form submits each as CRLF)", m.line_breaks));
        }
        if !hidden.is_empty() {
            lines.push(format!(
                "hidden       {:<5} invisible, bidi or control characters (textmeasure scan)",
                hidden.len()
            ));
        }
        if let Some((u, max)) = limit {
            lines.push(match over {
                None => format!("limit        ok    {} {} <= {max}", u.name(), opt_num(m.get(u))),
                Some((_, _, Some(v))) => format!("limit        OVER  {} {v} > {max} by {}", u.name(), v - max),
                Some((_, _, None)) => {
                    format!("limit        OVER  {} cannot be measured (control characters)", u.name())
                }
            });
        }
        let _ = writeln!(out, "{}", lines.join("\n"));
    }
    over.is_none()
}

fn cmd_graphemes(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let mut items = Vec::new();
    let mut human = Vec::new();
    let (mut byte, mut utf16) = (0usize, 0usize);
    for (i, g) in graphemes(text).enumerate() {
        let cps: Vec<String> = g.chars().map(u_plus).collect();
        let w = width(g, &a.opts);
        if a.json {
            items.push(format!(
                "{{\"text\":{},\"code_points\":[{}],\"byte\":{byte},\"utf16\":{utf16},\"width\":{}}}",
                json_str(g),
                cps.iter().map(|c| format!("\"{c}\"")).collect::<Vec<_>>().join(","),
                opt_num(w)
            ));
        } else {
            human.push(format!(
                "{:>4}  {} {:<4} {}",
                i + 1,
                pad(&shown(g), 14, &a.opts),
                w.map_or("-".into(), |w| format!("w{w}")),
                cps.join(" ")
            ));
        }
        byte += g.len();
        utf16 += g.encode_utf16().count();
    }
    if a.json {
        let _ = writeln!(
            out,
            "{{\"input\":{},\"ok\":true,\"graphemes\":[{}],\"findings\":[]}}",
            json_str(label),
            items.join(",")
        );
    } else {
        let _ = writeln!(out, "{}", human.join("\n"));
    }
    true
}

fn cmd_scan(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let found = scan(text);
    let hidden = textmeasure::hidden_tag_text(text);
    if a.json {
        let f: Vec<String> = found.iter().map(finding_json).collect();
        let _ = writeln!(
            out,
            "{{\"input\":{},\"ok\":{},\"hidden_tag_text\":{},\"findings\":[{}]}}",
            json_str(label),
            found.is_empty(),
            hidden.as_deref().map_or("null".into(), json_str),
            f.join(",")
        );
    } else if found.is_empty() {
        let _ = writeln!(out, "{}: nothing hidden", shown(label));
    } else {
        for f in &found {
            let _ = writeln!(
                out,
                "{:<18} {} (index {}, utf16 {}, byte {})",
                f.kind.name(),
                finding_message(f),
                f.index,
                f.utf16,
                f.byte
            );
        }
        if let Some(h) = hidden {
            let _ = writeln!(out, "hidden tag text    {}", json_str(&h));
        }
    }
    found.is_empty()
}

fn cmd_fit(a: &Args, label: &str, text: &str, out: &mut impl Write) -> bool {
    let (unit, max) = (a.unit.unwrap(), a.max.unwrap());
    let f = fit(text, unit, max, &a.opts);
    let kept = &text[..f.end];
    if a.json {
        let _ = writeln!(
            out,
            "{{\"input\":{},\"ok\":{},\"unit\":\"{}\",\"max\":{max},\"kept\":{},\"length\":{},\"end_byte\":{},\"end_utf16\":{},\"end_index\":{},\"dropped_graphemes\":{},\"stopped_at_control\":{},\"findings\":[]}}",
            json_str(label),
            f.complete,
            unit.name(),
            json_str(kept),
            f.length,
            f.end,
            kept.encode_utf16().count(),
            kept.chars().count(),
            textmeasure::grapheme_count(&text[f.end..]),
            f.stopped_at_control
        );
    } else {
        let _ = writeln!(out, "{kept}");
    }
    f.complete
}

fn conformance(path: &str) -> i32 {
    let text = std::fs::read_to_string(path).unwrap_or_else(|e| fatal(format_args!("{path}: {e}")));
    let (mut n, mut bad) = (0, 0);
    for line in text.lines() {
        let body = line.split('#').next().unwrap_or("").trim();
        if body.is_empty() {
            continue;
        }
        let mut expected: Vec<String> = Vec::new();
        let mut cur = String::new();
        for tok in body.split_whitespace() {
            match tok {
                "÷" => {
                    if !cur.is_empty() {
                        expected.push(std::mem::take(&mut cur));
                    }
                }
                "×" => {}
                h => match u32::from_str_radix(h, 16).ok().and_then(char::from_u32) {
                    Some(c) => cur.push(c),
                    None => fatal(format_args!("{path}: bad code point '{h}'")),
                },
            }
        }
        let s = expected.concat();
        let got: Vec<&str> = graphemes(&s).collect();
        n += 1;
        if got != expected {
            bad += 1;
            println!("FAIL {body}");
        }
    }
    println!("conformance: {}/{n} GraphemeBreakTest cases", n - bad);
    if bad == 0 && n > 0 { 0 } else { 1 }
}

fn decode_hex(line: &str) -> Option<String> {
    line.split_whitespace().map(|h| u32::from_str_radix(h, 16).ok().and_then(char::from_u32)).collect()
}

/// Compares against recorded oracle output (research/textmeasure/oracle/live.sh).
fn selftest(corpus: &str, icu: &str, wcw: &str) -> i32 {
    let read = |p: &str| std::fs::read_to_string(p).unwrap_or_else(|e| fatal(format_args!("{p}: {e}")));
    let (c, i, w) = (read(corpus), read(icu), read(wcw));
    let (c, i, w): (Vec<&str>, Vec<&str>, Vec<&str>) = (c.lines().collect(), i.lines().collect(), w.lines().collect());
    if c.len() != i.len() || c.len() != w.len() {
        fatal("selftest: the three files have different line counts");
    }
    let narrow = Options::default();
    let wide = Options { ambiguous_wide: true };
    let (mut gbad, mut wbad, mut corrected) = (0, 0, 0);
    for k in 0..c.len() {
        let s = decode_hex(c[k]).unwrap_or_else(|| fatal(format_args!("{corpus}:{}: bad line", k + 1)));
        let seg: Vec<String> = graphemes(&s).map(|g| g.chars().count().to_string()).collect();
        if seg.join(" ") != i[k] {
            gbad += 1;
            if gbad <= 10 {
                println!("grapheme {}: ours {} icu {}", c[k], seg.join(" "), i[k]);
            }
        }
        let ours = format!(
            "{} {} {}",
            compat::wcswidth(&s, &narrow),
            compat::wcswidth(&s, &wide),
            compat::wcswidth_ignoring_controls(&s, &narrow)
        );
        if ours != w[k] {
            wbad += 1;
            if wbad <= 10 {
                println!("wcswidth {}: ours {ours} wcwidth {}", c[k], w[k]);
            }
        }
        if width(&s, &narrow).map_or(-1, |v| v as i64) != compat::wcswidth(&s, &narrow) {
            corrected += 1;
        }
    }
    println!(
        "selftest: {} strings; graphemes differ from Intl.Segmenter: {gbad}; wcswidth differs from Python wcwidth: {wbad}; width corrections (ZWJ, VS15): {corrected}",
        c.len()
    );
    if gbad == 0 && wbad == 0 { 0 } else { 1 }
}

fn bench(args: &[String]) -> i32 {
    let quick = args.iter().any(|a| a == "--quick");
    let min_rate: f64 = match args.iter().position(|a| a == "--min-rate") {
        Some(p) => {
            args.get(p + 1).and_then(|v| v.parse().ok()).unwrap_or_else(|| usage_error("--min-rate needs a number"))
        }
        None => 0.0,
    };
    let sample = "Hello, 세계! 👨‍👩‍👧 café नमस्ते 🇰🇷 漢字 ①★ e\u{301} ";
    let text: String = sample.repeat(if quick { 4_000 } else { 40_000 });
    let mb = text.len() as f64 / 1e6;
    let o = Options::default();
    let mut worst = f64::MAX;
    for (name, f) in [
        ("graphemes", &(|s: &str| textmeasure::grapheme_count(s)) as &dyn Fn(&str) -> usize),
        ("width", &|s: &str| width(s, &o).unwrap_or(0)),
        ("measure", &|s: &str| measure(s, &o).graphemes),
        ("scan", &|s: &str| scan(s).len()),
    ] {
        let t = Instant::now();
        let mut reps = 0;
        let mut sink = 0;
        while t.elapsed().as_secs_f64() < if quick { 0.15 } else { 1.0 } {
            sink += f(&text);
            reps += 1;
        }
        let rate = mb * reps as f64 / t.elapsed().as_secs_f64();
        worst = worst.min(rate);
        println!("bench {name:<10} {rate:>8.1} MB/s ({sink} items)");
    }
    if worst < min_rate {
        println!("bench: slowest {worst:.1} MB/s is under the floor {min_rate} MB/s");
        return 1;
    }
    0
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    for a in &argv {
        if a == "--" {
            break;
        }
        if a == "-h" || a == "--help" {
            print!("{USAGE}");
            exit(0);
        }
        if a == "-V" || a == "--version" {
            println!("{NAME} {VERSION}");
            exit(0);
        }
    }
    match argv.first().map(String::as_str) {
        Some("conformance") => match argv.get(1) {
            Some(p) => exit(conformance(p)),
            None => usage_error("conformance needs GraphemeBreakTest.txt"),
        },
        Some("selftest") => match argv.get(1..4) {
            Some([c, i, w]) => exit(selftest(c, i, w)),
            _ => usage_error("selftest needs CORPUS ICU WCWIDTH"),
        },
        Some("bench") => exit(bench(&argv[1..])),
        _ => {}
    }
    let a = parse(argv);
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::new(stdout.lock());
    let mut all_ok = true;
    let inputs = inputs(&a);
    for (k, (label, text)) in inputs.iter().enumerate() {
        if k > 0 && !a.json && matches!(a.cmd, Cmd::Count | Cmd::Graphemes) {
            let _ = writeln!(out);
        }
        let ok = match a.cmd {
            Cmd::Count => cmd_count(&a, label, text, &mut out),
            Cmd::Graphemes => cmd_graphemes(&a, label, text, &mut out),
            Cmd::Scan => cmd_scan(&a, label, text, &mut out),
            Cmd::Fit => cmd_fit(&a, label, text, &mut out),
        };
        all_ok &= ok;
    }
    if out.flush().is_err() {
        exit(2);
    }
    exit(if all_ok { 0 } else { 1 });
}
