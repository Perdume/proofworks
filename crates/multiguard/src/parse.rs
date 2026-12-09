//! One pass over a multipart/form-data body: framing, part headers,
//! Content-Disposition, then the semantic checks on names, filenames and values.

use alloc::string::String;
use alloc::vec::Vec;
use core::ops::Range;

use crate::rules::Rule;
use crate::{Form, Part, Rejection, filename};

const CRLF: &[u8] = b"\r\n";

/// Finds `needle` in `hay[from..]`; returns the absolute index.
pub(crate) fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    let n = needle.len();
    if n == 0 || from > hay.len() || hay.len() - from < n {
        return None;
    }
    let first = needle[0];
    let last_start = hay.len() - n;
    let mut i = from;
    while i <= last_start {
        match hay[i..=last_start].iter().position(|&b| b == first) {
            None => return None,
            Some(k) => i += k,
        }
        if &hay[i..i + n] == needle {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

fn is_ows(b: u8) -> bool {
    b == b' ' || b == b'\t'
}

fn trim_ows(mut s: &[u8]) -> &[u8] {
    while let [first, rest @ ..] = s {
        if is_ows(*first) {
            s = rest
        } else {
            break;
        }
    }
    while let [rest @ .., last] = s {
        if is_ows(*last) {
            s = rest
        } else {
            break;
        }
    }
    s
}

fn rej(rule: Rule, offset: usize, part: Option<usize>) -> Rejection {
    Rejection { rule, offset, part }
}

/// Bytes allowed in a boundary: a subset of RFC 2046 `bchars` that is also an
/// HTTP token, so quoting never changes its meaning.
fn is_boundary_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"'+-._".contains(&b)
}

/// Strict request Content-Type: `multipart/form-data; boundary=B` with an
/// optional `charset=utf-8`, B possibly quoted, `;` followed by at most one space.
pub(crate) fn boundary(ct: &[u8]) -> Result<Range<usize>, Rejection> {
    const MT: &[u8] = b"multipart/form-data";
    let semi = ct.iter().position(|&b| b == b';').unwrap_or(ct.len());
    if &ct[..semi] != MT {
        return Err(rej(Rule::C01NotFormData, 0, None));
    }
    let mut i = semi;
    let mut bound: Option<Range<usize>> = None;
    let mut seen_charset = false;
    while i < ct.len() {
        // at ';'
        i += 1;
        if ct.get(i) == Some(&b' ') {
            i += 1;
        }
        let ns = i;
        while i < ct.len() && is_tchar(ct[i]) {
            i += 1;
        }
        let pname = &ct[ns..i];
        if pname.is_empty() || ct.get(i) != Some(&b'=') {
            return Err(rej(Rule::C04ContentTypeParams, ns, None));
        }
        i += 1;
        let (val, end) = if ct.get(i) == Some(&b'"') {
            let vs = i + 1;
            let Some(q) = ct[vs..].iter().position(|&b| b == b'"') else {
                return Err(rej(Rule::C04ContentTypeParams, i, None));
            };
            (vs..vs + q, vs + q + 1)
        } else {
            let vs = i;
            let mut e = i;
            while e < ct.len() && ct[e] != b';' {
                e += 1;
            }
            (vs..e, e)
        };
        if end < ct.len() && ct[end] != b';' {
            return Err(rej(Rule::C04ContentTypeParams, end, None));
        }
        if pname == b"boundary" {
            if bound.is_some() {
                return Err(rej(Rule::C02BoundaryMissing, ns, None));
            }
            let v = &ct[val.clone()];
            if v.is_empty()
                || v.len() > 70
                || !v.iter().all(|&b| is_boundary_byte(b))
                || v.iter().all(|&b| b == b'-')
            {
                return Err(rej(Rule::C03BoundarySyntax, val.start, None));
            }
            bound = Some(val);
        } else if pname == b"charset"
            && !seen_charset
            && ct[val.clone()].eq_ignore_ascii_case(b"utf-8")
        {
            seen_charset = true;
        } else {
            return Err(rej(Rule::C04ContentTypeParams, ns, None));
        }
        i = end;
    }
    bound.ok_or(rej(Rule::C02BoundaryMissing, ct.len(), None))
}

/// The parsed Content-Disposition of one part.
struct Disposition {
    name: Option<Range<usize>>,
    filename: Option<Range<usize>>,
}

/// Parses everything; framing problems end the pass, semantic findings are
/// collected in body order.
pub(crate) fn parse(
    ct: &[u8],
    body: &[u8],
    findings: &mut Vec<Rejection>,
) -> Result<Form, Rejection> {
    let br = boundary(ct)?;
    let b = &ct[br.clone()];
    let mut dash = Vec::with_capacity(b.len() + 2);
    dash.extend_from_slice(b"--");
    dash.extend_from_slice(b);

    if !body.starts_with(&dash) {
        return Err(match find(body, &dash, 0) {
            Some(_) => rej(Rule::B01Preamble, 0, None),
            None => rej(Rule::B05Truncated, body.len(), None),
        });
    }
    let mut parts: Vec<Part> = Vec::new();
    let mut after = dash.len(); // just past `--B` of the current delimiter
    loop {
        let rest = &body[after..];
        if rest.starts_with(b"--") {
            let tail = &rest[2..];
            if !(tail.is_empty() || tail == CRLF) {
                return Err(rej(Rule::B06Epilogue, after + 2, None));
            }
            break;
        }
        if !rest.starts_with(CRLF) {
            return Err(match rest.first() {
                None => rej(Rule::B05Truncated, after, None),
                Some(b'\n') | Some(b'\r') => rej(Rule::B03BareLineBreak, after, None),
                Some(_) => rej(Rule::B02DelimiterSuffix, after, None),
            });
        }
        let pi = parts.len();
        let hs = after + 2;
        // The first `--B` after the delimiter line must be the next delimiter.
        let next_dash = find(body, &dash, hs);
        let (he, ds) = if body[hs..].starts_with(CRLF) {
            (hs, hs + 2)
        } else {
            match find(body, b"\r\n\r\n", hs) {
                Some(e) if next_dash.is_none_or(|d| e + 4 <= d) => (e, e + 4),
                _ => {
                    // No blank line before the next boundary (or the end).
                    let bare = body[hs..next_dash.unwrap_or(body.len())]
                        .iter()
                        .any(|&c| c == b'\n' || c == b'\r');
                    let lf_only =
                        find(body, b"\n\n", hs).is_some_and(|e| next_dash.is_none_or(|d| e < d));
                    return Err(match (next_dash, bare && lf_only) {
                        (_, true) => rej(Rule::B03BareLineBreak, hs, Some(pi)),
                        (Some(d), _) => rej(Rule::B04BoundaryInPart, d, Some(pi)),
                        (None, _) => rej(Rule::B05Truncated, body.len(), Some(pi)),
                    });
                }
            }
        };
        let Some(d) = next_dash else {
            return Err(rej(Rule::B05Truncated, body.len(), Some(pi)));
        };
        if d < ds + 2 || body[d - 2..d] != *CRLF {
            // `--B` right after the blank line: the headers run into the boundary.
            // Anywhere else without CRLF before it: a boundary inside the data.
            let rule = if d == ds {
                Rule::B05Truncated
            } else {
                Rule::B04BoundaryInPart
            };
            return Err(rej(rule, d, Some(pi)));
        }
        let data = ds..d - 2;
        let part = headers(body, b, hs..he, data, pi, findings)?;
        parts.push(part);
        after = d + dash.len();
    }

    if parts.is_empty() {
        findings.push(rej(Rule::B07EmptyForm, 0, None));
    }
    // Field names given twice.
    for (i, p) in parts.iter().enumerate() {
        if parts[..i].iter().any(|q| q.name == p.name) {
            findings.push(rej(Rule::N08DuplicateName, p.header.start, Some(i)));
        }
    }
    findings.sort_by_key(|r| (r.offset, r.rule));
    Ok(Form {
        boundary: String::from(core::str::from_utf8(b).unwrap_or_default()),
        parts,
    })
}

fn headers(
    body: &[u8],
    boundary: &[u8],
    hdr: Range<usize>,
    data: Range<usize>,
    pi: usize,
    findings: &mut Vec<Rejection>,
) -> Result<Part, Rejection> {
    let p = Some(pi);
    // Line breaks inside the header block must all be CRLF.
    for i in hdr.clone() {
        let c = body[i];
        if (c == b'\n' && (i == hdr.start || body[i - 1] != b'\r'))
            || (c == b'\r' && body.get(i + 1) != Some(&b'\n'))
        {
            return Err(rej(Rule::B03BareLineBreak, i, p));
        }
    }
    let mut cd: Option<Range<usize>> = None;
    let mut cd_raw_end = 0;
    let mut ctype: Option<Range<usize>> = None;
    let mut ls = hdr.start;
    while ls < hdr.end {
        let le = find(&body[..hdr.end], CRLF, ls).unwrap_or(hdr.end);
        let line = &body[ls..le];
        if line.first().is_some_and(|&c| is_ows(c)) {
            return Err(rej(Rule::H02ObsFold, ls, p));
        }
        let Some(colon) = line.iter().position(|&c| c == b':') else {
            return Err(rej(Rule::H01HeaderSyntax, ls, p));
        };
        let name = &line[..colon];
        if name.is_empty() || !name.iter().all(|&c| is_tchar(c)) {
            return Err(rej(Rule::H01HeaderSyntax, ls, p));
        }
        let raw = &line[colon + 1..];
        if let Some(k) = raw
            .iter()
            .position(|&c| (c < 0x20 && c != b'\t') || c == 0x7f)
        {
            return Err(rej(Rule::H06HeaderControl, ls + colon + 1 + k, p));
        }
        let v = trim_ows(raw);
        let vs = ls + colon + 1 + (raw.len() - raw.iter().skip_while(|&&c| is_ows(c)).count());
        let vr = vs..vs + v.len();
        if name.eq_ignore_ascii_case(b"content-disposition") {
            if cd.is_some() {
                return Err(rej(Rule::H03DuplicateHeader, ls, p));
            }
            cd = Some(vr);
            cd_raw_end = le;
        } else if name.eq_ignore_ascii_case(b"content-type") {
            if ctype.is_some() {
                return Err(rej(Rule::H03DuplicateHeader, ls, p));
            }
            ctype = Some(vr);
        } else if name.eq_ignore_ascii_case(b"content-transfer-encoding") {
            return Err(rej(Rule::H04TransferEncoding, ls, p));
        }
        ls = le + 2;
    }
    let Some(cd) = cd else {
        return Err(rej(Rule::H07NoDisposition, hdr.start, p));
    };
    let disp = disposition(body, cd.clone(), pi, findings)?;
    let Some(nr) = disp.name else {
        return Err(rej(Rule::D09NameMissing, cd.start, p));
    };
    let Ok(name) = core::str::from_utf8(&body[nr.clone()]) else {
        return Err(rej(Rule::N01NotUtf8, nr.start, p));
    };
    check_name(name, nr.start, pi, findings);
    let filename = match disp.filename.clone() {
        None => None,
        Some(fr) => {
            let Ok(f) = core::str::from_utf8(&body[fr.clone()]) else {
                return Err(rej(Rule::F08NotUtf8, fr.start, p));
            };
            check_filename(f, fr.start, pi, findings);
            Some(String::from(f))
        }
    };
    // The exact layout undici matches: `form-data; name="N"[; filename="F"]`.
    {
        let mut canon = b"form-data; name=\"".to_vec();
        canon.extend_from_slice(&body[nr.clone()]);
        canon.push(b'"');
        if let Some(fr) = disp.filename.clone() {
            canon.extend_from_slice(b"; filename=\"");
            canon.extend_from_slice(&body[fr]);
            canon.push(b'"');
        }
        if body[cd.start..cd_raw_end] != canon[..] {
            findings.push(rej(Rule::D10DispositionLayout, cd.start, p));
        }
    }
    let content_type = match ctype {
        None => None,
        Some(tr) => {
            let t = &body[tr.clone()];
            if !valid_media_type(t) {
                findings.push(rej(Rule::T01PartContentType, tr.start, p));
            }
            // Only ASCII passes valid_media_type; anything else is reported lossily.
            Some(String::from_utf8_lossy(t).into_owned())
        }
    };
    if filename.is_none() && core::str::from_utf8(&body[data.clone()]).is_err() {
        findings.push(rej(Rule::V01ValueNotUtf8, data.start, p));
    }
    if filename.is_none() && body[data.clone()].starts_with(b"\xef\xbb\xbf") {
        findings.push(rej(Rule::V02ValueBom, data.start, p));
    }
    if filename.is_none() != content_type.is_none() {
        findings.push(rej(Rule::F09FieldFileSplit, cd.start, p));
    }
    if let Some(k) = find(&body[..data.end], boundary, data.start) {
        findings.push(rej(Rule::B08BoundaryInData, k, p));
    }
    Ok(Part {
        name: String::from(name),
        filename,
        content_type,
        header: hdr,
        data,
    })
}

/// `type/subtype *( ";" OWS token "=" ( token / quoted-string ) )`, ASCII only.
fn valid_media_type(t: &[u8]) -> bool {
    let semi = t.iter().position(|&c| c == b';').unwrap_or(t.len());
    let ess = &t[..semi];
    let Some(slash) = ess.iter().position(|&c| c == b'/') else {
        return false;
    };
    let (ty, sub) = (&ess[..slash], &ess[slash + 1..]);
    if ty.is_empty() || sub.is_empty() || !ty.iter().chain(sub).all(|&c| is_tchar(c)) {
        return false;
    }
    let mut i = semi;
    while i < t.len() {
        i += 1;
        while i < t.len() && is_ows(t[i]) {
            i += 1;
        }
        let ns = i;
        while i < t.len() && is_tchar(t[i]) {
            i += 1;
        }
        if i == ns || t.get(i) != Some(&b'=') {
            return false;
        }
        i += 1;
        if t.get(i) == Some(&b'"') {
            i += 1;
            while i < t.len() && t[i] != b'"' {
                if t[i] == b'\\' || !(0x20..0x7f).contains(&t[i]) {
                    return false;
                }
                i += 1;
            }
            if i == t.len() {
                return false;
            }
            i += 1;
        } else {
            let vs = i;
            while i < t.len() && is_tchar(t[i]) {
                i += 1;
            }
            if i == vs {
                return false;
            }
        }
        if i < t.len() && t[i] != b';' {
            return false;
        }
    }
    true
}

/// `form-data` then `; name="v"` parameters (one optional space after `;`).
fn disposition(
    body: &[u8],
    cd: Range<usize>,
    pi: usize,
    findings: &mut Vec<Rejection>,
) -> Result<Disposition, Rejection> {
    let p = Some(pi);
    let v = &body[cd.clone()];
    let base = cd.start;
    let semi = v.iter().position(|&c| c == b';').unwrap_or(v.len());
    if &v[..semi] != b"form-data" {
        return Err(rej(Rule::D01DispositionType, base, p));
    }
    let mut out = Disposition {
        name: None,
        filename: None,
    };
    let mut i = semi;
    let mut seen: Vec<&[u8]> = Vec::new();
    while i < v.len() {
        i += 1; // ';'
        if v.get(i) == Some(&b' ') {
            i += 1;
        }
        let ns = i;
        while i < v.len() && is_tchar(v[i]) {
            i += 1;
        }
        let pname = &v[ns..i];
        if pname.is_empty() || v.get(i) != Some(&b'=') {
            return Err(rej(Rule::D02ParamSyntax, base + ns, p));
        }
        i += 1;
        let val: Range<usize>;
        if v.get(i) == Some(&b'"') {
            let vs = i + 1;
            let mut e = vs;
            while e < v.len() && v[e] != b'"' {
                if v[e] == b'\\' {
                    return Err(rej(Rule::D07Backslash, base + e, p));
                }
                e += 1;
            }
            if e == v.len() {
                return Err(rej(Rule::D02ParamSyntax, base + i, p));
            }
            val = base + vs..base + e;
            i = e + 1;
        } else {
            let vs = i;
            while i < v.len() && is_tchar(v[i]) {
                i += 1;
            }
            if i == vs {
                return Err(rej(Rule::D02ParamSyntax, base + vs, p));
            }
            findings.push(rej(Rule::D08UnquotedValue, base + vs, p));
            val = base + vs..base + i;
        }
        if i < v.len() && v[i] != b';' {
            return Err(rej(Rule::D02ParamSyntax, base + i, p));
        }
        if seen.iter().any(|s| s.eq_ignore_ascii_case(pname)) {
            return Err(rej(Rule::D03DuplicateParam, base + ns, p));
        }
        seen.push(pname);
        if pname.ends_with(b"*") {
            return Err(rej(Rule::D05ExtendedParam, base + ns, p));
        }
        if pname.eq_ignore_ascii_case(b"name") {
            if pname != b"name" {
                findings.push(rej(Rule::D04ParamNameCase, base + ns, p));
            }
            out.name = Some(val);
        } else if pname.eq_ignore_ascii_case(b"filename") {
            if pname != b"filename" {
                findings.push(rej(Rule::D04ParamNameCase, base + ns, p));
            }
            out.filename = Some(val);
        } else {
            findings.push(rej(Rule::D06UnknownParam, base + ns, p));
        }
    }
    Ok(out)
}

fn has_percent_escape(s: &str) -> bool {
    let b = s.as_bytes();
    b.windows(3)
        .any(|w| w[0] == b'%' && w[1].is_ascii_hexdigit() && w[2].is_ascii_hexdigit())
}

fn check_name(n: &str, at: usize, pi: usize, out: &mut Vec<Rejection>) {
    let p = Some(pi);
    let mut push = |r: Rule| out.push(rej(r, at, p));
    if n.is_empty() {
        push(Rule::N02EmptyName);
    }
    if n.bytes().any(|c| matches!(c, b'[' | b']' | b'.' | b' ')) {
        push(Rule::N03PhpRackSyntax);
    }
    if n.starts_with(char::is_whitespace) || n.ends_with(char::is_whitespace) {
        push(Rule::N04SurroundingSpace);
    }
    if n.chars().any(|c| c.is_control()) {
        push(Rule::N05Control);
    }
    if !n.is_ascii() {
        push(Rule::N06NonAscii);
    }
    if has_percent_escape(n) {
        push(Rule::N07PercentEscape);
    }
}

fn check_filename(f: &str, at: usize, pi: usize, out: &mut Vec<Rejection>) {
    let p = Some(pi);
    let mut push = |r: Rule| out.push(rej(r, at, p));
    if f.is_empty() {
        push(Rule::F01EmptyFilename);
    }
    if f.contains(['/', '\\']) {
        push(Rule::F02PathSeparator);
    }
    if f == "." || f == ".." {
        push(Rule::F03DotName);
    }
    let b = f.as_bytes();
    if b.windows(2)
        .any(|w| w[0] == b'&' && (w[1].is_ascii_alphanumeric() || w[1] == b'#'))
    {
        push(Rule::F04HtmlEntity);
    }
    if f.chars().any(|c| !filename::printable(c)) {
        push(Rule::F05Unprintable);
    }
    if !f.is_ascii() {
        push(Rule::F06NonAscii);
    }
    if has_percent_escape(f) {
        push(Rule::F07PercentEscape);
    }
    if filename::check(f).is_err() {
        push(Rule::P01UnsafeFilename);
    }
}
