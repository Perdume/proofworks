# jpegmeta

Read, remove and edit photo metadata **without re-encoding**: the bytes that
make up the picture are copied untouched, so quality cannot change. Zero
dependencies, `no_std` + `alloc`, `#![forbid(unsafe_code)]`, builds for
`wasm32-unknown-unknown`, so the same code runs in a CLI and in a single
offline HTML page.

It is the engine of the Anollim tool `photofit` (photo size and format for
applications): "remove the location, keep the quality", write the DPI a form
asks for, and tell which way up a phone photo is.

| format | read | remove | DPI |
|---|---|---|---|
| JPEG | markers SOI..EOI with entropy-coded data skipped (RSTn, `FF 00` stuffing, fill bytes, junk between segments as libjpeg skips it), SOFn size / components / progressive, JFIF density, EXIF (IFD0, EXIF, GPS, Interop, IFD1 thumbnail; orientation, resolution, position), standard and extended XMP, ICC, MPF, IPTC / Photoshop, Adobe, COM, data after EOI | EXIF (whole, GPS only, all but orientation), XMP, IPTC, comments, ICC, unknown APPn, data after EOI with its MPF index | JFIF density set or added after SOI; EXIF XResolution / YResolution / ResolutionUnit rewritten in place to agree |
| PNG | chunks with CRC-32, IHDR, pHYs, eXIf, tEXt / zTXt / iTXt (XMP and ImageMagick raw profiles told apart), iCCP, APNG | eXIf, text chunks, tIME, unknown ancillary chunks | pHYs set or added before the first IDAT |
| WebP | RIFF chunks, VP8X / VP8 / VP8L size, EXIF, XMP, ICCP, animation | EXIF, XMP, ICCP, unknown chunks; VP8X flags and RIFF size rewritten | - |
| HEIC / AVIF | `ftyp` brands; the `Exif` item (`meta/iinf` + `iloc`, file offsets or `idat`); orientation from the primary item's `irot` / `imir` | - | - |
| GIF / BMP / TIFF | recognised (size for GIF and BMP) | - | - |

## Use

```rust
use jpegmeta::{inspect, strip_report, set_dpi, pixel_bytes, StripOptions, ExifMode, Notice};

let info = inspect(&bytes)?;          // format, width, height, orientation, dpi, has_gps, gps, segments
if info.has_gps { /* "this photo says where it was taken" */ }
if let Some(t) = info.taken { t.iso(); }  // "2026-03-02T14:30:15+09:00", t.tag, t.subsec_ms
info.make; info.model;                // Some("Apple"), Some("iPhone 17 Pro")

// the first 256 KB of a big file: a cut segment ends the walk instead of failing
let head = jpegmeta::inspect_prefix(&bytes[..bytes.len().min(256 << 10)])?;

// default: EXIF, XMP, IPTC, comments, data after the image and unknown segments go; ICC stays
let r = strip_report(&bytes, &StripOptions::default())?;
if r.notices.contains(&Notice::OrientationDropped(6)) { /* the photo will now show sideways */ }

// location only: GPS IFD zeroed in place, XMP and the data after the image removed;
// camera, date, orientation, thumbnail, ICC stay
let clean = jpegmeta::strip(&bytes, &StripOptions::location_only())?;

// keep the photo upright but drop everything else from EXIF
let o = StripOptions { exif: ExifMode::OrientationOnly, ..StripOptions::default() };

// the EXIF thumbnail (IFD1 JPEG) as a byte range of the file: JPEG APP1, PNG eXIf, WebP EXIF.
// Editors that keep EXIF keep the thumbnail made before a cover; decode it and compare.
if let Some(r) = jpegmeta::thumbnail(&bytes) { let thumb_jpeg = &bytes[r]; }

let printed = set_dpi(&clean, 300)?;  // JPEG and PNG
assert_eq!(pixel_bytes(&printed)?, pixel_bytes(&bytes)?);
let json = info.to_json();            // for the WASM glue
```

`Info.segments` tile the file: in order, each starts where the previous one
ends. Each has a `kind`: `header`, `image`, `color`, `density` are never
removed; `exif`, `xmp`, `iptc`, `comment`, `icc`, `mpf`, `trailer`, `other`
are, as the options say.

### Capture time and camera

`Info.taken` is the first readable of EXIF DateTimeOriginal (0x9003),
DateTimeDigitized (0x9004) and DateTime (IFD0 0x0132); `taken.tag` says which.
A value that is not `YYYY:MM:DD HH:MM:SS` (then only NUL or spaces) or not a
real date and time (`0000:00:00 00:00:00`, blanks, month 13, 30 February) is
skipped for the next. Each tag brings its own partners: OffsetTimeOriginal /
OffsetTimeDigitized / OffsetTime (0x9011 / 0x9012 / 0x9010, `+09:00` becomes
`offset_min = 540`) and SubSecTimeOriginal / Digitized / SubSecTime (0x9291 /
0x9292 / 0x9290, `"5"` is 500 ms). `Taken::iso()` gives
`2026-03-02T14:30:15+09:00`, without the offset when there is none (local
camera time). `make` and `model` are EXIF Make / Model up to the first NUL,
trimmed, `None` when blank. JSON adds `taken`, `taken_tag`,
`taken_subsec_ms`, `make` and `model`.

The same comes from JPEG, PNG eXIf (or a raw-profile text chunk), WebP EXIF,
and the HEIC / AVIF `Exif` item. For HEIF the orientation is what viewers
apply, the primary item's `irot` / `imir` mapped as libavif and Pillow map
them; without those properties a HEIF file shows as stored, so an EXIF
orientation in it reads as 1.

`inspect_prefix` reads the first part of a file: a segment, chunk or box cut
by the end of the data ends the walk with `Warning::Truncated`; the segments
still tile the data, and whatever came whole before the cut (EXIF, so the
capture time, camera, orientation and position) is reported. `strip` and
`set_dpi` keep wanting whole files.

### Where location hides

`has_gps` is true for any of these, and the default strip removes all of them:

- the EXIF GPS IFD (any tag besides GPSVersionID), in any EXIF block;
- XMP `exif:GPSLatitude` / `GPSLongitude` (photo editors, drones);
- a secondary JPEG after EOI with its own GPS IFD (iPhone depth and HDR gain
  maps, found through the MPF index or by its SOI);
- a motion-photo video after EOI with a QuickTime `©xyz` atom;
- PNG eXIf, an ImageMagick "Raw profile type exif" tEXt chunk, WebP EXIF.

`ExifMode::RemoveGps` takes the GPS pointer out of IFD0 (later entries move
up) and overwrites the GPS directory and its values with zeros, except bytes
another directory also uses. Nothing moves, so maker notes and the thumbnail
keep working. An EXIF block too damaged to parse is removed instead. A PNG
text raw profile is turned into a real `eXIf` chunk without the GPS IFD.

### DPI

Read as Pillow reads it: JPEG JFIF density when its unit is inch or cm,
otherwise EXIF XResolution (ResolutionUnit 3 = cm); PNG pHYs (unit metre).
`set_dpi` writes JFIF units 1 with the value (and keeps EXIF in step) and PNG
pHYs as `round(dpi / 0.0254)` pixels per metre, which reads back as
299.9994 for 300, as Pillow writes it.

## Gate

`make verify.jpegmeta` (about 25 s cold on 4 vCPU):

- 20 recorded fixtures built by `research/jpegmeta/make_fixtures.py` in the
  shapes cameras and phones write (Samsung-style little-endian EXIF with maker
  note, GPS and thumbnail; iPhone-style big-endian EXIF with XMP, ICC and an
  MPF index to a secondary image with its own GPS; Google motion photo;
  progressive with a comment between scans; restart markers with fill bytes;
  a 70 KB ICC over two APP2; CMYK + Adobe + IPTC; PNG eXIf / XMP / text /
  zTXt / tIME / iCCP, palette + tRNS, APNG, raw-profile EXIF; WebP lossy,
  lossless, animated; AVIF with an EXIF item; two phone-shaped HEIC files
  (infe v2 and v3, iloc file offsets and idat, with and without irot) and a
  HEIC header). `inspect` equals what Pillow read when they were built:
  format, size, orientation, DPI, GPS, position, capture time with offset and
  sub-seconds, make, model (HEIC: the truth by construction). Every prefix of
  every fixture reads without an error, and once the EXIF is whole it gives
  the same capture time, camera, orientation and position.
- Six strip modes on every fixture: image bytes identical (JPEG SOS..EOI,
  PNG IDAT, WebP bitstream), no location left, ICC byte for byte, output a
  fixed point of strip. GPS values are gone from the bytes, not only unlinked.
  A kept secondary image is still found through the rewritten MPF index.
- `set_dpi(300)` reads back as 300; JFIF and EXIF agree.
- `thumbnail` gives the Samsung-style fixture's 16 × 12 thumbnail where
  Pillow's IFD1 offset puts it, the same bytes from that TIFF block in a PNG
  `eXIf` chunk (bare and with the `Exif\0\0` prefix) and in a WebP `EXIF`
  chunk, nothing after the default strip, the same bytes after
  location-only; every mutated file's range lies in the file and starts with
  SOI. The fresh files below read their thumbnail back through the CLI byte
  for byte as built (about 1 in 7 JPEGs carries one), and files built without
  one exit 1.
- Every truncated prefix of every fixture (95,023 files), 120,000 mutated
  files (bit flips, truncation, lying length fields, inserted markers), EXIF
  loops, 65,535-entry IFDs, overflowing counts, 400 KB of fake SOIs after EOI,
  262,144 segments: no panic, and every successful strip keeps the image bytes
  and leaves no location. Peak heap stays under 2x the input + 1 MiB.
- With Python + Pillow: every output decoded by Pillow (and ImageMagick when
  installed) to the original's pixels, with EXIF / XMP / comments / GPS gone
  as the mode says; then 200 fresh random files (random seed, JPEG / PNG /
  WebP / AVIF, with real and broken dates, offsets, sub-seconds and camera
  names) through the CLI and the same checks, `inspect --json` equal to the
  capture time and camera computed from Pillow's EXIF.

`make verify-full.jpegmeta` (about 60 s) also rebuilds the fixtures with
today's Pillow and runs everything on them, 3,000 fresh random files and
2,000,000 mutated files with a random seed.

## CLI

```
jpegmeta inspect [--json] [--prefix] <file>
                                   format, size, orientation, DPI, GPS, capture time,
                                   camera, every segment; --prefix for the start of a file
jpegmeta strip [options] <in> <out>
    --exif=remove|gps|orientation|keep   --location-only
    --keep-xmp --keep-iptc --keep-comments --keep-trailer --keep-other --drop-icc
jpegmeta dpi <dpi> <in> <out>      JPEG JFIF + EXIF, PNG pHYs
jpegmeta pixels <file>             length and CRC-32 of the image-data bytes
jpegmeta thumbnail <in> <out>      the EXIF thumbnail JPEG as stored (range to stderr), exit 1 if none
```

Exit status 0 ok, 1 input rejected, 2 usage or I/O error. `<out>` may be `-`.

## Not done

- HEIC / AVIF metadata is read, not edited (browsers cannot open HEIC; the
  product asks for "Most Compatible" on the iPhone instead). Their size and
  XMP are not read.
- Compressed PNG text chunks (zTXt, compressed iTXt) are classified by keyword
  but not inflated, so location inside them is not reported; the default strip
  removes them anyway.
- Orientation is never applied to pixels (that needs a decoder); dropping it
  is reported as `Notice::OrientationDropped`.
