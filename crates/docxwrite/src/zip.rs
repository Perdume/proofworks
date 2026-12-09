//! A stored (uncompressed) ZIP writer and reader, enough to make a complete
//! `.docx` for tools and tests. Products pack [`crate::write`]'s parts with
//! `zipkit` instead (deflated).

use crate::Part;
use alloc::string::String;
use alloc::vec::Vec;

const fn crc_table() -> [u32; 256] {
    let mut t = [0u32; 256];
    let mut i = 0;
    while i < 256 {
        let mut c = i as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[i] = c;
        i += 1;
    }
    t
}

static CRC: [u32; 256] = crc_table();

/// CRC-32 (ISO-HDLC, the ZIP one).
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = CRC[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

fn u16le(o: &mut Vec<u8>, v: u16) {
    o.extend_from_slice(&v.to_le_bytes());
}

fn u32le(o: &mut Vec<u8>, v: u32) {
    o.extend_from_slice(&v.to_le_bytes());
}

/// DOS date and time of every entry: 1980-01-01 00:00, so output is reproducible.
const DOS_TIME: u16 = 0;
const DOS_DATE: u16 = (1 << 5) | 1;

/// Pack `parts` in order, all stored, names flagged UTF-8. Parts over 4 GiB or
/// more than 65,535 parts are out of scope (no ZIP64).
pub fn stored_zip(parts: &[Part]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for p in parts {
        let off = out.len() as u32;
        let crc = crc32(&p.data);
        let name = p.name.as_bytes();
        u32le(&mut out, 0x0403_4B50);
        u16le(&mut out, 20);
        u16le(&mut out, 0x0800);
        u16le(&mut out, 0);
        u16le(&mut out, DOS_TIME);
        u16le(&mut out, DOS_DATE);
        u32le(&mut out, crc);
        u32le(&mut out, p.data.len() as u32);
        u32le(&mut out, p.data.len() as u32);
        u16le(&mut out, name.len() as u16);
        u16le(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(&p.data);

        u32le(&mut central, 0x0201_4B50);
        u16le(&mut central, 20);
        u16le(&mut central, 20);
        u16le(&mut central, 0x0800);
        u16le(&mut central, 0);
        u16le(&mut central, DOS_TIME);
        u16le(&mut central, DOS_DATE);
        u32le(&mut central, crc);
        u32le(&mut central, p.data.len() as u32);
        u32le(&mut central, p.data.len() as u32);
        u16le(&mut central, name.len() as u16);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u16le(&mut central, 0);
        u32le(&mut central, 0);
        u32le(&mut central, off);
        central.extend_from_slice(name);
    }
    let cd_off = out.len() as u32;
    let cd_len = central.len() as u32;
    out.extend_from_slice(&central);
    u32le(&mut out, 0x0605_4B50);
    u16le(&mut out, 0);
    u16le(&mut out, 0);
    u16le(&mut out, parts.len() as u16);
    u16le(&mut out, parts.len() as u16);
    u32le(&mut out, cd_len);
    u32le(&mut out, cd_off);
    u16le(&mut out, 0);
    out
}

fn rd16(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}

fn rd32(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Read a ZIP whose entries are all stored (what [`stored_zip`] writes), through
/// its central directory, CRCs checked. `None` for anything else.
pub fn read_stored(b: &[u8]) -> Option<Vec<Part>> {
    let eocd = (0..=b.len().checked_sub(22)?).rev().take(65_557).find(|&i| rd32(b, i) == Some(0x0605_4B50))?;
    let n = rd16(b, eocd + 10)? as usize;
    let mut at = rd32(b, eocd + 16)? as usize;
    let mut parts = Vec::with_capacity(n);
    for _ in 0..n {
        if rd32(b, at)? != 0x0201_4B50 || rd16(b, at + 10)? != 0 {
            return None;
        }
        let crc = rd32(b, at + 16)?;
        let size = rd32(b, at + 20)? as usize;
        if rd32(b, at + 24)? as usize != size {
            return None;
        }
        let nlen = rd16(b, at + 28)? as usize;
        let extra = rd16(b, at + 30)? as usize;
        let comment = rd16(b, at + 32)? as usize;
        let off = rd32(b, at + 42)? as usize;
        let name = String::from_utf8(b.get(at + 46..at + 46 + nlen)?.to_vec()).ok()?;
        if rd32(b, off)? != 0x0403_4B50 {
            return None;
        }
        let lnlen = rd16(b, off + 26)? as usize;
        let lextra = rd16(b, off + 28)? as usize;
        let start = off.checked_add(30 + lnlen + lextra)?;
        let data = b.get(start..start.checked_add(size)?)?.to_vec();
        if crc32(&data) != crc {
            return None;
        }
        parts.push(Part { name, data, compress: true });
        at += 46 + nlen + extra + comment;
    }
    Some(parts)
}
