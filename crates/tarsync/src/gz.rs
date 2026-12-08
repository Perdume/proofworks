//! Minimal strict gzip (RFC 1952) + inflate (RFC 1951) decoder, so the CLI
//! and the corpus gate can read `.tar.gz`, `.tgz` and `.crate` files with no
//! dependencies.
//!
//! Strict where decoders disagree: exactly one gzip member and nothing after
//! it (flate2's `GzDecoder` reads only the first member, Go's reader fails on
//! trailing bytes, CPython reads every member), CRC32 and ISIZE checked.

use alloc::vec::Vec;
use core::fmt;

/// Why a gzip stream was rejected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GzError(pub &'static str);

impl fmt::Display for GzError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "gzip: {}", self.0)
    }
}

#[cfg(feature = "std")]
impl std::error::Error for GzError {}

/// True if `b` starts with the gzip magic.
pub fn is_gzip(b: &[u8]) -> bool {
    b.len() >= 2 && b[0] == 0x1f && b[1] == 0x8b
}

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

/// CRC-32 (IEEE) of `data`.
pub fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c = CRC[((c ^ u32::from(b)) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// Decompress a single-member gzip file. `limit` caps the output size.
pub fn gunzip(input: &[u8], limit: usize) -> Result<Vec<u8>, GzError> {
    let e = |m| GzError(m);
    if !is_gzip(input) || input.len() < 18 {
        return Err(e("not a gzip file"));
    }
    if input[2] != 8 {
        return Err(e("compression method is not deflate"));
    }
    let flg = input[3];
    if flg & 0xe0 != 0 {
        return Err(e("reserved header flags set"));
    }
    let mut p = 10;
    if flg & 4 != 0 {
        let xlen = usize::from(u16::from_le_bytes([*input.get(p).ok_or(e("truncated header"))?, *input.get(p + 1).ok_or(e("truncated header"))?]));
        p += 2 + xlen;
    }
    for bit in [8u8, 16] {
        if flg & bit != 0 {
            let n = input.get(p..).ok_or(e("truncated header"))?.iter().position(|&c| c == 0).ok_or(e("truncated header"))?;
            p += n + 1;
        }
    }
    if flg & 2 != 0 {
        let want = u16::from_le_bytes([*input.get(p).ok_or(e("truncated header"))?, *input.get(p + 1).ok_or(e("truncated header"))?]);
        if (crc32(&input[..p]) & 0xffff) as u16 != want {
            return Err(e("header CRC mismatch"));
        }
        p += 2;
    }
    if p > input.len() {
        return Err(e("truncated header"));
    }
    let mut out = Vec::new();
    let used = inflate(&input[p..], &mut out, limit)?;
    let t = p + used;
    let trailer = input.get(t..t + 8).ok_or(e("truncated trailer"))?;
    let crc = u32::from_le_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
    let isize = u32::from_le_bytes([trailer[4], trailer[5], trailer[6], trailer[7]]);
    if crc32(&out) != crc {
        return Err(e("CRC32 mismatch"));
    }
    if out.len() as u32 != isize {
        return Err(e("ISIZE mismatch"));
    }
    if t + 8 != input.len() {
        return Err(e(if is_gzip(&input[t + 8..]) {
            "more than one gzip member (decoders disagree on reading past the first)"
        } else {
            "bytes after the gzip trailer"
        }));
    }
    Ok(out)
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    n: u32,
}

impl<'a> Bits<'a> {
    fn refill(&mut self) {
        while self.n <= 56 {
            let b = if self.pos < self.data.len() { self.data[self.pos] } else { 0 };
            if self.pos < self.data.len() + 8 {
                self.pos += 1;
            }
            self.buf |= u64::from(b) << self.n;
            self.n += 8;
        }
    }
    fn consumed_bits(&self) -> u64 {
        self.pos as u64 * 8 - u64::from(self.n)
    }
    fn get(&mut self, k: u32) -> Result<u32, GzError> {
        if k == 0 {
            return Ok(0);
        }
        if self.n < k {
            self.refill();
        }
        let v = (self.buf & ((1u64 << k) - 1)) as u32;
        self.buf >>= k;
        self.n -= k;
        if self.consumed_bits() > self.data.len() as u64 * 8 {
            return Err(GzError("truncated deflate stream"));
        }
        Ok(v)
    }
    fn align(&mut self) {
        let r = self.n % 8;
        self.buf >>= r;
        self.n -= r;
    }
    /// bytes consumed, rounded up to whole bytes
    fn bytes_used(&self) -> usize {
        self.consumed_bits().div_ceil(8) as usize
    }
}

/// Lookup table for one canonical Huffman code: index by the next `bits`
/// input bits (LSB first), entry = symbol << 4 | length.
struct Huff {
    table: Vec<u16>,
    bits: u32,
}

impl Huff {
    fn new(lengths: &[u8]) -> Result<Huff, GzError> {
        let max = u32::from(*lengths.iter().max().unwrap_or(&0));
        if max == 0 {
            // an empty code (allowed for distances when unused)
            return Ok(Huff { table: Vec::new(), bits: 0 });
        }
        let mut count = [0u16; 16];
        for &l in lengths {
            count[usize::from(l)] += 1;
        }
        count[0] = 0;
        // check the code is not over-subscribed
        let mut left: i32 = 1;
        for len in 1..16 {
            left = (left << 1) - i32::from(count[len]);
            if left < 0 {
                return Err(GzError("over-subscribed Huffman code"));
            }
        }
        let mut next = [0u32; 16];
        let mut code = 0u32;
        for len in 1..16 {
            code = (code + u32::from(count[len - 1])) << 1;
            next[len] = code;
        }
        let size = 1usize << max;
        let mut table = alloc::vec![0u16; size];
        for (sym, &l) in lengths.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let l32 = u32::from(l);
            let c = next[usize::from(l)];
            next[usize::from(l)] += 1;
            let rev = c.reverse_bits() >> (32 - l32);
            let entry = ((sym as u16) << 4) | l as u16;
            let mut i = rev as usize;
            while i < size {
                table[i] = entry;
                i += 1 << l32;
            }
        }
        Ok(Huff { table, bits: max })
    }

    fn decode(&self, b: &mut Bits<'_>) -> Result<u16, GzError> {
        if self.bits == 0 {
            return Err(GzError("use of an empty Huffman code"));
        }
        if b.n < self.bits {
            b.refill();
        }
        let e = self.table[(b.buf & ((1u64 << self.bits) - 1)) as usize];
        let len = u32::from(e & 15);
        if len == 0 {
            return Err(GzError("invalid Huffman code"));
        }
        b.get(len)?;
        Ok(e >> 4)
    }
}

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];
const CL_ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Raw deflate. Appends to `out`, returns the number of input bytes used.
pub fn inflate(data: &[u8], out: &mut Vec<u8>, limit: usize) -> Result<usize, GzError> {
    let mut b = Bits { data, pos: 0, buf: 0, n: 0 };
    loop {
        let last = b.get(1)?;
        match b.get(2)? {
            0 => {
                b.align();
                let len = b.get(16)?;
                let nlen = b.get(16)?;
                if len != !nlen & 0xffff {
                    return Err(GzError("stored block length check failed"));
                }
                if out.len() + len as usize > limit {
                    return Err(GzError("output exceeds limit"));
                }
                for _ in 0..len {
                    out.push(b.get(8)? as u8);
                }
            }
            1 => {
                let mut l = [0u8; 288];
                l[..144].fill(8);
                l[144..256].fill(9);
                l[256..280].fill(7);
                l[280..].fill(8);
                let lit = Huff::new(&l)?;
                let dist = Huff::new(&[5u8; 30])?;
                codes(&mut b, out, &lit, &dist, limit)?;
            }
            2 => {
                let hlit = b.get(5)? as usize + 257;
                let hdist = b.get(5)? as usize + 1;
                let hclen = b.get(4)? as usize + 4;
                let mut cl = [0u8; 19];
                for &i in &CL_ORDER[..hclen] {
                    cl[i] = b.get(3)? as u8;
                }
                let clh = Huff::new(&cl)?;
                let mut lens = alloc::vec![0u8; hlit + hdist];
                let mut i = 0;
                while i < hlit + hdist {
                    let sym = clh.decode(&mut b)?;
                    let (val, rep) = match sym {
                        0..=15 => (sym as u8, 1),
                        16 => {
                            if i == 0 {
                                return Err(GzError("repeat with no previous length"));
                            }
                            (lens[i - 1], 3 + b.get(2)? as usize)
                        }
                        17 => (0, 3 + b.get(3)? as usize),
                        _ => (0, 11 + b.get(7)? as usize),
                    };
                    if i + rep > hlit + hdist {
                        return Err(GzError("code lengths overflow"));
                    }
                    lens[i..i + rep].fill(val);
                    i += rep;
                }
                if lens[256] == 0 {
                    return Err(GzError("no end-of-block code"));
                }
                let lit = Huff::new(&lens[..hlit])?;
                let dist = Huff::new(&lens[hlit..])?;
                codes(&mut b, out, &lit, &dist, limit)?;
            }
            _ => return Err(GzError("invalid block type")),
        }
        if last == 1 {
            return Ok(b.bytes_used());
        }
    }
}

fn codes(b: &mut Bits<'_>, out: &mut Vec<u8>, lit: &Huff, dist: &Huff, limit: usize) -> Result<(), GzError> {
    loop {
        let sym = lit.decode(b)?;
        if sym < 256 {
            if out.len() >= limit {
                return Err(GzError("output exceeds limit"));
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let s = usize::from(sym - 257);
            if s >= 29 {
                return Err(GzError("invalid length symbol"));
            }
            let len = usize::from(LEN_BASE[s]) + b.get(u32::from(LEN_EXTRA[s]))? as usize;
            let d = usize::from(dist.decode(b)?);
            if d >= 30 {
                return Err(GzError("invalid distance symbol"));
            }
            let dist = usize::from(DIST_BASE[d]) + b.get(u32::from(DIST_EXTRA[d]))? as usize;
            if dist > out.len() {
                return Err(GzError("distance before start of output"));
            }
            if out.len() + len > limit {
                return Err(GzError("output exceeds limit"));
            }
            let start = out.len() - dist;
            if dist >= len {
                out.extend_from_within(start..start + len);
            } else {
                for k in 0..len {
                    let c = out[start + k];
                    out.push(c);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    #[test]
    fn stored_and_fixed() {
        // python3 -c "import gzip,sys;sys.stdout.buffer.write(gzip.compress(b'hello hello hello\n', mtime=0))"
        let gz: &[u8] = &[
            0x1f, 0x8b, 0x08, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0xff, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0xc8,
            0x40, 0x90, 0x5c, 0x00, 0x3b, 0x7c, 0x8a, 0xdf, 0x12, 0x00, 0x00, 0x00,
        ];
        assert_eq!(gunzip(gz, 1 << 20).unwrap(), b"hello hello hello\n");
        let mut two = gz.to_vec();
        two.extend_from_slice(gz);
        assert!(gunzip(&two, 1 << 20).is_err());
    }
}
