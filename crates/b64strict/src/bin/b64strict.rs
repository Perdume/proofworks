//! b64strict command-line tool. Run `b64strict help`.

use b64strict::lint::{self, Issue};
use b64strict::model::Model;
use b64strict::{Alphabet, Codec, Padding};
use std::io::{Read, Write};
use std::process::ExitCode;

#[path = "../cli_std.rs"]
mod cli;

const HELP: &str = "\
b64strict - canonical base64, and how everyone else reads it

usage:
  b64strict encode  [CODEC] [--ct] [FILE]      bytes -> canonical base64 (stdin if no FILE)
  b64strict decode  [CODEC] [--ct] [FILE]      canonical base64 -> bytes; anything else is an
                                               error naming the rule and offset (one final
                                               newline of the input is ignored)
  b64strict check   [CODEC] INPUT...           exit 0 if every INPUT is canonical (under CODEC,
                                               or under some codec if none is given)
  b64strict lint    [--only M,..] INPUT        issues, and every decoder's reading of INPUT
  b64strict variants [--only M,..] INPUT       one-byte edits of INPUT each decoder still reads
                                               as the same bytes (malleability)
  b64strict jws     TOKEN                      JWS/JWT compact token: canonical segments?
                                               signature malleability per base64url decoder
  b64strict canon   --from MODEL [CODEC] INPUT what MODEL reads, re-encoded canonically
  b64strict models                             the decoder models
  b64strict matrix                             the leniency matrix (LENIENCY.md)

CODEC: --url (URL-safe alphabet), --no-pad (no '=' padding); default standard, padded.
INPUT: a command-line argument taken byte for byte; with -e, the escapes \\n \\r \\t \\\\ \\xNN
       are expanded; with --file PATH, the file's exact bytes.

options:
  -h, --help     print this help
  -V, --version  print the version

exit status: 0 ok / canonical, 1 rejected / findings, 2 usage or I/O error
";

struct Opts {
    codec: Option<Codec>,
    ct: bool,
    escaped: bool,
    only: Option<Vec<Model>>,
    from: Option<Model>,
    files: Vec<String>,
    args: Vec<Vec<u8>>,
}

fn usage(msg: &str) -> ExitCode {
    cli::usage_error(msg)
}

#[cfg(unix)]
fn os_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    s.as_bytes().to_vec()
}
#[cfg(not(unix))]
fn os_bytes(s: &std::ffi::OsStr) -> Vec<u8> {
    s.to_string_lossy().into_owned().into_bytes()
}

fn unescape(s: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] != b'\\' {
            out.push(s[i]);
            i += 1;
            continue;
        }
        match s.get(i + 1) {
            Some(b'n') => out.push(b'\n'),
            Some(b'r') => out.push(b'\r'),
            Some(b't') => out.push(b'\t'),
            Some(b'\\') => out.push(b'\\'),
            Some(b'x') => {
                let h = s.get(i + 2..i + 4).ok_or("truncated \\x escape")?;
                let h = std::str::from_utf8(h).map_err(|_| "bad \\x escape")?;
                out.push(u8::from_str_radix(h, 16).map_err(|_| "bad \\x escape")?);
                i += 2;
            }
            _ => return Err("unknown escape (use \\n \\r \\t \\\\ \\xNN)".into()),
        }
        i += 2;
    }
    Ok(out)
}

fn parse(args: Vec<std::ffi::OsString>) -> Result<Opts, String> {
    let mut o = Opts { codec: None, ct: false, escaped: false, only: None, from: None, files: vec![], args: vec![] };
    let (mut url, mut nopad) = (false, false);
    let mut it = args.into_iter();
    let mut raw: Vec<Vec<u8>> = vec![];
    let mut dashdash = false;
    while let Some(a) = it.next() {
        let s = a.to_string_lossy().into_owned();
        const OPTS: [&str; 8] = ["--", "--url", "--no-pad", "--ct", "-e", "--file", "--only", "--from"];
        if dashdash || !OPTS.contains(&s.as_str()) {
            // Anything that is not one of the options is input, so base64url strings that
            // start with '-' need no quoting.
            if !dashdash
                && s.starts_with("--")
                && s.len() > 2
                && s[2..].bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            {
                return Err(format!("unknown option {s} (put -- before an INPUT that looks like an option)"));
            }
            raw.push(os_bytes(&a));
            continue;
        }
        match s.as_str() {
            "--" => dashdash = true,
            "--url" => url = true,
            "--no-pad" => nopad = true,
            "--ct" => o.ct = true,
            "-e" => o.escaped = true,
            "--file" => o.files.push(it.next().ok_or("--file needs a path")?.to_string_lossy().into_owned()),
            "--only" => {
                let v = it.next().ok_or("--only needs a list")?.to_string_lossy().into_owned();
                let ms: Result<Vec<Model>, String> =
                    v.split(',').map(|n| Model::from_name(n).ok_or(format!("unknown model {n:?}"))).collect();
                o.only = Some(ms?);
            }
            "--from" => {
                let v = it.next().ok_or("--from needs a model")?.to_string_lossy().into_owned();
                o.from = Some(Model::from_name(&v).ok_or(format!("unknown model {v:?} (see b64strict models)"))?);
            }
            _ => unreachable!(),
        }
    }
    if url || nopad {
        o.codec = Some(Codec::new(
            if url { Alphabet::UrlSafe } else { Alphabet::Standard },
            if nopad { Padding::Forbidden } else { Padding::Required },
        ));
    }
    for r in raw {
        o.args.push(if o.escaped { unescape(&r)? } else { r });
    }
    Ok(o)
}

fn read_input(path: Option<&[u8]>) -> std::io::Result<Vec<u8>> {
    let mut v = Vec::new();
    match path {
        None | Some(b"-") => {
            cli::stdin_or_usage(HELP);
            std::io::stdin().read_to_end(&mut v)?;
        }
        Some(p) => v = std::fs::read(String::from_utf8_lossy(p).as_ref())?,
    }
    Ok(v)
}

/// The inputs given as arguments and files.
fn inputs(o: &Opts) -> std::io::Result<Vec<Vec<u8>>> {
    let mut v = o.args.clone();
    for f in &o.files {
        v.push(std::fs::read(f)?);
    }
    Ok(v)
}

fn show(b: &[u8]) -> String {
    let mut s = String::from("\"");
    for &c in b {
        match c {
            b'\n' => s.push_str("\\n"),
            b'\r' => s.push_str("\\r"),
            b'\t' => s.push_str("\\t"),
            b'"' => s.push_str("\\\""),
            b'\\' => s.push_str("\\\\"),
            0x20..=0x7e => s.push(c as char),
            _ => s.push_str(&format!("\\x{c:02x}")),
        }
    }
    s.push('"');
    s
}

fn show_bytes(b: &Option<Vec<u8>>) -> String {
    match b {
        None => "rejected".into(),
        Some(b) if b.is_empty() => "\"\" (empty)".into(),
        Some(b) => {
            let hex: String = b.iter().take(24).map(|x| format!("{x:02x}")).collect();
            let more = if b.len() > 24 { "…" } else { "" };
            let text = b.iter().all(|&c| (0x20..0x7f).contains(&c));
            let n = if b.len() == 1 { "1 byte".to_string() } else { format!("{} bytes", b.len()) };
            if text { format!("{} ({n})", show(b)) } else { format!("{hex}{more} ({n})") }
        }
    }
}

fn model_list(ms: &[Model]) -> String {
    ms.iter().map(|m| m.name()).collect::<Vec<_>>().join(", ")
}

fn main() -> ExitCode {
    cli::std_flags(HELP);
    let mut args = std::env::args_os().skip(1);
    let Some(cmd) = args.next() else {
        cli::stdin_or_usage(HELP);
        return usage("no command");
    };
    let cmd = cmd.to_string_lossy().into_owned();
    let o = match parse(args.collect()) {
        Ok(o) => o,
        Err(e) => return usage(&e),
    };
    let r = match cmd.as_str() {
        "encode" => encode(&o),
        "decode" => decode(&o),
        "check" => check(&o),
        "lint" => lint_cmd(&o),
        "variants" => variants(&o),
        "jws" | "jwt" => jws(&o),
        "canon" => canon(&o),
        "matrix" => {
            print!("{}", lint::leniency_markdown());
            Ok(true)
        }
        "models" => {
            for m in Model::ALL {
                println!("{:<18} {:<48} {}", m.name(), m.call(), m.runtime());
            }
            Ok(true)
        }
        "help" | "--help" | "-h" => {
            print!("{HELP}");
            Ok(true)
        }
        _ => return usage(&format!("unknown command {cmd:?}")),
    };
    match r {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("b64strict: {e}");
            ExitCode::from(2)
        }
    }
}

type R = Result<bool, String>;

fn encode(o: &Opts) -> R {
    let c = o.codec.unwrap_or(b64strict::STANDARD);
    let data = read_input(o.args.first().map(|v| &v[..])).map_err(|e| e.to_string())?;
    let s = if o.ct { c.encode_ct(&data) } else { c.encode(&data) };
    println!("{s}");
    Ok(true)
}

fn decode(o: &Opts) -> R {
    let c = o.codec.unwrap_or(b64strict::STANDARD);
    let mut data = read_input(o.args.first().map(|v| &v[..])).map_err(|e| e.to_string())?;
    if data.ends_with(b"\r\n") {
        data.truncate(data.len() - 2);
    } else if data.ends_with(b"\n") {
        data.pop();
    }
    let r = if o.ct { c.decode_ct(&data) } else { c.decode(&data) };
    match r {
        Ok(b) => {
            std::io::stdout().write_all(&b).map_err(|e| e.to_string())?;
            Ok(true)
        }
        Err(e) => {
            eprintln!("b64strict: {}: {e}", c.name());
            Ok(false)
        }
    }
}

fn check(o: &Opts) -> R {
    let ins = inputs(o).map_err(|e| e.to_string())?;
    if ins.is_empty() {
        return Err("check needs at least one INPUT".into());
    }
    let mut all = true;
    for s in &ins {
        let codecs: Vec<Codec> = match o.codec {
            Some(c) => vec![c],
            None => b64strict::ALL.to_vec(),
        };
        let ok: Vec<&str> = codecs.iter().filter(|c| c.is_canonical(s)).map(|c| c.name()).collect();
        if ok.is_empty() {
            all = false;
            let c = codecs[0];
            let e = c.validate(s).unwrap_err();
            println!("{}: not canonical ({}: {e})", show(s), c.name());
        } else {
            println!("{}: canonical ({})", show(s), ok.join(", "));
        }
    }
    Ok(all)
}

fn one_input(o: &Opts) -> Result<Vec<u8>, String> {
    let mut ins = inputs(o).map_err(|e| e.to_string())?;
    if ins.len() != 1 {
        return Err("give exactly one INPUT".into());
    }
    Ok(ins.remove(0))
}

fn lint_cmd(o: &Opts) -> R {
    let s = one_input(o)?;
    let rep = lint::lint(&s);
    println!("input: {} ({} bytes)", show(&s), s.len());
    let ok: Vec<&str> = rep.strict.iter().filter(|(_, r)| r.is_ok()).map(|(c, _)| c.name()).collect();
    if ok.is_empty() {
        println!("strict: not canonical under any codec");
        for (c, r) in &rep.strict {
            if let Err(e) = r {
                println!("    {:<16} {e}", c.name());
            }
        }
    } else {
        println!("strict: canonical ({})", ok.join(", "));
    }
    if !rep.issues.is_empty() {
        println!("issues:");
        for i in &rep.issues {
            println!("    {:<21} {i}", i.code());
        }
    }
    let groups: Vec<_> = rep
        .groups()
        .into_iter()
        .map(|(b, ms)| {
            let ms: Vec<Model> = ms.into_iter().filter(|m| o.only.as_ref().is_none_or(|v| v.contains(m))).collect();
            (b, ms)
        })
        .filter(|(_, ms)| !ms.is_empty())
        .collect();
    println!("read {} way{}:", groups.len(), if groups.len() == 1 { "" } else { "s" });
    for (b, ms) in &groups {
        println!("    {:<40} {}", show_bytes(b), model_list(ms));
    }
    let accepted: Vec<&Option<Vec<u8>>> = groups.iter().map(|(b, _)| b).filter(|b| b.is_some()).collect();
    Ok(!ok.is_empty() && accepted.len() <= 1 && rep.issues.iter().all(|i| matches!(i, Issue::Unpadded)))
}

fn describe_edit(s: &[u8], kind: &str, i: usize, b: u8) -> String {
    let c = show(&[b]);
    match kind {
        "sub" => format!("offset {i}: {} -> {c}", show(&[s[i]])),
        "ins" => format!("insert {c} at offset {i}"),
        _ => format!("delete {} at offset {i}", show(&[s[i]])),
    }
}

/// Up to `k` example edits that `m` reads as the same bytes.
fn examples(s: &[u8], m: Model, k: usize) -> Vec<String> {
    let Some(t) = m.decode(s) else { return vec![] };
    let mut out = vec![];
    let same = |v: &[u8]| m.decode(v).as_deref() == Some(&t[..]);
    for i in (0..s.len()).rev() {
        for b in [b'A', b'B', b'Q', b'g', b'w', b'+', b'/', b'-', b'_', b'=', b'!', b' ', b'\n'] {
            if b != s[i] && out.len() < k {
                let mut v = s.to_vec();
                v[i] = b;
                if same(&v) {
                    out.push(describe_edit(s, "sub", i, b));
                    break;
                }
            }
        }
    }
    for b in [b'\n', b' ', b'!', b'=', b'.'] {
        for i in [s.len(), s.len() / 2, 0] {
            if out.len() < k + 2 {
                let mut v = s.to_vec();
                v.insert(i, b);
                if same(&v) {
                    out.push(describe_edit(s, "ins", i, b));
                    break;
                }
            }
        }
    }
    out.truncate(k);
    out
}

fn variants_for(s: &[u8], models: &[Model]) -> bool {
    if s.len() > 2048 {
        println!("(input over 2,048 bytes: too long to enumerate edits)");
        return false;
    }
    println!(
        "one-byte edits read as the same bytes ({} substitutions, {} insertions, {} deletions tried):",
        s.len() * 255,
        (s.len() + 1) * 256,
        s.len()
    );
    let mut clean = true;
    for &m in models {
        match lint::malleability(s, |v| m.decode(v)) {
            None => println!("    {:<18} rejects the input", m.name()),
            Some(x) => {
                let ex = examples(s, m, 2);
                println!(
                    "    {:<18} {:>6} ({} substitutions, {} insertions, {} deletions){}",
                    m.name(),
                    x.total(),
                    x.substitutions,
                    x.insertions,
                    x.deletions,
                    if ex.is_empty() { String::new() } else { format!("  e.g. {}", ex.join("; ")) }
                );
                if x.total() > 0 {
                    clean = false;
                }
            }
        }
    }
    clean
}

fn variants(o: &Opts) -> R {
    let s = one_input(o)?;
    println!("input: {} ({} bytes)", show(&s), s.len());
    let ms = o.only.clone().unwrap_or_else(|| Model::ALL.to_vec());
    let strict: Vec<&str> = b64strict::ALL.iter().filter(|c| c.is_canonical(&s)).map(|c| c.name()).collect();
    if !strict.is_empty() {
        println!("b64strict ({}): 0 (only one spelling is accepted)", strict.join(", "));
    }
    Ok(variants_for(&s, &ms))
}

/// The models that take base64url input.
const URL_MODELS: [Model; 9] = [
    Model::PythonUrlsafe,
    Model::GoRawUrl,
    Model::GoRawUrlStrict,
    Model::GoUrl,
    Model::NodeUrl,
    Model::JavaUrl,
    Model::RubyUrlsafe,
    Model::PerlUrl,
    Model::Node,
];

fn jws(o: &Opts) -> R {
    let t = one_input(o)?;
    let segs: Vec<&[u8]> = t.split(|&b| b == b'.').collect();
    if segs.len() != 3 && segs.len() != 5 {
        return Err(format!("{} segments: a JWS has 3 (a JWE has 5)", segs.len()));
    }
    let names = ["header", "payload", "signature", "iv", "tag"];
    let mut ok = true;
    for (k, s) in segs.iter().enumerate() {
        let name = if segs.len() == 3 { names[k] } else { ["header", "key", "iv", "ciphertext", "tag"][k] };
        let _ = names;
        match b64strict::URL_SAFE_NO_PAD.validate(s) {
            Ok(()) => println!("{name:<10} canonical base64url ({} bytes)", s.len()),
            Err(e) => {
                ok = false;
                println!("{name:<10} NOT canonical base64url (RFC 7515 §2): {e}");
            }
        }
    }
    let sig = segs[segs.len() - 1];
    println!("\nsignature segment, as decoders used by JWT libraries read it:");
    let ms = o.only.clone().unwrap_or_else(|| URL_MODELS.to_vec());
    let clean = variants_for(sig, &ms);
    Ok(ok && clean)
}

fn canon(o: &Opts) -> R {
    let m = o.from.ok_or("canon needs --from MODEL")?;
    let s = one_input(o)?;
    let c = o.codec.unwrap_or(b64strict::STANDARD);
    match lint::canonicalize(m, &s, c) {
        Some(x) => {
            println!("{x}");
            Ok(true)
        }
        None => {
            eprintln!("b64strict: {} ({}) rejects {}", m.name(), m.call(), show(&s));
            Ok(false)
        }
    }
}
