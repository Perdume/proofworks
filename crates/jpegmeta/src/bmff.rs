//! ISO base media file format (`ftyp` box) brands: HEIC / HEIF and AVIF.
use crate::Format;

const HEIC: [&[u8; 4]; 10] = [b"heic", b"heix", b"heim", b"heis", b"hevc", b"hevx", b"hevm", b"hevs", b"mif1", b"msf1"];
const AVIF: [&[u8; 4]; 2] = [b"avif", b"avis"];

/// `Some(Heic | Avif)` when the file starts with an `ftyp` box naming one of their brands.
/// AVIF wins when both are named (AVIF files list `mif1` too).
pub(crate) fn detect(d: &[u8]) -> Option<Format> {
    if d.len() < 12 || &d[4..8] != b"ftyp" {
        return None;
    }
    let size = u32::from_be_bytes([d[0], d[1], d[2], d[3]]) as usize;
    let end = size.clamp(12, 4096).min(d.len());
    let mut brands = d[8..12].chunks_exact(4).chain(d[16.min(end)..end].chunks_exact(4));
    let (mut heic, mut avif) = (false, false);
    for b in brands.by_ref() {
        avif |= AVIF.iter().any(|x| &x[..] == b);
        heic |= HEIC.iter().any(|x| &x[..] == b);
    }
    if avif {
        Some(Format::Avif)
    } else if heic {
        Some(Format::Heic)
    } else {
        None
    }
}
