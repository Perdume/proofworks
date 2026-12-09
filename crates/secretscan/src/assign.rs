//! Secrets found by their context: passwords in URLs and connection strings,
//! values assigned to password- or secret-like names (`.env`, YAML, JSON,
//! TOML, INI, XML, command-line flags, query strings), `Authorization`
//! headers, and Korean labels such as `비밀번호:`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::check::{b64_decode, entropy, placeholder};
use crate::{Cand, Kind, Verdict};

const DB_SCHEMES: [&str; 20] = [
    "postgres",
    "postgresql",
    "mysql",
    "mysqlx",
    "mariadb",
    "mongodb",
    "mongodb+srv",
    "redis",
    "rediss",
    "amqp",
    "amqps",
    "mssql",
    "sqlserver",
    "oracle",
    "clickhouse",
    "cockroachdb",
    "couchdb",
    "neo4j",
    "cassandra",
    "memcached",
];

/// A value that refers to a secret kept elsewhere: not a leak.
fn is_reference(v: &[u8]) -> bool {
    const STARTS: [&[u8]; 14] = [
        b"${",
        b"$(",
        b"{{",
        b"%(",
        b"<%",
        b"%{",
        b"#{",
        b"process.env",
        b"os.environ",
        b"os.getenv",
        b"getenv(",
        b"secrets.",
        b"vault:",
        b"ref+",
    ];
    if STARTS.iter().any(|s| v.starts_with(s)) {
        return true;
    }
    if v.len() > 1
        && v[0] == b'$'
        && v[1..]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return true;
    }
    if v.len() > 2
        && v[0] == b'%'
        && v[v.len() - 1] == b'%'
        && v[1..v.len() - 1]
            .iter()
            .all(|&c| c.is_ascii_alphanumeric() || c == b'_')
    {
        return true;
    }
    false
}

fn scheme_before(b: &[u8], k: usize) -> &[u8] {
    let mut s = k;
    while s > 0
        && k - s < 32
        && (b[s - 1].is_ascii_alphanumeric() || matches!(b[s - 1], b'+' | b'.' | b'-'))
    {
        s -= 1;
    }
    while s < k && !b[s].is_ascii_alphabetic() {
        s += 1;
    }
    &b[s..k]
}

/// `scheme://user:password@host`: the password.
fn urls(b: &[u8], out: &mut Vec<Cand>) {
    let mut i = 0;
    while i + 3 <= b.len() {
        let Some(k) = b[i..].windows(3).position(|w| w == b"://").map(|k| k + i) else {
            break;
        };
        i = k + 3;
        let scheme = scheme_before(b, k);
        if scheme.is_empty() {
            continue;
        }
        let a = k + 3;
        let mut q = a;
        let mut at = None;
        while q < b.len() && q - a < 512 {
            let c = b[q];
            if matches!(
                c,
                b'/' | b'?' | b'#' | b'"' | b'\'' | b'<' | b'>' | b'`' | b'\\' | b'{' | b'}' | b'|'
            ) || c.is_ascii_whitespace()
                || c < 0x20
            {
                break;
            }
            if c == b'@' {
                at = Some(q);
            }
            q += 1;
        }
        let Some(at) = at else { continue };
        let Some(colon) = b[a..at].iter().position(|&c| c == b':').map(|p| p + a) else {
            continue;
        };
        let (ps, pe) = (colon + 1, at);
        if ps >= pe
            || !b
                .get(at + 1)
                .is_some_and(|&c| c.is_ascii_alphanumeric() || c == b'[')
        {
            continue;
        }
        let pw = &b[ps..pe];
        if is_reference(pw) {
            continue;
        }
        let lower: String = String::from_utf8_lossy(scheme).to_ascii_lowercase();
        let db = DB_SCHEMES.contains(&lower.as_str());
        let kind = if db {
            Kind::DbPassword
        } else {
            Kind::UrlPassword
        };
        let user = &b[a..colon];
        let same = !user.is_empty() && user.eq_ignore_ascii_case(pw);
        let (verdict, code, why) = match placeholder(pw) {
            Some(w) => (Verdict::Invalid, "placeholder", String::from(w)),
            None if same => (
                Verdict::Invalid,
                "placeholder",
                String::from("사용자 이름과 같은 비밀번호 (postgres:postgres 같은 기본값·예시)"),
            ),
            None if db => (
                Verdict::Unverifiable,
                "url",
                format!("{lower} 접속 주소 속 비밀번호"),
            ),
            None => (
                Verdict::Unverifiable,
                "url",
                format!("주소({lower}://)의 사용자 정보 속 비밀번호"),
            ),
        };
        out.push(Cand {
            start: ps,
            end: pe,
            kind,
            verdict,
            code,
            why,
            prio: 60,
        });
        i = at + 1;
    }
}

/// Lowercase words of an identifier: split at non-alphanumerics and camelCase.
fn words(name: &[u8]) -> Vec<String> {
    let mut w: Vec<String> = Vec::new();
    let mut cur = String::new();
    for (i, &c) in name.iter().enumerate() {
        if !c.is_ascii_alphanumeric() {
            if !cur.is_empty() {
                w.push(core::mem::take(&mut cur));
            }
            continue;
        }
        let boundary = c.is_ascii_uppercase()
            && i > 0
            && (name[i - 1].is_ascii_lowercase()
                || (name[i - 1].is_ascii_uppercase()
                    && name.get(i + 1).is_some_and(u8::is_ascii_lowercase)));
        if boundary && !cur.is_empty() {
            w.push(core::mem::take(&mut cur));
        }
        cur.push(c.to_ascii_lowercase() as char);
    }
    if !cur.is_empty() {
        w.push(cur);
    }
    w
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Name {
    Password,
    Secret,
    AwsSecret,
    Auth,
}

const NOT_VALUE_WORDS: [&str; 62] = [
    "type",
    "types",
    "url",
    "uri",
    "endpoint",
    "path",
    "file",
    "filename",
    "filepath",
    "dir",
    "name",
    "names",
    "length",
    "len",
    "count",
    "size",
    "policy",
    "policies",
    "hint",
    "field",
    "label",
    "prompt",
    "expiry",
    "expires",
    "expiration",
    "ttl",
    "ref",
    "header",
    "param",
    "params",
    "env",
    "var",
    "mode",
    "format",
    "kind",
    "limit",
    "max",
    "min",
    "required",
    "enabled",
    "enable",
    "regex",
    "pattern",
    "id",
    "ids",
    "index",
    "usage",
    "prefix",
    "suffix",
    "provider",
    "version",
    "method",
    "strategy",
    "algorithm",
    "scheme",
    "location",
    "source",
    "reset",
    "lifetime",
    "rotation",
    "encoding",
    "store",
];

const KEY_QUALIFIERS: [&str; 15] = [
    "api",
    "access",
    "secret",
    "private",
    "signing",
    "encryption",
    "master",
    "client",
    "app",
    "license",
    "subscription",
    "account",
    "auth",
    "shared",
    "service",
];

fn classify(name: &[u8]) -> Option<Name> {
    let ws = words(name);
    let last = ws.last()?;
    let lower: String = String::from_utf8_lossy(name).to_ascii_lowercase();
    if lower == "authorization" || lower == "proxy-authorization" {
        return Some(Name::Auth);
    }
    if NOT_VALUE_WORDS.contains(&last.as_str())
        || ws.first().is_some_and(|f| {
            matches!(
                f.as_str(),
                "max" | "min" | "num" | "total" | "is" | "has" | "use" | "no"
            )
        })
    {
        return None;
    }
    let has = |f: &dyn Fn(&str) -> bool| ws.iter().any(|w| f(w));
    let password =
        has(&|w| w.contains("password") || w.contains("passwd") || w == "pwd" || w == "passphrase")
            || (last == "pass" && (ws.len() > 1 || name == b"pass"));
    let aws = ws.iter().any(|w| w == "aws");
    let key = ws.iter().enumerate().any(|(i, w)| {
        (w == "key" || w == "keys") && i > 0 && KEY_QUALIFIERS.contains(&ws[i - 1].as_str())
    });
    let secret = has(&|w| {
        w.contains("secret")
            || w == "token"
            || w.ends_with("token")
            || w == "apikey"
            || w.ends_with("apikey")
            || w == "accesskey"
            || w == "secretkey"
            || w == "privatekey"
            || w == "credential"
            || w == "credentials"
            || w == "sig"
            || w == "auth"
    }) || key;
    if aws && (secret || key) && has(&|w| w.contains("secret")) {
        return Some(Name::AwsSecret);
    }
    if password {
        return Some(Name::Password);
    }
    if secret {
        return Some(Name::Secret);
    }
    None
}

/// Code rather than a literal: type names, attribute paths, calls.
/// A word that describes the field instead of filling it, as in docs and
/// schemas: `password: required`, `token: N/A`, `secret: TBD.`
fn is_status(v: &[u8]) -> bool {
    const WORDS: [&[u8]; 16] = [
        b"required",
        b"optional",
        b"none",
        b"n/a",
        b"na",
        b"tbd",
        b"todo",
        b"unset",
        b"notset",
        b"not set",
        b"empty",
        b"blank",
        b"hidden",
        b"masked",
        b"unknown",
        b"omitted",
    ];
    let mut v = v;
    while let [rest @ .., b'.'] = v {
        v = rest;
    }
    WORDS.iter().any(|w| v.eq_ignore_ascii_case(w))
}

fn is_code(v: &[u8]) -> bool {
    const TYPES: [&[u8]; 22] = [
        b"str",
        b"string",
        b"String",
        b"bytes",
        b"bool",
        b"int",
        b"None",
        b"null",
        b"nil",
        b"undefined",
        b"true",
        b"false",
        b"True",
        b"False",
        b"Optional",
        b"Option",
        b"SecretStr",
        b"SecretString",
        b"char",
        b"NULL",
        b"Null",
        b"object",
    ];
    if TYPES.contains(&v) {
        return true;
    }
    if v.starts_with(b"*") && TYPES.contains(&&v[1..]) {
        return true;
    }
    if v.starts_with(b"Option<")
        || v.starts_with(b"&str")
        || v.starts_with(b"&'")
        || v.starts_with(b"[]")
        || v.starts_with(b"Secret<")
    {
        return true;
    }
    if v.iter().any(|&c| matches!(c, b'(' | b'[' | b'{')) {
        return true;
    }
    // dotted attribute path: config.db.password
    let parts: Vec<&[u8]> = v.split(|&c| c == b'.').collect();
    parts.len() >= 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && (p[0].is_ascii_alphabetic() || p[0] == b'_')
                && p.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_')
        })
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.')
}

/// The value after a name ending at `e`: `(start, end, quoted)`.
fn value_after(b: &[u8], s: usize, e: usize, flag: bool) -> Option<(usize, usize, bool)> {
    let mut p = e;
    // closing quote of a quoted key
    if s > 0 && matches!(b[s - 1], b'"' | b'\'') && b.get(p) == Some(&b[s - 1]) {
        p += 1;
    }
    let xml = s > 0 && b[s - 1] == b'<' && b.get(p) == Some(&b'>');
    let sp = |p: &mut usize| {
        while *p < b.len() && (b[*p] == b' ' || b[*p] == b'\t') {
            *p += 1;
        }
    };
    if xml {
        p += 1;
    } else {
        sp(&mut p);
        let sep_start = p;
        if b[p..].starts_with(b":=") || b[p..].starts_with(b"=>") {
            p += 2;
        } else if b[p..].starts_with("：".as_bytes()) {
            p += 3;
        } else if p < b.len() && (b[p] == b'=' || b[p] == b':') {
            if b.get(p + 1) == Some(&b'=') || b.get(p + 1) == Some(&b':') {
                return None; // ==, ::
            }
            p += 1;
        } else if !(flag && p > e) {
            return None;
        }
        let _ = sep_start;
        sp(&mut p);
    }
    if p >= b.len() {
        return None;
    }
    let q = b[p];
    if !xml && matches!(q, b'"' | b'\'' | b'`') {
        let vs = p + 1;
        let mut k = vs;
        while k < b.len() && b[k] != q && b[k] != b'\n' && k - vs < 512 {
            if b[k] == b'\\' {
                k += 1;
            }
            k += 1;
        }
        if k < b.len() && b[k] == q {
            return Some((vs, k, true));
        }
        return None;
    }
    let mut k = p;
    while k < b.len() && k - p < 256 {
        let c = b[k];
        if c.is_ascii_whitespace()
            || matches!(
                c,
                b',' | b';' | b')' | b'}' | b']' | b'&' | b'<' | b'"' | b'\'' | b'`'
            )
        {
            break;
        }
        k += 1;
    }
    while k > p && b[k - 1] == b'.' {
        k -= 1;
    }
    if k == p {
        return None;
    }
    // the value must end the statement: end of line, a delimiter or a comment;
    // `token = await getToken()` is code
    let mut r = k;
    while r < b.len() && (b[r] == b' ' || b[r] == b'\t' || b[r] == b'.') {
        r += 1;
    }
    let v = &b[p..k];
    match b.get(r) {
        _ if flag => {}
        None
        | Some(b'\n' | b'\r' | b';' | b'&' | b'}' | b']' | b'#' | b'<' | b'"' | b'\'' | b'`') => {}
        Some(b',' | b')') => {
            // `f(password=pw)`, `{password: pw}`: a variable, not a literal
            if v[0].is_ascii_alphabetic()
                && v.iter().all(|&c| c.is_ascii_alphanumeric() || c == b'_')
                && v.iter().any(u8::is_ascii_lowercase)
                && !v.iter().any(u8::is_ascii_digit)
            {
                return None;
            }
        }
        _ => return None,
    }
    Some((p, k, false))
}

fn char_boundary(b: &[u8], i: usize) -> bool {
    i >= b.len() || (b[i] & 0xC0) != 0x80
}

fn assignment(b: &[u8], s: usize, e: usize, out: &mut Vec<Cand>) {
    let mut ns = s;
    let flag = b[s..e].starts_with(b"--");
    while ns < e && b[ns] == b'-' {
        ns += 1;
    }
    let name = &b[ns..e];
    if name.is_empty() || name.len() > 64 {
        return;
    }
    let Some(class) = classify(name) else { return };
    if class == Name::Auth {
        auth(b, s, e, out);
        return;
    }
    let Some((vs, ve, quoted)) = value_after(b, s, e, flag) else {
        return;
    };
    if !quoted && b[vs..ve].eq_ignore_ascii_case(name) {
        return; // `password = password`
    }
    if !char_boundary(b, ve) || !char_boundary(b, vs) {
        return;
    }
    let mut v = &b[vs..ve];
    let mut vs = vs;
    // strip a `Bearer ` inside a quoted secret value
    if quoted && v.len() > 7 && v[..7].eq_ignore_ascii_case(b"bearer ") {
        vs += 7;
        v = &v[7..];
    }
    if is_reference(v) || (!quoted && is_code(v)) || is_status(v) || v.contains(&b'\n') {
        return;
    }
    let kind = match class {
        Name::Password => Kind::Password,
        Name::AwsSecret => Kind::AwsSecret,
        _ => Kind::Secret,
    };
    if let Some(w) = placeholder(v) {
        out.push(Cand {
            start: vs,
            end: vs + v.len(),
            kind,
            verdict: Verdict::Invalid,
            code: "placeholder",
            why: w.into(),
            prio: 50,
        });
        return;
    }
    let ok = match class {
        Name::Password => v.len() >= 3,
        _ => {
            let h = entropy(v);
            let digit = v.iter().any(u8::is_ascii_digit);
            let alpha = v.iter().any(u8::is_ascii_alphabetic);
            !v.iter().all(u8::is_ascii_digit)
                && ((v.len() >= 12 && h >= 3.0) || (v.len() >= 8 && digit && alpha && h >= 2.75))
        }
    };
    if !ok {
        return;
    }
    let why = match class {
        Name::Password => format!("비밀번호 이름({})에 붙은 값", String::from_utf8_lossy(name)),
        Name::AwsSecret => format!(
            "AWS 비밀 키 이름({})에 붙은 값",
            String::from_utf8_lossy(name)
        ),
        _ => format!(
            "비밀 이름({})에 붙은 무작위 값",
            String::from_utf8_lossy(name)
        ),
    };
    out.push(Cand {
        start: vs,
        end: vs + v.len(),
        kind,
        verdict: Verdict::Unverifiable,
        code: "assignment",
        why,
        prio: 50,
    });
}

/// `Authorization: <scheme> <credential>` (also quoted, as in `curl -H`).
fn auth(b: &[u8], s: usize, e: usize, out: &mut Vec<Cand>) {
    const SCHEMES: [&str; 9] = [
        "bearer",
        "basic",
        "token",
        "digest",
        "apikey",
        "key",
        "negotiate",
        "ntlm",
        "sso-key",
    ];
    let mut p = e;
    if s > 0 && matches!(b[s - 1], b'"' | b'\'') && b.get(p) == Some(&b[s - 1]) {
        p += 1;
    }
    while p < b.len() && b[p] == b' ' {
        p += 1;
    }
    if p >= b.len() || !(b[p] == b':' || b[p] == b'=') {
        return;
    }
    p += 1;
    while p < b.len() && b[p] == b' ' {
        p += 1;
    }
    if p < b.len() && matches!(b[p], b'"' | b'\'') {
        p += 1;
    }
    let w0 = p;
    while p < b.len() && (b[p].is_ascii_alphanumeric() || b[p] == b'-') && p - w0 < 16 {
        p += 1;
    }
    let word: String = String::from_utf8_lossy(&b[w0..p]).to_ascii_lowercase();
    let (c0, scheme) = if SCHEMES.contains(&word.as_str()) && b.get(p) == Some(&b' ') {
        while p < b.len() && b[p] == b' ' {
            p += 1;
        }
        (p, word)
    } else {
        (w0, String::new())
    };
    let mut k = c0;
    while k < b.len()
        && k - c0 < 4096
        && !b[k].is_ascii_whitespace()
        && !matches!(b[k], b'"' | b'\'' | b',' | b';' | b'`')
    {
        k += 1;
    }
    if k > c0 && char_boundary(b, k) {
        push_auth(b, c0, k, &scheme, out);
    }
}

fn push_auth(b: &[u8], s: usize, e: usize, scheme: &str, out: &mut Vec<Cand>) {
    let v = &b[s..e];
    if is_reference(v) || v.len() < 6 {
        return;
    }
    if let Some(w) = placeholder(v) {
        out.push(Cand {
            start: s,
            end: e,
            kind: Kind::Secret,
            verdict: Verdict::Invalid,
            code: "placeholder",
            why: w.into(),
            prio: 50,
        });
        return;
    }
    let why = if scheme == "basic" {
        match b64_decode(v) {
            Some(d) if d.contains(&b':') => {
                String::from("Basic 인증: 사용자 이름과 비밀번호가 그대로 들어 있음")
            }
            _ => String::from("Basic 인증 값"),
        }
    } else if scheme.is_empty() {
        String::from("Authorization 헤더 값")
    } else {
        format!("Authorization 헤더의 {scheme} 자격 증명")
    };
    out.push(Cand {
        start: s,
        end: e,
        kind: Kind::Secret,
        verdict: Verdict::Unverifiable,
        code: "header",
        why,
        prio: 50,
    });
}

/// Korean labels: `비밀번호: …`, `패스워드 = …`, `암호：…`, `비번: …`.
fn korean(text: &str, out: &mut Vec<Cand>) {
    let b = text.as_bytes();
    for label in ["비밀번호", "패스워드", "비번", "암호"] {
        let mut from = 0;
        while let Some(k) = text[from..].find(label).map(|k| k + from) {
            from = k + label.len();
            let mut p = from;
            while p < b.len() && (b[p] == b' ' || b[p] == b'\t') {
                p += 1;
            }
            let sep = if b[p..].starts_with("：".as_bytes()) {
                3
            } else if p < b.len() && (b[p] == b':' || b[p] == b'=') {
                1
            } else {
                0
            };
            if sep == 0 {
                continue;
            }
            p += sep;
            while p < b.len() && (b[p] == b' ' || b[p] == b'\t') {
                p += 1;
            }
            let s = p;
            while p < b.len()
                && p - s < 128
                && !b[p].is_ascii_whitespace()
                && !matches!(b[p], b',' | b'"' | b'\'' | b')' | b']' | b'}')
                && b[p] < 0x80
            {
                p += 1;
            }
            let v = &b[s..p];
            if v.len() < 3 || is_reference(v) {
                continue;
            }
            let (verdict, code, why) = match placeholder(v) {
                Some(w) => (Verdict::Invalid, "placeholder", String::from(w)),
                None => (
                    Verdict::Unverifiable,
                    "label",
                    format!("'{label}' 뒤에 적힌 값"),
                ),
            };
            out.push(Cand {
                start: s,
                end: p,
                kind: Kind::Password,
                verdict,
                code,
                why,
                prio: 50,
            });
        }
    }
}

/// Find context secrets.
pub fn scan(text: &str, out: &mut Vec<Cand>) {
    let b = text.as_bytes();
    urls(b, out);
    let mut i = 0;
    while i < b.len() {
        if !is_name_char(b[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < b.len() && is_name_char(b[i]) {
            i += 1;
        }
        let e = i;
        if e - s <= 66 && (s == 0 || !matches!(b[s - 1], b'$' | b'@')) {
            assignment(b, s, e, out);
        }
    }
    if b.iter().any(|&c| c >= 0x80) {
        korean(text, out);
    }
}
