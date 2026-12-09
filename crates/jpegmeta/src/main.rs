//! `jpegmeta` command line: inspect, strip, set DPI, print the image-data digest.
use jpegmeta::{ExifMode, Id, StripOptions};
use std::io::Write;
use std::process::ExitCode;

#[path = "cli_std.rs"]
mod cli;

const USAGE: &str = "jpegmeta: read and remove photo metadata without re-encoding (JPEG, PNG, WebP; zero dependencies)

usage:
  jpegmeta inspect [--json] [--prefix] <file>
                                     format, size, orientation, DPI, GPS, capture time, camera,
                                     every segment; --prefix reads the first part of a file
                                     (a cut segment ends the walk instead of failing)
  jpegmeta strip [options] <in> <out>
                                     remove metadata; image data copied byte for byte
      --exif=remove|gps|orientation|keep
                                     remove EXIF (default), only its GPS part, all but the
                                     orientation, or nothing
      --location-only                preset: --exif=gps, XMP and data after the image removed, rest kept
      --keep-xmp --keep-iptc --keep-comments --keep-trailer --keep-other --drop-icc
  jpegmeta dpi <dpi> <in> <out>      write the resolution (JPEG JFIF + EXIF, PNG pHYs)
  jpegmeta pixels <file>             length and CRC-32 of the image-data bytes (equal before and after strip)
  jpegmeta thumbnail <in> <out>      write the EXIF thumbnail JPEG (IFD1) as stored; its byte range
                                     in <in> goes to stderr; exit 1 when there is none
  jpegmeta -h | --help               this text
  jpegmeta -V | --version            version

<out> may be - for stdout.
exit status: 0 ok, 1 input rejected (unknown format, corrupt, truncated), 2 usage or I/O error";

struct Fail(u8, String);

impl From<jpegmeta::Error> for Fail {
    fn from(e: jpegmeta::Error) -> Self {
        Fail(1, e.to_string())
    }
}

fn usage() -> Fail {
    Fail(2, USAGE.to_string())
}

fn read(path: &str) -> Result<Vec<u8>, Fail> {
    std::fs::read(path).map_err(|e| Fail(2, format!("{path}: {e}")))
}

fn write(path: &str, data: &[u8]) -> Result<(), Fail> {
    let r = if path == "-" { std::io::stdout().lock().write_all(data) } else { std::fs::write(path, data) };
    r.map_err(|e| Fail(2, format!("{path}: {e}")))
}

fn id_name(id: &Id) -> String {
    id.name()
}

fn inspect(args: &[String]) -> Result<(), Fail> {
    let (mut json, mut prefix, mut files) = (false, false, Vec::new());
    for a in args {
        match a.as_str() {
            "--json" => json = true,
            "--prefix" => prefix = true,
            s if s.starts_with("--") => return Err(Fail(2, format!("unknown option {s}\n\n{USAGE}"))),
            _ => files.push(a),
        }
    }
    let [path] = files[..] else { return Err(usage()) };
    let d = read(path)?;
    let read = if prefix { jpegmeta::inspect_prefix(&d) } else { jpegmeta::inspect(&d) };
    let i = match read {
        Ok(i) => i,
        Err(e) if json => {
            // A rejected file is a line too (CLI.md), still exit 1.
            println!("{{\"input\":{},\"ok\":false,\"error\":{}}}", cli::json_str(path), cli::json_str(&e.to_string()));
            return Err(Fail(1, format!("jpegmeta: {path}: {e}")));
        }
        Err(e) => return Err(e.into()),
    };
    let mut o = std::io::stdout().lock();
    let r = (|| -> std::io::Result<()> {
        if json {
            return writeln!(o, "{}", cli::json_line(path, true, &[], &i.to_json()));
        }
        writeln!(o, "format\t{}", i.format.name())?;
        writeln!(o, "size\t{}x{}", i.width, i.height)?;
        if i.components > 0 {
            writeln!(o, "components\t{}", i.components)?;
        }
        writeln!(o, "progressive\t{}", i.progressive)?;
        writeln!(o, "animated\t{}", i.animated)?;
        writeln!(o, "orientation\t{}", i.orientation.map_or("-".into(), |x| x.to_string()))?;
        match i.dpi {
            Some(d) => writeln!(o, "dpi\t{:.2}x{:.2}\t{:?}", d.x, d.y, d.source)?,
            None => writeln!(o, "dpi\t-")?,
        }
        writeln!(o, "gps\t{}", i.has_gps)?;
        if let Some(g) = i.gps {
            writeln!(o, "position\t{:.6},{:.6}", g.lat, g.lon)?;
        }
        writeln!(o, "thumbnail\t{}", i.has_thumbnail)?;
        match &i.taken {
            Some(t) => writeln!(o, "taken\t{}\t{}", t.iso(), t.tag.name())?,
            None => writeln!(o, "taken\t-")?,
        }
        writeln!(o, "make\t{}", i.make.as_deref().unwrap_or("-"))?;
        writeln!(o, "model\t{}", i.model.as_deref().unwrap_or("-"))?;
        for w in &i.warnings {
            writeln!(o, "warning\t{w:?}")?;
        }
        writeln!(o, "# offset\tlength\tid\tkind")?;
        for s in &i.segments {
            writeln!(o, "{}\t{}\t{}\t{}", s.offset, s.len, id_name(&s.id), s.kind.name())?;
        }
        Ok(())
    })();
    r.map_err(|e| Fail(2, e.to_string()))
}

fn strip(args: &[String]) -> Result<(), Fail> {
    let mut opts = StripOptions::default();
    let mut files = Vec::new();
    for a in args {
        match a.as_str() {
            "--exif=remove" => opts.exif = ExifMode::Remove,
            "--exif=gps" => opts.exif = ExifMode::RemoveGps,
            "--exif=orientation" => opts.exif = ExifMode::OrientationOnly,
            "--exif=keep" => opts.exif = ExifMode::Keep,
            "--location-only" => opts = StripOptions::location_only(),
            "--keep-xmp" => opts.xmp = false,
            "--keep-iptc" => opts.iptc = false,
            "--keep-comments" => opts.comments = false,
            "--keep-trailer" => opts.trailer = false,
            "--keep-other" => opts.other = false,
            "--drop-icc" => opts.icc = true,
            s if s.starts_with("--") => return Err(Fail(2, format!("unknown option {s}\n\n{USAGE}"))),
            _ => files.push(a),
        }
    }
    let [inp, outp] = files[..] else { return Err(usage()) };
    let d = read(inp)?;
    let r = jpegmeta::strip_report(&d, &opts)?;
    write(outp, &r.data)?;
    let mut e = std::io::stderr().lock();
    for s in &r.removed {
        let _ = writeln!(e, "removed\t{}\t{}\t{}\t{}", s.offset, s.len, id_name(&s.id), s.kind.name());
    }
    for s in &r.edited {
        let _ = writeln!(e, "edited\t{}\t{}\t{}\t{}", s.offset, s.len, id_name(&s.id), s.kind.name());
    }
    for n in &r.notices {
        let _ = writeln!(e, "notice\t{n:?}");
    }
    let _ = writeln!(e, "bytes\t{} -> {}", d.len(), r.data.len());
    Ok(())
}

fn run(args: &[String]) -> Result<(), Fail> {
    match args.first().map(String::as_str).unwrap_or("") {
        "-h" | "--help" => {
            println!("{USAGE}");
            Ok(())
        }
        "-V" | "--version" => {
            println!("jpegmeta {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "inspect" => inspect(&args[1..]),
        "strip" => strip(&args[1..]),
        "dpi" => {
            let [_, dpi, inp, outp] = args else { return Err(usage()) };
            let dpi: u16 = dpi.parse().map_err(|_| Fail(2, format!("bad DPI {dpi:?} (1..65535)")))?;
            let d = read(inp)?;
            write(outp, &jpegmeta::set_dpi(&d, dpi)?)
        }
        "pixels" => {
            let [_, f] = args else { return Err(usage()) };
            let p = jpegmeta::pixel_bytes(&read(f)?)?;
            println!("{}\t{:08x}", p.len(), jpegmeta::crc32::crc32(&p));
            Ok(())
        }
        "thumbnail" => {
            let [_, inp, outp] = args else { return Err(usage()) };
            let d = read(inp)?;
            jpegmeta::inspect(&d)?;
            let r =
                jpegmeta::thumbnail(&d).ok_or_else(|| Fail(1, format!("jpegmeta: {inp}: no EXIF JPEG thumbnail")))?;
            write(outp, &d[r.clone()])?;
            eprintln!("thumbnail\t{}\t{}", r.start, r.end);
            Ok(())
        }
        _ => Err(usage()),
    }
}

fn main() -> ExitCode {
    cli::std_flags(USAGE);
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Fail(code, msg)) => {
            eprintln!("{msg}");
            ExitCode::from(code)
        }
    }
}
