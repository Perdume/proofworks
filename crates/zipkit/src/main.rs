//! `zipkit` command line: list, test, extract one entry, raw deflate/inflate,
//! zip files, and a name-only rewrite driven by a TSV plan.
use std::fs::File;
use std::io::{Read, Write};
use std::process::ExitCode;
use zipkit::read::{Archive, Source};
use zipkit::rewrite::{Edit, Piece, RewriteOptions, rewrite};
use zipkit::write::{FileOptions, Method, Writer};

struct FileSrc(File, u64);
impl Source for FileSrc {
    fn size(&self) -> u64 {
        self.1
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        use std::os::unix::fs::FileExt;
        offset
            .checked_add(buf.len() as u64)
            .is_some_and(|e| e <= self.1)
            && self.0.read_exact_at(buf, offset).is_ok()
    }
}

fn open(path: &str) -> Result<FileSrc, String> {
    let f = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let n = f.metadata().map_err(|e| e.to_string())?.len();
    Ok(FileSrc(f, n))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Result<Vec<u8>, String> {
    if s.len() % 2 != 0 {
        return Err("odd hex length".into());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

const USAGE: &str = "usage:
  zipkit list <zip>                 one line per entry: index, flags, method, sizes, crc, name (hex), name (lossy)
  zipkit test <zip>                 decompress every entry and check CRC-32
  zipkit cat <zip> <index>          write one entry's data to stdout
  zipkit deflate [level] < in > out raw DEFLATE (default level 6)
  zipkit inflate < in > out         raw DEFLATE decode (limit 4 GiB)
  zipkit zip <out.zip> <file>...    new archive (UTF-8 names, auto method)
  zipkit rewrite <in.zip> <out.zip> <plan.tsv>
                                    plan lines: <index>\\tkeep | drop | utf8:<hexname> | raw:<hexname>";

fn run(args: &[String]) -> Result<(), String> {
    let cmd = args.first().map(String::as_str).unwrap_or("");
    match cmd {
        "list" => {
            let s = open(args.get(1).ok_or(USAGE)?)?;
            let a = Archive::open(&s).map_err(|e| e.to_string())?;
            let mut o = std::io::stdout().lock();
            writeln!(
                o,
                "# entries={} zip64={} prefix={} comment={}",
                a.entries.len(),
                a.zip64,
                a.prefix,
                hex(&a.comment)
            )
            .ok();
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
                )
                .ok();
            }
            Ok(())
        }
        "test" => {
            let s = open(args.get(1).ok_or(USAGE)?)?;
            let a = Archive::open(&s).map_err(|e| e.to_string())?;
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
                Err("CRC or format errors".into())
            }
        }
        "cat" => {
            let s = open(args.get(1).ok_or(USAGE)?)?;
            let i: usize = args.get(2).ok_or(USAGE)?.parse().map_err(|_| USAGE)?;
            let a = Archive::open(&s).map_err(|e| e.to_string())?;
            let e = a.entries.get(i).ok_or("no such entry")?;
            let d = a.extract(&s, e, 1 << 32).map_err(|e| e.to_string())?;
            std::io::stdout().write_all(&d).map_err(|e| e.to_string())
        }
        "deflate" | "inflate" => {
            let mut inp = Vec::new();
            std::io::stdin()
                .read_to_end(&mut inp)
                .map_err(|e| e.to_string())?;
            let out = if cmd == "deflate" {
                let level = args
                    .get(1)
                    .map(|l| l.parse().map_err(|_| USAGE))
                    .transpose()?
                    .unwrap_or(6u8);
                zipkit::deflate::deflate(&inp, level)
            } else {
                zipkit::inflate::inflate(&inp, 1 << 32).map_err(|e| e.to_string())?
            };
            std::io::stdout().write_all(&out).map_err(|e| e.to_string())
        }
        "zip" => {
            let out = args.get(1).ok_or(USAGE)?;
            let mut w = Writer::new();
            for f in &args[2..] {
                let data = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
                let opt = FileOptions {
                    method: Method::Auto(6),
                    ..FileOptions::default()
                };
                w.add_file(f.trim_start_matches("./").as_bytes(), &data, &opt)
                    .map_err(|e| e.to_string())?;
            }
            std::fs::write(out, w.finish(b"")).map_err(|e| e.to_string())
        }
        "rewrite" => {
            let (inp, outp, planp) = (
                args.get(1).ok_or(USAGE)?,
                args.get(2).ok_or(USAGE)?,
                args.get(3).ok_or(USAGE)?,
            );
            let s = open(inp)?;
            let a = Archive::open(&s).map_err(|e| e.to_string())?;
            let mut edits = vec![Edit::Keep; a.entries.len()];
            for line in std::fs::read_to_string(planp)
                .map_err(|e| e.to_string())?
                .lines()
            {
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
                    _ => return Err(format!("bad plan line: {line}")),
                };
            }
            let plan =
                rewrite(&a, &edits, &RewriteOptions::default()).map_err(|e| e.to_string())?;
            let mut o = std::io::BufWriter::new(File::create(outp).map_err(|e| e.to_string())?);
            let mut buf = vec![0u8; 1 << 20];
            for p in &plan.pieces {
                match p {
                    Piece::Bytes(b) => o.write_all(b).map_err(|e| e.to_string())?,
                    Piece::Copy { offset, len } => {
                        let mut done = 0u64;
                        while done < *len {
                            let k = ((*len - done) as usize).min(buf.len());
                            if !s.read_at(offset + done, &mut buf[..k]) {
                                return Err("read failed".into());
                            }
                            o.write_all(&buf[..k]).map_err(|e| e.to_string())?;
                            done += k as u64;
                        }
                    }
                }
            }
            o.flush().map_err(|e| e.to_string())
        }
        _ => Err(USAGE.into()),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("zipkit: {e}");
            ExitCode::FAILURE
        }
    }
}
