//! `mp4kit` command line: movie facts as JSON, sample tables, the
//! FFmpeg-compatible packet list, and a faststart remux. Follows CLI.md.
use mp4kit::{Movie, MuxOptions, Muxer, Part, Payload, SampleMeta, Source};
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "mp4kit: read and write MP4 / MOV containers (zero dependencies)

usage:
  mp4kit info <file>                 brands, timescale and tracks as one JSON object
  mp4kit samples <file> [track]      one line per sample (decode order, media time):
                                     track, index, offset, size, dts, cts, duration, key
  mp4kit packets <file>              presentation timeline as ffprobe -show_packets prints it:
                                     stream,pts,dts,size,pos,flags (K = key, D = discard)
  mp4kit remux <in> <out> [--gap N]  copy every writable track into a new MP4 with the index
                                     first (faststart); --gap N puts an N-byte free box
                                     before the samples (written sparse)
  mp4kit -h | --help                 this text
  mp4kit -V | --version              version

<file> and <in> may be - for standard input (read whole), <out> - for standard output.

exit status: 0 ok, 1 input rejected (not MP4, no movie header, a limit reached),
2 usage or I/O error
";

/// A file on disk, read in place.
struct FileSrc(File, u64);

impl Source for FileSrc {
    fn size(&self) -> u64 {
        self.1
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        use std::io::Read;
        let mut f = &self.0;
        offset.checked_add(buf.len() as u64).is_some_and(|e| e <= self.1)
            && f.seek(SeekFrom::Start(offset)).is_ok()
            && f.read_exact(buf).is_ok()
    }
}

enum Input {
    File(FileSrc),
    Mem(Vec<u8>),
}

impl Input {
    fn src(&self) -> &dyn Source {
        match self {
            Input::File(f) => f,
            Input::Mem(v) => v,
        }
    }
}

fn input(path: &str) -> Input {
    if path == "-" {
        return Input::Mem(cli::read_stdin(USAGE));
    }
    let f = File::open(path).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    let n = f.metadata().map(|m| m.len()).unwrap_or_else(|e| cli::fatal(format_args!("{path}: {e}")));
    Input::File(FileSrc(f, n))
}

fn movie(path: &str, inp: &Input) -> Movie {
    Movie::open(inp.src()).unwrap_or_else(|e| reject(path, e))
}

/// The input was read and refused: exit 1.
fn reject(path: &str, e: impl std::fmt::Display) -> ! {
    eprintln!("{}: {path}: {e}", cli::NAME);
    std::process::exit(cli::EXIT_FAIL)
}

fn main() {
    cli::std_flags(USAGE);
    let mut ops = Vec::new();
    let mut gap: Option<u64> = None;
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--" {
            ops.extend(it.by_ref());
        } else if a == "--gap" {
            let v = it.next().unwrap_or_else(|| cli::usage_error("--gap needs a byte count"));
            gap = Some(v.parse().unwrap_or_else(|_| cli::usage_error(format_args!("--gap: not a byte count: '{v}'"))));
        } else {
            cli::reject_option(&a);
            ops.push(a);
        }
    }
    let ops: Vec<&str> = ops.iter().map(String::as_str).collect();
    if ops.is_empty() {
        cli::stdin_or_usage(USAGE);
        cli::usage_error("missing command");
    }
    if gap.is_some() && ops[0] != "remux" {
        cli::usage_error("--gap only goes with remux");
    }
    let out = std::io::stdout();
    let mut out = BufWriter::new(out.lock());
    let res = match ops.as_slice() {
        ["info", f] => {
            let inp = input(f);
            let m = movie(f, &inp);
            writeln!(out, "{}", m.info_json())
        }
        ["samples", f, rest @ ..] if rest.len() <= 1 => {
            let only: Option<usize> = rest
                .first()
                .map(|t| t.parse().unwrap_or_else(|_| cli::usage_error(format_args!("not a track number: '{t}'"))));
            let inp = input(f);
            let m = movie(f, &inp);
            samples(&m, only, &mut out)
        }
        ["packets", f] => {
            let inp = input(f);
            let m = movie(f, &inp);
            packets(&m, f, &mut out)
        }
        ["remux", i, o] => {
            remux(i, o, gap.unwrap_or(0));
            Ok(())
        }
        [cmd, ..] if ["info", "samples", "packets", "remux"].contains(cmd) => {
            cli::usage_error(format_args!("wrong arguments for '{cmd}'"))
        }
        [cmd, ..] => cli::usage_error(format_args!("unknown command '{cmd}'")),
        [] => unreachable!(),
    };
    if let Err(e) = res.and_then(|_| out.flush()) {
        if e.kind() != std::io::ErrorKind::BrokenPipe {
            cli::fatal(e);
        }
    }
}

fn samples(m: &Movie, only: Option<usize>, out: &mut impl Write) -> std::io::Result<()> {
    for ti in 0..m.tracks().len() {
        if only.is_some_and(|o| o != ti) {
            continue;
        }
        for (i, s) in m.samples(ti).enumerate() {
            writeln!(
                out,
                "{ti}\t{i}\t{}\t{}\t{}\t{}\t{}\t{}",
                s.offset, s.size, s.dts, s.cts, s.duration, s.key as u8
            )?;
        }
    }
    Ok(())
}

fn packets(m: &Movie, path: &str, out: &mut impl Write) -> std::io::Result<()> {
    for ti in 0..m.tracks().len() {
        let ps = m.packets(ti).unwrap_or_else(|e| reject(path, e));
        for p in ps {
            let k = if p.key { 'K' } else { '_' };
            let d = if p.discard { 'D' } else { '_' };
            writeln!(out, "{ti},{},{},{},{},{k}{d}_", p.pts, p.dts, p.size, p.offset)?;
        }
    }
    Ok(())
}

fn remux(input_path: &str, output: &str, gap: u64) {
    let inp = input(input_path);
    let m = movie(input_path, &inp);
    let src = inp.src();
    let opts = MuxOptions { timescale: if m.timescale > 0 { m.timescale } else { 1000 }, gap, ..MuxOptions::default() };
    let mut mux = Muxer::new(opts);
    let mut added = 0;
    for (ti, t) in m.tracks().iter().enumerate() {
        let id = match mux.add_track(t) {
            Ok(id) => id,
            Err(e) => {
                eprintln!("{}: track {ti} ({}) skipped: {e}", cli::NAME, t.codec);
                continue;
            }
        };
        added += 1;
        let mut last: Option<i64> = None;
        let mut dropped = 0u32;
        for s in m.samples(ti) {
            // Fragments that overlap in time: FFmpeg discards the later
            // samples, and a progressive file cannot hold them.
            if m.fragmented && last.is_some_and(|l| s.dts <= l) {
                dropped += 1;
                continue;
            }
            last = Some(s.dts);
            let meta = SampleMeta { dts: s.dts, cts: s.cts, duration: s.duration, key: s.key };
            let data = Payload::Ref { source: 0, offset: s.offset, len: s.size };
            mux.push(id, meta, data).unwrap_or_else(|e| reject(input_path, e));
        }
        if dropped > 0 {
            eprintln!("{}: track {ti}: {dropped} samples dropped (fragments overlap in time)", cli::NAME);
        }
    }
    if added == 0 {
        reject(input_path, "no track can be written");
    }
    let parts = mux.finish().unwrap_or_else(|e| reject(input_path, e));
    let r = if output == "-" {
        let mut o = Pipe(std::io::stdout().lock());
        write_parts(&parts, src, &mut o, false).and_then(|n| o.flush().map(|_| n))
    } else {
        let f = File::create(output).unwrap_or_else(|e| cli::fatal(format_args!("{output}: {e}")));
        let mut w = BufWriter::with_capacity(1 << 20, f);
        write_parts(&parts, src, &mut w, true).and_then(|total| {
            w.flush()?;
            w.get_mut().set_len(total)?;
            Ok(total)
        })
    };
    match r {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => reject(input_path, e),
        Err(e) => cli::fatal(format_args!("{output}: {e}")),
    }
}

/// Standard output: written in order, never seeked.
struct Pipe<W: Write>(W);

impl<W: Write> Write for Pipe<W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

impl<W: Write> Seek for Pipe<W> {
    fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
        Err(std::io::Error::other("standard output cannot seek"))
    }
}

/// Write the parts in order; on a seekable file `Part::Zeros` becomes a hole.
fn write_parts<W: Write + Seek>(parts: &[Part], src: &dyn Source, w: &mut W, seekable: bool) -> std::io::Result<u64> {
    let mut buf = vec![0u8; 1 << 20];
    let mut total = 0u64;
    for p in parts {
        match p {
            Part::Bytes(b) => w.write_all(b)?,
            Part::Ref { offset, len, .. } => {
                let mut done = 0u64;
                while done < *len {
                    let n = ((*len - done) as usize).min(buf.len());
                    if !src.read_at(offset + done, &mut buf[..n]) {
                        let msg = format!("sample bytes at {} are past the end of the input", offset + done);
                        return Err(std::io::Error::new(std::io::ErrorKind::UnexpectedEof, msg));
                    }
                    w.write_all(&buf[..n])?;
                    done += n as u64;
                }
            }
            Part::Zeros(n) if seekable => {
                w.flush()?;
                w.seek(SeekFrom::Current(*n as i64))?;
            }
            Part::Zeros(n) => {
                let z = vec![0u8; (*n).min(1 << 20) as usize];
                let mut left = *n;
                while left > 0 {
                    let k = left.min(z.len() as u64) as usize;
                    w.write_all(&z[..k])?;
                    left -= k as u64;
                }
            }
        }
        total += mp4kit::parts_len(std::slice::from_ref(p));
    }
    Ok(total)
}
