//! `inkmask` command line: Netpbm in, PAM with alpha out (conventions: CLI.md).
#[rustfmt::skip]
#[path = "cli_std.rs"]
mod cli;

use inkmask::{Ink, Options, Output, extract};
use std::io::{IsTerminal, Read, Write};

const HELP: &str = "\
inkmask: keep the ink of a scanned or photographed seal or signature, make the paper transparent

usage: inkmask [options] [<in> [<out>]]
  <in>    8-bit PAM (P7: RGB, RGB_ALPHA, GRAYSCALE, GRAYSCALE_ALPHA), PPM (P6) or PGM (P5);
          - or left out: standard input (convert a photo with e.g. `magick photo.jpg pam:-`)
  <out>   PAM RGB_ALPHA, straight alpha; - or left out: standard output

options:
  --ink auto|red|blue|black|#rrggbb   which ink to keep (default auto)
  --threshold N       cut on the 0..255 ink score (default: Otsu's)
  --softness N        edge softness 0..100 (default 35)
  --no-flatten        do not even out lighting slopes and shadows
  --min-speck N       remove ink blobs under N pixels (default by size; 0: no clean-up)
  --recolor #rrggbb   paint all kept ink this colour
  --trim              write only the box around the ink
  --mask              write the alpha plane as PGM (P5) instead
  --json              one JSON line on stdout (on stderr when <out> is -): input, ok,
                      findings, then the ink, paper, threshold and box found
  -h, --help          this text
  -V, --version       version
  --                  what follows is a file name, even if it starts with -

exit status: 0 done, 1 the input is not a picture inkmask reads (format, size),
             2 bad usage or a file that cannot be read or written
";

struct Args {
    opts: Options,
    trim: bool,
    mask: bool,
    json: bool,
    input: String,
    output: String,
}

fn hex(s: &str) -> Option<[u8; 3]> {
    let s = s.strip_prefix('#').unwrap_or(s);
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut opts = Options::default();
    let (mut trim, mut mask, mut json) = (false, false, false);
    let mut pos = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |name: &str| it.next().cloned().ok_or_else(|| format!("option '{name}' needs a value"));
        match a.as_str() {
            "--" => {
                pos.extend(it.by_ref().cloned());
                break;
            }
            "--ink" => {
                let v = val("--ink")?;
                opts.ink = match v.as_str() {
                    "auto" => Ink::Auto,
                    "red" => Ink::Red,
                    "blue" => Ink::Blue,
                    "black" => Ink::Black,
                    s => Ink::Rgb(hex(s).ok_or("--ink: auto, red, blue, black or #rrggbb")?),
                };
            }
            "--threshold" => {
                opts.threshold = Some(val("--threshold")?.parse().map_err(|_| "--threshold: 0..255")?);
            }
            "--softness" => {
                let v: u8 = val("--softness")?.parse().map_err(|_| "--softness: 0..100")?;
                if v > 100 {
                    return Err("--softness: 0..100".into());
                }
                opts.softness = v;
            }
            "--no-flatten" => opts.flatten = false,
            "--min-speck" => {
                opts.min_speck = Some(val("--min-speck")?.parse().map_err(|_| "--min-speck: a pixel count")?);
            }
            "--recolor" => opts.recolor = Some(hex(&val("--recolor")?).ok_or("--recolor: #rrggbb")?),
            "--trim" => trim = true,
            "--mask" => mask = true,
            "--json" => json = true,
            s if s.len() > 1 && s.starts_with('-') => return Err(format!("unknown option '{s}'")),
            s => pos.push(s.to_string()),
        }
    }
    if pos.len() > 2 {
        return Err(format!("unexpected argument '{}'", pos[2]));
    }
    let mut pos = pos.into_iter();
    let input = pos.next().unwrap_or_else(|| "-".into());
    let output = pos.next().unwrap_or_else(|| "-".into());
    Ok(Args { opts, trim, mask, json, input, output })
}

/// Why nothing was written: the input is not a picture (exit 1), or a file
/// could not be read or written (exit 2).
enum Failure {
    Picture(String),
    Io(String),
}

/// 8-bit Netpbm (P5, P6, P7) to RGBA.
fn read_netpbm(data: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    let mut pos = 2;
    let magic = data.get(..2).ok_or("empty input")?;
    // whitespace-separated header tokens, # comments to end of line
    let token = |pos: &mut usize| -> Option<String> {
        loop {
            match data.get(*pos)? {
                b'#' => {
                    while *data.get(*pos)? != b'\n' {
                        *pos += 1;
                    }
                }
                c if c.is_ascii_whitespace() => *pos += 1,
                _ => break,
            }
        }
        let s = *pos;
        while data.get(*pos).is_some_and(|c| !c.is_ascii_whitespace()) {
            *pos += 1;
        }
        Some(String::from_utf8_lossy(&data[s..*pos]).into_owned())
    };
    let num = |t: Option<String>| -> Result<u32, String> {
        t.and_then(|t| t.parse().ok()).ok_or_else(|| "bad Netpbm header".to_string())
    };
    let (w, h, depth, maxval) = match magic {
        b"P5" | b"P6" => {
            let w = num(token(&mut pos))?;
            let h = num(token(&mut pos))?;
            let m = num(token(&mut pos))?;
            (w, h, if magic == b"P5" { 1 } else { 3 }, m)
        }
        b"P7" => {
            let (mut w, mut h, mut d, mut m) = (None, None, None, None);
            loop {
                let t = token(&mut pos).ok_or("PAM header without ENDHDR")?;
                match t.as_str() {
                    "ENDHDR" => break,
                    "WIDTH" => w = Some(num(token(&mut pos))?),
                    "HEIGHT" => h = Some(num(token(&mut pos))?),
                    "DEPTH" => d = Some(num(token(&mut pos))?),
                    "MAXVAL" => m = Some(num(token(&mut pos))?),
                    "TUPLTYPE" => {
                        token(&mut pos);
                    }
                    _ => return Err(format!("unknown PAM header field {t}")),
                }
            }
            (
                w.ok_or("PAM without WIDTH")?,
                h.ok_or("PAM without HEIGHT")?,
                d.ok_or("PAM without DEPTH")?,
                m.unwrap_or(255),
            )
        }
        _ => return Err("not an 8-bit Netpbm file (P5, P6 or P7)".into()),
    };
    if maxval != 255 {
        return Err(format!("MAXVAL {maxval}: only 8-bit (255) pictures"));
    }
    if !(1..=4).contains(&depth) {
        return Err(format!("DEPTH {depth}: 1 to 4 channels"));
    }
    pos += 1; // the single whitespace byte after the header
    let n = w as u64 * h as u64;
    if n == 0 || n > inkmask::MAX_PIXELS {
        return Err(format!("{w} x {h}: a side is 0 or the picture is over {} pixels", inkmask::MAX_PIXELS));
    }
    let px = data.get(pos..).unwrap_or(&[]);
    let need = n as usize * depth as usize;
    if px.len() < need {
        return Err(format!("{} bytes of pixels, {need} expected", px.len()));
    }
    let mut rgba = Vec::with_capacity(n as usize * 4);
    for p in px[..need].chunks_exact(depth as usize) {
        rgba.extend_from_slice(&match depth {
            1 => [p[0], p[0], p[0], 255],
            2 => [p[0], p[0], p[0], p[1]],
            3 => [p[0], p[1], p[2], 255],
            _ => [p[0], p[1], p[2], p[3]],
        });
    }
    Ok((w, h, rgba))
}

fn report(o: &Output) -> String {
    let c = |c: [u8; 3]| format!("\"#{:02x}{:02x}{:02x}\"", c[0], c[1], c[2]);
    let bbox = match o.bbox {
        Some((x, y, w, h)) => format!("[{x},{y},{w},{h}]"),
        None => "null".into(),
    };
    format!(
        "{{\"width\":{},\"height\":{},\"ink\":{},\"paper\":{},\"threshold\":{},\"auto_threshold\":{},\"bbox\":{},\"ink_pixels\":{}}}",
        o.width,
        o.height,
        c(o.ink),
        c(o.paper),
        o.threshold,
        o.auto_threshold,
        bbox,
        o.ink_pixels
    )
}

fn run(a: &Args) -> Result<(), Failure> {
    let data = if a.input == "-" {
        cli::stdin_or_usage(HELP);
        let mut v = Vec::new();
        std::io::stdin().read_to_end(&mut v).map_err(|e| Failure::Io(format!("cannot read standard input: {e}")))?;
        v
    } else {
        std::fs::read(&a.input).map_err(|e| Failure::Io(format!("{}: {e}", a.input)))?
    };
    let name = if a.input == "-" { "standard input" } else { a.input.as_str() };
    let (w, h, rgba) = read_netpbm(&data).map_err(|e| Failure::Picture(format!("{name}: {e}")))?;
    let o = extract(w, h, &rgba, &a.opts).map_err(|e| Failure::Picture(format!("{name}: {e}")))?;
    let (x0, y0, ow, oh) = match (a.trim, o.bbox) {
        (true, Some(b)) => b,
        (true, None) => (0, 0, 1, 1),
        _ => (0, 0, w, h),
    };
    let mut file = if a.mask {
        format!("P5\n{ow} {oh}\n255\n").into_bytes()
    } else {
        format!("P7\nWIDTH {ow}\nHEIGHT {oh}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n").into_bytes()
    };
    for y in y0..y0 + oh {
        let row = &o.rgba[((y * w + x0) * 4) as usize..((y * w + x0 + ow) * 4) as usize];
        if a.mask {
            file.extend(row.chunks_exact(4).map(|p| p[3]));
        } else {
            file.extend_from_slice(row);
        }
    }
    if a.output == "-" {
        std::io::stdout().write_all(&file).map_err(|e| Failure::Io(format!("cannot write standard output: {e}")))?;
    } else {
        std::fs::write(&a.output, &file).map_err(|e| Failure::Io(format!("{}: {e}", a.output)))?;
    }
    if a.json {
        let found = if o.ink_pixels == 0 {
            vec![cli::finding_json("inkmask/no-ink", "medium", "no ink was found: the output is all transparent")]
        } else {
            Vec::new()
        };
        json_out(a, &cli::json_line(&a.input, true, &found, &report(&o)));
    }
    Ok(())
}

/// A `--json` line: standard output, or standard error when the picture goes there.
fn json_out(a: &Args, line: &str) {
    if a.output == "-" {
        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

fn main() {
    cli::std_flags(HELP);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let a = parse(&args).unwrap_or_else(|e| cli::usage_error(e));
    if a.input == "-" && args.is_empty() && std::io::stdin().is_terminal() {
        // nothing given on a terminal: say how, do not wait for a picture
        cli::stdin_or_usage(HELP);
    }
    match run(&a) {
        Ok(()) => {}
        Err(Failure::Io(e)) => cli::fatal(e),
        Err(Failure::Picture(e)) => {
            if a.json {
                // Not a picture is a line too (CLI.md), still exit 1.
                let f = cli::finding_json("inkmask/not-a-picture", "high", &e);
                json_out(&a, &cli::json_line(&a.input, false, &[f], &format!("{{\"error\":{}}}", cli::json_str(&e))));
            }
            eprintln!("inkmask: {e}");
            std::process::exit(cli::EXIT_FAIL);
        }
    }
}
