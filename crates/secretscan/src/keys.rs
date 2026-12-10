//! Private key blocks: PEM (PKCS#1, PKCS#8, SEC1, DSA, encrypted), OpenSSH
//! and OpenPGP armor, also when escaped inside JSON strings (`\n`).
//!
//! RSA keys are checked with their own arithmetic, DSA keys with `y = g^x`,
//! OpenPGP armor with its CRC-24. Other key types get a structure check.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::bignum::Big;
use crate::check::{b64_decode, crc24};
use crate::der::Der;
use crate::{Cand, Kind, Verdict};

const BEGIN: &[u8] = b"-----BEGIN ";
const END: &[u8] = b"-----END ";
const MAX_BLOCK: usize = 1 << 17;

fn find(b: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from >= b.len() {
        return None;
    }
    let first = pat[0];
    let mut i = from;
    while i + pat.len() <= b.len() {
        i += b[i..].iter().position(|&c| c == first)?;
        if b[i..].starts_with(pat) {
            return Some(i);
        }
        i += 1;
    }
    None
}

/// `(label, index after the closing dashes)` of `-----BEGIN LABEL-----` at `p`
/// (p points after `-----BEGIN ` or `-----END `).
fn label_at(b: &[u8], p: usize) -> Option<(&[u8], usize)> {
    let mut q = p;
    while q < b.len()
        && q - p <= 40
        && (b[q].is_ascii_uppercase() || b[q].is_ascii_digit() || b[q] == b' ')
    {
        q += 1;
    }
    if q == p || !b[q..].starts_with(b"-----") {
        return None;
    }
    Some((&b[p..q], q + 5))
}

fn is_private_label(l: &[u8]) -> bool {
    l.ends_with(b"PRIVATE KEY") || l == b"PGP PRIVATE KEY BLOCK"
}

/// The first occurrence of one pattern at or after a position, remembered:
/// asking again from a later position costs nothing while the answer holds,
/// so a text of many BEGIN lines is still read once.
struct Next {
    pat: &'static [u8],
    from: usize,
    at: Option<usize>,
    known: bool,
}

impl Next {
    fn new(pat: &'static [u8]) -> Next {
        Next {
            pat,
            from: 0,
            at: None,
            known: false,
        }
    }
    fn at_or_after(&mut self, b: &[u8], p: usize) -> Option<usize> {
        if !(self.known && self.from <= p && self.at.is_none_or(|a| a >= p)) {
            self.from = p;
            self.at = find(b, p, self.pat);
            self.known = true;
        }
        self.at
    }
}

/// The longest text before a BEGIN or END line, on its own line, that is read
/// as a decoration of every line.
const MAX_DECORATION: usize = 256;

/// What stands before a BEGIN line (or an END line) on its own line: the `+`
/// of a diff, the `> ` of quoted mail, a comment marker, the time a log puts
/// before every line, a line number, the name a log collector gives each
/// line. When the lines of the block start the same way, that start is not
/// part of the key. Digits stand for any digits (the time and the line number
/// change from line to line) and blanks for any blanks.
#[derive(Clone, Copy)]
struct Decoration<'a> {
    pat: &'a [u8],
    /// For a block without its END line, where nothing is checked and the
    /// only question is how far the key goes: take off as much of a line's
    /// start as follows the pattern, not only all of it (a log tool's name
    /// for the line, when the BEGIN line also holds the program's own
    /// words), but only where what is left is a line of key data.
    loose: bool,
}

fn is_b64(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'=')
}

/// Whether the rest of a line, up to a literal `\n`, is a line of base64 (or
/// nothing), as it stands between blanks, quotes and a comma.
fn key_data(rest: &[u8]) -> bool {
    let end = rest
        .windows(2)
        .position(|w| w == b"\\n")
        .unwrap_or(rest.len());
    let (mut a, mut z) = (0, end);
    while a < z && matches!(rest[a], b' ' | b'\t' | b'\r' | b'"' | b'\'') {
        a += 1;
    }
    while z > a && matches!(rest[z - 1], b' ' | b'\t' | b'\r' | b'"' | b'\'' | b',') {
        z -= 1;
    }
    rest[a..z].iter().all(|&c| is_b64(c))
}

impl<'a> Decoration<'a> {
    fn none(b: &'a [u8]) -> Decoration<'a> {
        Decoration {
            pat: &b[..0],
            loose: false,
        }
    }

    /// The decoration of the line that holds a BEGIN or END line at `pos`.
    fn before(b: &'a [u8], pos: usize) -> Decoration<'a> {
        let from = pos.saturating_sub(MAX_DECORATION + 1);
        let pat = match b[from..pos].iter().rposition(|&c| c == b'\n') {
            Some(k) => &b[from + k + 1..pos],
            None if from == 0 => &b[..pos],
            None => &b[pos..pos],
        };
        if pat.iter().all(|&c| c == b' ' || c == b'\t') {
            // indentation is trimmed anyway
            return Decoration::none(b);
        }
        Decoration { pat, loose: false }
    }

    fn loose(self) -> Decoration<'a> {
        Decoration {
            pat: self.pat,
            loose: true,
        }
    }

    /// How many bytes at the start of `line` follow the pattern, and whether
    /// that is all of the pattern.
    fn follow(&self, line: &[u8]) -> (usize, bool) {
        let p = self.pat;
        let (mut i, mut j) = (0, 0);
        while i < p.len() {
            let c = p[i];
            if c.is_ascii_digit() {
                let s = j;
                while j < line.len() && line[j].is_ascii_digit() {
                    j += 1;
                }
                if j == s {
                    return (j, false);
                }
                while i < p.len() && p[i].is_ascii_digit() {
                    i += 1;
                }
            } else if c == b' ' || c == b'\t' {
                while i < p.len() && (p[i] == b' ' || p[i] == b'\t') {
                    i += 1;
                }
                while j < line.len() && (line[j] == b' ' || line[j] == b'\t') {
                    j += 1;
                }
            } else {
                if line.get(j) != Some(&c) {
                    return (j, false);
                }
                i += 1;
                j += 1;
            }
        }
        (j, true)
    }

    /// How many bytes at the start of `line` are decoration and not key.
    fn cut(&self, line: &[u8]) -> usize {
        let (n, all) = self.follow(line);
        if !self.loose {
            return if all { n } else { 0 };
        }
        // A start made of base64 characters alone is told from key data only
        // when it is the whole decoration (the `+` of a diff).
        if n == 0 || (!all && line[..n].iter().all(|&c| is_b64(c))) || !key_data(&line[n..]) {
            return 0;
        }
        n
    }

    /// Whether every line of `body` after its first (the rest of the BEGIN
    /// line) starts with this decoration, and at least `least` of them do.
    /// Only then is it taken off the lines of a block that has its END line:
    /// one line that happens to begin like it is not a reason to cut into a
    /// key.
    fn on_every_line(&self, body: &[u8], least: usize) -> bool {
        if self.pat.is_empty() {
            return false;
        }
        let mut with = 0;
        for l in body.split(|&c| c == b'\n').skip(1) {
            if self.follow(l).1 {
                with += 1;
            } else if !l.iter().all(u8::is_ascii_whitespace) {
                return false;
            }
        }
        with >= least
    }
}

/// Where the next BEGIN line of a private key starts at or after `from`; the
/// end of the text when there is none.
fn next_key_line(b: &[u8], mut from: usize, begins: &mut Next) -> usize {
    while let Some(p) = begins.at_or_after(b, from) {
        match label_at(b, p + BEGIN.len()) {
            Some((label, _)) if is_private_label(label) => return p,
            _ => from = p + BEGIN.len(),
        }
    }
    b.len()
}

/// Find every private key block.
pub fn scan(text: &str, out: &mut Vec<Cand>) {
    let b = text.as_bytes();
    let mut i = 0;
    let mut begins = Next::new(BEGIN);
    let mut ahead = Next::new(BEGIN);
    let mut ends = Next::new(END);
    while let Some(pos) = begins.at_or_after(b, i) {
        let Some((label, body_start)) = label_at(b, pos + BEGIN.len()) else {
            i = pos + BEGIN.len();
            continue;
        };
        if !is_private_label(label) {
            i = body_start;
            continue;
        }
        let deco = Decoration::before(b, pos);
        // An END line closes the nearest BEGIN line of a private key before
        // it. A BEGIN line that is followed by another one before any END
        // line (a sentence that names the line, a copy that was cut off) is
        // a block without its end: it does not take the key after it as its
        // own body, and it is read no further than that next BEGIN line.
        let next_begin = next_key_line(b, body_start, &mut ahead);
        let mut complete = None;
        if let Some(e) = ends.at_or_after(b, body_start) {
            if e < next_begin && e - body_start <= MAX_BLOCK {
                if let Some((el, after)) = label_at(b, e + END.len()) {
                    if el == label {
                        complete = Some((e, after));
                    }
                }
            }
        }
        let c = match complete {
            Some((e, after)) => {
                let body = &b[body_start..e];
                // The lines of the block start like its BEGIN line, or like
                // its END line (a log collector's name for every line, with
                // the program's own words before the BEGIN line), or the
                // block is read as it stands.
                let at_end = Decoration::before(b, e);
                let deco = if deco.on_every_line(body, 1) {
                    deco
                } else if at_end.on_every_line(body, 2) {
                    at_end
                } else {
                    Decoration::none(b)
                };
                let (verdict, code, why) = check_block(label, body, deco);
                Cand {
                    start: pos,
                    end: after,
                    kind: Kind::PrivateKey,
                    verdict,
                    code,
                    why,
                    prio: 100,
                }
            }
            None => {
                // truncated: the BEGIN line and the base64 lines that follow
                let deco = deco.loose();
                let q = truncated_end(b, body_start, next_begin, deco);
                let body = data_lines(&b[body_start..q], deco);
                if body.data.len() < 16 {
                    // a lone BEGIN line: label only
                    Cand {
                        start: pos,
                        end: body_start,
                        kind: Kind::PrivateKey,
                        verdict: Verdict::Invalid,
                        code: "empty",
                        why: "개인 키 머리줄만 있고 내용이 없음".into(),
                        prio: 100,
                    }
                } else {
                    Cand {
                        start: pos,
                        end: q,
                        kind: Kind::PrivateKey,
                        verdict: Verdict::Unverifiable,
                        code: "truncated",
                        why: "끝 줄(END)이 없는 잘린 개인 키: 일부만으로도 위험할 수 있어 가림"
                            .into(),
                        prio: 100,
                    }
                }
            }
        };
        i = c.end.max(pos + 1);
        out.push(c);
    }
}

/// End of the base64 lines (or `Key: value` headers) after a BEGIN line
/// without its END line, not past `limit` (the next BEGIN line of a private
/// key: every byte is read for the nearest such line before it, so a text of
/// BEGIN lines is read once). Lines end at a newline or a literal `\n`; a
/// line of the text is read without the start it shares with the BEGIN line.
fn truncated_end(b: &[u8], start: usize, limit: usize, deco: Decoration) -> usize {
    let limit = limit.min(b.len()).min(start.saturating_add(MAX_BLOCK));
    let mut q = start;
    let mut last = start;
    let mut lines = 0;
    let mut first = true;
    // at the start of a line of the text, where a decoration can stand
    let mut fresh = false;
    while q < limit {
        let s0 = q;
        while q < limit && b[q] != b'\n' && !(b[q] == b'\\' && b.get(q + 1) == Some(&b'n')) {
            q += 1;
        }
        let (mut a, mut z) = (s0, q);
        if fresh {
            a += deco.cut(&b[s0..q]);
        }
        while a < z && matches!(b[a], b' ' | b'\t' | b'\r' | b'"' | b'\'') {
            a += 1;
        }
        while z > a && matches!(b[z - 1], b' ' | b'\t' | b'\r' | b'"' | b'\'' | b',') {
            z -= 1;
        }
        let seg = &b[a..z];
        if seg.is_empty() {
            if !first && lines > 0 {
                break;
            }
        } else if seg
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/' | b'='))
        {
            last = z;
            lines += 1;
        } else if lines == 0 && seg.contains(&b':') && seg.len() < 128 {
            last = z;
        } else {
            break;
        }
        first = false;
        if q >= limit {
            break;
        }
        fresh = b[q] == b'\n';
        q += if fresh { 1 } else { 2 };
    }
    last
}

struct Body {
    data: Vec<u8>,
    headers: Vec<Vec<u8>>,
    /// OpenPGP armor checksum line (`=XXXX`), decoded.
    crc: Option<Vec<u8>>,
}

/// Undo `\n`-style escapes and quotes, split lines, separate `Key: value`
/// headers and the armor checksum from the base64 data. The lines of the
/// text after the first are read without the decoration.
fn data_lines(body: &[u8], deco: Decoration) -> Body {
    let mut flat = Vec::with_capacity(body.len());
    for (n, line) in body.split(|&c| c == b'\n').enumerate() {
        let mut line = line;
        if n > 0 {
            flat.push(b'\n');
            line = &line[deco.cut(line)..];
        }
        let mut k = 0;
        while k < line.len() {
            let c = line[k];
            if c == b'\\' && k + 1 < line.len() {
                match line[k + 1] {
                    b'n' => flat.push(b'\n'),
                    b'r' | b't' => {}
                    b'/' => flat.push(b'/'),
                    b'\\' => {}
                    x => {
                        flat.push(b'\\');
                        flat.push(x);
                    }
                }
                k += 2;
                continue;
            }
            if c != b'"' && c != b'\'' {
                flat.push(c);
            }
            k += 1;
        }
    }
    let mut data = Vec::with_capacity(flat.len());
    let mut headers = Vec::new();
    let mut crc = None;
    for line in flat.split(|&c| c == b'\n') {
        let l = trim(line);
        if l.is_empty() {
            continue;
        }
        if l.contains(&b':') {
            headers.push(l.to_vec());
        } else if l.len() == 5 && l[0] == b'=' {
            crc = b64_decode(&l[1..]);
        } else {
            data.extend(l.iter().filter(|c| !c.is_ascii_whitespace()));
        }
    }
    Body { data, headers, crc }
}

fn trim(mut l: &[u8]) -> &[u8] {
    while let [first, rest @ ..] = l {
        if first.is_ascii_whitespace() || *first == b',' {
            l = rest;
        } else {
            break;
        }
    }
    while let [rest @ .., last] = l {
        if last.is_ascii_whitespace() || *last == b',' {
            l = rest;
        } else {
            break;
        }
    }
    l
}

type Check = (Verdict, &'static str, String);

fn ok(code: &'static str, why: &str) -> Check {
    (Verdict::Valid, code, why.into())
}
fn bad(code: &'static str, why: &str) -> Check {
    (Verdict::Invalid, code, why.into())
}
fn unv(code: &'static str, why: &str) -> Check {
    (Verdict::Unverifiable, code, why.into())
}

fn check_block(label: &[u8], body: &[u8], deco: Decoration) -> Check {
    let body = data_lines(body, deco);
    if label == b"PGP PRIVATE KEY BLOCK" {
        let Some(raw) = b64_decode(&body.data) else {
            return bad("base64", "본문이 올바른 base64가 아님 (잘렸거나 바뀜)");
        };
        return match body.crc {
            Some(c) if c.len() == 3 => {
                let want = (c[0] as u32) << 16 | (c[1] as u32) << 8 | c[2] as u32;
                if crc24(&raw) == want {
                    ok("crc24", "OpenPGP 비밀 키: 본문 CRC-24 체크섬 일치")
                } else {
                    bad(
                        "crc24-mismatch",
                        "OpenPGP 체크섬 불일치: 예시이거나 글자가 바뀐 키",
                    )
                }
            }
            _ => unv("format", "OpenPGP 비밀 키 (체크섬 줄 없음)"),
        };
    }
    let encrypted = body
        .headers
        .iter()
        .any(|h| h.starts_with(b"Proc-Type:") && h.ends_with(b"ENCRYPTED"));
    let Some(der) = b64_decode(&body.data) else {
        return bad("base64", "본문이 올바른 base64가 아님 (잘렸거나 바뀜)");
    };
    if der.is_empty() {
        return bad("empty", "개인 키 본문이 비어 있음");
    }
    if encrypted {
        return unv(
            "encrypted",
            "암호로 잠긴 개인 키 (내용 확인 불가, 그래도 가림)",
        );
    }
    match label {
        b"RSA PRIVATE KEY" => whole(&der, rsa_pkcs1),
        b"PRIVATE KEY" => pkcs8(&der),
        b"EC PRIVATE KEY" => whole(&der, sec1),
        b"DSA PRIVATE KEY" => whole(&der, dsa),
        b"ENCRYPTED PRIVATE KEY" => whole(&der, encrypted_pkcs8),
        b"OPENSSH PRIVATE KEY" => openssh(&der),
        _ => unv("format", "개인 키 블록 (형식별 검사 없음)"),
    }
}

/// Run `f` on the single outer element of `der`; trailing bytes are an error.
fn whole(der: &[u8], f: fn(&[u8]) -> Check) -> Check {
    let mut d = Der::new(der);
    match d.expect(0x30) {
        Some(seq) if d.done() => f(seq),
        _ => bad("der", "DER 구조가 깨짐 (잘렸거나 바뀐 키)"),
    }
}

/// RSAPrivateKey (RFC 8017 A.1.2) contents.
fn rsa_pkcs1(seq: &[u8]) -> Check {
    let mut d = Der::new(seq);
    let broken = || bad("der", "RSA 키 구조가 깨짐 (잘렸거나 바뀐 키)");
    let Some(v) = d.small() else { return broken() };
    let ints: Option<Vec<Big>> = (0..8).map(|_| d.uint()).collect();
    let Some(ints) = ints else { return broken() };
    if v == 1 {
        return unv("rsa-multiprime", "다중 소수 RSA 개인 키 (구조만 확인)");
    }
    if v != 0 || !d.done() {
        return broken();
    }
    let [n, e, dd, p, q, dp, dq, qi] =
        <[Big; 8]>::try_from(ints).unwrap_or_else(|_| unreachable!());
    rsa_math(&n, &e, Some(&dd), &p, &q, Some((&dp, &dq)), &qi)
}

/// The RSA identities that tie every field together.
fn rsa_math(
    n: &Big,
    e: &Big,
    d: Option<&Big>,
    p: &Big,
    q: &Big,
    dpq: Option<(&Big, &Big)>,
    qinv: &Big,
) -> Check {
    let fail = || {
        bad(
            "rsa-math",
            "RSA 키 수식이 맞지 않음: 예시이거나 글자가 바뀐 키",
        )
    };
    let one = Big::from_u64(1);
    if p.cmp(&one).is_le() || q.cmp(&one).is_le() || e.cmp(&one).is_le() {
        return fail();
    }
    if p.mul(q) != *n {
        return fail();
    }
    let (Some(p1), Some(q1)) = (p.dec(), q.dec()) else {
        return fail();
    };
    let (dp, dq) = match (dpq, d) {
        (Some((dp, dq)), Some(d)) => {
            if d.rem(&p1).as_ref() != Some(dp) || d.rem(&q1).as_ref() != Some(dq) {
                return fail();
            }
            (dp.clone(), dq.clone())
        }
        (None, Some(d)) => match (d.rem(&p1), d.rem(&q1)) {
            (Some(a), Some(b)) => (a, b),
            _ => return fail(),
        },
        _ => return fail(),
    };
    if e.mul(&dp).rem(&p1).as_ref().is_none_or(|r| !r.is_one())
        || e.mul(&dq).rem(&q1).as_ref().is_none_or(|r| !r.is_one())
    {
        return fail();
    }
    if qinv.cmp(p).is_ge() || qinv.mul(q).rem(p).as_ref().is_none_or(|r| !r.is_one()) {
        return fail();
    }
    (
        Verdict::Valid,
        "rsa-math",
        format!(
            "RSA {}비트 개인 키: n = p·q, e·d ≡ 1, q⁻¹ 모두 일치 (실제로 쓸 수 있는 키)",
            n.bits()
        ),
    )
}

const OID_RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x01];
const OID_RSA_PSS: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x01, 0x0A];
const OID_EC: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 0x02, 0x01];
const OID_DSA: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x38, 0x04, 0x01];
const OID_X25519: &[u8] = &[0x2B, 0x65, 0x6E];
const OID_X448: &[u8] = &[0x2B, 0x65, 0x6F];
const OID_ED25519: &[u8] = &[0x2B, 0x65, 0x70];
const OID_ED448: &[u8] = &[0x2B, 0x65, 0x71];

/// PrivateKeyInfo / OneAsymmetricKey (RFC 5958).
fn pkcs8(der: &[u8]) -> Check {
    let broken = || bad("der", "PKCS#8 구조가 깨짐 (잘렸거나 바뀐 키)");
    let mut outer = Der::new(der);
    let Some(seq) = outer.expect(0x30) else {
        return broken();
    };
    if !outer.done() {
        return broken();
    }
    let mut d = Der::new(seq);
    let Some(v) = d.small() else { return broken() };
    if v > 1 {
        return broken();
    }
    let Some(alg) = d.expect(0x30) else {
        return broken();
    };
    let Some(key) = d.expect(0x04) else {
        return broken();
    };
    // optional [0] attributes, [1] public key
    while !d.done() {
        match d.any() {
            Some((0xA0, _)) | Some((0x81, _)) | Some((0xA1, _)) => {}
            _ => return broken(),
        }
    }
    let mut a = Der::new(alg);
    let Some(oid) = a.expect(0x06) else {
        return broken();
    };
    let params = if a.done() { None } else { a.any() };
    if !a.done() {
        return broken();
    }
    match oid {
        OID_RSA => {
            if params.is_some_and(|p| p != (0x05, &[][..])) {
                return broken();
            }
            whole(key, rsa_pkcs1)
        }
        OID_RSA_PSS => whole(key, rsa_pkcs1),
        OID_EC => match whole(key, sec1) {
            (Verdict::Invalid, c, w) => (Verdict::Invalid, c, w),
            _ => unv("structure", "EC 개인 키 (구조 정상, 수식 검사 없음)"),
        },
        OID_ED25519 | OID_X25519 | OID_ED448 | OID_X448 => {
            // RFC 8410: Ed448 keys are 57 bytes, X448 keys 56 (RFC 7748)
            let want = match oid {
                OID_ED448 => 57,
                OID_X448 => 56,
                _ => 32,
            };
            let mut k = Der::new(key);
            match k.expect(0x04) {
                Some(s) if k.done() && s.len() == want && params.is_none() => unv(
                    "structure",
                    if want == 32 {
                        "Ed25519/X25519 개인 키 (구조 정상, 수식 검사 없음)"
                    } else {
                        "Ed448/X448 개인 키 (구조 정상)"
                    },
                ),
                _ => broken(),
            }
        }
        OID_DSA => unv(
            "structure",
            "DSA 개인 키 (PKCS#8에는 공개값이 없어 구조만 확인)",
        ),
        _ => unv("structure", "알 수 없는 알고리즘의 개인 키 (구조만 확인)"),
    }
}

/// ECPrivateKey (RFC 5915).
fn sec1(seq: &[u8]) -> Check {
    let broken = || bad("der", "EC 키 구조가 깨짐 (잘렸거나 바뀐 키)");
    let mut d = Der::new(seq);
    if d.small() != Some(1) {
        return broken();
    }
    match d.expect(0x04) {
        Some(k) if !k.is_empty() && k.len() <= 72 => {}
        _ => return broken(),
    }
    while !d.done() {
        match d.any() {
            Some((0xA0, _)) | Some((0xA1, _)) => {}
            _ => return broken(),
        }
    }
    unv("structure", "EC 개인 키 (구조 정상, 수식 검사 없음)")
}

/// Dss-Parms + keys as OpenSSL writes `DSA PRIVATE KEY`: version, p, q, g, y, x.
fn dsa(seq: &[u8]) -> Check {
    let broken = || bad("der", "DSA 키 구조가 깨짐 (잘렸거나 바뀐 키)");
    let mut d = Der::new(seq);
    if d.small() != Some(0) {
        return broken();
    }
    let ints: Option<Vec<Big>> = (0..5).map(|_| d.uint()).collect();
    let Some(v) = ints else { return broken() };
    if !d.done() {
        return broken();
    }
    let (p, q, g, y, x) = (&v[0], &v[1], &v[2], &v[3], &v[4]);
    let one = Big::from_u64(1);
    let fail = || {
        bad(
            "dsa-math",
            "DSA 키 수식이 맞지 않음: 예시이거나 글자가 바뀐 키",
        )
    };
    if p.bits() > 4096
        || q.bits() > 512
        || p.cmp(&one).is_le()
        || q.cmp(&one).is_le()
        || x.cmp(q).is_ge()
        || x.is_zero()
    {
        return fail();
    }
    let Some(p1) = p.dec() else { return fail() };
    if p1.rem(q).is_none_or(|r| !r.is_zero()) || g.cmp(&one).is_le() || g.cmp(p).is_ge() {
        return fail();
    }
    if !g.modpow(q, p).is_one() || g.modpow(x, p) != *y {
        return fail();
    }
    (
        Verdict::Valid,
        "dsa-math",
        format!("DSA {}비트 개인 키: y = g^x mod p 일치", p.bits()),
    )
}

/// EncryptedPrivateKeyInfo: algorithm and ciphertext.
fn encrypted_pkcs8(seq: &[u8]) -> Check {
    let mut d = Der::new(seq);
    match (d.expect(0x30), d.expect(0x04)) {
        (Some(_), Some(c)) if d.done() && !c.is_empty() => unv(
            "encrypted",
            "암호로 잠긴 개인 키 (내용 확인 불가, 그래도 가림)",
        ),
        _ => bad("der", "암호화된 개인 키 구조가 깨짐"),
    }
}

/// A reader for the SSH wire format.
struct Ssh<'a> {
    b: &'a [u8],
    p: usize,
}

impl<'a> Ssh<'a> {
    fn u32(&mut self) -> Option<u32> {
        let s = self.b.get(self.p..self.p + 4)?;
        self.p += 4;
        Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
    fn string(&mut self) -> Option<&'a [u8]> {
        let n = self.u32()? as usize;
        let s = self.b.get(self.p..self.p.checked_add(n)?)?;
        self.p += n;
        Some(s)
    }
    /// A non-negative mpint (RFC 4251 §5), minimal.
    fn mpint(&mut self) -> Option<Big> {
        let s = self.string()?;
        if s.first().is_some_and(|&c| c & 0x80 != 0) {
            return None;
        }
        if s.len() > 1 && s[0] == 0 && s[1] & 0x80 == 0 {
            return None;
        }
        Some(Big::from_be(s))
    }
}

/// `openssh-key-v1` (OpenSSH PROTOCOL.key).
fn openssh(raw: &[u8]) -> Check {
    let broken = || bad("structure", "OpenSSH 키 구조가 깨짐 (잘렸거나 바뀐 키)");
    const MAGIC: &[u8] = b"openssh-key-v1\0";
    if !raw.starts_with(MAGIC) {
        return broken();
    }
    let mut r = Ssh {
        b: raw,
        p: MAGIC.len(),
    };
    let (Some(cipher), Some(_kdf), Some(_opts), Some(nkeys)) =
        (r.string(), r.string(), r.string(), r.u32())
    else {
        return broken();
    };
    if nkeys != 1 {
        return broken();
    }
    let Some(pubblob) = r.string() else {
        return broken();
    };
    let Some(private) = r.string() else {
        return broken();
    };
    if r.p != raw.len() {
        return broken();
    }
    if cipher != b"none" {
        return unv(
            "encrypted",
            "암호로 잠긴 OpenSSH 개인 키 (내용 확인 불가, 그래도 가림)",
        );
    }
    let mut s = Ssh { b: private, p: 0 };
    let (Some(c1), Some(c2)) = (s.u32(), s.u32()) else {
        return broken();
    };
    if c1 != c2 {
        return bad("checkint", "OpenSSH 확인값 두 개가 다름: 바뀐 키");
    }
    let Some(kt) = s.string() else {
        return broken();
    };
    let mut pb = Ssh { b: pubblob, p: 0 };
    if pb.string() != Some(kt) {
        return bad("structure", "OpenSSH 공개 부분과 비밀 부분의 형식이 다름");
    }
    let result = match kt {
        b"ssh-rsa" => {
            let f: Option<Vec<Big>> = (0..6).map(|_| s.mpint()).collect();
            let Some(f) = f else { return broken() };
            let (n, e, d, iqmp, p, q) = (&f[0], &f[1], &f[2], &f[3], &f[4], &f[5]);
            if pb.mpint().as_ref() != Some(e)
                || pb.mpint().as_ref() != Some(n)
                || pb.p != pubblob.len()
            {
                return bad("structure", "OpenSSH 공개 키와 비밀 키가 맞지 않음");
            }
            rsa_math(n, e, Some(d), p, q, None, iqmp)
        }
        b"ssh-ed25519" => {
            let (Some(pk), Some(sk)) = (s.string(), s.string()) else {
                return broken();
            };
            if pk.len() != 32
                || sk.len() != 64
                || &sk[32..] != pk
                || pb.string() != Some(pk)
                || pb.p != pubblob.len()
            {
                return bad("structure", "Ed25519 공개 키 사본이 서로 다름: 바뀐 키");
            }
            unv(
                "structure",
                "OpenSSH Ed25519 개인 키 (공개 키 사본 일치, 비밀 부분 수식 검사 없음)",
            )
        }
        t if t.starts_with(b"ecdsa-sha2-") => {
            let (Some(curve), Some(qpt), Some(_d)) = (s.string(), s.string(), s.mpint()) else {
                return broken();
            };
            if pb.string() != Some(curve) || pb.string() != Some(qpt) || pb.p != pubblob.len() {
                return bad("structure", "ECDSA 공개 키 사본이 서로 다름: 바뀐 키");
            }
            unv("structure", "OpenSSH ECDSA 개인 키 (공개 키 사본 일치)")
        }
        _ => return unv("structure", "OpenSSH 개인 키 (이 형식은 구조만 확인)"),
    };
    // comment, then padding 1, 2, 3, …
    if s.string().is_none() {
        return broken();
    }
    for (i, &c) in private[s.p..].iter().enumerate() {
        if c as usize != i + 1 {
            return bad("structure", "OpenSSH 키 끝 채움 바이트가 바뀜");
        }
    }
    result
}
