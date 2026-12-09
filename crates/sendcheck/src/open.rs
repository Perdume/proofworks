//! Reading the `.xlsx` container (with zipkit) into an [`ooxmlscan::Package`],
//! refusing what is not an Office package or would cost more than it should,
//! and writing a package back.

use std::collections::BTreeSet;
use std::string::{String, ToString};
use std::vec::Vec;

use ooxmlscan::{DocKind, Package};
use zipkit::read::Archive;
use zipkit::write::{FileOptions, Writer};

/// Caps on what one file may cost.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Largest input file.
    pub max_input: usize,
    /// Most entries in the container.
    pub max_entries: usize,
    /// Largest single part after decompression.
    pub max_part: usize,
    /// Largest total of all parts after decompression.
    pub max_total: usize,
    /// A part larger than [`Limits::ratio_floor`] that decompresses to more
    /// than this many times its stored size is treated as a compression bomb.
    pub max_ratio: u64,
    /// Parts up to this size are never refused for their ratio.
    pub ratio_floor: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            max_input: 200 << 20,
            max_entries: 20_000,
            max_part: 256 << 20,
            max_total: 512 << 20,
            max_ratio: 500,
            ratio_floor: 16 << 20,
        }
    }
}

/// Why a file cannot be checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Zero bytes.
    Empty,
    /// Not a ZIP container at all.
    NotZip,
    /// A ZIP container, but not an Office document.
    NotOffice,
    /// An Excel 97-2003 (`.xls`) or other compound file without encryption.
    Legacy,
    /// Password-protected: the content is encrypted.
    Encrypted,
    /// An Office document that is not a workbook (Word, PowerPoint).
    OtherKind(DocKind),
    /// Larger than a limit (the text says which).
    TooLarge(&'static str),
    /// Decompresses to far more than its size (compression bomb shape).
    Bomb,
    /// Two entries with the same name, or entries sharing bytes: programs
    /// would disagree on what the file holds.
    Ambiguous,
    /// Damaged container (the text says how).
    Damaged(String),
}

impl Refusal {
    /// Stable code.
    pub fn code(&self) -> &'static str {
        match self {
            Refusal::Empty => "empty",
            Refusal::NotZip => "not-zip",
            Refusal::NotOffice => "not-office",
            Refusal::Legacy => "legacy",
            Refusal::Encrypted => "encrypted",
            Refusal::OtherKind(DocKind::Word) => "word",
            Refusal::OtherKind(DocKind::Presentation) => "presentation",
            Refusal::OtherKind(_) => "not-workbook",
            Refusal::TooLarge(_) => "too-large",
            Refusal::Bomb => "bomb",
            Refusal::Ambiguous => "ambiguous",
            Refusal::Damaged(_) => "damaged",
        }
    }

    /// One plain Korean sentence for the person who dropped the file.
    pub fn message_ko(&self) -> String {
        match self {
            Refusal::Empty => "빈 파일이에요.".into(),
            Refusal::NotZip => "엑셀 파일(.xlsx)이 아니에요. 엑셀에서 연 뒤 '다른 이름으로 저장'에서 Excel 통합 문서(.xlsx)로 저장해 주세요.".into(),
            Refusal::NotOffice => "압축 파일이지만 엑셀 문서가 아니에요.".into(),
            Refusal::Legacy => "예전 엑셀 형식(.xls)이라 점검할 수 없어요. 엑셀에서 '다른 이름으로 저장'으로 Excel 통합 문서(.xlsx)로 저장한 뒤 다시 넣어 주세요.".into(),
            Refusal::Encrypted => "암호가 걸린 파일이라 안을 볼 수 없어요. 엑셀에서 암호를 풀고 저장한 뒤 다시 넣어 주세요.".into(),
            Refusal::OtherKind(DocKind::Word) => "워드 문서예요. 지금은 엑셀 파일(.xlsx)만 점검해요.".into(),
            Refusal::OtherKind(DocKind::Presentation) => "파워포인트 문서예요. 지금은 엑셀 파일(.xlsx)만 점검해요.".into(),
            Refusal::OtherKind(_) => "엑셀 통합 문서가 아니에요. 지금은 엑셀 파일(.xlsx)만 점검해요.".into(),
            Refusal::TooLarge(what) => std::format!("파일이 너무 커서 점검하지 않았어요 ({what})."),
            Refusal::Bomb => "풀면 크기가 비정상적으로 커지는 파일이에요. 열지 않는 것이 좋아요.".into(),
            Refusal::Ambiguous => "같은 이름의 항목이 겹쳐 있어 프로그램마다 다르게 읽을 수 있는 파일이에요. 엑셀에서 다시 저장한 뒤 넣어 주세요.".into(),
            Refusal::Damaged(why) => std::format!("파일이 손상되어 읽을 수 없어요 ({why})."),
        }
    }
}

/// A package read from a container, with the order its entries had.
#[derive(Clone, Debug)]
pub struct Opened {
    pub package: Package,
    /// Part names in container order (directories left out).
    pub order: Vec<String>,
}

const CFB_MAGIC: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Does a compound file hold an `EncryptedPackage` stream (an encrypted
/// Office Open XML document)? Directory entry names are UTF-16LE.
fn cfb_encrypted(b: &[u8]) -> bool {
    let needle: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    b.windows(needle.len()).any(|w| w == needle.as_slice())
}

fn zip_error(e: zipkit::Error) -> Refusal {
    match e {
        zipkit::Error::NotZip => Refusal::NotZip,
        zipkit::Error::Overlap => Refusal::Ambiguous,
        zipkit::Error::Limit(w) => Refusal::TooLarge(w),
        zipkit::Error::Unsupported("encrypted entry") => Refusal::Encrypted,
        e => Refusal::Damaged(e.to_string()),
    }
}

/// Read `bytes` as an Office package.
pub fn open(bytes: &[u8], lim: &Limits) -> Result<Opened, Refusal> {
    if bytes.is_empty() {
        return Err(Refusal::Empty);
    }
    if bytes.len() > lim.max_input {
        return Err(Refusal::TooLarge("파일 크기"));
    }
    if bytes.starts_with(&CFB_MAGIC) {
        return Err(if cfb_encrypted(bytes) { Refusal::Encrypted } else { Refusal::Legacy });
    }
    let zl = zipkit::read::Limits {
        max_entries: lim.max_entries,
        max_central_dir: 64 << 20,
    };
    let archive = Archive::open_with(bytes, &zl).map_err(zip_error)?;
    let mut package = Package::new();
    let mut order = Vec::new();
    let mut seen = BTreeSet::new();
    let mut total = 0usize;
    for e in &archive.entries {
        if e.is_dir() {
            continue;
        }
        if e.is_encrypted() {
            return Err(Refusal::Encrypted);
        }
        let name = String::from_utf8_lossy(&e.name).into_owned();
        let key = ooxmlscan::package::normalize(&name).to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(Refusal::Ambiguous);
        }
        if e.uncompressed_size > lim.max_part as u64 {
            return Err(Refusal::TooLarge("파일 안 항목 하나의 크기"));
        }
        if e.uncompressed_size > lim.ratio_floor && e.uncompressed_size > e.compressed_size.saturating_mul(lim.max_ratio)
        {
            return Err(Refusal::Bomb);
        }
        let room = lim.max_total.saturating_sub(total).min(lim.max_part);
        if e.uncompressed_size > room as u64 {
            return Err(Refusal::TooLarge("풀었을 때 전체 크기"));
        }
        let data = archive.extract(bytes, e, room).map_err(zip_error)?;
        total += data.len();
        package.insert(&name, data);
        order.push(name);
    }
    if !package.contains("[Content_Types].xml") {
        return Err(Refusal::NotOffice);
    }
    Ok(Opened { package, order })
}

/// Write `pkg` as a ZIP container: parts that were in `order` keep their
/// position, `[Content_Types].xml` goes first, new parts (if any) go last.
pub fn write(pkg: &Package, order: &[String]) -> Vec<u8> {
    let mut names: Vec<&str> = Vec::new();
    let mut done = BTreeSet::new();
    let ct = "[Content_Types].xml";
    for n in core::iter::once(ct).chain(order.iter().map(|s| s.as_str())).chain(pkg.names()) {
        let key = ooxmlscan::package::normalize(n).to_ascii_lowercase();
        if pkg.contains(n) && done.insert(key) {
            names.push(n);
        }
    }
    let mut w = Writer::new();
    let opt = FileOptions::default();
    for n in names {
        let data = pkg.get(n).unwrap_or_default();
        let stored = ooxmlscan::package::normalize(n);
        // The writer only fails on sizes beyond 4 GiB entries x 65,535, which
        // the reading limits rule out.
        let _ = w.add_file(stored.as_bytes(), data, &opt);
    }
    w.finish(b"")
}
