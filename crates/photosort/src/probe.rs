//! What a file is and when it was taken.
//!
//! [`probe`] looks at the parts of a file supplied so far and either answers
//! or asks for one more byte range ([`Need`]). [`decide`] then picks the
//! capture time, best evidence first:
//!
//! 1. photo metadata: EXIF DateTimeOriginal, DateTimeDigitized, DateTime, then XMP;
//! 2. video metadata: QuickTime `com.apple.quicktime.creationdate` (local time
//!    with offset), user data `©day`, then `mvhd` creation time (UTC, shown in
//!    the caller's zone);
//! 3. a time written in the file name ([`crate::fname`]);
//! 4. the file's modified time (in the caller's zone).

use crate::bmff::{self, Brand, Need, Src, VideoMeta};
use crate::exif::{self, Camera, TakenTag};
use crate::fname;
use crate::json::push_str;
use crate::when::{DateTime, offset_text};

/// Photo, video or something else.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Kind {
    /// A still picture.
    Photo,
    /// A movie.
    Video,
    /// Neither (sidecars like `.AAE`, documents): listed, not copied.
    Other,
}

impl Kind {
    /// Name used in JSON.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Photo => "photo",
            Kind::Video => "video",
            Kind::Other => "other",
        }
    }
    /// Parse [`Kind::name`].
    pub fn parse(s: &str) -> Option<Kind> {
        Some(match s {
            "photo" => Kind::Photo,
            "video" => Kind::Video,
            "other" => Kind::Other,
            _ => return None,
        })
    }
}

/// What [`probe`] found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Photo, video or other.
    pub kind: Kind,
    /// Container: `jpeg`, `png`, `webp`, `heic`, `avif`, `gif`, `bmp`, `tiff`,
    /// `cr3`, `mov`, `mp4`, `3gp`; or `""` when only the extension was used.
    pub format: &'static str,
    /// From EXIF / XMP (photos).
    pub camera: Camera,
    /// From `moov` (videos).
    pub video: VideoMeta,
    /// EXIF orientation (JPEG, PNG, WebP).
    pub orientation: Option<u16>,
    /// Pixel size where the container says it (JPEG, PNG, WebP, GIF, BMP).
    pub width: u32,
    /// Pixel height.
    pub height: u32,
}

/// Bytes read whole for a JPEG, PNG, WebP or TIFF (their metadata can sit
/// anywhere before the picture data, or after it in PNG).
pub const WHOLE: u64 = 64 << 20;
/// What a caller should supply first for any file.
pub const HEAD: u64 = 1 << 20;

const PHOTO_EXT: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "webp", "heic", "heif", "hif", "avif", "gif", "bmp",
    "tif", "tiff", "dng", "cr2", "cr3", "crw", "nef", "nrw", "arw", "srf", "sr2", "orf", "rw2",
    "raf", "pef", "srw", "x3f", "3fr", "iiq", "jxl",
];
const VIDEO_EXT: &[&str] = &[
    "mp4", "m4v", "mov", "qt", "3gp", "3g2", "avi", "mkv", "webm", "wmv", "asf", "mts", "m2ts",
    "ts", "mpg", "mpeg", "vob", "flv", "insv", "lrv",
];

/// The extension of the last path component, lower-case, without the dot.
pub fn extension(path: &str) -> String {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match base.rfind('.') {
        Some(i) if i > 0 && i + 1 < base.len() => base[i + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

/// The last path component.
pub fn base_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// Look at the supplied parts of a file of `size` bytes named `name`.
/// Always supply `[0, min(size, HEAD))` first.
pub fn probe(src: &Src, name: &str) -> Result<Found, Need> {
    let size = src.size;
    let mut f = Found {
        kind: Kind::Other,
        format: "",
        camera: Camera::default(),
        video: VideoMeta::default(),
        orientation: None,
        width: 0,
        height: 0,
    };
    let head = src.get(0, size.min(64))?.unwrap_or(&[]);
    match bmff::brand(head) {
        Some(Brand::Heif) => {
            f.kind = Kind::Photo;
            f.format = if jpegmeta::detect(head) == Some(jpegmeta::Format::Avif) {
                "avif"
            } else {
                "heic"
            };
            // jpegmeta reads the EXIF item (iinf + iloc) and the turn (irot / imir)
            if size <= WHOLE {
                let d = src.get(0, size)?.unwrap_or(&[]);
                if let Ok(info) = jpegmeta::inspect(d) {
                    f.camera = exif::camera(&info, d);
                    f.orientation = info.orientation;
                }
            }
            return Ok(f);
        }
        Some(Brand::Cr3) => {
            f.kind = Kind::Photo;
            f.format = "cr3";
            return Ok(f);
        }
        Some(Brand::Movie) => {
            f.kind = Kind::Video;
            f.format = match head.get(4..12) {
                Some(b) if &b[..4] == b"ftyp" && &b[4..] == b"qt  " => "mov",
                Some(b) if &b[..4] == b"ftyp" && &b[4..7] == b"3g2" => "3gp",
                Some(b) if &b[..4] == b"ftyp" && &b[4..7] == b"3gp" => "3gp",
                Some(b) if &b[..4] == b"ftyp" => "mp4",
                _ => "mov",
            };
            f.video = bmff::video_meta(src)?;
            return Ok(f);
        }
        None => {}
    }
    use jpegmeta::Format as F;
    let detected = jpegmeta::detect(head).or_else(|| raw_tiff(head).then_some(F::Tiff));
    match detected {
        Some(fmt @ (F::Jpeg | F::Png | F::WebP)) => {
            f.kind = Kind::Photo;
            f.format = fmt.name();
            let d = src.get(0, size.min(WHOLE))?.unwrap_or(&[]);
            // a file cut short (or longer than WHOLE) still has its EXIF near the start
            if let Ok(info) = jpegmeta::inspect(d).or_else(|_| jpegmeta::inspect_prefix(d)) {
                f.camera = exif::camera(&info, d);
                f.orientation = info.orientation;
                f.width = info.width;
                f.height = info.height;
            }
        }
        Some(F::Tiff) => {
            f.kind = Kind::Photo;
            f.format = "tiff";
            let d = src.get(0, size.min(WHOLE))?.unwrap_or(&[]);
            f.camera = exif::read_tiff(d).unwrap_or_default();
        }
        Some(fmt) => {
            f.kind = Kind::Photo;
            f.format = fmt.name();
            if let Ok(info) = jpegmeta::inspect(head) {
                f.width = info.width;
                f.height = info.height;
            }
        }
        None => {
            let ext = extension(name);
            f.kind = if PHOTO_EXT.contains(&ext.as_str()) {
                Kind::Photo
            } else if VIDEO_EXT.contains(&ext.as_str()) {
                Kind::Video
            } else {
                Kind::Other
            };
        }
    }
    Ok(f)
}

/// TIFF-like raw files whose magic number is not 42 (Olympus ORF, Panasonic RW2).
fn raw_tiff(h: &[u8]) -> bool {
    matches!(
        h.get(..4),
        Some([b'I', b'I', b'R', b'O'] | [b'I', b'I', b'R', b'S'] | [b'I', b'I', 0x55, 0])
    )
}

/// Where a capture time came from, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Source {
    /// EXIF or XMP inside the photo.
    Exif(TakenTag),
    /// `com.apple.quicktime.creationdate` in a video.
    QuickTime,
    /// `©day` in a video's user data.
    UserData,
    /// The `mvhd` creation time of a video (UTC).
    Mvhd,
    /// A time written in the file name.
    FileName,
    /// The file's modified time.
    Modified,
}

impl Source {
    /// Short name used in JSON: `exif`, `xmp`, `quicktime`, `userdata`, `mvhd`, `name`, `modified`.
    pub fn name(self) -> &'static str {
        match self {
            Source::Exif(TakenTag::Xmp) => "xmp",
            Source::Exif(_) => "exif",
            Source::QuickTime => "quicktime",
            Source::UserData => "userdata",
            Source::Mvhd => "mvhd",
            Source::FileName => "name",
            Source::Modified => "modified",
        }
    }
    /// 0 is the most trustworthy; used to pick which copy of a file to keep.
    pub fn rank(self) -> u8 {
        match self {
            Source::Exif(TakenTag::DateTimeOriginal) => 0,
            Source::Exif(TakenTag::DateTimeDigitized) => 1,
            Source::QuickTime => 2,
            Source::UserData => 3,
            Source::Exif(TakenTag::Xmp) => 4,
            Source::Mvhd => 5,
            Source::Exif(TakenTag::DateTime) => 6,
            Source::FileName => 7,
            Source::Modified => 8,
        }
    }
    /// Parse the JSON form (`source` and, for EXIF, `tag`).
    pub fn parse(source: &str, tag: Option<&str>) -> Option<Source> {
        Some(match source {
            "exif" => Source::Exif(match tag? {
                "DateTimeOriginal" => TakenTag::DateTimeOriginal,
                "DateTimeDigitized" => TakenTag::DateTimeDigitized,
                "DateTime" => TakenTag::DateTime,
                _ => return None,
            }),
            "xmp" => Source::Exif(TakenTag::Xmp),
            "quicktime" => Source::QuickTime,
            "userdata" => Source::UserData,
            "mvhd" => Source::Mvhd,
            "name" => Source::FileName,
            "modified" => Source::Modified,
            _ => return None,
        })
    }
}

/// The capture time photosort uses for a file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct When {
    /// Local wall time: the name and folder come from it.
    pub at: DateTime,
    /// Milliseconds (orders photos taken in the same second).
    pub ms: Option<u16>,
    /// Offset from UTC in minutes, when known (written, or the caller's zone
    /// for times that were UTC).
    pub offset: Option<i16>,
    /// Where it came from.
    pub source: Source,
}

impl When {
    /// `{"at":"2026-03-02 14:30:15","ms":120,"offset":540,"source":"exif","tag":"DateTimeOriginal"}`.
    pub fn to_json(&self) -> String {
        let mut s = String::from("{\"at\":");
        push_str(&mut s, &self.at.display());
        if let Some(ms) = self.ms {
            s.push_str(&format!(",\"ms\":{ms}"));
        }
        if let Some(o) = self.offset {
            s.push_str(&format!(",\"offset\":{o},\"zone\":\"{}\"", offset_text(o)));
        }
        s.push_str(",\"source\":");
        push_str(&mut s, self.source.name());
        if let Source::Exif(t) = self.source {
            if t != TakenTag::Xmp {
                s.push_str(",\"tag\":");
                push_str(&mut s, t.name());
            }
        }
        s.push('}');
        s
    }

    /// Moment as Unix seconds, when the offset is known.
    pub fn unix(&self) -> Option<i64> {
        self.offset.map(|o| self.at.to_unix() - o as i64 * 60)
    }
}

/// Pick the capture time of a probed file. `mtime_ms` is the file's
/// modified time (Unix milliseconds); `zone` (minutes east of UTC) turns UTC
/// times into local wall time.
pub fn decide(f: &Found, name: &str, mtime_ms: Option<i64>, zone: i16) -> Option<When> {
    let local = |unix: i64| DateTime::from_unix(unix + zone as i64 * 60);
    if let Some(t) = f.camera.taken {
        return Some(When {
            at: t.at,
            ms: t.subsec_ms,
            offset: t.offset_min,
            source: Source::Exif(t.tag),
        });
    }
    if let Some((at, ms, offset)) = f.video.creationdate {
        return Some(When {
            at,
            ms,
            offset,
            source: Source::QuickTime,
        });
    }
    if let Some((at, ms, offset)) = f.video.day {
        return Some(When {
            at,
            ms,
            offset,
            source: Source::UserData,
        });
    }
    if let Some(u) = f.video.mvhd_unix {
        if let Some(at) = local(u) {
            return Some(When {
                at,
                ms: None,
                offset: Some(zone),
                source: Source::Mvhd,
            });
        }
    }
    if let Some(n) = fname::from_name(base_name(name)) {
        let at = if n.utc {
            local(n.at.to_unix())
        } else {
            Some(n.at)
        };
        if let Some(at) = at {
            return Some(When {
                at,
                ms: n.ms,
                offset: n.utc.then_some(zone),
                source: Source::FileName,
            });
        }
    }
    let ms = mtime_ms?;
    let at = local(ms.div_euclid(1000))?;
    Some(When {
        at,
        ms: Some(ms.rem_euclid(1000) as u16),
        offset: Some(zone),
        source: Source::Modified,
    })
}

/// One line of JSON for a probed file (the `probe` operation's answer).
pub fn found_json(f: &Found, when: Option<&When>, ext: &str) -> String {
    let mut s = String::from("{\"kind\":");
    push_str(&mut s, f.kind.name());
    s.push_str(",\"format\":");
    push_str(&mut s, f.format);
    s.push_str(",\"ext\":");
    push_str(&mut s, ext);
    s.push_str(",\"when\":");
    match when {
        Some(w) => s.push_str(&w.to_json()),
        None => s.push_str("null"),
    }
    let make = f.camera.make.as_ref().or(f.video.make.as_ref());
    let model = f.camera.model.as_ref().or(f.video.model.as_ref());
    for (k, v) in [("make", make), ("model", model)] {
        s.push_str(&format!(",\"{k}\":"));
        match v {
            Some(v) => push_str(&mut s, v),
            None => s.push_str("null"),
        }
    }
    s.push_str(",\"camera\":");
    match camera_text(make, model) {
        Some(c) => push_str(&mut s, &c),
        None => s.push_str("null"),
    }
    match f.orientation {
        Some(o) => s.push_str(&format!(",\"orientation\":{o}")),
        None => s.push_str(",\"orientation\":null"),
    }
    s.push_str(&format!(",\"width\":{},\"height\":{}}}", f.width, f.height));
    s
}

/// `Apple iPhone 15` from make and model (the model alone when it already starts with the make).
pub fn camera_text(make: Option<&String>, model: Option<&String>) -> Option<String> {
    match (make, model) {
        (Some(a), Some(b)) if b.to_lowercase().starts_with(&a.to_lowercase()) => Some(b.clone()),
        (Some(a), Some(b)) => Some(format!("{a} {b}")),
        (Some(a), None) => Some(a.clone()),
        (None, Some(b)) => Some(b.clone()),
        (None, None) => None,
    }
}

/// The extension a renamed copy gets: the original's, lower-case, with
/// `jpeg`/`jpe`/`jfif` as `jpg`; the container's when the name has none.
pub fn out_ext(name: &str, f: &Found) -> String {
    let e = extension(name);
    match e.as_str() {
        "jpeg" | "jpe" | "jfif" => "jpg".into(),
        "" => match f.format {
            "jpeg" => "jpg".into(),
            "tiff" => "tif".into(),
            other => other.into(),
        },
        _ => e,
    }
}

/// Run [`probe`] to the end over a whole file in memory (tests, command line).
pub fn probe_all(d: &[u8], name: &str) -> Found {
    let src = Src {
        size: d.len() as u64,
        pieces: vec![(0, d)],
    };
    probe(&src, name).expect("the whole file is there")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bmff::tests::{heic, mov, rounds};
    use crate::exif::tests::exif_block;

    fn jpeg_with(exif: &[u8]) -> Vec<u8> {
        let mut d = vec![0xFF, 0xD8, 0xFF, 0xE1];
        d.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
        d.extend_from_slice(exif);
        d.extend_from_slice(&jpegmeta::testdata::tiny_jpeg_with_gps()[2..]);
        d
    }

    #[test]
    fn jpeg_exif_wins_over_name_and_mtime() {
        let e = exif_block(
            true,
            &[(0x010F, b"samsung\0"), (0x0110, b"SM-S921N\0")],
            &[(0x9003, b"2026:03:02 14:30:15\0")],
        );
        let d = jpeg_with(&e);
        let f = probe_all(&d, "20250101_000000.jpg");
        assert_eq!((f.kind, f.format), (Kind::Photo, "jpeg"));
        let w = decide(&f, "20250101_000000.jpg", Some(0), 540).unwrap();
        assert_eq!(
            (w.at.display().as_str(), w.source),
            (
                "2026-03-02 14:30:15",
                Source::Exif(TakenTag::DateTimeOriginal)
            )
        );
        assert_eq!(
            camera_text(f.camera.make.as_ref(), f.camera.model.as_ref()).as_deref(),
            Some("samsung SM-S921N")
        );
    }

    #[test]
    fn name_then_modified_time() {
        let d = jpegmeta::testdata::tiny_jpeg_with_gps();
        let f = probe_all(&d, "x");
        // the tiny test JPEG carries no capture time
        assert_eq!(f.camera.taken, None);
        let w = decide(&f, "KakaoTalk_20260305_091500123.jpg", Some(0), 540).unwrap();
        assert_eq!(
            (w.at.display().as_str(), w.ms, w.source),
            ("2026-03-05 09:15:00", Some(123), Source::FileName)
        );
        let w = decide(&f, "PXL_20260302_053015123.jpg", None, 540).unwrap();
        assert_eq!(
            (w.at.display().as_str(), w.offset),
            ("2026-03-02 14:30:15", Some(540))
        );
        // 2026-03-02 05:30:15.250 UTC seen from Seoul
        let w = decide(&f, "scan.jpg", Some(1_772_429_415_250), 540).unwrap();
        assert_eq!(
            (w.at.display().as_str(), w.ms, w.source),
            ("2026-03-02 14:30:15", Some(250), Source::Modified)
        );
        assert_eq!(w.unix(), Some(1_772_429_415));
        assert_eq!(decide(&f, "scan.jpg", None, 540), None);
    }

    #[test]
    fn videos_and_heic_by_ranges() {
        let t = (DateTime::new(2026, 3, 8, 1, 10, 10).unwrap().to_unix() + bmff::EPOCH_1904) as u32;
        let d = mov(2_000_000, t, None);
        let (f, n) = rounds(&d, HEAD as usize, |s| probe(s, "20260308_101010.mp4"));
        assert_eq!(n, 3);
        assert_eq!((f.kind, f.format), (Kind::Video, "mov"));
        let w = decide(&f, "20260308_101010.mp4", Some(0), 540).unwrap();
        assert_eq!(
            (w.at.display().as_str(), w.source),
            ("2026-03-08 10:10:10", Source::Mvhd)
        );
        let d = mov(100, t, Some("2026-03-08T10:10:11+09:00"));
        let w = decide(&probe_all(&d, "a.mov"), "a.mov", None, 0).unwrap();
        assert_eq!(
            (w.at.display().as_str(), w.offset, w.source),
            ("2026-03-08 10:10:11", Some(540), Source::QuickTime)
        );
        // HEIC: the EXIF item in mdat or in idat, read by jpegmeta, by ranges too
        let e = exif_block(
            false,
            &[(0x010F, b"Apple\0"), (0x0110, b"iPhone 15\0")],
            &[(0x9003, b"2026:03:03 08:00:00\0"), (0x9011, b"+09:00\0")],
        );
        for idat in [false, true] {
            let d = heic(&e[6..], idat);
            let f = probe_all(&d, "IMG_0005.HEIC");
            assert_eq!((f.kind, f.format), (Kind::Photo, "heic"));
            let w = decide(&f, "IMG_0005.HEIC", None, 0).unwrap();
            assert_eq!(
                (w.at.display().as_str(), w.offset),
                ("2026-03-03 08:00:00", Some(540)),
                "idat {idat}"
            );
            assert_eq!(
                camera_text(f.camera.make.as_ref(), f.camera.model.as_ref()).as_deref(),
                Some("Apple iPhone 15")
            );
            let (g, n) = rounds(&d, 64, |s| probe(s, "IMG_0005.HEIC"));
            assert_eq!(g, f);
            assert_eq!(n, 2);
        }
    }

    #[test]
    fn kinds_by_extension_and_out_ext() {
        let f = probe_all(b"bplist00", "IMG_0001.AAE");
        assert_eq!(f.kind, Kind::Other);
        assert_eq!(probe_all(b"RIFF....AVI LIST", "clip.AVI").kind, Kind::Video);
        assert_eq!(probe_all(b"\0\0\0\x0cjP  ", "a.jxl").kind, Kind::Photo);
        assert_eq!(probe_all(b"", "empty.jpg").kind, Kind::Photo);
        let j = probe_all(&jpegmeta::testdata::tiny_jpeg_with_gps(), "a");
        assert_eq!(out_ext("DSC0001.JPEG", &j), "jpg");
        assert_eq!(out_ext("photo", &j), "jpg");
        assert_eq!(out_ext("a.HEIC", &j), "heic");
        assert_eq!(extension("dir.v2/README"), "");
        assert_eq!(extension(".hidden"), "");
    }

    #[test]
    fn when_json() {
        let w = When {
            at: DateTime::new(2026, 3, 2, 14, 30, 15).unwrap(),
            ms: Some(120),
            offset: Some(540),
            source: Source::Exif(TakenTag::DateTimeOriginal),
        };
        assert_eq!(
            w.to_json(),
            r#"{"at":"2026-03-02 14:30:15","ms":120,"offset":540,"zone":"+09:00","source":"exif","tag":"DateTimeOriginal"}"#
        );
        for s in [
            Source::Exif(TakenTag::DateTimeOriginal),
            Source::Exif(TakenTag::Xmp),
            Source::Mvhd,
            Source::Modified,
        ] {
            let tag = if let Source::Exif(t) = s {
                Some(t.name())
            } else {
                None
            };
            assert_eq!(Source::parse(s.name(), tag), Some(s));
        }
    }
}
