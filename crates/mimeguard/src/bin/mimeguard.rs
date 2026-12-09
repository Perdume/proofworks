//! `mimeguard` command line: check, canonicalize, repair and parse
//! `Content-Type` values. Run `mimeguard help`.

use mimeguard::guard::{self, Report};
use mimeguard::python::PyOutcome;
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

const HELP: &str = "\
mimeguard - Content-Type values as browsers, Go and Python read them

usage:
  mimeguard check   [--json] [--escaped] [VALUE...]  what each parser sees; exit 1 if any disagree
  mimeguard headers [--json] [--escaped] VALUE...    the same for several Content-Type headers of one message
  mimeguard canon   [--escaped] [VALUE...]           strict canonical form; exit 1 if any value is refused
  mimeguard repair  [--escaped] VALUE...             the browser's reading of the headers, made strict
  mimeguard parse   [--escaped] [VALUE...]           WHATWG parse: serialization, essence, charset, decoder

Without VALUE, check/canon/parse read one value per line from stdin (raw bytes).
--escaped reads \\xHH, \\t, \\r, \\n and \\\\ in values, for control and non-ASCII bytes.

options:
  --json         check and headers: one JSON object per value (per message for
                 headers): {\"input\", \"ok\", \"browser\", \"go\", \"python\",
                 \"consistent\", \"findings\": [{\"rule\", \"severity\", \"message\", \"parser\"}]}
  --escaped      read escapes in VALUE (see above)
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 the parsers agree / the value is accepted, 1 they disagree or
the value is refused, 2 usage or I/O error
";

fn unescape(s: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i] != b'\\' {
            out.push(s[i]);
            i += 1;
            continue;
        }
        match s.get(i + 1) {
            Some(b'\\') => out.push(b'\\'),
            Some(b't') => out.push(b'\t'),
            Some(b'r') => out.push(b'\r'),
            Some(b'n') => out.push(b'\n'),
            Some(b'x') => {
                let h = s.get(i + 2..i + 4).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok());
                match h {
                    Some(b) => {
                        out.push(b);
                        i += 4;
                        continue;
                    }
                    None => return Err(String::from("bad \\x escape")),
                }
            }
            _ => return Err(String::from("bad escape (use \\\\, \\t, \\r, \\n or \\xHH)")),
        }
        i += 2;
    }
    Ok(out)
}

/// Bytes for a terminal: printable ASCII as is, the rest as \xHH.
fn show(b: &[u8]) -> String {
    let mut s = String::new();
    for &c in b {
        if (0x20..0x7F).contains(&c) && c != b'\\' {
            s.push(c as char);
        } else {
            s.push_str(&format!("\\x{c:02x}"));
        }
    }
    s
}

/// Bytes as a JSON string, each byte one code point (ISO-8859-1).
fn json_str(b: &[u8]) -> String {
    let mut s = String::from("\"");
    for &c in b {
        match c {
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7E => s.push(c as char),
            _ => s.push_str(&format!("\\u{c:04x}")),
        }
    }
    s.push('"');
    s
}

fn json_opt(b: Option<&[u8]>) -> String {
    b.map_or_else(|| String::from("null"), json_str)
}

fn latin1(s: &str) -> Vec<u8> {
    s.chars().map(|c| c as u32 as u8).collect()
}

fn report_json(values: &[&[u8]], r: &Report) -> String {
    let vals: Vec<String> = values.iter().map(|v| json_str(v)).collect();
    let browser = match &r.browser {
        None => String::from("null"),
        Some(m) => format!(
            "{{\"mime\":{},\"essence\":{},\"charset\":{},\"encoding\":{}}}",
            json_str(&m.to_bytes()),
            json_str(m.essence().as_bytes()),
            json_opt(m.charset().map(latin1).as_deref()),
            json_opt(r.browser_encoding.map(|e| e.name().as_bytes())),
        ),
    };
    let go = format!(
        "{{\"ok\":{},\"error\":{},\"mediatype\":{},\"charset\":{}}}",
        r.go.ok(),
        json_opt(r.go.err.map(|e| e.message().as_bytes())),
        json_str(&r.go.mediatype),
        json_opt(r.go.charset()),
    );
    let python = match &r.python {
        PyOutcome::Unmodeled => String::from("\"unmodeled\""),
        PyOutcome::RaisesValueError { content_type } => {
            format!("{{\"content_type\":{},\"charset\":\"raises ValueError\"}}", json_str(content_type))
        }
        PyOutcome::Modeled { content_type, charset } => {
            format!("{{\"content_type\":{},\"charset\":{}}}", json_str(content_type), json_opt(charset.as_deref()))
        }
    };
    let findings: Vec<String> = r
        .findings
        .iter()
        .map(|f| {
            format!(
                "{{\"rule\":\"mimeguard/{}\",\"severity\":\"medium\",\"message\":{},\"parser\":\"{}\"}}",
                f.kind.name(),
                json_str(f.to_string().as_bytes()),
                f.parser.name()
            )
        })
        .collect();
    let input = if vals.len() == 1 { vals[0].clone() } else { format!("[{}]", vals.join(",")) };
    format!(
        "{{\"input\":{input},\"ok\":{},\"values\":[{}],\"browser\":{},\"go\":{},\"python\":{},\"consistent\":{},\"findings\":[{}]}}",
        r.is_consistent(),
        vals.join(","),
        browser,
        go,
        python,
        r.is_consistent(),
        findings.join(",")
    )
}

fn report_text(values: &[&[u8]], r: &Report) -> String {
    let mut s = String::new();
    for v in values {
        s.push_str(&format!("value:   {}\n", show(v)));
    }
    match &r.browser {
        None => s.push_str("browser: no MIME type (the body is sniffed)\n"),
        Some(m) => {
            s.push_str(&format!("browser: {}", show(&m.to_bytes())));
            match (m.charset(), r.browser_encoding) {
                (Some(_), Some(e)) => s.push_str(&format!("  (decodes as {})", e.name())),
                (Some(_), None) => s.push_str("  (unknown charset label: default decoder)"),
                _ => {}
            }
            s.push('\n');
        }
    }
    match r.go.err {
        None => {
            s.push_str(&format!("go:      {}", show(&r.go.mediatype)));
            if let Some(c) = r.go.charset() {
                s.push_str(&format!("  charset={}", show(c)));
            }
            s.push('\n');
        }
        Some(e) => {
            s.push_str(&format!("go:      error \"{}\"", e.message()));
            if !r.go.mediatype.is_empty() {
                s.push_str(&format!(" (media type {})", show(&r.go.mediatype)));
            }
            s.push('\n');
        }
    }
    match &r.python {
        PyOutcome::Unmodeled => s.push_str("python:  not modeled (RFC 2231 charset in an unmodeled codec)\n"),
        PyOutcome::RaisesValueError { content_type } => {
            s.push_str(&format!("python:  {}  get_content_charset() raises ValueError\n", show(content_type)));
        }
        PyOutcome::Modeled { content_type, charset } => {
            s.push_str(&format!("python:  {}", show(content_type)));
            if let Some(c) = charset {
                s.push_str(&format!("  charset={}", show(c)));
            }
            s.push('\n');
        }
    }
    if r.is_consistent() {
        s.push_str("OK      all parsers agree\n");
    } else {
        let f: Vec<String> = r.findings.iter().map(|f| f.to_string()).collect();
        s.push_str(&format!("FLAG    {}\n", f.join(" ")));
    }
    s
}

fn stdin_values() -> io::Result<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    for line in io::stdin().lock().split(b'\n') {
        let mut l = line?;
        if l.last() == Some(&b'\r') {
            l.pop();
        }
        out.push(l);
    }
    Ok(out)
}

fn run() -> Result<ExitCode, String> {
    cli::std_flags(HELP);
    let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let Some(cmd) = args.first().and_then(|a| a.to_str()) else {
        cli::stdin_or_usage(HELP);
        cli::usage_error("missing command");
    };
    let mut json = false;
    let mut escaped = false;
    let mut values: Vec<Vec<u8>> = Vec::new();
    let mut rest = args[1..].iter();
    while let Some(a) = rest.next() {
        match a.to_str() {
            Some("--json") => json = true,
            Some("--escaped") => escaped = true,
            Some("--") => values.extend(rest.by_ref().map(|a| a.as_encoded_bytes().to_vec())),
            Some(o) if o.len() > 2 && o.starts_with("--") => cli::usage_error(format_args!("unknown option '{o}'")),
            _ => values.push(a.as_encoded_bytes().to_vec()),
        }
    }
    if escaped {
        values = values.iter().map(|v| unescape(v)).collect::<Result<_, _>>()?;
    }
    let need_values = |values: &mut Vec<Vec<u8>>| -> Result<(), String> {
        if values.is_empty() {
            cli::stdin_or_usage(HELP);
            *values = stdin_values().map_err(|e| e.to_string())?;
            if escaped {
                *values = values.iter().map(|v| unescape(v)).collect::<Result<_, _>>()?;
            }
        }
        Ok(())
    };
    let mut out = io::stdout().lock();
    let mut failed = false;
    match cmd {
        "help" => {
            print!("{HELP}");
            return Ok(ExitCode::SUCCESS);
        }
        "check" => {
            need_values(&mut values)?;
            for v in &values {
                let r = guard::analyze(v);
                failed |= !r.is_consistent();
                let text = if json { report_json(&[v], &r) + "\n" } else { report_text(&[v], &r) + "\n" };
                out.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
            }
        }
        "headers" => {
            if values.is_empty() {
                return Err(String::from("headers: give the Content-Type values of one message"));
            }
            let vs: Vec<&[u8]> = values.iter().map(|v| v.as_slice()).collect();
            let r = guard::analyze_headers(&vs);
            failed = !r.is_consistent();
            let text = if json { report_json(&vs, &r) + "\n" } else { report_text(&vs, &r) };
            out.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        }
        "canon" => {
            need_values(&mut values)?;
            for v in &values {
                let line = match guard::canonicalize(v) {
                    Ok(c) => format!("{}\n", show(&c)),
                    Err(e) => {
                        failed = true;
                        format!("REFUSED {}: {}\n", e, show(v))
                    }
                };
                out.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
            }
        }
        "repair" => {
            if values.is_empty() {
                return Err(String::from("repair: give the Content-Type values of one message"));
            }
            let vs: Vec<&[u8]> = values.iter().map(|v| v.as_slice()).collect();
            match guard::repair(&vs) {
                Some(r) => {
                    let mut s = format!("{}\n", show(&r.value));
                    for (n, v) in &r.dropped {
                        s.push_str(&format!("dropped {}={}\n", n, show(&latin1(v))));
                    }
                    out.write_all(s.as_bytes()).map_err(|e| e.to_string())?;
                }
                None => {
                    failed = true;
                    out.write_all(b"no MIME type: send application/octet-stream with X-Content-Type-Options: nosniff\n").map_err(|e| e.to_string())?;
                }
            }
        }
        "parse" => {
            need_values(&mut values)?;
            for v in &values {
                let line = match mimeguard::parse_bytes(v) {
                    None => {
                        failed = true;
                        String::from("failure\n")
                    }
                    Some(m) => {
                        let enc = mimeguard::fetch::legacy_extract_encoding(Some(&m));
                        format!(
                            "{}\tessence={}\tcharset={}\tdecoder={}\n",
                            show(&m.to_bytes()),
                            m.essence(),
                            m.charset().map_or_else(|| String::from("-"), |c| show(&latin1(c))),
                            enc.map_or("-", |e| e.name())
                        )
                    }
                };
                out.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
            }
        }
        other => cli::usage_error(format_args!("unknown command '{other}'")),
    }
    Ok(if failed { ExitCode::FAILURE } else { ExitCode::SUCCESS })
}

fn main() -> ExitCode {
    match run() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("mimeguard: {e}");
            ExitCode::from(2)
        }
    }
}
