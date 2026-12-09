//! Stream filters (ISO 32000-1 §7.4): FlateDecode (an inflate of its own,
//! RFC 1950/1951), LZWDecode, ASCIIHexDecode, ASCII85Decode,
//! RunLengthDecode, and the PNG and TIFF predictors. Image codecs (DCT, JPX,
//! JBIG2, CCITT) are never decoded: a chain stops at them.
//!
//! Every decoder is bounded by an output limit and returns what it decoded
//! so far when the input is damaged, as pypdf and poppler do for content.

use alloc::vec::Vec;

/// Why a decoder stopped early.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilterError {
    /// The input is malformed (bad code, bad header, bad digit).
    Corrupt,
    /// The input ends before its end marker.
    Truncated,
    /// The output would exceed the limit.
    TooLarge,
}

/// A decoder's output: the bytes, and why it stopped early if it did.
pub type Decoded = (Vec<u8>, Option<FilterError>);

// ---------------------------------------------------------------- inflate

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
    buf: u64,
    n: u32,
    /// Bits consumed past the end of the input (zeros were supplied).
    over: u32,
}

impl Bits<'_> {
    #[inline]
    fn refill(&mut self) {
        while self.n <= 56 {
            match self.d.get(self.pos) {
                Some(&b) => {
                    self.buf |= (b as u64) << self.n;
                    self.pos += 1;
                    self.n += 8;
                }
                None => break,
            }
        }
    }
    #[inline]
    fn peek(&mut self, k: u32) -> u32 {
        if self.n < k {
            self.refill();
        }
        (self.buf & ((1u64 << k) - 1)) as u32
    }
    #[inline]
    fn consume(&mut self, k: u32) {
        if self.n >= k {
            self.buf >>= k;
            self.n -= k;
        } else {
            self.over += k - self.n;
            self.buf = 0;
            self.n = 0;
        }
    }
    #[inline]
    fn bits(&mut self, k: u32) -> u32 {
        if k == 0 {
            return 0;
        }
        let v = self.peek(k);
        self.consume(k);
        v
    }
    fn align(&mut self) {
        let r = self.n % 8;
        self.consume(r);
    }
}

const FAST: u32 = 10;

struct Huff {
    counts: [u16; 16],
    symbols: Vec<u16>,
    /// FAST-bit lookup: (length << 9) | symbol, 0 when the code is longer.
    fast: Vec<u16>,
}

impl Huff {
    /// Canonical code from code lengths; `None` when over-subscribed.
    fn new(lengths: &[u8]) -> Option<Huff> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[l as usize] += 1;
        }
        counts[0] = 0;
        let mut left: i32 = 1;
        for &c in counts.iter().skip(1) {
            left <<= 1;
            left -= c as i32;
            if left < 0 {
                return None;
            }
        }
        let mut offs = [0u16; 16];
        for l in 1..15 {
            offs[l + 1] = offs[l] + counts[l];
        }
        let mut symbols = alloc::vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        // fast table
        let mut fast = alloc::vec![0u16; 1 << FAST];
        let mut code: u32 = 0;
        let mut idx = 0usize;
        for len in 1..=15u32 {
            for _ in 0..counts[len as usize] {
                if len <= FAST {
                    let sym = symbols[idx];
                    let mut rev = 0u32;
                    for b in 0..len {
                        rev |= ((code >> b) & 1) << (len - 1 - b);
                    }
                    let mut j = rev;
                    while j < (1 << FAST) {
                        fast[j as usize] = ((len as u16) << 9) | sym;
                        j += 1 << len;
                    }
                }
                code += 1;
                idx += 1;
            }
            code <<= 1;
        }
        Some(Huff {
            counts,
            symbols,
            fast,
        })
    }

    #[inline]
    fn decode(&self, b: &mut Bits) -> Option<u16> {
        let e = self.fast[b.peek(FAST) as usize];
        if e != 0 {
            b.consume((e >> 9) as u32);
            return Some(e & 0x1ff);
        }
        // slow path, bit by bit (puff)
        let mut code: i32 = 0;
        let mut first: i32 = 0;
        let mut index: i32 = 0;
        for len in 1..16 {
            code |= b.bits(1) as i32;
            let count = self.counts[len] as i32;
            if code - count < first {
                return self.symbols.get((index + (code - first)) as usize).copied();
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        None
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

/// Inflates a raw DEFLATE stream (RFC 1951).
pub fn inflate_raw(input: &[u8], max_out: usize) -> Decoded {
    let mut out = Vec::new();
    let e = inflate_into(input, &mut out, max_out).err();
    (out, e)
}

/// Inflates a zlib stream (RFC 1950); a stream without the two-byte header
/// (raw DEFLATE, written by some producers) is accepted too. The Adler-32
/// trailer is not checked, as in pdf.js and poppler.
pub fn inflate(input: &[u8], max_out: usize) -> Decoded {
    let zlib = input.len() >= 2
        && input[0] & 0x0f == 8
        && input[0] >> 4 <= 7
        && ((input[0] as u16) << 8 | input[1] as u16) % 31 == 0;
    if zlib {
        if input[1] & 0x20 != 0 {
            // a preset dictionary: not used in PDF
            return (Vec::new(), Some(FilterError::Corrupt));
        }
        inflate_raw(&input[2..], max_out)
    } else {
        inflate_raw(input, max_out)
    }
}

fn inflate_into(input: &[u8], out: &mut Vec<u8>, max_out: usize) -> Result<(), FilterError> {
    let mut b = Bits {
        d: input,
        pos: 0,
        buf: 0,
        n: 0,
        over: 0,
    };
    let mut fixed: Option<(Huff, Huff)> = None;
    loop {
        let last = b.bits(1);
        let kind = b.bits(2);
        if b.over > 0 {
            return Err(FilterError::Truncated);
        }
        match kind {
            0 => {
                b.align();
                let len = b.bits(16);
                let nlen = b.bits(16);
                if b.over > 0 {
                    return Err(FilterError::Truncated);
                }
                if len != !nlen & 0xffff {
                    return Err(FilterError::Corrupt);
                }
                for _ in 0..len {
                    if out.len() >= max_out {
                        return Err(FilterError::TooLarge);
                    }
                    let v = b.bits(8);
                    if b.over > 0 {
                        return Err(FilterError::Truncated);
                    }
                    out.push(v as u8);
                }
            }
            1 => {
                if fixed.is_none() {
                    let mut l = [0u8; 288];
                    for (i, x) in l.iter_mut().enumerate() {
                        *x = match i {
                            0..=143 => 8,
                            144..=255 => 9,
                            256..=279 => 7,
                            _ => 8,
                        };
                    }
                    let lit = Huff::new(&l).ok_or(FilterError::Corrupt)?;
                    let dist = Huff::new(&[5u8; 30]).ok_or(FilterError::Corrupt)?;
                    fixed = Some((lit, dist));
                }
                let (lit, dist) = fixed.as_ref().ok_or(FilterError::Corrupt)?;
                codes(&mut b, out, lit, dist, max_out)?;
            }
            2 => {
                let nlen = b.bits(5) as usize + 257;
                let ndist = b.bits(5) as usize + 1;
                let ncode = b.bits(4) as usize + 4;
                if nlen > 286 || ndist > 30 {
                    return Err(FilterError::Corrupt);
                }
                const ORDER: [usize; 19] = [
                    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
                ];
                let mut cl = [0u8; 19];
                for &o in ORDER.iter().take(ncode) {
                    cl[o] = b.bits(3) as u8;
                }
                if b.over > 0 {
                    return Err(FilterError::Truncated);
                }
                let ch = Huff::new(&cl).ok_or(FilterError::Corrupt)?;
                let mut lens = [0u8; 316];
                let mut i = 0;
                while i < nlen + ndist {
                    let sym = ch.decode(&mut b).ok_or(FilterError::Corrupt)?;
                    if b.over > 0 {
                        return Err(FilterError::Truncated);
                    }
                    if sym < 16 {
                        lens[i] = sym as u8;
                        i += 1;
                        continue;
                    }
                    let (val, rep) = match sym {
                        16 => {
                            if i == 0 {
                                return Err(FilterError::Corrupt);
                            }
                            (lens[i - 1], 3 + b.bits(2))
                        }
                        17 => (0, 3 + b.bits(3)),
                        _ => (0, 11 + b.bits(7)),
                    };
                    if i + rep as usize > nlen + ndist {
                        return Err(FilterError::Corrupt);
                    }
                    for _ in 0..rep {
                        lens[i] = val;
                        i += 1;
                    }
                }
                if lens[256] == 0 {
                    return Err(FilterError::Corrupt);
                }
                let lit = Huff::new(&lens[..nlen]).ok_or(FilterError::Corrupt)?;
                let dist = Huff::new(&lens[nlen..nlen + ndist]).ok_or(FilterError::Corrupt)?;
                codes(&mut b, out, &lit, &dist, max_out)?;
            }
            _ => return Err(FilterError::Corrupt),
        }
        if last == 1 {
            return Ok(());
        }
    }
}

fn codes(
    b: &mut Bits,
    out: &mut Vec<u8>,
    lit: &Huff,
    dist: &Huff,
    max_out: usize,
) -> Result<(), FilterError> {
    loop {
        let sym = lit.decode(b).ok_or(FilterError::Corrupt)?;
        if b.over > 0 {
            return Err(FilterError::Truncated);
        }
        if sym < 256 {
            if out.len() >= max_out {
                return Err(FilterError::TooLarge);
            }
            out.push(sym as u8);
        } else if sym == 256 {
            return Ok(());
        } else {
            let s = (sym - 257) as usize;
            if s >= 29 {
                return Err(FilterError::Corrupt);
            }
            let len = LBASE[s] as usize + b.bits(LEXT[s] as u32) as usize;
            let ds = dist.decode(b).ok_or(FilterError::Corrupt)? as usize;
            if ds >= 30 {
                return Err(FilterError::Corrupt);
            }
            let d = DBASE[ds] as usize + b.bits(DEXT[ds] as u32) as usize;
            if b.over > 0 {
                return Err(FilterError::Truncated);
            }
            if d > out.len() {
                return Err(FilterError::Corrupt);
            }
            if out.len() + len > max_out {
                return Err(FilterError::TooLarge);
            }
            let st = out.len() - d;
            if d >= len {
                out.extend_from_within(st..st + len);
            } else {
                for k in 0..len {
                    let v = out[st + k];
                    out.push(v);
                }
            }
        }
    }
}

// ---------------------------------------------------------------- LZW

/// LZWDecode (§7.4.4) with `early` = the `/EarlyChange` value (1 by default).
pub fn lzw(input: &[u8], early: bool, max_out: usize) -> Decoded {
    let mut out = Vec::new();
    // dictionary entries 258..4095 as (prefix code, last byte, length)
    let mut prefix: Vec<u16> = Vec::with_capacity(4096);
    let mut suffix: Vec<u8> = Vec::with_capacity(4096);
    let mut first: Vec<u8> = Vec::with_capacity(4096);
    let mut lens: Vec<u32> = Vec::with_capacity(4096);
    let reset = |p: &mut Vec<u16>, s: &mut Vec<u8>, f: &mut Vec<u8>, l: &mut Vec<u32>| {
        p.clear();
        s.clear();
        f.clear();
        l.clear();
        for i in 0..258u16 {
            p.push(0);
            s.push(i as u8);
            f.push(i as u8);
            l.push(1);
        }
    };
    reset(&mut prefix, &mut suffix, &mut first, &mut lens);
    let mut width = 9u32;
    let mut buf: u32 = 0;
    let mut nbits = 0u32;
    let mut pos = 0usize;
    let mut prev: Option<u16> = None;
    let mut tmp: Vec<u8> = Vec::new();
    loop {
        while nbits < width {
            let Some(&c) = input.get(pos) else {
                return (out, None); // no EOD: what was decoded stands
            };
            pos += 1;
            buf = (buf << 8) | c as u32;
            nbits += 8;
        }
        let code = ((buf >> (nbits - width)) & ((1 << width) - 1)) as u16;
        nbits -= width;
        buf &= (1u32 << nbits).wrapping_sub(1);
        if code == 256 {
            reset(&mut prefix, &mut suffix, &mut first, &mut lens);
            width = 9;
            prev = None;
            continue;
        }
        if code == 257 {
            return (out, None);
        }
        let next = prefix.len() as u16;
        let c = code as usize;
        let entry_first;
        if c < prefix.len() && c != 256 && c != 257 {
            entry_first = first[c];
            // write the string for code c
            tmp.clear();
            let mut k = c;
            loop {
                tmp.push(suffix[k]);
                if lens[k] == 1 {
                    break;
                }
                k = prefix[k] as usize;
            }
            if out.len() + tmp.len() > max_out {
                return (out, Some(FilterError::TooLarge));
            }
            out.extend(tmp.iter().rev());
        } else if c == next as usize {
            let Some(p) = prev else {
                return (out, Some(FilterError::Corrupt));
            };
            entry_first = first[p as usize];
            tmp.clear();
            let mut k = p as usize;
            loop {
                tmp.push(suffix[k]);
                if lens[k] == 1 {
                    break;
                }
                k = prefix[k] as usize;
            }
            if out.len() + tmp.len() + 1 > max_out {
                return (out, Some(FilterError::TooLarge));
            }
            out.extend(tmp.iter().rev());
            out.push(entry_first);
        } else {
            return (out, Some(FilterError::Corrupt));
        }
        if let Some(p) = prev {
            if prefix.len() < 4096 {
                prefix.push(p);
                suffix.push(entry_first);
                first.push(first[p as usize]);
                lens.push(lens[p as usize] + 1);
            }
        }
        prev = Some(code);
        let n = prefix.len() as u32 + if early { 1 } else { 0 };
        width = if n >= 2048 {
            12
        } else if n >= 1024 {
            11
        } else if n >= 512 {
            10
        } else {
            9
        };
    }
}

// ---------------------------------------------------------------- ASCII filters

fn is_ws(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t' | b'\x0c' | b'\0')
}

/// ASCIIHexDecode (§7.4.2): `>` ends the data; an odd last digit counts as followed by 0.
pub fn ascii_hex(input: &[u8], max_out: usize) -> Decoded {
    let mut out = Vec::with_capacity(input.len().min(max_out) / 2);
    let mut hi: Option<u8> = None;
    for &c in input {
        let v = match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            b'A'..=b'F' => c - b'A' + 10,
            b'>' => break,
            _ if is_ws(c) => continue,
            _ => return (out, Some(FilterError::Corrupt)),
        };
        match hi.take() {
            Some(h) => {
                if out.len() >= max_out {
                    return (out, Some(FilterError::TooLarge));
                }
                out.push(h << 4 | v)
            }
            None => hi = Some(v),
        }
    }
    if let Some(h) = hi {
        out.push(h << 4);
    }
    (out, None)
}

/// ASCII85Decode (§7.4.3): `~>` ends the data, `z` is four zero bytes.
pub fn ascii85(input: &[u8], max_out: usize) -> Decoded {
    let mut out = Vec::with_capacity(input.len().min(max_out) * 4 / 5);
    let mut group = [0u8; 5];
    let mut n = 0usize;
    let mut i = 0;
    // an optional `<~` prefix (Adobe's framing) is tolerated
    if input.starts_with(b"<~") {
        i = 2;
    }
    while i < input.len() {
        let c = input[i];
        i += 1;
        if is_ws(c) {
            continue;
        }
        if c == b'~' {
            break;
        }
        if c == b'z' && n == 0 {
            if out.len() + 4 > max_out {
                return (out, Some(FilterError::TooLarge));
            }
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        if !(b'!'..=b'u').contains(&c) {
            return (out, Some(FilterError::Corrupt));
        }
        group[n] = c - b'!';
        n += 1;
        if n == 5 {
            let v = group.iter().fold(0u64, |a, &d| a * 85 + d as u64);
            if v > u32::MAX as u64 {
                return (out, Some(FilterError::Corrupt));
            }
            if out.len() + 4 > max_out {
                return (out, Some(FilterError::TooLarge));
            }
            out.extend_from_slice(&(v as u32).to_be_bytes());
            n = 0;
        }
    }
    if n == 1 {
        return (out, Some(FilterError::Corrupt));
    }
    if n > 1 {
        for g in group.iter_mut().skip(n) {
            *g = 84;
        }
        let v = group.iter().fold(0u64, |a, &d| a * 85 + d as u64);
        if v > u32::MAX as u64 {
            return (out, Some(FilterError::Corrupt));
        }
        out.extend_from_slice(&(v as u32).to_be_bytes()[..n - 1]);
    }
    (out, None)
}

/// RunLengthDecode (§7.4.5).
pub fn run_length(input: &[u8], max_out: usize) -> Decoded {
    let mut out = Vec::new();
    let mut i = 0;
    while i < input.len() {
        let l = input[i] as usize;
        i += 1;
        if l == 128 {
            return (out, None);
        }
        if l < 128 {
            let end = i + l + 1;
            let Some(chunk) = input.get(i..end) else {
                let rest = &input[i..];
                if out.len() + rest.len() > max_out {
                    return (out, Some(FilterError::TooLarge));
                }
                out.extend_from_slice(rest);
                return (out, Some(FilterError::Truncated));
            };
            if out.len() + chunk.len() > max_out {
                return (out, Some(FilterError::TooLarge));
            }
            out.extend_from_slice(chunk);
            i = end;
        } else {
            let Some(&b) = input.get(i) else {
                return (out, Some(FilterError::Truncated));
            };
            i += 1;
            let k = 257 - l;
            if out.len() + k > max_out {
                return (out, Some(FilterError::TooLarge));
            }
            out.resize(out.len() + k, b);
        }
    }
    (out, None)
}

// ---------------------------------------------------------------- predictors

/// Predictor parameters (`/DecodeParms` of Flate and LZW).
#[derive(Clone, Copy, Debug)]
pub struct Predictor {
    /// 1 none, 2 TIFF, 10-15 PNG.
    pub predictor: i64,
    /// Samples per pixel.
    pub colors: i64,
    /// Bits per sample.
    pub bpc: i64,
    /// Pixels per row.
    pub columns: i64,
}

/// Undoes a predictor. Rows cut short at the end are kept as far as they go.
pub fn unpredict(data: Vec<u8>, p: Predictor) -> Result<Vec<u8>, FilterError> {
    if p.predictor <= 1 {
        return Ok(data);
    }
    let colors = p.colors.clamp(1, 32) as usize;
    let bpc = match p.bpc {
        1 | 2 | 4 | 8 | 16 => p.bpc as usize,
        _ => return Err(FilterError::Corrupt),
    };
    if p.columns < 1 || p.columns > 1 << 24 {
        return Err(FilterError::Corrupt);
    }
    let columns = p.columns as usize;
    let row = (colors * bpc * columns).div_ceil(8);
    let bpp = (colors * bpc).div_ceil(8).max(1);
    if p.predictor == 2 {
        let mut d = data;
        for r in d.chunks_mut(row) {
            tiff_row(r, colors, bpc);
        }
        return Ok(d);
    }
    if p.predictor < 10 {
        return Err(FilterError::Corrupt);
    }
    let mut out = Vec::with_capacity(data.len() / (row + 1) * row + row);
    let mut prev = alloc::vec![0u8; row];
    let mut cur = alloc::vec![0u8; row];
    for chunk in data.chunks(row + 1) {
        let ft = chunk[0];
        let src = &chunk[1..];
        let n = src.len();
        cur[..n].copy_from_slice(src);
        for i in 0..n {
            let a = if i >= bpp { cur[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            cur[i] = match ft {
                0 => cur[i],
                1 => cur[i].wrapping_add(a),
                2 => cur[i].wrapping_add(b),
                3 => cur[i].wrapping_add(((a as u16 + b as u16) / 2) as u8),
                4 => cur[i].wrapping_add(paeth(a, b, c)),
                _ => return Err(FilterError::Corrupt),
            };
        }
        out.extend_from_slice(&cur[..n]);
        core::mem::swap(&mut prev, &mut cur);
    }
    Ok(out)
}

fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = a as i16 + b as i16 - c as i16;
    let pa = (p - a as i16).abs();
    let pb = (p - b as i16).abs();
    let pc = (p - c as i16).abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

fn tiff_row(r: &mut [u8], colors: usize, bpc: usize) {
    match bpc {
        8 => {
            for i in colors..r.len() {
                r[i] = r[i].wrapping_add(r[i - colors]);
            }
        }
        16 => {
            let step = 2 * colors;
            let mut i = step;
            while i + 1 < r.len() {
                let v = u16::from_be_bytes([r[i], r[i + 1]])
                    .wrapping_add(u16::from_be_bytes([r[i - step], r[i - step + 1]]));
                r[i..i + 2].copy_from_slice(&v.to_be_bytes());
                i += 2;
            }
        }
        _ => {
            // 1, 2 or 4 bits: work sample by sample
            let samples = r.len() * 8 / bpc;
            let mask = (1u16 << bpc) - 1;
            let get = |r: &[u8], k: usize| -> u16 {
                let bit = k * bpc;
                ((r[bit / 8] >> (8 - bpc - bit % 8)) as u16) & mask
            };
            for k in colors..samples {
                let v = (get(r, k) + get(r, k - colors)) & mask;
                let bit = k * bpc;
                let sh = 8 - bpc - bit % 8;
                r[bit / 8] = (r[bit / 8] & !((mask as u8) << sh)) | ((v as u8) << sh);
            }
        }
    }
}

// ---------------------------------------------------------------- chains

/// One filter of a chain, by its name (full or abbreviated).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// `/FlateDecode` or `/Fl`.
    Flate,
    /// `/LZWDecode` or `/LZW`.
    Lzw,
    /// `/ASCIIHexDecode` or `/AHx`.
    AsciiHex,
    /// `/ASCII85Decode` or `/A85`.
    Ascii85,
    /// `/RunLengthDecode` or `/RL`.
    RunLength,
    /// `/Crypt`: decryption already happened when the document was opened.
    Crypt,
    /// An image codec left encoded: DCT, JPX, JBIG2, CCITT fax.
    Image,
    /// A name this engine does not know.
    Unknown,
}

impl Filter {
    /// The filter a name stands for.
    pub fn from_name(n: &[u8]) -> Filter {
        match n {
            b"FlateDecode" | b"Fl" => Filter::Flate,
            b"LZWDecode" | b"LZW" => Filter::Lzw,
            b"ASCIIHexDecode" | b"AHx" => Filter::AsciiHex,
            b"ASCII85Decode" | b"A85" => Filter::Ascii85,
            b"RunLengthDecode" | b"RL" => Filter::RunLength,
            b"Crypt" => Filter::Crypt,
            b"DCTDecode" | b"DCT" | b"JPXDecode" | b"JBIG2Decode" | b"CCITTFaxDecode" | b"CCF" => {
                Filter::Image
            }
            _ => Filter::Unknown,
        }
    }
}

/// Applies one non-image filter with its (already resolved) parameters.
pub(crate) fn apply(
    f: Filter,
    parms: Option<&crate::obj::Dict>,
    data: &[u8],
    max_out: usize,
) -> Decoded {
    let int = |k: &[u8], d: i64| {
        parms
            .and_then(|p| p.get(k))
            .and_then(crate::obj::Obj::as_int)
            .unwrap_or(d)
    };
    let pred = || Predictor {
        predictor: int(b"Predictor", 1),
        colors: int(b"Colors", 1),
        bpc: int(b"BitsPerComponent", 8),
        columns: int(b"Columns", 1),
    };
    let (out, err) = match f {
        Filter::Flate => inflate(data, max_out),
        Filter::Lzw => lzw(data, int(b"EarlyChange", 1) != 0, max_out),
        Filter::AsciiHex => return ascii_hex(data, max_out),
        Filter::Ascii85 => return ascii85(data, max_out),
        Filter::RunLength => return run_length(data, max_out),
        _ => return (data.to_vec(), None),
    };
    match unpredict(out, pred()) {
        Ok(v) => (v, err),
        Err(e) => (Vec::new(), Some(e)),
    }
}
