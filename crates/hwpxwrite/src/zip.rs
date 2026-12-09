//! A minimal ZIP writer that stores parts uncompressed, for the command line
//! tool and tests. Products pack the parts with `zipkit` (DEFLATE for every
//! part but `mimetype`); see [`crate::Part::compress`].

use crate::Part;
use alloc::vec::Vec;

/// CRC-32 (IEEE 802.3, reflected, as ZIP uses).
pub fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = !0u32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

fn u16le(v: &mut Vec<u8>, x: u16) {
    v.extend_from_slice(&x.to_le_bytes());
}
fn u32le(v: &mut Vec<u8>, x: u32) {
    v.extend_from_slice(&x.to_le_bytes());
}

/// Pack parts in the given order, all stored, no extra fields, UTF-8 names,
/// DOS time 1980-01-01 00:00 (byte-for-byte reproducible). Parts must be
/// under 4 GiB each and in total (no ZIP64).
pub fn stored_zip(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for p in parts {
        let offset = out.len() as u32;
        let crc = crc32(&p.data);
        let name = p.name.as_bytes();
        let ascii = name.is_ascii();
        let flags: u16 = if ascii { 0 } else { 1 << 11 };
        // local header
        u32le(&mut out, 0x0403_4B50);
        u16le(&mut out, 10); // version needed: 1.0, stored
        u16le(&mut out, flags);
        u16le(&mut out, 0); // stored
        u16le(&mut out, 0); // time
        u16le(&mut out, (1 << 5) | 1); // date 1980-01-01
        u32le(&mut out, crc);
        u32le(&mut out, p.data.len() as u32);
        u32le(&mut out, p.data.len() as u32);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(&p.data);
        // central directory entry
        u32le(&mut central, 0x0201_4B50);
        u16le(&mut central, (3 << 8) | 20); // made by Unix, 2.0
        u16le(&mut central, 10);
        u16le(&mut central, flags);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, (1 << 5) | 1);
        u32le(&mut central, crc);
        u32le(&mut central, p.data.len() as u32);
        u32le(&mut central, p.data.len() as u32);
        u16le(&mut central, name.len() as u16);
        u16le(&mut central, 0); // extra
        u16le(&mut central, 0); // comment
        u16le(&mut central, 0); // disk
        u16le(&mut central, 0); // internal attributes
        u32le(&mut central, 0o100644 << 16); // regular file, rw-r--r--
        u32le(&mut central, offset);
        central.extend_from_slice(name);
    }
    let cd_offset = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    u32le(&mut out, 0x0605_4B50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, parts.len() as u16);
    u16le(&mut out, parts.len() as u16);
    u32le(&mut out, cd_len);
    u32le(&mut out, cd_offset);
    u16le(&mut out, 0);
    out
}

/// Read back a ZIP of stored entries (what [`stored_zip`] writes): names and
/// data in order. `None` if the bytes are not such a ZIP.
pub fn read_stored(zip: &[u8]) -> Option<Vec<Part>> {
    let mut parts = Vec::new();
    let mut i = 0usize;
    let rd16 = |i: usize| -> Option<u16> { Some(u16::from_le_bytes(zip.get(i..i + 2)?.try_into().ok()?)) };
    let rd32 = |i: usize| -> Option<u32> { Some(u32::from_le_bytes(zip.get(i..i + 4)?.try_into().ok()?)) };
    while rd32(i)? == 0x0403_4B50 {
        let method = rd16(i + 8)?;
        let crc = rd32(i + 14)?;
        let csize = rd32(i + 18)? as usize;
        let size = rd32(i + 22)? as usize;
        let nlen = rd16(i + 26)? as usize;
        let xlen = rd16(i + 28)? as usize;
        if method != 0 || csize != size {
            return None;
        }
        let name = core::str::from_utf8(zip.get(i + 30..i + 30 + nlen)?).ok()?;
        let start = i + 30 + nlen + xlen;
        let data = zip.get(start..start + size)?;
        if crc32(data) != crc {
            return None;
        }
        parts.push(Part { name: alloc::string::String::from(name), data: data.to_vec(), compress: name != "mimetype" });
        i = start + size;
    }
    Some(parts)
}
