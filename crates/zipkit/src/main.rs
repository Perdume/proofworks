//! `zipkit` command line: list, test, extract one entry, raw deflate/inflate,
//! zip files, and a name-only rewrite driven by a TSV plan.
use std::fs::File;
use std::io::{Read, Write};
use std::process::ExitCode;
use zipkit::read::{Archive, Source};
use zipkit::rewrite::{Edit, Piece, RewriteOptions, rewrite};
use zipkit::write::{FileOptions, Method, Writer};

const USAGE: &str = "zipkit: read, rewrite and write ZIP archives (zero dependencies)

usage:
  zipkit list <zip>                 one line per entry: index, flags, method, sizes, crc, name (hex), name (lossy)
  zipkit test <zip>                 decompress every entry and check CRC-32
  zipkit cat <zip> <index>          write one entry's data to stdout
  zipkit deflate [level] < in > out raw DEFLATE (default level 6)
  zipkit inflate < in > out         raw DEFLATE decode (limit 4 GiB)
  zipkit zip <out.zip> <file>...    new archive (UTF-8 names, auto method)
  zipkit rewrite <in.zip> <out.zip> <plan.tsv>
                                    plan lines: <index>\\tkeep | drop | utf8:<hexname> | raw:<hexname>
  zipkit -h | --help                this text
  zipkit -V | --version             version

exit status: 0 ok, 1 input rejected (not a ZIP, corrupt, CRC mismatch), 2 usage or I/O error";

/// Exit 1: the input was read and rejected. Exit 2: usage or I/O error.
struct Fail(u8, String);

impl From<String> for Fail {
    fn from(s: String) -> Self {
        Fail(2, s)
    }
}
impl From<&str> for Fail {
    fn from(s: &str) -> Self {
        Fail(2, s.to_string())
    }
}
impl From<zipkit::Error> for Fail {
    fn from(e: zipkit::Error) -> Self {
        Fail(1, e.to_string())
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Self {
        Fail(2, e.to_string())
    }
}

fn usage() -> Fail {
    Fail(2, USAGE.to_string())
}

struct FileSrc(File, u64);
impl Source for FileSrc {
    fn size(&self) -> u64 {
        self.1
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        // Seek + Read through `&File`: portable (Unix, Windows, WASI), single-threaded here.
        use std::io::{Read, Seek, SeekFrom};
        let mut f = &self.0;
        offset
            .checked_add(buf.len() as u64)
            .is_some_and(|e| e <= self.1)
            && f.seek(SeekFrom::Start(offset)).is_ok()
            && f.read_exact(buf).is_ok()
    }
}

fn open(path: &str) -> Result<FileSrc, Fail> {
    let f = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let n = f.metadata()?.len();
    Ok(FileSrc(f, n))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, Fail> {
    let bad = || Fail::from("bad hex name in plan");
    if s.len() % 2 != 0 || !s.is_ascii() {
        return Err(bad());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| bad()))
        .collect()
}

fn arg(args: &[String], i: usize) -> Result<&str, Fail> {
    args.get(i).map(String::as_str).ok_or_else(usage)
}

fn run(args: &[String]) -> Result<(), Fail> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "list" => {
            let s = open(arg(args, 1)?)?;
            let a = Archive::open(&s)?;
            let mut o = std::io::stdout().lock();
            writeln!(
                o,
                "# entries={} zip64={} prefix={} comment={}",
                a.entries.len(),
                a.zip64,
                a.prefix,
                hex(&a.comment)
            )?;
            for (i, e) in a.entries.iter().enumerate() {
                writeln!(
                    o,
                    "{i}\t{:04x}\t{}\t{}\t{}\t{:08x}\t{}\t{}",
                    e.flags,
                    e.method,
                    e.compressed_size,
                    e.uncompressed_size,
                    e.crc32,
                    hex(&e.name),
                    String::from_utf8_lossy(&e.name)
                )?;
            }
            Ok(())
        }
        "test" => {
            let s = open(arg(args, 1)?)?;
            let a = Archive::open(&s)?;
            let mut bad = 0;
            for (i, e) in a.entries.iter().enumerate() {
                if e.is_encrypted() {
                    continue;
                }
                if let Err(err) = a.extract(&s, e, 1 << 32) {
                    eprintln!("{i}: {err}");
                    bad += 1;
                }
            }
            println!("{} entries, {bad} bad", a.entries.len());
            if bad == 0 {
                Ok(())
            } else {
                Err(Fail(1, format!("{bad} entries failed")))
            }
        }
        "cat" => {
            let s = open(arg(args, 1)?)?;
            let i: usize = arg(args, 2)?.parse().map_err(|_| usage())?;
            let a = Archive::open(&s)?;
            let e = a.entries.get(i).ok_or("no such entry")?;
            let d = a.extract(&s, e, 1 << 32)?;
            Ok(std::io::stdout().write_all(&d)?)
        }
        "deflate" | "inflate" => {
            let level = match args.get(1) {
                Some(l) => l.parse::<u8>().map_err(|_| usage())?,
                None => 6,
            };
            let mut inp = Vec::new();
            std::io::stdin().read_to_end(&mut inp)?;
            let out = if cmd == "deflate" {
                zipkit::deflate::deflate(&inp, level)
            } else {
                zipkit::inflate::inflate(&inp, 1 << 32).map_err(|e| Fail(1, e.to_string()))?
            };
            Ok(std::io::stdout().write_all(&out)?)
        }
        "zip" => {
            let out = arg(args, 1)?;
            let mut w = Writer::new();
            for f in &args[2..] {
                let data = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
                let opt = FileOptions {
                    method: Method::Auto(6),
                    ..FileOptions::default()
                };
                w.add_file(f.trim_start_matches("./").as_bytes(), &data, &opt)?;
            }
            Ok(std::fs::write(out, w.finish(b""))?)
        }
        "rewrite" => {
            let (inp, outp, planp) = (arg(args, 1)?, arg(args, 2)?, arg(args, 3)?);
            let s = open(inp)?;
            let a = Archive::open(&s)?;
            let mut edits = vec![Edit::Keep; a.entries.len()];
            for line in std::fs::read_to_string(planp)?.lines() {
                let Some((i, what)) = line.split_once('\t') else {
                    continue;
                };
                let i: usize = i.parse().map_err(|_| format!("bad plan line: {line}"))?;
                let slot = edits.get_mut(i).ok_or("plan index out of range")?;
                *slot = match what {
                    "keep" => Edit::Keep,
                    "drop" => Edit::Drop,
                    w if w.starts_with("utf8:") => Edit::Rename {
                        name: unhex(&w[5..])?,
                        utf8: true,
                    },
                    w if w.starts_with("raw:") => Edit::Rename {
                        name: unhex(&w[4..])?,
                        utf8: false,
                    },
                    _ => return Err(format!("bad plan line: {line}").into()),
                };
            }
            let plan = rewrite(&a, &edits, &RewriteOptions::default())?;
            let mut o = std::io::BufWriter::new(File::create(outp)?);
            let mut buf = vec![0u8; 1 << 20];
            for p in &plan.pieces {
                match p {
                    Piece::Bytes(b) => o.write_all(b)?,
                    Piece::Copy { offset, len } => {
                        let mut done = 0u64;
                        while done < *len {
                            let k = ((*len - done) as usize).min(buf.len());
                            if !s.read_at(offset + done, &mut buf[..k]) {
                                return Err("read failed".into());
                            }
                            o.write_all(&buf[..k])?;
                            done += k as u64;
                        }
                    }
                }
            }
            Ok(o.flush()?)
        }
        "" => Err(usage()),
        _ => Err(format!("unknown command '{cmd}'\nTry 'zipkit --help'.").into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("zipkit {}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(code, msg)) => {
            eprintln!("zipkit: {msg}");
            ExitCode::from(code)
        }
    }
}
