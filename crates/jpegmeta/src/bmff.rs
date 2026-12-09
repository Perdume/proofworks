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

/// Upper bound on boxes looked at, against hostile nesting and counts.
const MAX_BOXES: usize = 4096;

fn be(d: &[u8], o: usize, n: usize) -> Option<u64> {
    let b = d.get(o..o.checked_add(n)?)?;
    Some(b.iter().fold(0u64, |a, &x| a << 8 | x as u64))
}

/// Child boxes of `d`: (type, body). A box cut by the end of the data gives what is there.
fn boxes(d: &[u8]) -> alloc::vec::Vec<([u8; 4], &[u8])> {
    let mut v = alloc::vec::Vec::new();
    let mut p = 0usize;
    while p + 8 <= d.len() && v.len() < MAX_BOXES {
        let size = be(d, p, 4).unwrap_or(0);
        let ty = [d[p + 4], d[p + 5], d[p + 6], d[p + 7]];
        let (hdr, size) = match size {
            0 => (8, (d.len() - p) as u64),
            1 => match be(d, p + 8, 8) {
                Some(s) => (16, s),
                None => break,
            },
            s => (8, s),
        };
        if size < hdr as u64 {
            break;
        }
        let end = p.saturating_add(usize::try_from(size).unwrap_or(usize::MAX)).min(d.len());
        if p + hdr > end {
            break;
        }
        v.push((ty, &d[p + hdr..end]));
        p = end;
    }
    v
}

/// The bytes of the item of type `Exif` named in `meta/iinf` and located by `meta/iloc`
/// (construction method 0, file offsets, or 1, inside `meta/idat`), extents concatenated.
fn exif_item(d: &[u8]) -> Option<alloc::vec::Vec<u8>> {
    let top = boxes(d);
    let meta = top.iter().find(|(t, _)| t == b"meta")?.1.get(4..)?;
    let kids = boxes(meta);
    let iinf = kids.iter().find(|(t, _)| t == b"iinf")?.1;
    let iloc = kids.iter().find(|(t, _)| t == b"iloc")?.1;
    let idat = kids.iter().find(|(t, _)| t == b"idat").map(|x| x.1);
    // iinf: full box, entry count (16 bits in version 0, else 32), then infe boxes
    let skip = if *iinf.first()? == 0 { 6 } else { 8 };
    let mut exif_id = None;
    for (t, b) in boxes(iinf.get(skip..)?) {
        if &t != b"infe" || b.first().is_none_or(|&v| v < 2) {
            continue;
        }
        let (id, at) = if b[0] == 2 { (be(b, 4, 2)?, 6) } else { (be(b, 4, 4)?, 8) };
        if b.get(at + 2..at + 6) == Some(b"Exif") {
            exif_id = Some(id);
            break;
        }
    }
    let exif_id = exif_id?;
    // iloc
    let v = *iloc.first()?;
    if v > 2 {
        return None;
    }
    let mut p = 4;
    let a = *iloc.get(p)?;
    let b = *iloc.get(p + 1)?;
    let (osz, lsz, bsz) = ((a >> 4) as usize, (a & 15) as usize, (b >> 4) as usize);
    let isz = if v == 0 { 0 } else { (b & 15) as usize };
    if [osz, lsz, bsz, isz].iter().any(|&s| !matches!(s, 0 | 4 | 8)) {
        return None;
    }
    p += 2;
    let wide = if v < 2 { 2 } else { 4 };
    let count = be(iloc, p, wide)?;
    p += wide;
    for _ in 0..count.min(MAX_BOXES as u64) {
        let id = be(iloc, p, wide)?;
        p += wide;
        let method = if v == 0 {
            0
        } else {
            p += 2;
            be(iloc, p - 2, 2)? & 15
        };
        p += 2; // data_reference_index
        let base = be(iloc, p, bsz)?;
        p += bsz;
        let n = be(iloc, p, 2)?;
        p += 2;
        let mut out = alloc::vec::Vec::new();
        for _ in 0..n {
            p += isz;
            let off = be(iloc, p, osz)?;
            p += osz;
            let len = be(iloc, p, lsz)?;
            p += lsz;
            if id != exif_id {
                continue;
            }
            let src = match method {
                0 => d,
                1 => idat?,
                _ => return None,
            };
            let start = usize::try_from(base.checked_add(off)?).ok()?;
            let end = if len == 0 { src.len() } else { start.checked_add(usize::try_from(len).ok()?)? };
            out.extend_from_slice(src.get(start..end)?);
            if out.len() > d.len() {
                return None;
            }
        }
        if id == exif_id {
            return Some(out);
        }
    }
    None
}

/// The display orientation of the primary item as an EXIF orientation value, from its
/// `irot` (anticlockwise quarter turns) and `imir` (axis 0 vertical, 1 horizontal) properties,
/// as libavif and Pillow map them. `None` when the primary item has neither.
fn transform_orientation(d: &[u8]) -> Option<u16> {
    let top = boxes(d);
    let meta = top.iter().find(|(t, _)| t == b"meta")?.1.get(4..)?;
    let kids = boxes(meta);
    let pitm = kids.iter().find(|(t, _)| t == b"pitm")?.1;
    let primary = if *pitm.first()? == 0 { be(pitm, 4, 2)? } else { be(pitm, 4, 4)? };
    let iprp = boxes(kids.iter().find(|(t, _)| t == b"iprp")?.1);
    let ipco = boxes(iprp.iter().find(|(t, _)| t == b"ipco")?.1);
    let ipma = iprp.iter().find(|(t, _)| t == b"ipma")?.1;
    let (version, flags) = (*ipma.first()?, *ipma.get(3)?);
    let mut p = 4;
    let n = be(ipma, p, 4)?;
    p += 4;
    let (mut rot, mut mir) = (None, None);
    for _ in 0..n.min(MAX_BOXES as u64) {
        let wide = if version < 1 { 2 } else { 4 };
        let id = be(ipma, p, wide)?;
        p += wide;
        let k = *ipma.get(p)? as usize;
        p += 1;
        for _ in 0..k {
            let index = if flags & 1 != 0 {
                p += 2;
                be(ipma, p - 2, 2)? & 0x7FFF
            } else {
                p += 1;
                be(ipma, p - 1, 1)? & 0x7F
            } as usize;
            if id != primary || index == 0 {
                continue;
            }
            match ipco.get(index - 1).map(|(t, b)| (t, *b)) {
                Some((b"irot", b)) => rot = Some(*b.first()? & 3),
                Some((b"imir", b)) => mir = Some(*b.first()? & 1),
                _ => {}
            }
        }
        if id == primary {
            break;
        }
    }
    if rot.is_none() && mir.is_none() {
        return None;
    }
    Some(match (rot.unwrap_or(0), mir) {
        (0, None) => 1,
        (0, Some(axis)) => {
            if axis == 1 {
                2
            } else {
                4
            }
        }
        (1, None) => 8,
        (1, Some(axis)) => {
            if axis == 1 {
                7
            } else {
                5
            }
        }
        (2, None) => 3,
        (2, Some(axis)) => {
            if axis == 1 {
                4
            } else {
                2
            }
        }
        (_, None) => 6,
        (_, Some(axis)) => {
            if axis == 1 {
                5
            } else {
                7
            }
        }
    })
}

/// HEIC / AVIF: recognised, and the EXIF item read. The orientation is the one viewers
/// apply: from the primary item's `irot` / `imir` properties; a HEIF file without them is
/// shown as stored, so an EXIF orientation there reads as 1 (HEIF says to ignore it).
pub(crate) fn inspect(d: &[u8], format: Format) -> crate::Info {
    let mut info = crate::basic(d, format);
    if let Some(item) = exif_item(d) {
        // the item starts with a 32-bit offset to the TIFF header (after "Exif\0\0")
        let tiff = be(&item, 0, 4)
            .and_then(|k| item.get(4usize.checked_add(usize::try_from(k).ok()?)?..))
            .map(|t| t.strip_prefix(b"Exif\0\0").unwrap_or(t));
        if let Some(f) = tiff.and_then(crate::tiff::facts) {
            crate::apply_exif(&mut info, f);
        }
    }
    info.orientation = match transform_orientation(d) {
        Some(o) => Some(o),
        None => info.orientation.map(|_| 1),
    };
    info
}
