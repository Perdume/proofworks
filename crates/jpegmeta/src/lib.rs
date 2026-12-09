//! # jpegmeta
//!
//! Read, remove and edit photo metadata **without re-encoding**: the image
//! data bytes of the output are the image data bytes of the input. Zero
//! dependencies, `#![no_std]` + `alloc`, `#![forbid(unsafe_code)]`; it builds
//! for `wasm32-unknown-unknown` as is.
//!
//! | format | read | remove | DPI |
//! |---|---|---|---|
//! | JPEG | markers SOI..EOI, entropy data skipped (RST, stuffing, fill bytes), SOFn size and components, JFIF density, EXIF (IFD0, EXIF, GPS, IFD1 thumbnail; orientation, resolution, position), XMP, extended XMP, ICC, MPF, IPTC, Adobe, COM, data after EOI (secondary images, motion-photo video) | any of EXIF / GPS only / all but orientation, XMP, IPTC, comments, ICC, unknown APPn, data after EOI | JFIF density set or added; EXIF resolution kept in step |
//! | PNG | chunks with CRC-32, IHDR, pHYs, eXIf, tEXt / zTXt / iTXt (XMP and ImageMagick raw profiles classified), iCCP, APNG | eXIf, text chunks, tIME, unknown ancillary chunks | pHYs set or added |
//! | WebP | RIFF chunks, VP8X / VP8 / VP8L size, EXIF, XMP, ICCP, animation | EXIF, XMP, ICCP, unknown chunks; VP8X flags and RIFF size rewritten | - |
//! | HEIC / AVIF | `ftyp` brands only (so a caller can say "this phone format does not open in a browser") | - | - |
//! | GIF / BMP / TIFF | recognised, size for GIF and BMP | - | - |
//!
//! ```
//! # let jpeg = jpegmeta::testdata::tiny_jpeg_with_gps();
//! let info = jpegmeta::inspect(&jpeg).unwrap();
//! assert!(info.has_gps);
//! let clean = jpegmeta::strip(&jpeg, &jpegmeta::StripOptions::default()).unwrap();
//! assert!(!jpegmeta::inspect(&clean).unwrap().has_gps);
//! // the compressed image itself is untouched
//! assert_eq!(jpegmeta::pixel_bytes(&clean).unwrap(), jpegmeta::pixel_bytes(&jpeg).unwrap());
//! let printed = jpegmeta::set_dpi(&clean, 300).unwrap();
//! assert_eq!(jpegmeta::inspect(&printed).unwrap().dpi.unwrap().x, 300.0);
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;

mod bmff;
pub mod crc32;
mod jpeg;
mod json;
mod png;
#[doc(hidden)]
pub mod testdata;
mod tiff;
mod webp;

/// Upper bound on segments (markers, chunks) in one file. Real photos have
/// fewer than a few hundred; the cap bounds memory on hostile input.
pub const MAX_SEGMENTS: usize = 1 << 17;

/// Image container formats this crate recognises.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// JPEG / JFIF / EXIF JPEG.
    Jpeg,
    /// PNG and APNG.
    Png,
    /// WebP (lossy, lossless, extended, animated).
    WebP,
    /// HEIF / HEIC (iPhone and Samsung "high efficiency" photos). Recognised only.
    Heic,
    /// AVIF. Recognised only.
    Avif,
    /// GIF. Recognised only.
    Gif,
    /// BMP. Recognised only.
    Bmp,
    /// TIFF. Recognised only.
    Tiff,
}

impl Format {
    /// Lower-case short name: `jpeg`, `png`, `webp`, `heic`, `avif`, `gif`, `bmp`, `tiff`.
    pub fn name(self) -> &'static str {
        match self {
            Format::Jpeg => "jpeg",
            Format::Png => "png",
            Format::WebP => "webp",
            Format::Heic => "heic",
            Format::Avif => "avif",
            Format::Gif => "gif",
            Format::Bmp => "bmp",
            Format::Tiff => "tiff",
        }
    }
    /// True for the formats [`strip`] can rewrite (JPEG, PNG, WebP).
    pub fn editable(self) -> bool {
        matches!(self, Format::Jpeg | Format::Png | Format::WebP)
    }
}

/// What a segment holds. Only [`Kind::Exif`], [`Kind::Xmp`], [`Kind::Iptc`],
/// [`Kind::Comment`], [`Kind::Icc`], [`Kind::Mpf`], [`Kind::Trailer`] and
/// [`Kind::Other`] are ever removed; the rest define the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Container header that may be rewritten (JPEG SOI, PNG signature, RIFF header, WebP VP8X).
    Header,
    /// Compressed image data and everything a decoder needs for it
    /// (JPEG DQT, DHT, SOFn, SOS + entropy data, DRI, EOI; PNG IHDR, PLTE, tRNS, IDAT, APNG frames, IEND;
    /// WebP VP8, VP8L, ALPH, ANIM, ANMF; unknown critical PNG chunks and non-APP JPEG markers).
    Image,
    /// Colour interpretation (JPEG APP14 Adobe; PNG gAMA, cHRM, sRGB, cICP, mDCV, cLLI, sBIT).
    Color,
    /// Physical size (JPEG APP0 JFIF, PNG pHYs).
    Density,
    /// ICC colour profile (JPEG APP2 ICC_PROFILE, PNG iCCP, WebP ICCP).
    Icc,
    /// EXIF (JPEG APP1 Exif, PNG eXIf or a "Raw profile type exif" text chunk, WebP EXIF).
    Exif,
    /// XMP (JPEG APP1 standard and extended XMP, PNG iTXt XML:com.adobe.xmp, WebP XMP).
    Xmp,
    /// IPTC / Photoshop resources (JPEG APP13, PNG raw iptc / 8bim text chunk).
    Iptc,
    /// Free text (JPEG COM, PNG tEXt / zTXt / iTXt).
    Comment,
    /// JPEG APP2 MPF: index of the images stored after EOI.
    Mpf,
    /// Bytes after the end of the image (JPEG after EOI, PNG after IEND, WebP after the RIFF size):
    /// secondary images (depth maps, HDR gain maps), motion-photo video, appended junk.
    Trailer,
    /// Anything else that is safe to drop: unknown APPn (JFXX thumbnails, FlashPix, JUMBF / C2PA, Ducky, ...),
    /// PNG tIME and unknown ancillary chunks, unknown WebP chunks.
    Other,
}

impl Kind {
    /// Lower-case name used by the CLI and JSON.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Header => "header",
            Kind::Image => "image",
            Kind::Color => "color",
            Kind::Density => "density",
            Kind::Icc => "icc",
            Kind::Exif => "exif",
            Kind::Xmp => "xmp",
            Kind::Iptc => "iptc",
            Kind::Comment => "comment",
            Kind::Mpf => "mpf",
            Kind::Trailer => "trailer",
            Kind::Other => "other",
        }
    }
}

/// The container-level name of a segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Id {
    /// A JPEG marker (the byte after `0xFF`): `0xE1` is APP1, `0xDA` SOS, ...
    Marker(u8),
    /// A PNG or WebP chunk type / FourCC.
    Chunk([u8; 4]),
    /// The bytes after the end of the image.
    Trailer,
}

impl Id {
    /// Display name: JPEG marker names (`APP1`, `SOF2`, `SOS`, `FFxx` for the rest),
    /// chunk types as text (non-printable bytes as `?`), `trailer`.
    pub fn name(&self) -> String {
        match self {
            Id::Marker(m) => json::marker_name(*m),
            Id::Chunk(c) => {
                c.iter().map(|&b| if b.is_ascii_graphic() || b == b' ' { b as char } else { '?' }).collect()
            }
            Id::Trailer => String::from("trailer"),
        }
    }
}

/// One segment of the file. Segments tile the file: in order, each starts
/// where the previous one ends, and together they cover every byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seg {
    /// What it holds.
    pub kind: Kind,
    /// Its container name.
    pub id: Id,
    /// Byte offset in the file (for JPEG: the first `0xFF`, fill bytes included).
    pub offset: usize,
    /// Length in bytes (JPEG SOS: header and entropy-coded data; PNG: length, type, data and CRC).
    pub len: usize,
}

/// Where a resolution came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DpiSource {
    /// JPEG APP0 JFIF density (units 1 = inch or 2 = cm).
    Jfif,
    /// EXIF IFD0 XResolution / YResolution / ResolutionUnit.
    Exif,
    /// PNG pHYs (unit 1 = metre).
    Phys,
}

/// Resolution in dots per inch. Pillow reports the same numbers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dpi {
    /// Horizontal dots per inch.
    pub x: f64,
    /// Vertical dots per inch.
    pub y: f64,
    /// The field it was read from.
    pub source: DpiSource,
}

/// A position from the EXIF GPS IFD, in decimal degrees (south and west negative).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpsPos {
    /// Latitude.
    pub lat: f64,
    /// Longitude.
    pub lon: f64,
}

/// Which EXIF tag a capture time came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TakenTag {
    /// 0x9003, when the picture was taken.
    DateTimeOriginal,
    /// 0x9004, when it was digitised (scanners; equal to the original on cameras).
    DateTimeDigitized,
    /// IFD0 0x0132, when the file was last changed (often by an editor).
    DateTime,
}

impl TakenTag {
    /// The EXIF tag name.
    pub fn name(self) -> &'static str {
        match self {
            TakenTag::DateTimeOriginal => "DateTimeOriginal",
            TakenTag::DateTimeDigitized => "DateTimeDigitized",
            TakenTag::DateTime => "DateTime",
        }
    }
}

/// When the photo was taken, as the camera's clock said: the first readable of
/// DateTimeOriginal, DateTimeDigitized and DateTime. A value that is not
/// `YYYY:MM:DD HH:MM:SS`, or not a real date and time (`0000:00:00 00:00:00`,
/// blanks, month 13, 30 February), is skipped for the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Taken {
    /// 1..=9999.
    pub year: u16,
    /// 1..=12.
    pub month: u8,
    /// 1..=31, valid for the month.
    pub day: u8,
    /// 0..=23.
    pub hour: u8,
    /// 0..=59.
    pub minute: u8,
    /// 0..=59.
    pub second: u8,
    /// From the matching SubSecTime tag (0x9291 / 0x9292 / 0x9290): "5" is 500 ms, "123456" 123 ms.
    pub subsec_ms: Option<u16>,
    /// Minutes east of UTC from the matching OffsetTime tag (0x9011 / 0x9012 / 0x9010), `"+09:00"` is 540.
    pub offset_min: Option<i16>,
    /// Which tag the date came from.
    pub tag: TakenTag,
}

impl Taken {
    /// `2026-03-02T14:30:15+09:00`, or without the offset when there is none (local time).
    pub fn iso(&self) -> String {
        use core::fmt::Write;
        let mut s = String::with_capacity(25);
        let _ = write!(
            s,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        );
        if let Some(o) = self.offset_min {
            let a = o.unsigned_abs();
            let _ = write!(s, "{}{:02}:{:02}", if o < 0 { '-' } else { '+' }, a / 60, a % 60);
        }
        s
    }
}

/// Something odd that did not stop the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Warning {
    /// The file ends before the end-of-image marker / IEND / declared RIFF size.
    Truncated,
    /// Bytes where a JPEG marker was expected (libjpeg skips them too); they stay with the segment before them.
    Junk {
        /// Where they start.
        offset: usize,
        /// How many.
        len: usize,
    },
    /// A PNG chunk whose CRC-32 does not match (kept byte for byte).
    BadCrc {
        /// Offset of the chunk.
        offset: usize,
    },
    /// An EXIF block that could not be parsed (kept or removed as a whole).
    BadExif {
        /// Offset of the segment holding it.
        offset: usize,
    },
}

/// What [`inspect`] found.
#[derive(Clone, Debug, PartialEq)]
pub struct Info {
    /// Container format.
    pub format: Format,
    /// Width in pixels (0 when not read: HEIC, AVIF, TIFF).
    pub width: u32,
    /// Height in pixels (0 when not read; JPEG may also say 0 and give it in DNL).
    pub height: u32,
    /// JPEG colour components (1 grey, 3 YCbCr, 4 CMYK / YCCK); 0 for other formats.
    pub components: u8,
    /// JPEG progressive (SOF2, SOF6, SOF10, SOF14).
    pub progressive: bool,
    /// APNG or animated WebP.
    pub animated: bool,
    /// EXIF orientation tag (1 upright, 3 rotated 180°, 6 rotate 90° clockwise to view, 8 counter-clockwise; 2, 4, 5, 7 mirrored).
    /// `None` when there is no tag.
    pub orientation: Option<u16>,
    /// Resolution: JFIF first, then EXIF (JPEG); pHYs (PNG).
    pub dpi: Option<Dpi>,
    /// Location data anywhere in the file: an EXIF GPS IFD with any tag besides the version,
    /// XMP GPS properties, a GPS IFD in an image stored after EOI, or a QuickTime `©xyz` atom in a motion-photo trailer.
    pub has_gps: bool,
    /// The position from the main EXIF GPS IFD, when it has latitude and longitude.
    pub gps: Option<GpsPos>,
    /// The EXIF block carries a thumbnail image (IFD1).
    pub has_thumbnail: bool,
    /// When the photo was taken (EXIF), see [`Taken`].
    pub taken: Option<Taken>,
    /// Camera maker (EXIF Make), trimmed; `None` when absent or blank.
    pub make: Option<String>,
    /// Camera model (EXIF Model), trimmed; `None` when absent or blank.
    pub model: Option<String>,
    /// Every segment, in file order, tiling the file.
    pub segments: Vec<Seg>,
    /// Oddities that did not stop the reader.
    pub warnings: Vec<Warning>,
}

impl Info {
    /// True when some segment has this kind.
    pub fn has(&self, kind: Kind) -> bool {
        self.segments.iter().any(|s| s.kind == kind)
    }
    /// Total bytes of segments of this kind.
    pub fn bytes_of(&self, kind: Kind) -> usize {
        self.segments.iter().filter(|s| s.kind == kind).map(|s| s.len).sum()
    }
    /// The whole report as one JSON object (the WASM glue passes it as is).
    pub fn to_json(&self) -> String {
        json::info(self)
    }
}

/// What to do with EXIF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExifMode {
    /// Leave it as it is.
    Keep,
    /// Keep EXIF but remove the GPS IFD: the IFD0 pointer is taken out and the GPS
    /// directory and its values are overwritten with zeros, in place (every other offset,
    /// maker notes and the thumbnail stay valid).
    RemoveGps,
    /// Replace EXIF by a 26-byte block holding only the orientation tag, so the photo
    /// still shows the right way up; removed entirely when the orientation is absent or 1.
    OrientationOnly,
    /// Remove it.
    Remove,
}

/// What [`strip`] removes. The default removes everything that is not needed to
/// show the picture, except the ICC profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StripOptions {
    /// EXIF handling (default [`ExifMode::Remove`]).
    pub exif: ExifMode,
    /// Remove XMP (default true).
    pub xmp: bool,
    /// Remove IPTC / Photoshop resources (default true).
    pub iptc: bool,
    /// Remove comments and PNG text chunks (default true).
    pub comments: bool,
    /// Remove the ICC profile (default false: colours would shift).
    pub icc: bool,
    /// Remove data after the end of the image and the JPEG MPF index that points into it (default true).
    pub trailer: bool,
    /// Remove other non-image segments: unknown APPn, PNG tIME and unknown ancillary chunks, unknown WebP chunks (default true).
    pub other: bool,
}

impl Default for StripOptions {
    fn default() -> Self {
        StripOptions {
            exif: ExifMode::Remove,
            xmp: true,
            iptc: true,
            comments: true,
            icc: false,
            trailer: true,
            other: true,
        }
    }
}

impl StripOptions {
    /// Remove nothing (a starting point for removing one thing).
    pub fn none() -> Self {
        StripOptions {
            exif: ExifMode::Keep,
            xmp: false,
            iptc: false,
            comments: false,
            icc: false,
            trailer: false,
            other: false,
        }
    }
    /// "Location only": the EXIF GPS IFD, XMP (where editors put GPS) and the data after
    /// the image (secondary images and motion-photo video carry their own location).
    /// Camera, date, orientation, thumbnail, ICC, comments and IPTC stay.
    pub fn location_only() -> Self {
        StripOptions { exif: ExifMode::RemoveGps, xmp: true, trailer: true, ..StripOptions::none() }
    }
    /// True when this segment kind goes (EXIF depends on the mode and is handled separately).
    fn drops(&self, kind: Kind) -> bool {
        match kind {
            Kind::Header | Kind::Image | Kind::Color | Kind::Density => false,
            Kind::Exif => self.exif == ExifMode::Remove,
            Kind::Xmp => self.xmp,
            Kind::Iptc => self.iptc,
            Kind::Comment => self.comments,
            Kind::Icc => self.icc,
            Kind::Mpf | Kind::Trailer => self.trailer,
            Kind::Other => self.other,
        }
    }
}

/// A note from [`strip_report`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// EXIF with this orientation was removed; viewers will now show the stored pixels
    /// unrotated (use [`ExifMode::OrientationOnly`] to keep it).
    OrientationDropped(u16),
    /// The output still has location data (a kept XMP, a kept trailer, or an EXIF block too damaged to edit).
    GpsRemains,
}

/// The result of [`strip_report`].
#[derive(Clone, Debug, PartialEq)]
pub struct Stripped {
    /// The new file.
    pub data: Vec<u8>,
    /// Segments of the input that were removed whole.
    pub removed: Vec<Seg>,
    /// Segments of the input that were rewritten (EXIF edited, VP8X flags, RIFF header).
    pub edited: Vec<Seg>,
    /// Things the caller should tell the user.
    pub notices: Vec<Notice>,
}

/// Everything that can go wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Not an image format this crate recognises.
    UnknownFormat,
    /// Recognised, but this operation does not handle it (HEIC, AVIF, GIF, BMP, TIFF; DPI on WebP).
    Unsupported(Format),
    /// The input ends inside a structure it promises (the text says which).
    Truncated(&'static str),
    /// A structure is malformed (the text says which).
    Corrupt(&'static str),
    /// More than [`MAX_SEGMENTS`] segments.
    TooManySegments,
    /// DPI must be 1..=65535.
    BadDpi,
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::UnknownFormat => f.write_str("not a JPEG, PNG, WebP, HEIC, AVIF, GIF, BMP or TIFF file"),
            Error::Unsupported(x) => write!(f, "{} files are recognised but not edited", x.name()),
            Error::Truncated(w) => write!(f, "truncated: {w}"),
            Error::Corrupt(w) => write!(f, "corrupt: {w}"),
            Error::TooManySegments => write!(f, "more than {MAX_SEGMENTS} segments"),
            Error::BadDpi => f.write_str("DPI must be between 1 and 65535"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// Recognise the container from its first bytes.
pub fn detect(d: &[u8]) -> Option<Format> {
    // a bare SOI is a JPEG cut short (and what is left of one after its metadata went)
    if d.len() >= 2 && d[0] == 0xFF && d[1] == 0xD8 && d.get(2).is_none_or(|&b| b == 0xFF) {
        Some(Format::Jpeg)
    } else if d.starts_with(png::SIGNATURE) {
        Some(Format::Png)
    } else if d.len() >= 12 && &d[0..4] == b"RIFF" && &d[8..12] == b"WEBP" {
        Some(Format::WebP)
    } else if let Some(f) = bmff::detect(d) {
        Some(f)
    } else if d.starts_with(b"GIF87a") || d.starts_with(b"GIF89a") {
        Some(Format::Gif)
    } else if d.len() >= 26 && d.starts_with(b"BM") {
        Some(Format::Bmp)
    } else if d.starts_with(b"II*\0") || d.starts_with(b"MM\0*") {
        Some(Format::Tiff)
    } else {
        None
    }
}

/// Read the structure and the facts a photo tool needs.
pub fn inspect(d: &[u8]) -> Result<Info, Error> {
    read(d, false)
}

/// [`inspect`] for the first part of a file (say its first 256 KB): a segment or chunk cut
/// by the end of the data ends the walk with [`Warning::Truncated`] instead of an error. What
/// was read before the cut (EXIF with orientation, capture time, camera, GPS) is reported; the
/// cut segment is the last one listed, so the segments still tile the data. Not for
/// [`strip`] or [`set_dpi`], which want whole files.
pub fn inspect_prefix(d: &[u8]) -> Result<Info, Error> {
    read(d, true)
}

fn read(d: &[u8], prefix: bool) -> Result<Info, Error> {
    match detect(d).ok_or(Error::UnknownFormat)? {
        Format::Jpeg => jpeg::inspect(d, 0, prefix),
        Format::Png => png::inspect(d, prefix),
        Format::WebP => webp::inspect(d, prefix),
        f @ (Format::Heic | Format::Avif) => Ok(bmff::inspect(d, f)),
        f => Ok(basic(d, f)),
    }
}

/// Copy what EXIF says into the report (the first EXIF block of a file).
pub(crate) fn apply_exif(info: &mut Info, f: tiff::Facts) {
    info.orientation = f.orientation;
    info.has_gps |= f.gps;
    info.gps = f.gps_pos.map(|(lat, lon)| GpsPos { lat, lon });
    info.has_thumbnail = f.thumbnail;
    info.taken = f.taken;
    info.make = f.make;
    info.model = f.model;
}

/// The byte range of the EXIF thumbnail in the file `d`: the JPEG that IFD1 points at
/// (JPEGInterchangeFormat / JPEGInterchangeFormatLength) inside the first EXIF block, which is
/// a JPEG APP1 `Exif` segment, a PNG `eXIf` chunk or a WebP `EXIF` chunk. `d[range]` is that
/// JPEG as stored, ready for a decoder. A tool that covered part of a photo compares it with
/// the photo: editors that keep the EXIF block keep the thumbnail made before the cover.
///
/// `None` when there is no such thumbnail ([`Info::has_thumbnail`] is also true for an
/// uncompressed strip thumbnail, which has no JPEG to give), when the pointer does not land on
/// a JPEG SOI inside the block, for a PNG whose EXIF is a hex "Raw profile" text chunk, and for
/// HEIC / AVIF (their thumbnails are separate image items, not EXIF). A stated length that runs
/// past the EXIF block is cut at its end.
pub fn thumbnail(d: &[u8]) -> Option<core::ops::Range<usize>> {
    let info = inspect(d).ok()?;
    if let Some(s) = info.segments.iter().find(|s| s.kind == Kind::Exif) {
        let seg = d.get(s.offset..s.offset + s.len)?;
        let (data, base) = match info.format {
            Format::Jpeg => {
                // fill bytes, the marker, the length, then "Exif\0\0" (the payload's first 6 bytes)
                let m = seg.iter().position(|&b| b != 0xFF)?;
                let at = m + 1 + 2;
                let len = usize::from(u16::from_be_bytes([*seg.get(m + 1)?, *seg.get(m + 2)?]));
                let body = seg.get(at..(m + 1 + len).min(seg.len()))?;
                (body.get(6..)?, s.offset + at + 6)
            }
            Format::Png | Format::WebP => {
                let ty = seg.get(4..8)?;
                if info.format == Format::Png && ty != b"eXIf" {
                    return None; // a "Raw profile type exif" text chunk: hex, no byte range
                }
                let n = match info.format {
                    Format::Png => u32::from_be_bytes(seg.get(0..4)?.try_into().ok()?),
                    _ => u32::from_le_bytes(seg.get(4..8)?.try_into().ok()?),
                } as usize;
                let (data, mut base) = if info.format == Format::Png {
                    (seg.get(8..8usize.checked_add(n)?)?, s.offset + 8)
                } else {
                    // WebP: FourCC, size, data
                    (seg.get(8..8usize.checked_add(n)?.min(seg.len()))?, s.offset + 8)
                };
                let t = data.strip_prefix(b"Exif\0\0").unwrap_or(data);
                base += data.len() - t.len();
                (t, base)
            }
            _ => return None,
        };
        // the first EXIF block is the one inspect reports
        return tiff::thumbnail(data).map(|r| base + r.start..base + r.end);
    }
    None
}

/// Remove metadata. The image segments are copied byte for byte.
pub fn strip(d: &[u8], opts: &StripOptions) -> Result<Vec<u8>, Error> {
    strip_report(d, opts).map(|s| s.data)
}

/// [`strip`], with what was removed or rewritten and what the user should hear about.
pub fn strip_report(d: &[u8], opts: &StripOptions) -> Result<Stripped, Error> {
    let info = inspect(d)?;
    let mut out = match info.format {
        Format::Jpeg => jpeg::strip(d, &info, opts)?,
        Format::Png => png::strip(d, &info, opts)?,
        Format::WebP => webp::strip(d, &info, opts)?,
        f => return Err(Error::Unsupported(f)),
    };
    if let (ExifMode::Remove, Some(o)) = (opts.exif, info.orientation) {
        if o != 1 && info.has(Kind::Exif) {
            out.notices.push(Notice::OrientationDropped(o));
        }
    }
    if inspect(&out.data).map(|i| i.has_gps).unwrap_or(true) {
        out.notices.push(Notice::GpsRemains);
    }
    Ok(out)
}

/// Write the resolution: JPEG JFIF density (added after SOI when missing; EXIF
/// XResolution / YResolution / ResolutionUnit, when present, rewritten in place to agree),
/// PNG pHYs (added before the first IDAT when missing). The image segments are untouched.
pub fn set_dpi(d: &[u8], dpi: u16) -> Result<Vec<u8>, Error> {
    if dpi == 0 {
        return Err(Error::BadDpi);
    }
    let info = inspect(d)?;
    match info.format {
        Format::Jpeg => jpeg::set_dpi(d, &info, dpi),
        Format::Png => png::set_dpi(d, &info, dpi),
        f => Err(Error::Unsupported(f)),
    }
}

/// The bytes that define the picture, concatenated: every [`Kind::Image`] segment
/// (for JPEG: DQT, DHT, SOFn, DRI, each SOS with its entropy-coded data, EOI; for PNG:
/// IHDR, PLTE, tRNS, IDAT, APNG frames, IEND; for WebP: VP8 / VP8L / ALPH / ANIM / ANMF).
/// [`strip`] and [`set_dpi`] never change them; the tests compare them before and after.
pub fn pixel_bytes(d: &[u8]) -> Result<Vec<u8>, Error> {
    let info = inspect(d)?;
    if !info.format.editable() {
        return Err(Error::Unsupported(info.format));
    }
    let mut v = Vec::new();
    for s in info.segments.iter().filter(|s| s.kind == Kind::Image) {
        v.extend_from_slice(&d[s.offset..s.offset + s.len]);
    }
    Ok(v)
}

fn basic(d: &[u8], format: Format) -> Info {
    let (width, height) = match format {
        Format::Gif if d.len() >= 10 => {
            (u16::from_le_bytes([d[6], d[7]]) as u32, u16::from_le_bytes([d[8], d[9]]) as u32)
        }
        Format::Bmp if d.len() >= 26 => {
            let w = i32::from_le_bytes([d[18], d[19], d[20], d[21]]);
            let h = i32::from_le_bytes([d[22], d[23], d[24], d[25]]);
            (w.unsigned_abs(), h.unsigned_abs())
        }
        _ => (0, 0),
    };
    Info {
        format,
        width,
        height,
        components: 0,
        progressive: false,
        animated: false,
        orientation: None,
        dpi: None,
        has_gps: false,
        gps: None,
        has_thumbnail: false,
        taken: None,
        make: None,
        model: None,
        segments: Vec::new(),
        warnings: Vec::new(),
    }
}

/// `needle` occurs in `hay` (no allocation; fine for the short needles used here).
pub(crate) fn contains(hay: &[u8], needle: &[u8]) -> bool {
    find(hay, needle, 0).is_some()
}

/// First occurrence of `needle` in `hay` at or after `from`.
pub(crate) fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return None;
    }
    let first = needle[0];
    let last = hay.len() - needle.len();
    let mut i = from;
    while i <= last {
        i += hay[i..=last].iter().position(|&b| b == first)?;
        if &hay[i..i + needle.len()] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// XMP that carries a position (exif:GPSLatitude / GPSLongitude, as attribute or element).
pub(crate) fn xmp_has_gps(x: &[u8]) -> bool {
    contains(x, b"GPSLatitude") || contains(x, b"GPSLongitude")
}

/// Shared tail of the inspectors: push a segment, enforcing the cap.
pub(crate) fn push(segs: &mut Vec<Seg>, kind: Kind, id: Id, offset: usize, len: usize) -> Result<(), Error> {
    if segs.len() >= MAX_SEGMENTS {
        return Err(Error::TooManySegments);
    }
    segs.push(Seg { kind, id, offset, len });
    Ok(())
}
