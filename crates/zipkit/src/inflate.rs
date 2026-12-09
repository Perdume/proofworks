//! Raw DEFLATE decoder (RFC 1951), with an output limit.
//!
//! Accepts exactly what zlib's `inflate` accepts for raw streams (`wbits=-15`):
//! the same rules for incomplete and over-subscribed codes, the same symbol
//! ranges, distances never reaching before the start of the output. Every
//! failure is an [`InflateError`]; no input panics or allocates beyond
//! `max_out` bytes of output.

use alloc::vec::Vec;

/// Why a stream did not decode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InflateError {
    /// The input ended before the final block did.
    Truncated,
    /// The stream breaks a DEFLATE rule (the text names which one, in zlib's words).
    Corrupt(&'static str),
    /// The output would be larger than the caller's limit.
    TooLarge,
}

impl core::fmt::Display for InflateError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            InflateError::Truncated => f.write_str("deflate stream ends early"),
            InflateError::Corrupt(why) => write!(f, "corrupt deflate stream: {why}"),
            InflateError::TooLarge => f.write_str("output larger than the limit"),
        }
    }
}

type R<T> = Result<T, InflateError>;

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    buf: u64,
    n: u32,
}

impl<'a> Bits<'a> {
    #[inline]
    fn refill(&mut self) {
        if self.pos + 8 <= self.data.len() {
            let mut w = [0u8; 8];
            w.copy_from_slice(&self.data[self.pos..self.pos + 8]);
            // Bits above `n` hold the same bytes that will be ORed in again
            // later, so OR-ing a whole word is idempotent.
            self.buf |= u64::from_le_bytes(w) << self.n;
            let take = (63 - self.n) >> 3;
            self.pos += take as usize;
            self.n += take * 8;
        } else {
            while self.n <= 56 && self.pos < self.data.len() {
                self.buf |= (self.data[self.pos] as u64) << self.n;
                self.pos += 1;
                self.n += 8;
            }
        }
    }

    #[inline]
    fn bits(&mut self, k: u32) -> R<u32> {
        if self.n < k {
            self.refill();
            if self.n < k {
                return Err(InflateError::Truncated);
            }
        }
        let v = (self.buf & ((1u64 << k) - 1)) as u32;
        self.buf >>= k;
        self.n -= k;
        Ok(v)
    }

    /// Drop to a byte boundary and hand the unread whole bytes back to the input.
    fn align(&mut self) {
        let r = self.n % 8;
        self.buf >>= r;
        self.n -= r;
        self.pos -= (self.n / 8) as usize;
        self.buf = 0;
        self.n = 0;
    }

    fn consumed(&self) -> usize {
        self.pos - (self.n / 8) as usize
    }
}

const FAST: u32 = 10;
const MAXBITS: usize = 15;

/// A canonical Huffman decoder: a 10-bit direct table plus the puff-style
/// slow path (`count`/`symbol`) for longer codes.
struct Huff {
    fast: [u16; 1 << FAST], // (len << 9) | sym, 0 = slow path
    count: [u16; MAXBITS + 1],
    symbol: [u16; 320],
    empty: bool,
}

impl Huff {
    fn new() -> Self {
        Huff {
            fast: [0; 1 << FAST],
            count: [0; MAXBITS + 1],
            symbol: [0; 320],
            empty: true,
        }
    }

    /// Build from code lengths. `complete_required` is zlib's rule for the
    /// code-length code; literal/length and distance codes may be incomplete
    /// only when they hold a single one-bit code.
    fn build(&mut self, lens: &[u8], complete_required: bool) -> R<()> {
        self.count = [0; MAXBITS + 1];
        for &l in lens {
            self.count[l as usize] += 1;
        }
        self.fast = [0; 1 << FAST];
        if self.count[0] as usize == lens.len() {
            self.empty = true;
            return if complete_required {
                Err(InflateError::Corrupt("invalid code lengths set"))
            } else {
                Ok(())
            };
        }
        self.empty = false;
        let mut left: i32 = 1;
        let mut max = 0;
        for len in 1..=MAXBITS {
            left <<= 1;
            left -= self.count[len] as i32;
            if left < 0 {
                return Err(InflateError::Corrupt("over-subscribed code"));
            }
            if self.count[len] != 0 {
                max = len;
            }
        }
        if left > 0 && (complete_required || max != 1) {
            return Err(InflateError::Corrupt("incomplete code"));
        }
        let mut offs = [0u16; MAXBITS + 2];
        for len in 1..=MAXBITS {
            offs[len + 1] = offs[len] + self.count[len];
        }
        // canonical codes, filled into the fast table bit-reversed
        // (count[0] is the number of unused symbols, so it is left out)
        let mut next = [0u32; MAXBITS + 1];
        let mut code = 0u32;
        #[allow(clippy::needless_range_loop)]
        for len in 2..=MAXBITS {
            code = (code + self.count[len - 1] as u32) << 1;
            next[len] = code;
        }
        for (sym, &l) in lens.iter().enumerate() {
            if l == 0 {
                continue;
            }
            let l = l as usize;
            self.symbol[offs[l] as usize] = sym as u16;
            offs[l] += 1;
            let c = next[l];
            next[l] += 1;
            if l as u32 <= FAST {
                let mut rev = 0u32;
                for i in 0..l {
                    rev |= ((c >> i) & 1) << (l - 1 - i);
                }
                let mut j = rev;
                while j < (1 << FAST) {
                    self.fast[j as usize] = ((l as u16) << 9) | sym as u16;
                    j += 1 << l;
                }
            }
        }
        Ok(())
    }

    #[inline]
    fn decode(&self, b: &mut Bits) -> R<u16> {
        if self.empty {
            return Err(InflateError::Corrupt("invalid distance code"));
        }
        if b.n < MAXBITS as u32 {
            b.refill();
        }
        let e = self.fast[(b.buf & ((1 << FAST) - 1)) as usize];
        if e != 0 {
            let l = (e >> 9) as u32;
            if l > b.n {
                return Err(InflateError::Truncated);
            }
            b.buf >>= l;
            b.n -= l;
            return Ok(e & 0x1ff);
        }
        // slow path: walk the code one bit at a time (puff.c)
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..=MAXBITS {
            if b.n == 0 {
                return Err(InflateError::Truncated);
            }
            code |= (b.buf & 1) as i32;
            b.buf >>= 1;
            b.n -= 1;
            let count = self.count[len] as i32;
            if code - count < first {
                return Ok(self.symbol[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err(InflateError::Corrupt("invalid code"))
    }
}

const LBASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEXT: [u8; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DBASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DEXT: [u8; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];
const CLORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Decode a whole raw DEFLATE stream. The output may not exceed `max_out` bytes.
pub fn inflate(input: &[u8], max_out: usize) -> R<Vec<u8>> {
    let mut out = Vec::new();
    inflate_into(input, &mut out, max_out)?;
    Ok(out)
}

/// Decode a raw DEFLATE stream, appending to `out` (whose existing bytes are
/// not part of the window). Returns how many input bytes the stream used, so
/// a caller can find what follows it (a ZIP data descriptor, say).
pub fn inflate_into(input: &[u8], out: &mut Vec<u8>, max_out: usize) -> R<usize> {
    let base = out.len();
    let mut b = Bits {
        data: input,
        pos: 0,
        buf: 0,
        n: 0,
    };
    let mut lit = Huff::new();
    let mut dist = Huff::new();
    let mut fixed_built = false;
    let mut fixed_lit = Huff::new();
    let mut fixed_dist = Huff::new();
    loop {
        let last = b.bits(1)?;
        let typ = b.bits(2)?;
        match typ {
            0 => {
                b.align();
                if b.pos + 4 > input.len() {
                    return Err(InflateError::Truncated);
                }
                let len = u16::from_le_bytes([input[b.pos], input[b.pos + 1]]) as usize;
                let nlen = u16::from_le_bytes([input[b.pos + 2], input[b.pos + 3]]) as usize;
                if len != (!nlen & 0xffff) {
                    return Err(InflateError::Corrupt("invalid stored block lengths"));
                }
                b.pos += 4;
                if b.pos + len > input.len() {
                    return Err(InflateError::Truncated);
                }
                if out.len() - base + len > max_out {
                    return Err(InflateError::TooLarge);
                }
                out.extend_from_slice(&input[b.pos..b.pos + len]);
                b.pos += len;
            }
            1 => {
                if !fixed_built {
                    let mut l = [0u8; 288];
                    for (i, v) in l.iter_mut().enumerate() {
                        *v = match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        };
                    }
                    fixed_lit.build(&l, false)?;
                    fixed_dist.build(&[5u8; 32], false)?;
                    fixed_built = true;
                }
                codes(&mut b, out, base, max_out, &fixed_lit, &fixed_dist)?;
            }
            2 => {
                let nlen = b.bits(5)? as usize + 257;
                let ndist = b.bits(5)? as usize + 1;
                let ncode = b.bits(4)? as usize + 4;
                if nlen > 286 || ndist > 30 {
                    return Err(InflateError::Corrupt("too many length or distance symbols"));
                }
                let mut cl = [0u8; 19];
                for &k in CLORDER.iter().take(ncode) {
                    cl[k] = b.bits(3)? as u8;
                }
                let mut clh = Huff::new();
                clh.build(&cl, true)?;
                let mut lens = [0u8; 316];
                let mut i = 0;
                while i < nlen + ndist {
                    let sym = clh.decode(&mut b)?;
                    match sym {
                        0..=15 => {
                            lens[i] = sym as u8;
                            i += 1;
                        }
                        16 => {
                            if i == 0 {
                                return Err(InflateError::Corrupt("invalid bit length repeat"));
                            }
                            let prev = lens[i - 1];
                            let r = 3 + b.bits(2)? as usize;
                            if i + r > nlen + ndist {
                                return Err(InflateError::Corrupt("invalid bit length repeat"));
                            }
                            for _ in 0..r {
                                lens[i] = prev;
                                i += 1;
                            }
                        }
                        17 | 18 => {
                            let r = if sym == 17 {
                                3 + b.bits(3)? as usize
                            } else {
                                11 + b.bits(7)? as usize
                            };
                            if i + r > nlen + ndist {
                                return Err(InflateError::Corrupt("invalid bit length repeat"));
                            }
                            for _ in 0..r {
                                lens[i] = 0;
                                i += 1;
                            }
                        }
                        _ => return Err(InflateError::Corrupt("invalid code lengths set")),
                    }
                }
                if lens[256] == 0 {
                    return Err(InflateError::Corrupt(
                        "invalid code -- missing end-of-block",
                    ));
                }
                lit.build(&lens[..nlen], false)?;
                dist.build(&lens[nlen..nlen + ndist], false)?;
                codes(&mut b, out, base, max_out, &lit, &dist)?;
            }
            _ => return Err(InflateError::Corrupt("invalid block type")),
        }
        if last == 1 {
            return Ok(b.consumed());
        }
    }
}

fn codes(
    b: &mut Bits,
    out: &mut Vec<u8>,
    base: usize,
    max_out: usize,
    lit: &Huff,
    dist: &Huff,
) -> R<()> {
    loop {
        let sym = lit.decode(b)? as usize;
        if sym < 256 {
            if out.len() - base >= max_out {
                return Err(InflateError::TooLarge);
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let s = sym - 257;
            if s >= 29 {
                return Err(InflateError::Corrupt("invalid literal/length code"));
            }
            let len = LBASE[s] as usize + b.bits(LEXT[s] as u32)? as usize;
            let ds = dist.decode(b)? as usize;
            if ds >= 30 {
                return Err(InflateError::Corrupt("invalid distance code"));
            }
            let d = DBASE[ds] as usize + b.bits(DEXT[ds] as u32)? as usize;
            let have = out.len() - base;
            if d > have {
                return Err(InflateError::Corrupt("invalid distance too far back"));
            }
            if have + len > max_out {
                return Err(InflateError::TooLarge);
            }
            let start = out.len() - d;
            if d >= len {
                out.extend_from_within(start..start + len);
            } else {
                for k in 0..len {
                    let v = out[start + k];
                    out.push(v);
                }
            }
        }
    }
}
