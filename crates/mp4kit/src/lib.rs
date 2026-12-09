//! # mp4kit
//!
//! Read and write the MP4 / QuickTime MOV **container** without decoding a
//! single frame. Zero dependencies, `#![no_std]` + `alloc`,
//! `#![forbid(unsafe_code)]`; it builds for `wasm32-unknown-unknown` as is.
//!
//! The reader finds where every sample (video frame, audio packet) lives, when
//! it is decoded and shown, and whether it is a key frame. The writer takes
//! samples someone else encoded (a browser's WebCodecs, or the bytes of
//! another file) and lays them out as a progressive MP4 with the index
//! (`moov`) in front, so a player can start before the file is fully read.
//!
//! | side | boxes |
//! |---|---|
//! | read | `ftyp`, `moov/mvhd`, `trak/tkhd` (matrix → rotation), `edts/elst`, `mdia/mdhd` (timescale, language), `hdlr`, `stsd` (avc1/avc3 + `avcC`, hvc1/hev1 + `hvcC`, mp4a + `esds` (also inside QuickTime `wave`), Opus + `dOps`, vp09 + `vpcC`, av01 + `av1C`), `stts`, `ctts` (v0 and signed v1), `stss`, `stps`, `sbgp rap `, `stsz`, `stz2`, `stsc`, `stco`, `co64`; fragments: `mvex/trex`, `moof/traf/tfhd/tfdt/trun` |
//! | write | `ftyp`, `moov` first (faststart), one `mdat`; `avc1`/`avc3`/`hvc1`/`hev1`/`vp09`/`av01` from a configuration record, `mp4a` (fresh `esds`) and `Opus` from their configs, any other entry copied as read; `stts`, `ctts` (v1 when an offset is negative), `stss`, `stsc`, `stsz`, `stco` or `co64` past 4 GiB, `elst` |
//!
//! [`Movie::packets`] turns the tables into the presentation timeline exactly
//! the way FFmpeg 6.1's `mov` demuxer does (edit lists, AAC priming, B-frame
//! delay, fragments), so `ffprobe -show_packets` and this crate agree packet
//! for packet: position, size, pts, dts, key and discard flags.
//!
//! The input is never read whole: [`Source::read_at`] fetches the index boxes
//! only (`moov`, each `moof`), which maps onto a browser's `File.slice` (for
//! example `FileReaderSync` in a worker).
//!
//! ```
//! use mp4kit::{Movie, Muxer, MuxOptions, Payload, SampleMeta};
//! # let file = mp4kit::testdata::tiny_mp4();
//! let movie = Movie::open(&file).unwrap();
//! let video = &movie.tracks()[0];
//! assert_eq!(video.codec, "avc1.64000a");
//! let mut mux = Muxer::new(MuxOptions::default());
//! let id = mux.add_track(video).unwrap();
//! for s in movie.samples(0) {
//!     let meta = SampleMeta { dts: s.dts, cts: s.cts, duration: s.duration, key: s.key };
//!     mux.push(id, meta, Payload::Ref { source: 0, offset: s.offset, len: s.size }).unwrap();
//! }
//! let parts = mux.finish().unwrap();
//! // parts[0] is ftyp + moov + mdat header; the rest are sample bytes in order
//! assert!(matches!(&parts[0], mp4kit::Part::Bytes(b) if &b[4..8] == b"ftyp"));
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

use alloc::string::String;
use alloc::vec::Vec;

mod bytes;
mod codec;
pub mod json;
mod read;
#[doc(hidden)]
pub mod testdata;
mod timeline;
mod write;

pub use read::Samples;
pub use write::{MuxOptions, Muxer, Part, Payload, SampleMeta, parts_len};

/// Random-access bytes: a slice in memory, a file on disk (the CLI), or a
/// browser `File` read in slices.
pub trait Source {
    /// Total length in bytes.
    fn size(&self) -> u64;
    /// Fill `buf` from `offset`; `false` if that range is not all there.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool;
}

impl Source for [u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        let Ok(o) = usize::try_from(offset) else {
            return false;
        };
        match o.checked_add(buf.len()) {
            Some(end) if end <= self.len() => {
                buf.copy_from_slice(&self[o..end]);
                true
            }
            _ => false,
        }
    }
}

impl<T: Source + ?Sized> Source for &T {
    fn size(&self) -> u64 {
        (**self).size()
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        (**self).read_at(offset, buf)
    }
}

impl Source for Vec<u8> {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> bool {
        self.as_slice().read_at(offset, buf)
    }
}

/// Why a file could not be read or written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Error {
    /// The bytes do not start like an MP4 / MOV file.
    NotMp4,
    /// The file has boxes but no movie header (`moov`); a recording that was
    /// cut off before it was finished looks like this.
    NoMovie,
    /// The movie header runs past the end of the input.
    Truncated,
    /// [`Source::read_at`] failed inside the input's stated length.
    Read,
    /// The movie header compresses its index (`cmov`), or a similar feature
    /// this crate does not read.
    Unsupported(&'static str),
    /// A cap in [`Limits`] was reached (hostile or absurd input).
    Limit(&'static str),
    /// The muxer was given something it cannot write.
    Mux(&'static str),
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::NotMp4 => f.write_str("not an MP4 or MOV file"),
            Error::NoMovie => f.write_str("no movie header (moov): the recording may not have been finished"),
            Error::Truncated => f.write_str("the movie header runs past the end of the file"),
            Error::Read => f.write_str("read failed"),
            Error::Unsupported(w) => write!(f, "unsupported: {w}"),
            Error::Limit(w) => write!(f, "limit reached: {w}"),
            Error::Mux(w) => write!(f, "cannot write: {w}"),
        }
    }
}

#[cfg(feature = "std")]
impl std::error::Error for Error {}

/// Result alias.
pub type Result<T> = core::result::Result<T, Error>;

/// Caps that keep a hostile file from costing more than a real one.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Largest `moov` box read into memory.
    pub max_moov: u64,
    /// Largest single `moof` box read into memory.
    pub max_moof: u64,
    /// Most samples (all tracks together). A real file never has more samples
    /// than bytes, so the effective cap is also the input length.
    pub max_samples: u32,
    /// Most top-level boxes walked.
    pub max_top_boxes: u32,
    /// Most tracks.
    pub max_tracks: u32,
    /// Most edit-list entries honoured per track.
    pub max_edits: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_moov: 256 << 20,
            max_moof: 64 << 20,
            max_samples: 1 << 22,
            max_top_boxes: 1 << 20,
            max_tracks: 256,
            max_edits: 1 << 16,
        }
    }
}

/// What a track carries, from its handler (`hdlr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `vide`
    Video,
    /// `soun`
    Audio,
    /// Anything else (subtitles, timecode, metadata, hint).
    Other,
}

impl Kind {
    /// `video`, `audio` or `other`.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Video => "video",
            Kind::Audio => "audio",
            Kind::Other => "other",
        }
    }
}

/// One edit-list entry (`elst`): play `duration` (in [`TrackInfo::edit_timescale`]
/// units, the movie's timescale) of media starting at `media_time` (in the
/// track's timescale); `media_time == -1` is an empty edit (a delay).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Edit {
    /// Segment duration in movie timescale units.
    pub duration: u64,
    /// Start in media time, or -1 for an empty edit.
    pub media_time: i64,
    /// Playback rate, 16.16 fixed point (0x10000 = normal).
    pub rate: i32,
}

/// Everything about one track that a decoder, a player or the muxer needs.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackInfo {
    /// `track_ID` from `tkhd`.
    pub id: u32,
    /// Video, audio or other.
    pub kind: Kind,
    /// Handler type (`vide`, `soun`, `text`, `tmcd`, ...).
    pub handler: [u8; 4],
    /// Sample entry type of the first description (`avc1`, `hvc1`, `mp4a`, ...).
    pub fourcc: [u8; 4],
    /// RFC 6381 codec string for WebCodecs / `canPlayType`: `avc1.64001f`,
    /// `hvc1.1.6.L93.B0`, `mp4a.40.2`, `opus`, `vp09.00.10.08`, `av01.0.04M.08`;
    /// the fourcc for anything else.
    pub codec: String,
    /// Decoder configuration: the `avcC` / `hvcC` / `vpcC` / `av1C` / `dOps`
    /// payload, or the AAC AudioSpecificConfig. This is what WebCodecs takes
    /// as `description`.
    pub codec_config: Vec<u8>,
    /// Media timescale (units per second) from `mdhd`.
    pub timescale: u32,
    /// Media duration from `mdhd`, in `timescale` units.
    pub duration: u64,
    /// Coded width from the sample entry (video).
    pub width: u32,
    /// Coded height from the sample entry (video).
    pub height: u32,
    /// Display width from `tkhd` (integer part of 16.16).
    pub display_width: u32,
    /// Display height from `tkhd` (integer part of 16.16).
    pub display_height: u32,
    /// Clockwise rotation in degrees a player applies to show the picture
    /// upright: 0, 90, 180 or 270 (nearest quarter turn of the matrix).
    pub rotation: u16,
    /// The `tkhd` transformation matrix as stored (a, b, u, c, d, v, x, y, w).
    pub matrix: [i32; 9],
    /// ISO 639-2/T language code from `mdhd` (`und` when unset).
    pub language: [u8; 3],
    /// Audio sampling rate (Hz); from the AudioSpecificConfig for AAC.
    pub sample_rate: u32,
    /// Audio channel count.
    pub channels: u16,
    /// Number of samples (moov tables plus fragments).
    pub sample_count: u32,
    /// Edit list, as stored.
    pub edits: Vec<Edit>,
    /// Timescale of [`Edit::duration`] (the movie's `mvhd` timescale).
    pub edit_timescale: u32,
    /// The whole first sample entry box as read (`stsd` child), so a muxer can
    /// copy entries it does not build itself.
    pub sample_entry: Vec<u8>,
    /// How many sample descriptions `stsd` lists (more than one is rare).
    pub descriptions: u32,
    /// Samples whose bytes lie (partly) past the end of the input.
    pub samples_past_end: u32,
}

impl TrackInfo {
    /// A track description for samples the caller encodes itself (for example
    /// WebCodecs `VideoEncoder` output). `fourcc` is `avc1`, `avc3`, `hvc1`,
    /// `hev1`, `vp09`, `av01`, `mp4a` or `Opus`; `config` is the matching
    /// configuration record (WebCodecs `decoderConfig.description`). For
    /// video set `width` / `height`, for audio `sample_rate` / `channels`.
    pub fn new(kind: Kind, fourcc: [u8; 4], config: Vec<u8>, timescale: u32) -> TrackInfo {
        TrackInfo {
            id: 0,
            kind,
            handler: match kind {
                Kind::Video => *b"vide",
                Kind::Audio => *b"soun",
                Kind::Other => *b"data",
            },
            fourcc,
            codec: codec::codec_string(&fourcc, &config),
            codec_config: config,
            timescale,
            duration: 0,
            width: 0,
            height: 0,
            display_width: 0,
            display_height: 0,
            rotation: 0,
            matrix: IDENTITY,
            language: *b"und",
            sample_rate: 0,
            channels: 0,
            sample_count: 0,
            edits: Vec::new(),
            edit_timescale: 0,
            sample_entry: Vec::new(),
            descriptions: 1,
            samples_past_end: 0,
        }
    }

    /// The same track turned by `degrees` clockwise (0, 90, 180, 270): sets
    /// [`TrackInfo::matrix`] and [`TrackInfo::rotation`] the way phones write them.
    pub fn with_rotation(mut self, degrees: u16) -> TrackInfo {
        let (w, h) = (self.display_width.max(self.width) as i32, self.display_height.max(self.height) as i32);
        let one = 0x10000;
        let z = 0x4000_0000;
        self.matrix = match degrees % 360 {
            90 => [0, one, 0, -one, 0, 0, h << 16, 0, z],
            180 => [-one, 0, 0, 0, -one, 0, w << 16, h << 16, z],
            270 => [0, -one, 0, one, 0, 0, 0, w << 16, z],
            _ => IDENTITY,
        };
        self.rotation = rotation_of(&self.matrix);
        self
    }
}

/// The identity matrix in `tkhd` form.
pub const IDENTITY: [i32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

/// Clockwise display rotation (0, 90, 180, 270) of a `tkhd` matrix, to the
/// nearest quarter turn.
pub fn rotation_of(m: &[i32; 9]) -> u16 {
    let (a, b) = (m[0] as i64, m[1] as i64);
    if a.abs() >= b.abs() {
        if a >= 0 { 0 } else { 180 }
    } else if b > 0 {
        90
    } else {
        270
    }
}

/// One sample as the tables describe it, in decoding order. Times are media
/// times in the track's timescale, before the edit list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    /// Byte offset in the file.
    pub offset: u64,
    /// Byte length.
    pub size: u32,
    /// Decoding time.
    pub dts: i64,
    /// Composition (presentation) time before edits: `dts` + composition offset.
    pub cts: i64,
    /// Time until the next sample.
    pub duration: u32,
    /// Sync sample (key frame); every audio sample is one.
    pub key: bool,
}

/// One packet on the presentation timeline, as FFmpeg's demuxer hands it out
/// (and `ffprobe -show_packets` prints it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Packet {
    /// Index into [`Movie::samples`] of this track.
    pub sample: u32,
    /// Byte offset in the file.
    pub offset: u64,
    /// Byte length.
    pub size: u32,
    /// Presentation timestamp (track timescale).
    pub pts: i64,
    /// Decoding timestamp (track timescale).
    pub dts: i64,
    /// Key frame.
    pub key: bool,
    /// Decode it but do not show it (before an edit's start, AAC priming).
    pub discard: bool,
}

/// An opened MP4 / MOV file: its brands, movie header and tracks.
#[derive(Clone, Debug)]
pub struct Movie {
    /// `ftyp` major brand (`isom`, `mp42`, `qt  `, ...); zeros without `ftyp`.
    pub major_brand: [u8; 4],
    /// `ftyp` compatible brands.
    pub compatible_brands: Vec<[u8; 4]>,
    /// `mvhd` timescale.
    pub timescale: u32,
    /// `mvhd` duration in `timescale` units.
    pub duration: u64,
    /// The file has movie fragments (`moof`).
    pub fragmented: bool,
    /// `moov` comes before the first `mdat` (playable while downloading).
    pub moov_first: bool,
    /// Input length in bytes.
    pub file_size: u64,
    pub(crate) tracks: Vec<read::Track>,
    pub(crate) limits: Limits,
}

impl Movie {
    /// Read the index of `src` with default [`Limits`].
    pub fn open(src: &dyn Source) -> Result<Movie> {
        read::open(src, Limits::default())
    }

    /// Read the index of `src` with explicit caps.
    pub fn open_with(src: &dyn Source, limits: Limits) -> Result<Movie> {
        read::open(src, limits)
    }

    /// Every track, in file order.
    pub fn tracks(&self) -> Vec<TrackInfo> {
        self.tracks.iter().map(|t| t.info.clone()).collect()
    }

    /// One track by position (0-based, file order).
    pub fn track(&self, index: usize) -> Option<&TrackInfo> {
        self.tracks.get(index).map(|t| &t.info)
    }

    /// The samples of track `index` (position, not `track_ID`) in decoding
    /// order; empty for an index out of range. Lazy: the tables stay compact.
    pub fn samples(&self, index: usize) -> Samples<'_> {
        read::Samples::new(self.tracks.get(index))
    }

    /// The presentation timeline of track `index`: FFmpeg-compatible packets
    /// (edit lists applied, AAC priming and pre-roll frames flagged
    /// `discard`). Errors only when the edit list would exceed [`Limits`].
    pub fn packets(&self, index: usize) -> Result<Vec<Packet>> {
        match self.tracks.get(index) {
            Some(t) => timeline::packets(self, t),
            None => Ok(Vec::new()),
        }
    }

    /// The movie as JSON (brands, timescale, tracks), for the CLI and WASM glue.
    pub fn info_json(&self) -> String {
        json::movie(self)
    }
}
