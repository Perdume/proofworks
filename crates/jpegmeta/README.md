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
| HEIC / AVIF | `ftyp` brands only, so a caller can say "this phone format does not open in a browser" | - | - |
| GIF / BMP / TIFF | recognised (size for GIF and BMP) | - | - |

## Use

```rust
use jpegmeta::{inspect, strip_report, set_dpi, pixel_bytes, StripOptions, ExifMode, Notice};

let info = inspect(&bytes)?;          // format, width, height, orientation, dpi, has_gps, gps, segments
if info.has_gps { /* "this photo says where it was taken" */ }

// default: EXIF, XMP, IPTC, comments, data after the image and unknown segments go; ICC stays
let r = strip_report(&bytes, &StripOptions::default())?;
if r.notices.contains(&Notice::OrientationDropped(6)) { /* the photo will now show sideways */ }

// location only: GPS IFD zeroed in place, XMP and the data after the image removed;
// camera, date, orientation, thumbnail, ICC stay
let clean = jpegmeta::strip(&bytes, &StripOptions::location_only())?;

// keep the photo upright but drop everything else from EXIF
let o = StripOptions { exif: ExifMode::OrientationOnly, ..StripOptions::default() };

let printed = set_dpi(&clean, 300)?;  // JPEG and PNG
assert_eq!(pixel_bytes(&printed)?, pixel_bytes(&bytes)?);
let json = info.to_json();            // for the WASM glue
```

`Info.segments` tile the file: in order, each starts where the previous one
ends. Each has a `kind`: `header`, `image`, `color`, `density` are never
removed; `exif`, `xmp`, `iptc`, `comment`, `icc`, `mpf`, `trailer`, `other`
are, as the options say.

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

- 18 recorded fixtures built by `research/jpegmeta/make_fixtures.py` in the
  shapes cameras and phones write (Samsung-style little-endian EXIF with maker
  note, GPS and thumbnail; iPhone-style big-endian EXIF with XMP, ICC and an
  MPF index to a secondary image with its own GPS; Google motion photo;
  progressive with a comment between scans; restart markers with fill bytes;
  a 70 KB ICC over two APP2; CMYK + Adobe + IPTC; PNG eXIf / XMP / text /
  zTXt / tIME / iCCP, palette + tRNS, APNG, raw-profile EXIF; WebP lossy,
  lossless, animated; AVIF; a HEIC header). `inspect` equals what Pillow read
  when they were built: format, size, orientation, DPI, GPS, position.
- Six strip modes on every fixture: image bytes identical (JPEG SOS..EOI,
  PNG IDAT, WebP bitstream), no location left, ICC byte for byte, output a
  fixed point of strip. GPS values are gone from the bytes, not only unlinked.
  A kept secondary image is still found through the rewritten MPF index.
- `set_dpi(300)` reads back as 300; JFIF and EXIF agree.
- Every truncated prefix of every fixture (95,023 files), 120,000 mutated
  files (bit flips, truncation, lying length fields, inserted markers), EXIF
  loops, 65,535-entry IFDs, overflowing counts, 400 KB of fake SOIs after EOI,
  262,144 segments: no panic, and every successful strip keeps the image bytes
  and leaves no location. Peak heap stays under 2x the input + 1 MiB.
- With Python + Pillow: every output decoded by Pillow (and ImageMagick when
  installed) to the original's pixels, with EXIF / XMP / comments / GPS gone
  as the mode says; then 200 fresh random files (random seed) through the CLI
  and the same checks.

`make verify-full.jpegmeta` (about 60 s) also rebuilds the fixtures with
today's Pillow and runs everything on them, 3,000 fresh random files and
2,000,000 mutated files with a random seed.

## CLI

```
jpegmeta inspect [--json] <file>   format, size, orientation, DPI, GPS, every segment
jpegmeta strip [options] <in> <out>
    --exif=remove|gps|orientation|keep   --location-only
    --keep-xmp --keep-iptc --keep-comments --keep-trailer --keep-other --drop-icc
jpegmeta dpi <dpi> <in> <out>      JPEG JFIF + EXIF, PNG pHYs
jpegmeta pixels <file>             length and CRC-32 of the image-data bytes
```

Exit status 0 ok, 1 input rejected, 2 usage or I/O error. `<out>` may be `-`.

## Not done

- HEIC / AVIF metadata is not edited (browsers cannot open HEIC; the product
  asks for "Most Compatible" on the iPhone instead).
- Compressed PNG text chunks (zTXt, compressed iTXt) are classified by keyword
  but not inflated, so location inside them is not reported; the default strip
  removes them anyway.
- Orientation is never applied to pixels (that needs a decoder); dropping it
  is reported as `Notice::OrientationDropped`.
