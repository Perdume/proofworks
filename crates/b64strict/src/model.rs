//! Executable models of the base64 decoders that programs actually call.
//!
//! Each [`Model`] reproduces one library call byte for byte: which inputs it rejects, and
//! which bytes it returns for the rest. They are transcriptions of the libraries' own decoding
//! loops (CPython `binascii.c`, Go `encoding/base64`, Node's `nbytes` legacy decoder and its
//! `simdutf` front end, the WHATWG forgiving-base64 algorithm, OpenJDK `java.util.Base64`,
//! Ruby `pack.c`, PHP `ext/standard/base64.c`, Perl `MIME::Base64`), and
//! `tests/models.rs` replays a recorded run of the real runtimes over a 614,181-string corpus
//! (per-block digests in `tests/data/oracle-record.tsv`) and requires every model to give the
//! same result on every string. `make verify-full` re-records the real runtimes.
//!
//! Inputs are bytes. For the runtimes whose API takes a text string (Node, `atob`), the model
//! is of the call on the Latin-1 string with those code units, which is what a Node `Buffer`
//! or an HTTP header turns into. Node models are for strings of at most 4,095 characters
//! (longer strings take an allocation path whose buffer size is computed differently).

use alloc::vec::Vec;

const NO: u8 = 0xFF;

const fn table(s62: u8, s63: u8, extra62: u8, extra63: u8) -> [u8; 256] {
    let mut t = [NO; 256];
    let mut i = 0u8;
    while i < 26 {
        t[(b'A' + i) as usize] = i;
        t[(b'a' + i) as usize] = 26 + i;
        i += 1;
    }
    let mut d = 0u8;
    while d < 10 {
        t[(b'0' + d) as usize] = 52 + d;
        d += 1;
    }
    t[s62 as usize] = 62;
    t[s63 as usize] = 63;
    t[extra62 as usize] = 62;
    t[extra63 as usize] = 63;
    t
}

static STD: [u8; 256] = table(b'+', b'/', b'+', b'/');
static URL: [u8; 256] = table(b'-', b'_', b'-', b'_');
/// Both alphabets at once (Node's legacy decoder).
static BOTH: [u8; 256] = table(b'+', b'/', b'-', b'_');

/// A decoder as called from a program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Model {
    /// Python `base64.b64decode(s)` (`validate=False`, the default).
    Python,
    /// Python `base64.b64decode(s, validate=True)`.
    PythonValidate,
    /// Python `base64.urlsafe_b64decode(s)`.
    PythonUrlsafe,
    /// Go `base64.StdEncoding.DecodeString`.
    GoStd,
    /// Go `base64.StdEncoding.Strict().DecodeString`.
    GoStdStrict,
    /// Go `base64.RawStdEncoding.DecodeString`.
    GoRawStd,
    /// Go `base64.RawStdEncoding.Strict().DecodeString`.
    GoRawStdStrict,
    /// Go `base64.URLEncoding.DecodeString`.
    GoUrl,
    /// Go `base64.URLEncoding.Strict().DecodeString`.
    GoUrlStrict,
    /// Go `base64.RawURLEncoding.DecodeString` (JWT libraries).
    GoRawUrl,
    /// Go `base64.RawURLEncoding.Strict().DecodeString`.
    GoRawUrlStrict,
    /// Node.js `Buffer.from(s, 'base64')`.
    Node,
    /// Node.js `Buffer.from(s, 'base64url')`.
    NodeUrl,
    /// Node.js `atob(s)`.
    NodeAtob,
    /// WHATWG forgiving-base64 decode: `atob` in every browser.
    Whatwg,
    /// Java `Base64.getDecoder().decode`.
    Java,
    /// Java `Base64.getUrlDecoder().decode`.
    JavaUrl,
    /// Java `Base64.getMimeDecoder().decode`.
    JavaMime,
    /// Ruby `Base64.decode64` (`unpack1("m")`).
    Ruby,
    /// Ruby `Base64.strict_decode64` (`unpack1("m0")`).
    RubyStrict,
    /// Ruby `Base64.urlsafe_decode64`.
    RubyUrlsafe,
    /// PHP `base64_decode($s)`.
    Php,
    /// PHP `base64_decode($s, true)`.
    PhpStrict,
    /// Perl `MIME::Base64::decode_base64`.
    Perl,
    /// Perl `MIME::Base64::decode_base64url`.
    PerlUrl,
}

use Model::*;

impl Model {
    /// Every model, in a fixed order (the column order of the oracle record).
    pub const ALL: [Model; 25] = [
        Python,
        PythonValidate,
        PythonUrlsafe,
        GoStd,
        GoStdStrict,
        GoRawStd,
        GoRawStdStrict,
        GoUrl,
        GoUrlStrict,
        GoRawUrl,
        GoRawUrlStrict,
        Node,
        NodeUrl,
        NodeAtob,
        Whatwg,
        Java,
        JavaUrl,
        JavaMime,
        Ruby,
        RubyStrict,
        RubyUrlsafe,
        Php,
        PhpStrict,
        Perl,
        PerlUrl,
    ];

    /// Short identifier, as used on the command line and in the record.
    pub const fn name(self) -> &'static str {
        match self {
            Python => "python",
            PythonValidate => "python-validate",
            PythonUrlsafe => "python-urlsafe",
            GoStd => "go-std",
            GoStdStrict => "go-std-strict",
            GoRawStd => "go-rawstd",
            GoRawStdStrict => "go-rawstd-strict",
            GoUrl => "go-url",
            GoUrlStrict => "go-url-strict",
            GoRawUrl => "go-rawurl",
            GoRawUrlStrict => "go-rawurl-strict",
            Node => "node",
            NodeUrl => "node-base64url",
            NodeAtob => "node-atob",
            Whatwg => "whatwg",
            Java => "java",
            JavaUrl => "java-url",
            JavaMime => "java-mime",
            Ruby => "ruby",
            RubyStrict => "ruby-strict",
            RubyUrlsafe => "ruby-urlsafe",
            Php => "php",
            PhpStrict => "php-strict",
            Perl => "perl",
            PerlUrl => "perl-url",
        }
    }

    /// The call this models.
    pub const fn call(self) -> &'static str {
        match self {
            Python => "base64.b64decode(s)",
            PythonValidate => "base64.b64decode(s, validate=True)",
            PythonUrlsafe => "base64.urlsafe_b64decode(s)",
            GoStd => "base64.StdEncoding.DecodeString(s)",
            GoStdStrict => "base64.StdEncoding.Strict().DecodeString(s)",
            GoRawStd => "base64.RawStdEncoding.DecodeString(s)",
            GoRawStdStrict => "base64.RawStdEncoding.Strict().DecodeString(s)",
            GoUrl => "base64.URLEncoding.DecodeString(s)",
            GoUrlStrict => "base64.URLEncoding.Strict().DecodeString(s)",
            GoRawUrl => "base64.RawURLEncoding.DecodeString(s)",
            GoRawUrlStrict => "base64.RawURLEncoding.Strict().DecodeString(s)",
            Node => "Buffer.from(s, 'base64')",
            NodeUrl => "Buffer.from(s, 'base64url')",
            NodeAtob => "atob(s)",
            Whatwg => "forgiving-base64 decode (browser atob)",
            Java => "Base64.getDecoder().decode(s)",
            JavaUrl => "Base64.getUrlDecoder().decode(s)",
            JavaMime => "Base64.getMimeDecoder().decode(s)",
            Ruby => "Base64.decode64(s)",
            RubyStrict => "Base64.strict_decode64(s)",
            RubyUrlsafe => "Base64.urlsafe_decode64(s)",
            Php => "base64_decode($s)",
            PhpStrict => "base64_decode($s, true)",
            Perl => "MIME::Base64::decode_base64($s)",
            PerlUrl => "MIME::Base64::decode_base64url($s)",
        }
    }

    /// The runtime the model was matched against (`make verify-full` re-checks the installed
    /// one).
    pub const fn runtime(self) -> &'static str {
        match self {
            Python | PythonValidate | PythonUrlsafe => "CPython 3.13.18",
            GoStd | GoStdStrict | GoRawStd | GoRawStdStrict | GoUrl | GoUrlStrict | GoRawUrl | GoRawUrlStrict => {
                "Go 1.24"
            }
            Node | NodeUrl | NodeAtob => "Node.js 22",
            Whatwg => "WHATWG Infra standard",
            Java | JavaUrl | JavaMime => "OpenJDK 21",
            Ruby | RubyStrict | RubyUrlsafe => "Ruby 3.3",
            Php | PhpStrict => "PHP 8.3",
            Perl | PerlUrl => "Perl 5.38 (MIME::Base64 3.16)",
        }
    }

    /// The model with this [`Model::name`].
    pub fn from_name(name: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.name() == name)
    }

    /// What the call returns for `input`: `Some(bytes)`, or `None` if it raises or returns an
    /// error.
    pub fn decode(self, input: &[u8]) -> Option<Vec<u8>> {
        match self {
            Python => python(input, false),
            PythonValidate => python(input, true),
            PythonUrlsafe => {
                let s: Vec<u8> = input
                    .iter()
                    .map(|&b| match b {
                        b'-' => b'+',
                        b'_' => b'/',
                        b => b,
                    })
                    .collect();
                python(&s, false)
            }
            GoStd => go(input, &STD, true, false),
            GoStdStrict => go(input, &STD, true, true),
            GoRawStd => go(input, &STD, false, false),
            GoRawStdStrict => go(input, &STD, false, true),
            GoUrl => go(input, &URL, true, false),
            GoUrlStrict => go(input, &URL, true, true),
            GoRawUrl => go(input, &URL, false, false),
            GoRawUrlStrict => go(input, &URL, false, true),
            Node | NodeUrl => Some(node_buffer(input)),
            NodeAtob | Whatwg => whatwg(input),
            Java => java(input, &STD, false),
            JavaUrl => java(input, &URL, false),
            JavaMime => java(input, &STD, true),
            Ruby => Some(ruby_m(input)),
            RubyStrict => ruby_m0(input),
            RubyUrlsafe => {
                let mut s: Vec<u8> = input
                    .iter()
                    .map(|&b| match b {
                        b'-' => b'+',
                        b'_' => b'/',
                        b => b,
                    })
                    .collect();
                if input.last() != Some(&b'=') && input.len() % 4 != 0 {
                    while s.len() % 4 != 0 {
                        s.push(b'=');
                    }
                }
                ruby_m0(&s)
            }
            Php => php(input, false),
            PhpStrict => php(input, true),
            Perl => Some(perl(input)),
            PerlUrl => {
                let mut s: Vec<u8> = input
                    .iter()
                    .map(|&b| match b {
                        b'-' => b'+',
                        b'_' => b'/',
                        b => b,
                    })
                    .collect();
                while s.len() % 4 != 0 {
                    s.push(b'=');
                }
                Some(perl(&s))
            }
        }
    }
}

/// CPython `binascii.a2b_base64(s, strict_mode=strict)` (Modules/binascii.c as of 3.13.18),
/// which `base64.b64decode` calls with `strict_mode=validate`. Earlier 3.13 releases stopped
/// at the first complete padding in the default mode; this one skips `=` anywhere and keeps
/// decoding (RFC 4648 §3.3 "MAY ignore the pad character").
fn python(s: &[u8], strict: bool) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3 + 3);
    let mut quad_pos = 0u8;
    let mut left = 0u8;
    let mut pads = 0usize;
    for &c in s {
        if c == b'=' {
            pads += 1;
            if quad_pos >= 2 && quad_pos as usize + pads <= 4 {
                continue;
            }
            if !strict {
                continue;
            }
            if quad_pos == 1 {
                break; // error below
            }
            return None; // "Leading padding not allowed" / "Excess padding not allowed"
        }
        let v = STD[c as usize];
        if v == NO {
            if strict {
                return None; // "Only base64 data is allowed"
            }
            continue;
        }
        if pads > 0 && strict {
            return None; // "Excess data after padding" / "Discontinuous padding not allowed"
        }
        pads = 0;
        match quad_pos {
            0 => {
                quad_pos = 1;
                left = v;
            }
            1 => {
                quad_pos = 2;
                out.push(left << 2 | v >> 4);
                left = v & 0x0F;
            }
            2 => {
                quad_pos = 3;
                out.push(left << 4 | v >> 2);
                left = v & 0x03;
            }
            _ => {
                quad_pos = 0;
                out.push(left << 6 | v);
                left = 0;
            }
        }
    }
    if quad_pos == 1 {
        return None; // "cannot be 1 more than a multiple of 4"
    }
    if quad_pos != 0 && quad_pos as usize + pads < 4 {
        return None; // "Incorrect padding"
    }
    Some(out)
}

/// Go `(*Encoding).DecodeString` (encoding/base64): a loop of `decodeQuantum`. The 8- and
/// 4-symbol fast paths decode whole quanta of plain symbols exactly as `decodeQuantum` does.
fn go(src: &[u8], table: &[u8; 256], padded: bool, strict: bool) -> Option<Vec<u8>> {
    let n = src.len();
    let nl = |c: u8| c == b'\n' || c == b'\r';
    let mut out = Vec::with_capacity(n / 4 * 3 + 3);
    let mut si = 0;
    while si < n {
        let mut dbuf = [0u8; 4];
        let mut dlen = 4;
        let mut trailing_garbage = false;
        let mut j = 0;
        while j < 4 {
            if si == n {
                if j == 0 {
                    return Some(out);
                }
                if j == 1 || padded {
                    return None;
                }
                dlen = j;
                break;
            }
            let c = src[si];
            si += 1;
            let v = table[c as usize];
            if v != NO {
                dbuf[j] = v;
                j += 1;
                continue;
            }
            if nl(c) {
                continue;
            }
            if !padded || c != b'=' {
                return None;
            }
            match j {
                0 | 1 => return None,
                2 => {
                    while si < n && nl(src[si]) {
                        si += 1;
                    }
                    if si == n || src[si] != b'=' {
                        return None;
                    }
                    si += 1;
                }
                _ => {}
            }
            while si < n && nl(src[si]) {
                si += 1;
            }
            trailing_garbage = si < n;
            dlen = j;
            break;
        }
        let val = (dbuf[0] as u32) << 18 | (dbuf[1] as u32) << 12 | (dbuf[2] as u32) << 6 | dbuf[3] as u32;
        let b = [(val >> 16) as u8, (val >> 8) as u8, val as u8];
        match dlen {
            4 => out.extend_from_slice(&b),
            3 => {
                if strict && b[2] != 0 {
                    return None;
                }
                out.extend_from_slice(&b[..2]);
            }
            _ => {
                if strict && (b[1] != 0 || b[2] != 0) {
                    return None;
                }
                out.push(b[0]);
            }
        }
        if trailing_garbage {
            return None;
        }
    }
    Some(out)
}

/// Node.js `Buffer.from(s, 'base64' | 'base64url')` for a one-byte string of under 1,024
/// characters: `simdutf::base64_to_binary_safe` and, when it reports an error, the legacy
/// `nbytes::Base64Decode`, into a buffer of `4 * s.length` bytes. Where simdutf succeeds the
/// legacy decoder returns the same bytes, so the legacy decoder alone is the model.
#[allow(clippy::manual_div_ceil)] // kept as nbytes writes it
fn node_buffer(src: &[u8]) -> Vec<u8> {
    let srclen = src.len();
    let dstlen = if srclen * 4 < 4096 {
        srclen * 4
    } else {
        // lib/buffer.js base64ByteLength
        let mut bytes = srclen;
        if src[bytes - 1] == b'=' {
            bytes -= 1;
        }
        if bytes > 1 && src[bytes - 1] == b'=' {
            bytes -= 1;
        }
        (bytes * 3) >> 2
    };
    let mut dst: Vec<u8> = Vec::with_capacity(dstlen.min(srclen));
    if srclen == 0 || dstlen == 0 {
        return dst;
    }
    // nbytes::Base64DecodedSize
    let decoded_size = if srclen < 2 {
        0
    } else {
        let mut size = srclen;
        if src[size - 1] == b'=' {
            size -= 1;
            if src[size - 1] == b'=' {
                size -= 1;
            }
        }
        if size > 1 { size / 4 * 3 + (size % 4 + 1) / 2 } else { 0 }
    };
    let available = dstlen.min(decoded_size);
    let max_k = available / 3 * 3;
    let mut max_i = srclen / 4 * 4;
    let mut i = 0usize;
    while i < max_i && dst.len() < max_k {
        let t =
            [BOTH[src[i] as usize], BOTH[src[i + 1] as usize], BOTH[src[i + 2] as usize], BOTH[src[i + 3] as usize]];
        if (t[0] | t[1] | t[2] | t[3]) & 0x80 != 0 {
            if !node_group_slow(src, dstlen, &mut i, &mut dst) {
                return dst;
            }
            max_i = i + (srclen - i) / 4 * 4;
        } else {
            dst.push(t[0] << 2 | t[1] >> 4);
            dst.push(t[1] << 4 | t[2] >> 2);
            dst.push(t[2] << 6 | t[3]);
            i += 4;
        }
    }
    if i < srclen && dst.len() < dstlen {
        node_group_slow(src, dstlen, &mut i, &mut dst);
    }
    dst
}

/// `nbytes::Base64DecodeGroupSlow`: one group of four legal characters, skipping illegal
/// ones, stopping at `=` or at the end. Returns false to stop decoding.
fn node_group_slow(src: &[u8], dstlen: usize, i: &mut usize, dst: &mut Vec<u8>) -> bool {
    let srclen = src.len();
    let mut hi = 0u8;
    for step in 0..4 {
        let lo;
        loop {
            let c = src[*i];
            let v = BOTH[c as usize];
            *i += 1;
            if v < 64 {
                lo = v;
                break;
            }
            if c == b'=' || *i >= srclen {
                return false;
            }
        }
        match step {
            0 => {}
            1 => dst.push((hi & 0x3F) << 2 | (lo & 0x30) >> 4),
            2 => dst.push((hi & 0x0F) << 4 | (lo & 0x3C) >> 2),
            _ => dst.push((hi & 0x03) << 6 | lo),
        }
        if *i >= srclen || dst.len() >= dstlen {
            return false;
        }
        hi = lo;
    }
    true
}

/// WHATWG Infra "forgiving-base64 decode".
fn whatwg(input: &[u8]) -> Option<Vec<u8>> {
    // 1. Remove all ASCII whitespace (TAB, LF, FF, CR, SPACE).
    let mut d: Vec<u8> = input.iter().copied().filter(|b| !matches!(b, b'\t' | b'\n' | 0x0c | b'\r' | b' ')).collect();
    // 2. If the length is a multiple of 4, remove one or two trailing '='.
    if d.len() % 4 == 0 && d.last() == Some(&b'=') {
        d.pop();
        if d.last() == Some(&b'=') {
            d.pop();
        }
    }
    // 3. A remainder of 1 is failure.
    if d.len() % 4 == 1 {
        return None;
    }
    // 4. Anything outside + / ASCII alphanumeric is failure.
    let mut out = Vec::with_capacity(d.len() / 4 * 3 + 2);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for &c in &d {
        let v = STD[c as usize];
        if v == NO {
            return None;
        }
        buf = buf << 6 | v as u32;
        bits += 6;
        if bits == 24 {
            out.extend_from_slice(&[(buf >> 16) as u8, (buf >> 8) as u8, buf as u8]);
            buf = 0;
            bits = 0;
        }
    }
    // 5. Discard the bits that do not make a whole byte.
    match bits {
        12 => out.push((buf >> 4) as u8),
        18 => out.extend_from_slice(&[(buf >> 10) as u8, (buf >> 2) as u8]),
        _ => {}
    }
    Some(out)
}

/// OpenJDK 21 `java.util.Base64.Decoder.decode(byte[])`: `decodedOutLength` sizes the array,
/// `decode0` fills it (an index past its end is an exception).
fn java(src: &[u8], table: &[u8; 256], mime: bool) -> Option<Vec<u8>> {
    let sl = src.len();
    if sl == 0 {
        return Some(Vec::new());
    }
    let alpha = |b: u8| table[b as usize] != NO;
    // decodedOutLength
    let cap: usize = {
        let mut len = sl as i64;
        let mut paddings = 0i64;
        if len < 2 {
            if !mime {
                return None; // "should at least have 2 bytes"
            }
            0
        } else {
            if mime {
                let mut n = 0i64;
                let mut sp = 0;
                while sp < sl {
                    let b = src[sp];
                    sp += 1;
                    if b == b'=' {
                        len -= (sl - sp + 1) as i64;
                        break;
                    }
                    if !alpha(b) {
                        n += 1;
                    }
                }
                len -= n;
            } else if src[sl - 1] == b'=' {
                paddings += 1;
                if src[sl - 2] == b'=' {
                    paddings += 1;
                }
            }
            if paddings == 0 && (len & 3) != 0 {
                paddings = 4 - (len & 3);
            }
            (3 * ((len + 3) / 4) - paddings) as usize
        }
    };
    let mut dst: Vec<u8> = Vec::with_capacity(cap);
    let push = |dst: &mut Vec<u8>, b: u8| -> Option<()> {
        if dst.len() >= cap {
            return None; // ArrayIndexOutOfBoundsException
        }
        dst.push(b);
        Some(())
    };
    let mut sp = 0;
    let mut bits: u32 = 0;
    let mut shiftto: i32 = 18;
    while sp < sl {
        let c = src[sp];
        sp += 1;
        let v = table[c as usize];
        if v == NO {
            if c == b'=' {
                if (shiftto == 6
                    && (sp == sl || {
                        let nxt = src[sp];
                        sp += 1;
                        nxt != b'='
                    }))
                    || shiftto == 18
                {
                    return None; // "wrong 4-byte ending unit"
                }
                break;
            }
            if mime {
                continue;
            }
            return None; // "Illegal base64 character"
        }
        bits |= (v as u32) << shiftto;
        shiftto -= 6;
        if shiftto < 0 {
            push(&mut dst, (bits >> 16) as u8)?;
            push(&mut dst, (bits >> 8) as u8)?;
            push(&mut dst, bits as u8)?;
            shiftto = 18;
            bits = 0;
        }
    }
    match shiftto {
        6 => push(&mut dst, (bits >> 16) as u8)?,
        0 => {
            push(&mut dst, (bits >> 16) as u8)?;
            push(&mut dst, (bits >> 8) as u8)?;
        }
        12 => return None, // "Last unit does not have enough valid bits"
        _ => {}
    }
    while sp < sl {
        let c = src[sp];
        sp += 1;
        if mime && !alpha(c) {
            continue;
        }
        return None; // "Input byte array has incorrect ending byte"
    }
    Some(dst)
}

/// Ruby `String#unpack1("m")` (pack.c): skips anything that is not a symbol, stops at `=`
/// in the third or fourth position of a group, never raises.
fn ruby_m(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    // The C code reads one byte past the end (the string's NUL terminator).
    let at = |s: usize| -> u8 { if s < n { src[s] } else { 0 } };
    let x = |s: usize| -> i32 {
        let v = STD[at(s) as usize];
        if v == NO { -1 } else { v as i32 }
    };
    let mut out = Vec::with_capacity(n / 4 * 3 + 2);
    let mut s = 0usize;
    let (mut a, mut b, mut c) = (-1i32, -1i32, 0i32);
    while s < n {
        b = -1;
        c = -1;
        loop {
            a = x(s);
            if !(a == -1 && s < n) {
                break;
            }
            s += 1;
        }
        if s >= n {
            break;
        }
        s += 1;
        loop {
            b = x(s);
            if !(b == -1 && s < n) {
                break;
            }
            s += 1;
        }
        if s >= n {
            break;
        }
        s += 1;
        loop {
            c = x(s);
            if !(c == -1 && s < n) {
                break;
            }
            if at(s) == b'=' {
                break;
            }
            s += 1;
        }
        if at(s) == b'=' || s >= n {
            break;
        }
        s += 1;
        let d = loop {
            let v = x(s);
            if !(v == -1 && s < n) || at(s) == b'=' {
                break v;
            }
            s += 1;
        };
        if at(s) == b'=' || s >= n {
            break;
        }
        s += 1;
        out.push((a << 2 | b >> 4) as u8);
        out.push((b << 4 | c >> 2) as u8);
        out.push((c << 6 | d) as u8);
        a = -1;
    }
    if a != -1 && b != -1 {
        out.push((a << 2 | b >> 4) as u8);
        if c != -1 {
            out.push((b << 4 | c >> 2) as u8);
        }
    }
    out
}

/// Ruby `String#unpack1("m0")` (pack.c, RFC 4648 strict mode).
fn ruby_m0(src: &[u8]) -> Option<Vec<u8>> {
    let n = src.len();
    let at = |s: usize| -> u8 { if s < n { src[s] } else { 0 } };
    let x = |s: usize| -> i32 {
        let v = STD[at(s) as usize];
        if v == NO { -1 } else { v as i32 }
    };
    let mut out = Vec::with_capacity(n / 4 * 3);
    let mut s = 0usize;
    let (mut a, mut b, mut c, mut d) = (-1i32, -1i32, 0i32, 0i32);
    while s < n {
        a = x(s);
        s += 1;
        if s >= n || a == -1 {
            return None;
        }
        b = x(s);
        s += 1;
        if s >= n || b == -1 {
            return None;
        }
        if at(s) == b'=' {
            if s + 2 == n && at(s + 1) == b'=' {
                c = -1;
                d = -1;
                break;
            }
            return None;
        }
        c = x(s);
        s += 1;
        if s >= n || c == -1 {
            return None;
        }
        if s + 1 == n && at(s) == b'=' {
            d = -1;
            break;
        }
        d = x(s);
        s += 1;
        if d == -1 {
            return None;
        }
        out.push((a << 2 | b >> 4) as u8);
        out.push((b << 4 | c >> 2) as u8);
        out.push((c << 6 | d) as u8);
    }
    if c == -1 {
        out.push((a << 2 | b >> 4) as u8);
        if b & 0xF != 0 {
            return None;
        }
    } else if d == -1 {
        out.push((a << 2 | b >> 4) as u8);
        out.push((b << 4 | c >> 2) as u8);
        if c & 0x3 != 0 {
            return None;
        }
    }
    Some(out)
}

/// PHP `base64_decode($s, $strict)` (ext/standard/base64.c `php_base64_decode_impl`).
fn php(src: &[u8], strict: bool) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(src.len() / 4 * 3 + 2);
    let mut cur = 0u8; // out[j], the byte being assembled
    let mut i = 0usize;
    let mut padding = 0usize;
    for &c in src {
        if c == b'=' {
            padding += 1;
            continue;
        }
        let v = STD[c as usize];
        if v == NO {
            if !strict {
                continue;
            }
            if matches!(c, b'\t' | b'\n' | b'\r' | b' ') {
                continue;
            }
            return None;
        }
        if strict && padding > 0 {
            return None;
        }
        match i % 4 {
            0 => cur = v << 2,
            1 => {
                out.push(cur | v >> 4);
                cur = (v & 0x0F) << 4;
            }
            2 => {
                out.push(cur | v >> 2);
                cur = (v & 0x03) << 6;
            }
            _ => out.push(cur | v),
        }
        i += 1;
    }
    if strict && i % 4 == 1 {
        return None;
    }
    if strict && padding > 0 && (padding > 2 || (i + padding) % 4 != 0) {
        return None;
    }
    Some(out)
}

/// Perl `MIME::Base64::decode_base64` (Base64.xs): skips non-symbols, treats `=` as a symbol
/// that ends the data, never fails.
fn perl(src: &[u8]) -> Vec<u8> {
    const EQ: u8 = 254;
    let idx = |b: u8| -> u8 { if b == b'=' { EQ } else { STD[b as usize] } };
    let mut out = Vec::with_capacity(src.len() / 4 * 3 + 2);
    let end = src.len();
    let mut p = 0usize;
    let mut c = [0u8; 4];
    while p < end {
        let mut i = 0usize;
        loop {
            let uc = idx(src[p]);
            p += 1;
            if uc != NO {
                c[i] = uc;
                i += 1;
            }
            if p == end {
                if i < 4 {
                    if i < 2 {
                        return out;
                    }
                    if i == 2 {
                        c[2] = EQ;
                    }
                    c[3] = EQ;
                }
                break;
            }
            if i >= 4 {
                break;
            }
        }
        if c[0] == EQ || c[1] == EQ {
            break;
        }
        out.push(c[0] << 2 | (c[1] & 0x30) >> 4);
        if c[2] == EQ {
            break;
        }
        out.push((c[1] & 0x0F) << 4 | (c[2] & 0x3C) >> 2);
        if c[3] == EQ {
            break;
        }
        out.push((c[2] & 0x03) << 6 | c[3]);
    }
    out
}
