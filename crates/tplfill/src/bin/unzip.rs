//! Just enough ZIP for the command line tool to open a .docx or .hwpx: the central directory,
//! stored and deflated entries (RFC 1951, after Mark Adler's puff), CRC-32 checked. The
//! library itself takes parts already unzipped.

use std::collections::BTreeMap;

fn u16le(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32le(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(i..i + 4)?.try_into().ok()?))
}

/// Largest total of uncompressed bytes accepted (against zip bombs).
pub const MAX_TOTAL: usize = 2 << 30;

/// Every entry of the archive, by name.
pub fn unzip(z: &[u8]) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let bad = |w: &str| format!("not a readable .docx or .hwpx (zip): {w}");
    let start = z.len().saturating_sub(65_557);
    let eocd = (start..z.len().saturating_sub(21))
        .rev()
        .find(|&i| z[i..].starts_with(b"PK\x05\x06"))
        .ok_or_else(|| bad("no end of central directory"))?;
    let count = u16le(z, eocd + 10).ok_or_else(|| bad("short"))? as usize;
    let mut p = u32le(z, eocd + 16).ok_or_else(|| bad("short"))? as usize;
    let mut out = BTreeMap::new();
    let mut total = 0usize;
    for _ in 0..count {
        if u32le(z, p) != Some(0x0201_4b50) {
            return Err(bad("damaged central directory"));
        }
        let flags = u16le(z, p + 8).ok_or_else(|| bad("short"))?;
        let method = u16le(z, p + 10).ok_or_else(|| bad("short"))?;
        let crc = u32le(z, p + 16).ok_or_else(|| bad("short"))?;
        let csize = u32le(z, p + 20).ok_or_else(|| bad("short"))? as usize;
        let usize_ = u32le(z, p + 24).ok_or_else(|| bad("short"))? as usize;
        let nlen = u16le(z, p + 28).ok_or_else(|| bad("short"))? as usize;
        let xlen = u16le(z, p + 30).ok_or_else(|| bad("short"))? as usize;
        let clen = u16le(z, p + 32).ok_or_else(|| bad("short"))? as usize;
        let off = u32le(z, p + 42).ok_or_else(|| bad("short"))? as usize;
        let name_bytes = z.get(p + 46..p + 46 + nlen).ok_or_else(|| bad("short"))?;
        let name = if flags & 0x800 != 0 || name_bytes.is_ascii() {
            String::from_utf8_lossy(name_bytes).into_owned()
        } else {
            name_bytes.iter().map(|&b| b as char).collect()
        };
        p += 46 + nlen + xlen + clen;
        if flags & 1 != 0 {
            return Err(bad("encrypted entry (password-protected document)"));
        }
        if u32le(z, off) != Some(0x0403_4b50) {
            return Err(bad("damaged local header"));
        }
        let lnlen = u16le(z, off + 26).ok_or_else(|| bad("short"))? as usize;
        let lxlen = u16le(z, off + 28).ok_or_else(|| bad("short"))? as usize;
        let data_at = off + 30 + lnlen + lxlen;
        let data = z.get(data_at..data_at + csize).ok_or_else(|| bad("entry past the end"))?;
        total = total.saturating_add(usize_);
        if total > MAX_TOTAL {
            return Err(bad("too large when unpacked"));
        }
        let bytes = match method {
            0 => data.to_vec(),
            8 => inflate(data, usize_).map_err(|e| bad(&format!("{name}: {e}")))?,
            m => return Err(bad(&format!("{name}: compression method {m}"))),
        };
        if crc32(&bytes) != crc {
            return Err(bad(&format!("{name}: CRC mismatch")));
        }
        if name.ends_with('/') {
            continue;
        }
        out.insert(name, bytes);
    }
    Ok(out)
}

fn crc32(b: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = !0u32;
    for &x in b {
        c = table[((c ^ x as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    !c
}

struct Huff {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huff {
    fn new(lengths: &[u8]) -> Result<Huff, &'static str> {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        let mut offs = [0u16; 16];
        for i in 1..15 {
            offs[i + 1] = offs[i] + count[i];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        // over-subscribed codes are refused; incomplete ones are allowed (as zlib does for
        // single-code distance trees)
        let mut left: i32 = 1;
        for &c in count.iter().skip(1) {
            left = left * 2 - c as i32;
            if left < 0 {
                return Err("over-subscribed Huffman code");
            }
        }
        Ok(Huff { count, symbol })
    }
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u32,
    cnt: u32,
}

impl Bits<'_> {
    fn bits(&mut self, need: u32) -> Result<u32, &'static str> {
        let mut val = self.buf;
        while self.cnt < need {
            let b = *self.d.get(self.pos).ok_or("unexpected end of data")?;
            self.pos += 1;
            val |= (b as u32) << self.cnt;
            self.cnt += 8;
        }
        self.buf = if need >= 32 { 0 } else { val >> need };
        self.cnt -= need;
        Ok(if need >= 32 { val } else { val & ((1u32 << need) - 1) })
    }

    fn decode(&mut self, h: &Huff) -> Result<u16, &'static str> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= self.bits(1)? as i32;
            let count = h.count[len] as i32;
            if code - count < first {
                return Ok(h.symbol[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("bad Huffman code")
    }
}

const LBASE: [u16; 29] =
    [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEXT: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145,
    8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] =
    [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Raw DEFLATE data to bytes; `hint` is the expected size (capacity only).
pub fn inflate(d: &[u8], hint: usize) -> Result<Vec<u8>, &'static str> {
    let mut out: Vec<u8> = Vec::with_capacity(hint.min(1 << 28));
    let mut s = Bits { d, pos: 0, buf: 0, cnt: 0 };
    let mut fixed: Option<(Huff, Huff)> = None;
    loop {
        let last = s.bits(1)?;
        match s.bits(2)? {
            0 => {
                s.buf = 0;
                s.cnt = 0;
                let len = u16le(d, s.pos).ok_or("unexpected end of data")?;
                let nlen = u16le(d, s.pos + 2).ok_or("unexpected end of data")?;
                if len != !nlen {
                    return Err("stored block length mismatch");
                }
                let start = s.pos + 4;
                let blk = d.get(start..start + len as usize).ok_or("unexpected end of data")?;
                out.extend_from_slice(blk);
                s.pos = start + len as usize;
            }
            1 => {
                if fixed.is_none() {
                    let mut l = [0u8; 288];
                    l[..144].fill(8);
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    l[280..].fill(8);
                    fixed = Some((Huff::new(&l)?, Huff::new(&[5u8; 30])?));
                }
                let (lit, dist) = fixed.as_ref().ok_or("internal")?;
                codes(&mut s, &mut out, lit, dist)?;
            }
            2 => {
                let nlen = s.bits(5)? as usize + 257;
                let ndist = s.bits(5)? as usize + 1;
                let ncode = s.bits(4)? as usize + 4;
                if nlen > 286 || ndist > 30 {
                    return Err("bad code lengths");
                }
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut lens = [0u8; 19];
                for &o in ORDER.iter().take(ncode) {
                    lens[o] = s.bits(3)? as u8;
                }
                let lencode = Huff::new(&lens)?;
                let mut l = vec![0u8; nlen + ndist];
                let mut i = 0;
                while i < nlen + ndist {
                    let sym = s.decode(&lencode)?;
                    if sym < 16 {
                        l[i] = sym as u8;
                        i += 1;
                    } else {
                        let (val, rep) = match sym {
                            16 => {
                                if i == 0 {
                                    return Err("repeat with no first length");
                                }
                                (l[i - 1], 3 + s.bits(2)? as usize)
                            }
                            17 => (0, 3 + s.bits(3)? as usize),
                            _ => (0, 11 + s.bits(7)? as usize),
                        };
                        if i + rep > nlen + ndist {
                            return Err("too many lengths");
                        }
                        l[i..i + rep].fill(val);
                        i += rep;
                    }
                }
                if l[256] == 0 {
                    return Err("no end-of-block code");
                }
                let lit = Huff::new(&l[..nlen])?;
                let dist = Huff::new(&l[nlen..])?;
                codes(&mut s, &mut out, &lit, &dist)?;
            }
            _ => return Err("invalid block type"),
        }
        if out.len() > MAX_TOTAL {
            return Err("too large when unpacked");
        }
        if last == 1 {
            return Ok(out);
        }
    }
}

fn codes(s: &mut Bits, out: &mut Vec<u8>, lit: &Huff, dist: &Huff) -> Result<(), &'static str> {
    loop {
        let sym = s.decode(lit)? as usize;
        if sym < 256 {
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let k = sym - 257;
            if k >= 29 {
                return Err("bad length symbol");
            }
            let len = LBASE[k] as usize + s.bits(LEXT[k] as u32)? as usize;
            let ds = s.decode(dist)? as usize;
            if ds >= 30 {
                return Err("bad distance symbol");
            }
            let dd = DBASE[ds] as usize + s.bits(DEXT[ds] as u32)? as usize;
            if dd > out.len() {
                return Err("distance too far back");
            }
            let from = out.len() - dd;
            for j in 0..len {
                let b = out[from + j];
                out.push(b);
            }
            if out.len() > MAX_TOTAL {
                return Err("too large when unpacked");
            }
        }
    }
}
