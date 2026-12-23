//! Content lines into contacts, and every check on the way.
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::date::bday_ok;
use crate::findings::{Check, Finding};
use crate::line::{Count, Layout, Prop, lossy, parse_line, scan};
use crate::phone::{Phone, PhoneClass, parse_phone};
use crate::qp::qp_decode;
use crate::text::{has_unescaped_separator, split_escaped, unescape_text};

/// At most this many findings of one check are listed one by one; the rest
/// are counted in one more finding.
pub const MAX_PER_CHECK: usize = 50;

/// A photo larger than this many octets (decoded) is reported (`huge-photo`).
pub const HUGE_PHOTO: u64 = 1 << 20;

/// The `N` value: family, given and additional names, prefixes, suffixes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Name {
    pub family: String,
    pub given: String,
    pub additional: String,
    pub prefix: String,
    pub suffix: String,
}

impl Name {
    /// Every part empty (`N:;;;;`).
    pub fn is_empty(&self) -> bool {
        [&self.family, &self.given, &self.additional, &self.prefix, &self.suffix].iter().all(|p| p.trim().is_empty())
    }
}

/// One `TEL`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tel {
    /// As written (escapes removed).
    pub value: String,
    /// TYPE values and vCard 2.1 bare parameters, upper case, sorted
    /// (`CELL`, `HOME`, `PREF`, `VOICE`, `WORK`, ...).
    pub types: Vec<String>,
    /// The group (`item1` of `item1.TEL`), if any.
    pub group: Option<String>,
    /// The `X-ABLabel` of the same group (Apple and Google custom labels;
    /// Apple's built-in `_$!<Other>!$_` is `Other`).
    pub label: Option<String>,
    /// The number, when [`parse_phone`] reads it.
    pub phone: Option<Phone>,
    pub line: u32,
}

/// One `EMAIL`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Email {
    pub value: String,
    pub types: Vec<String>,
    pub group: Option<String>,
    pub label: Option<String>,
    pub line: u32,
}

/// One `ADR`: post office box, extended address, street, locality (시·군·구),
/// region (시·도), postal code, country.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Adr {
    pub types: Vec<String>,
    pub group: Option<String>,
    pub label: Option<String>,
    pub po_box: String,
    pub extended: String,
    pub street: String,
    pub locality: String,
    pub region: String,
    pub code: String,
    pub country: String,
    pub line: u32,
}

/// One contact (`BEGIN:VCARD` ... `END:VCARD`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Contact {
    /// The line of `BEGIN:VCARD`.
    pub line: u32,
    /// The VERSION value as written.
    pub version: Option<String>,
    /// `FN`: the name as shown.
    pub full_name: Option<String>,
    /// `N`: the name in parts.
    pub name: Option<Name>,
    pub nickname: Option<String>,
    pub tels: Vec<Tel>,
    pub emails: Vec<Email>,
    /// `ORG`: organization, then units (부서), trailing empty ones dropped.
    pub org: Vec<String>,
    pub title: Option<String>,
    pub notes: Vec<String>,
    /// `BDAY` as written.
    pub bday: Option<String>,
    /// `CATEGORIES` (groups), every one, empty ones dropped.
    pub categories: Vec<String>,
    pub urls: Vec<String>,
    pub uid: Option<String>,
    pub adrs: Vec<Adr>,
    /// `PHOTO` properties (embedded or linked).
    pub photos: u32,
    /// Octets of the embedded photos, decoded.
    pub photo_bytes: u64,
}

impl Contact {
    /// The name a phone shows: FN, else the N parts (`홍길동`, `John Smith`),
    /// else the organization, else the first number or address.
    pub fn display_name(&self) -> String {
        if let Some(f) = self.full_name.as_deref().map(str::trim).filter(|f| !f.is_empty()) {
            return f.to_string();
        }
        if let Some(n) = &self.name {
            let (f, g) = (n.family.trim(), n.given.trim());
            let hangul = |s: &str| s.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c));
            let s = if f.is_empty() || g.is_empty() || hangul(f) || hangul(g) {
                format!("{f}{g}")
            } else {
                format!("{g} {f}")
            };
            if !s.is_empty() {
                return s;
            }
        }
        if let Some(o) = self.org.iter().map(|o| o.trim()).find(|o| !o.is_empty()) {
            return o.to_string();
        }
        if let Some(t) = self.tels.first() {
            return t.value.trim().to_string();
        }
        self.emails.first().map(|e| e.value.trim().to_string()).unwrap_or_default()
    }
}

/// Everything read from one file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub contacts: Vec<Contact>,
    /// Sorted: most severe first, then by line.
    pub findings: Vec<Finding>,
    pub layout: Layout,
}

impl Report {
    /// The most severe finding's severity, if any.
    pub fn worst(&self) -> Option<crate::Severity> {
        self.findings.iter().map(Finding::severity).max()
    }
}

struct Sink {
    out: Vec<Finding>,
    per: BTreeMap<Check, (usize, u32, u32)>, // listed, extra count, first extra line
}

impl Sink {
    fn push(&mut self, check: Check, line: u32, count: u32, message: String) {
        let e = self.per.entry(check).or_insert((0, 0, 0));
        if e.0 < MAX_PER_CHECK {
            e.0 += 1;
            self.out.push(Finding::new(check, line, count, message));
        } else {
            if e.1 == 0 {
                e.2 = line;
            }
            e.1 = e.1.saturating_add(count);
        }
    }

    fn count(&mut self, check: Check, c: Count, message: impl FnOnce(u32) -> String) {
        if c.n > 0 {
            let m = message(c.n);
            self.push(check, c.first, c.n, m);
        }
    }

    fn finish(mut self) -> Vec<Finding> {
        for (check, (_, extra, line)) in core::mem::take(&mut self.per) {
            if extra > 0 {
                self.out.push(Finding::new(check, line, extra, format!("같은 문제가 {extra}건 더 있어요")));
            }
        }
        let mut v = self.out;
        v.sort_by(|a, b| b.severity().cmp(&a.severity()).then(a.line.cmp(&b.line)).then(a.check.cmp(&b.check)));
        v
    }
}

/// Problems counted over the whole file and reported once each.
#[derive(Default)]
struct Agg {
    per: BTreeMap<Check, Count>,
    charsets: Vec<String>,
}

impl Agg {
    fn note(&mut self, check: Check, line: u32) {
        self.per.entry(check).or_default().add(line);
    }

    fn flush(self, s: &mut Sink) {
        let cs = match self.charsets.as_slice() {
            [] => String::new(),
            [one] => one.clone(),
            [one, ..] => format!("{one} 등"),
        };
        for (check, c) in self.per {
            let n = c.n;
            let m = match check {
                Check::NotUtf8 => format!(
                    "UTF-8이 아닌 글자가 있는 줄이 {n}개예요(옛 한글 CP949·EUC-KR 등). 휴대폰 연락처에서 이름과 메모가 깨져 보여요"
                ),
                Check::LegacyCharset => format!(
                    "옛 문자 집합(CHARSET={cs})으로 쓴 줄이 {n}개예요. 아이폰·구글 주소록은 UTF-8로 읽어서 한글이 깨져요. UTF-8로 바꿔 저장해야 해요"
                ),
                Check::NoCharset => format!(
                    "vCard 2.1인데 CHARSET 없이 한글 같은 ASCII 밖의 글자를 쓴 줄이 {n}개예요. 옛 안드로이드·아웃룩은 다른 문자 집합으로 읽어 글자가 깨질 수 있어요(CHARSET=UTF-8을 붙이세요)"
                ),
                Check::BadQp => format!(
                    "QUOTED-PRINTABLE 값이 틀린 줄이 {n}개예요('=' 뒤가 두 자리 16진수가 아니거나, '='로 끝났는데 이어지는 줄이 없음). 글자가 빠지거나 깨져요"
                ),
                Check::QpSplitChar => format!(
                    "QUOTED-PRINTABLE 줄 나눔이 글자 하나를 가른 곳이 {n}군데예요. 규격상 괜찮지만 줄마다 따로 해독하는 앱에서는 글자가 깨질 수 있어요"
                ),
                Check::OldEncoding => format!(
                    "vCard 3.0·4.0인데 2.1 방식(QUOTED-PRINTABLE·CHARSET)으로 쓴 줄이 {n}개예요. 대부분 읽지만 규격에는 없어요"
                ),
                Check::BareParam => format!(
                    "vCard 3.0·4.0인데 TYPE= 없이 쓴 매개변수(TEL;CELL 같은)가 있는 줄이 {n}개예요. 일부 앱은 번호의 종류(휴대폰·집·직장)를 잃어요"
                ),
                Check::ControlChar => {
                    format!(
                        "값에 제어 문자가 있는 줄이 {n}개예요. 일부 앱이 연락처를 거부하거나 글자가 이상하게 보여요"
                    )
                }
                Check::BadEscape => {
                    format!("규격에 없는 \\ 이스케이프(\\: 등)가 있는 줄이 {n}개예요. 앱에 따라 \\가 그대로 보여요")
                }
                Check::UnescapedText => format!(
                    "글에 \\ 없이 쓴 쉼표·세미콜론이 있는 줄이 {n}개예요. 일부 앱은 그 자리에서 글을 잘라 읽어요"
                ),
                Check::StrayLine => {
                    format!("연락처(BEGIN:VCARD~END:VCARD) 밖에 있는 줄이 {n}개예요. 읽지 않고 건너뛰어요")
                }
                _ => continue,
            };
            s.push(check, c.first, n, m);
        }
    }
}

/// A UTF-16 file (a byte order mark, or `B\0E\0G\0I\0N\0` with none) as
/// UTF-8, without the byte order mark; `None` for any other file. An
/// unpaired surrogate or a last odd octet becomes U+FFFD.
fn from_utf16(bytes: &[u8]) -> Option<Vec<u8>> {
    let (le, body) = match bytes {
        [0xff, 0xfe, rest @ ..] => (true, rest),
        [0xfe, 0xff, rest @ ..] => (false, rest),
        _ => {
            let head = &bytes[..bytes.len().min(16) & !1];
            if head.len() < 8 {
                return None;
            }
            let pairs = || head.chunks_exact(2);
            let ascii = |b: u8| (0x09..0x7f).contains(&b);
            if pairs().all(|p| ascii(p[0]) && p[1] == 0) {
                (true, bytes)
            } else if pairs().all(|p| p[0] == 0 && ascii(p[1])) {
                (false, bytes)
            } else {
                return None;
            }
        }
    };
    let units = body
        .chunks_exact(2)
        .map(|p| if le { u16::from_le_bytes([p[0], p[1]]) } else { u16::from_be_bytes([p[0], p[1]]) });
    let mut s = String::with_capacity(body.len() * 3 / 2);
    s.extend(core::char::decode_utf16(units).map(|r| r.unwrap_or('\u{fffd}')));
    if body.len() % 2 == 1 {
        s.push('\u{fffd}');
    }
    Some(s.into_bytes())
}

/// Whether octets outside ASCII are pairs that both CP949 (Hangul from 징 to
/// 효) and UTF-8 (two-octet characters) can read.
fn ambiguous(run: &[u8]) -> bool {
    run.len() % 2 == 0 && run.chunks(2).all(|p| (0xc2..=0xc8).contains(&p[0]) && (0xa1..=0xbf).contains(&p[1]))
}

/// Whether text that is valid UTF-8 is rather Hangul in CP949 (EUC-KR):
/// 홍창호 in CP949 is `ȫâȣ` in UTF-8. True when every octet outside ASCII can be
/// either and two different letters stand together with no ASCII letter beside
/// them, unlike the accents of `Núñez` and `Dương`; signs (`···`, `25°`) and
/// long vowels (`öö`) do not count.
///
/// ```
/// assert!(vcardkit::looks_cp949(b"\xc8\xab\xc3\xa2\xc8\xa3"));
/// assert!(!vcardkit::looks_cp949("홍창호".as_bytes()));
/// assert!(!vcardkit::looks_cp949("Dương ···".as_bytes()));
/// ```
pub fn looks_cp949(b: &[u8]) -> bool {
    let letter = |c: Option<&u8>| c.is_some_and(u8::is_ascii_alphabetic);
    let mut found = false;
    let mut i = 0;
    while i < b.len() {
        let end = i + b[i..].iter().take_while(|c| !c.is_ascii()).count();
        if !ambiguous(&b[i..end]) {
            return false;
        }
        // 0xC2 leads only signs in UTF-8.
        let mut letters = b[i..end].chunks(2).filter(|p| p[0] > 0xc2);
        let first = letters.next();
        found |= letters.any(|p| Some(p) != first) && !letter(b[..i].last()) && !letter(b.get(end));
        i = end + 1;
    }
    found
}

/// Turns the octets of a value in a legacy character set into text:
/// `(charset, octets)`, where `charset` is the upper-case CHARSET parameter
/// (`EUC-KR`, `KS_C_5601-1987`) or empty for octets with no CHARSET that are
/// not UTF-8 or look like CP949 ([`looks_cp949`]). `None` leaves the value
/// with U+FFFD for the octets that are not UTF-8.
pub type Decode<'a> = &'a dyn Fn(&str, &[u8]) -> Option<String>;

struct Ctx<'a> {
    s: Sink,
    agg: Agg,
    decode: Decode<'a>,
    /// Some text in the file can only be UTF-8, or it was UTF-16.
    utf8: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ver {
    V21,
    V30,
    V40,
}

fn short(v: &str) -> String {
    let one: String = v.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let one = one.trim();
    if one.chars().count() > 40 {
        let mut s: String = one.chars().take(40).collect();
        s.push('…');
        s
    } else {
        one.to_string()
    }
}

/// Reads a vCard file: contacts and every finding. Never fails and never
/// panics; a file that is not a vCard gives no contacts and a `no-vcard`
/// finding. Values in a legacy character set (CHARSET=EUC-KR, octets that
/// are not UTF-8) are read with U+FFFD for the bad octets; see [`read_with`].
///
/// ```
/// let vcf = "BEGIN:VCARD\r\nVERSION:3.0\r\nN:홍;길동;;;\r\nFN:홍길동\r\n\
/// item1.TEL;TYPE=CELL:010 1234 5678\r\nitem1.X-ABLabel:학부모\r\nEND:VCARD\r\n";
/// let r = vcardkit::read(vcf.as_bytes());
/// assert!(r.findings.is_empty());
/// let c = &r.contacts[0];
/// assert_eq!(c.display_name(), "홍길동");
/// assert_eq!(c.tels[0].label.as_deref(), Some("학부모"));
/// assert_eq!(c.tels[0].phone.as_ref().unwrap().domestic(), "010-1234-5678");
/// ```
pub fn read(bytes: &[u8]) -> Report {
    read_with(bytes, &|_, _| None)
}

/// [`read`] with a decoder for legacy character sets, such as the CP949
/// decoder of the `hanenc` crate: Outlook's Korean vCards are
/// `CHARSET=ks_c_5601-1987`. The findings are the same as [`read`]'s; only
/// the text of those values differs.
pub fn read_with(bytes: &[u8], decode: Decode<'_>) -> Report {
    let utf8;
    let (bytes, utf16) = match from_utf16(bytes) {
        Some(b) => {
            utf8 = b;
            (&utf8[..], true)
        }
        None => (bytes, false),
    };
    let (logicals, lay) = scan(bytes);
    let only_utf8 = |run: &[u8]| !ambiguous(run) && core::str::from_utf8(run).is_ok();
    let mut cx = Ctx {
        s: Sink { out: Vec::new(), per: BTreeMap::new() },
        agg: Agg::default(),
        decode,
        utf8: utf16 || bytes.split(u8::is_ascii).any(only_utf8),
    };
    let s = &mut cx.s;
    if utf16 {
        s.push(
            Check::Utf16,
            lay.lines.min(1),
            1,
            String::from(
                "UTF-16으로 저장한 파일이에요(메모장·엑셀의 '유니코드', 옛 맥 주소록). 안드로이드 휴대폰은 이 파일을 가져오지 못하고 다른 앱도 글자가 깨질 수 있어요. UTF-8로 다시 저장해 주세요",
            ),
        );
    }
    if lay.bom {
        s.push(
            Check::Bom,
            1,
            1,
            String::from(
                "파일 맨 앞에 BOM(EF BB BF)이 있어요. 대부분 읽지만 일부 앱은 첫 줄(BEGIN:VCARD)을 알아보지 못해요",
            ),
        );
    }
    let mut eol = lay.lf;
    eol.add_n(lay.cr.first, lay.cr.n);
    if lay.cr.n > 0 && lay.lf.n > 0 {
        eol.first = lay.lf.first.min(lay.cr.first);
    }
    s.count(Check::BareLf, eol, |n| format!("줄바꿈이 CRLF가 아닌 줄이 {n}개예요. 대부분 읽지만 규격은 CRLF예요"));
    s.count(Check::LongLine, lay.long, |n| {
        format!("75바이트가 넘는 줄이 {n}개예요(접지 않음). 대부분 읽지만 규격은 75바이트에서 접어요")
    });
    s.count(Check::SplitUtf8, lay.split, |n| {
        format!("줄 접기가 글자를 바이트 중간에서 자른 곳이 {n}군데예요. 줄마다 따로 읽는 앱에서 한글이 깨져 보여요")
    });

    let mut contacts = Vec::new();
    let mut cur: Option<(u32, Vec<Prop>)> = None;
    let mut saw_begin = false;
    for l in &logicals {
        let p = match parse_line(&l.raw, l.line) {
            Ok(p) => p,
            Err(why) => {
                if cur.is_some() {
                    cx.s.push(Check::BadLine, l.line, 1, format!("형식이 틀린 줄이에요({why}). 읽지 않고 건너뛰어요"));
                } else {
                    cx.agg.note(Check::StrayLine, l.line);
                }
                continue;
            }
        };
        let edge = |name: &str| p.name == name && lossy(&p.value).trim().eq_ignore_ascii_case("VCARD");
        if edge("BEGIN") {
            saw_begin = true;
            if let Some((line, props)) = cur.take() {
                cx.s.push(
                    Check::Unbalanced,
                    line,
                    1,
                    String::from("END:VCARD 없이 다음 연락처(BEGIN:VCARD)가 시작돼요. 앱에 따라 이 연락처가 빠져요"),
                );
                contacts.push(card(line, props, &mut cx));
            }
            cur = Some((l.line, Vec::new()));
        } else if edge("END") {
            match cur.take() {
                Some((line, props)) => contacts.push(card(line, props, &mut cx)),
                None => cx.s.push(Check::Unbalanced, l.line, 1, String::from("BEGIN:VCARD 없이 END:VCARD가 있어요")),
            }
        } else if let Some((_, props)) = cur.as_mut() {
            if l.dangling {
                cx.agg.note(Check::BadQp, l.line);
            }
            props.push(p);
        } else {
            cx.agg.note(Check::StrayLine, l.line);
        }
    }
    if let Some((line, props)) = cur.take() {
        cx.s.push(
            Check::Unbalanced,
            line,
            1,
            String::from("END:VCARD 없이 파일이 끝나요. 앱에 따라 마지막 연락처가 빠져요"),
        );
        contacts.push(card(line, props, &mut cx));
    }
    if !saw_begin {
        let m = if lay.lines == 0 {
            "빈 파일이에요"
        } else {
            "BEGIN:VCARD가 없어요. 연락처(.vcf) 파일이 아니에요"
        };
        cx.s.push(Check::NoVcard, u32::from(lay.lines > 0), 1, String::from(m));
    }
    duplicates(&contacts, &mut cx.s);
    let Ctx { mut s, agg, .. } = cx;
    agg.flush(&mut s);
    Report { contacts, findings: s.finish(), layout: lay }
}

fn upper(s: &str) -> String {
    s.trim().to_ascii_uppercase()
}

/// TYPE values, PREF and vCard 2.1 bare parameters, upper case, sorted.
fn types_of(p: &Prop) -> Vec<String> {
    let mut t = Vec::new();
    for prm in &p.params {
        if prm.name == "TYPE" {
            for v in &prm.values {
                t.extend(v.split(',').map(upper).filter(|x| !x.is_empty()));
            }
        } else if prm.name == "PREF" {
            t.push(String::from("PREF"));
        } else if prm.values.is_empty()
            && !matches!(prm.name.as_str(), "QUOTED-PRINTABLE" | "BASE64" | "8BIT" | "7BIT" | "B")
        {
            t.push(prm.name.clone());
        }
    }
    t.sort();
    t.dedup();
    t
}

/// Whether a property uses something only vCard 2.1 has.
fn looks_21(p: &Prop) -> bool {
    p.params.iter().any(|prm| prm.values.is_empty() || prm.name == "CHARSET")
        || p.param("ENCODING").is_some_and(|e| e.eq_ignore_ascii_case("QUOTED-PRINTABLE"))
}

enum Val {
    Text(String),
    Binary(u64),
}

fn value_of(p: &Prop, v: Ver, cx: &mut Ctx) -> Val {
    let (mut qp, mut b64) = (false, false);
    for prm in &p.params {
        let vals: Vec<&str> = if prm.name == "ENCODING" {
            prm.values.iter().map(String::as_str).collect()
        } else if prm.values.is_empty() {
            Vec::from([prm.name.as_str()])
        } else {
            continue;
        };
        for x in vals {
            match upper(x).as_str() {
                "QUOTED-PRINTABLE" => qp = true,
                "BASE64" | "B" => b64 = true,
                _ => {}
            }
        }
    }
    if b64 {
        let n = p.value.iter().filter(|c| c.is_ascii_alphanumeric() || matches!(c, b'+' | b'/')).count() as u64;
        return Val::Binary(n * 3 / 4);
    }
    let charset = p.param("CHARSET").map(upper);
    if v != Ver::V21 && (qp || charset.is_some()) {
        cx.agg.note(Check::OldEncoding, p.line);
    }
    let (bytes, breaks) = if qp {
        let d = qp_decode(&p.value);
        if d.bad > 0 {
            cx.agg.note(Check::BadQp, p.line);
        }
        (d.bytes, d.breaks)
    } else {
        (p.value.clone(), Vec::new())
    };
    let ascii = bytes.is_ascii();
    let text = match charset.as_deref() {
        None | Some("UTF-8" | "UTF8" | "US-ASCII" | "ASCII") => match core::str::from_utf8(&bytes) {
            Ok(s) if charset.is_some() || cx.utf8 || !looks_cp949(&bytes) => {
                if breaks.iter().any(|b| !s.is_char_boundary(*b)) {
                    cx.agg.note(Check::QpSplitChar, p.line);
                }
                String::from(s)
            }
            _ => {
                cx.agg.note(Check::NotUtf8, p.line);
                (cx.decode)("", &bytes).unwrap_or_else(|| lossy(&bytes))
            }
        },
        Some(cs) => {
            if ascii {
                lossy(&bytes)
            } else {
                cx.agg.note(Check::LegacyCharset, p.line);
                if !cx.agg.charsets.iter().any(|c| c == cs) && cx.agg.charsets.len() < 4 {
                    cx.agg.charsets.push(cs.to_string());
                }
                (cx.decode)(cs, &bytes).unwrap_or_else(|| lossy(&bytes))
            }
        }
    };
    if v == Ver::V21 && charset.is_none() && !ascii {
        cx.agg.note(Check::NoCharset, p.line);
    }
    let text = if qp && text.contains('\r') { text.replace("\r\n", "\n").replace('\r', "\n") } else { text };
    Val::Text(text)
}

/// Adds a photo of `n` octets to the contact; over [`HUGE_PHOTO`] it is
/// reported.
fn photo_size(c: &mut Contact, n: u64, line: u32, cx: &mut Ctx) {
    c.photo_bytes = c.photo_bytes.saturating_add(n);
    if n > HUGE_PHOTO {
        cx.s.push(
            Check::HugePhoto,
            line,
            1,
            format!(
                "사진이 {}KB예요. 1MB가 넘는 사진은 휴대폰·앱에 따라 사진이 빠지거나 가져오기가 실패할 수 있어요",
                n / 1024
            ),
        );
    }
}

fn card(line: u32, props: Vec<Prop>, cx: &mut Ctx) -> Contact {
    let mut c = Contact { line, ..Contact::default() };
    let version = props.iter().find(|p| p.name == "VERSION").map(|p| lossy(&p.value).trim().to_string());
    let v = match version.as_deref() {
        Some("2.1") => Ver::V21,
        Some("3.0") => Ver::V30,
        Some("4.0") => Ver::V40,
        Some(other) => {
            let at = props.iter().find(|p| p.name == "VERSION").map_or(line, |p| p.line);
            cx.s.push(
                Check::BadVersion,
                at,
                1,
                format!("VERSION이 2.1·3.0·4.0이 아니에요(값: {}). 휴대폰이 연락처를 거부할 수 있어요", short(other)),
            );
            if other.starts_with('2') { Ver::V21 } else { Ver::V30 }
        }
        None => {
            cx.s.push(Check::MissingVersion, line, 1, String::from("VERSION이 없는 연락처예요. 일부 앱이 거부해요"));
            if props.iter().any(looks_21) { Ver::V21 } else { Ver::V30 }
        }
    };
    c.version = version;
    let mut labels: BTreeMap<String, String> = BTreeMap::new();
    for p in &props {
        if p.name == "VERSION" {
            continue;
        }
        if v != Ver::V21 && p.bare().next().is_some() {
            cx.agg.note(Check::BareParam, p.line);
        }
        let t = match value_of(p, v, cx) {
            Val::Binary(n) => {
                if p.name == "PHOTO" {
                    c.photos += 1;
                    photo_size(&mut c, n, p.line, cx);
                }
                continue;
            }
            Val::Text(t) => t,
        };
        if t.chars().any(|ch| (ch < ' ' && ch != '\t' && ch != '\n') || ch == '\u{7f}') {
            cx.agg.note(Check::ControlChar, p.line);
        }
        let value_is = |t: &str| p.param("VALUE").is_some_and(|x| x.trim().eq_ignore_ascii_case(t));
        let is_text = p.param("VALUE").is_none() || value_is("text") || value_is("phone-number");
        let un = |s: &str, cx: &mut Ctx| -> String {
            if !is_text {
                return s.to_string();
            }
            let (o, bad) = unescape_text(s);
            if bad > 0 && v != Ver::V21 {
                cx.agg.note(Check::BadEscape, p.line);
            }
            o
        };
        let single_text = matches!(p.name.as_str(), "FN" | "TITLE" | "NOTE" | "ROLE");
        if single_text && v != Ver::V21 && is_text && has_unescaped_separator(&t) {
            cx.agg.note(Check::UnescapedText, p.line);
        }
        match p.name.as_str() {
            "FN" => {
                let f = un(&t, cx);
                if c.full_name.is_none() {
                    c.full_name = Some(f);
                }
            }
            "N" => {
                let parts: Vec<String> = split_escaped(&t, ';').into_iter().map(|x| un(x, cx)).collect();
                if c.name.is_none() {
                    let g = |i: usize| parts.get(i).cloned().unwrap_or_default();
                    c.name = Some(Name { family: g(0), given: g(1), additional: g(2), prefix: g(3), suffix: g(4) });
                }
            }
            "NICKNAME" => {
                let n = un(&t, cx);
                if c.nickname.is_none() {
                    c.nickname = Some(n);
                }
            }
            "TEL" => {
                let value = un(&t, cx);
                let phone = match parse_phone(&value) {
                    Ok(ph) => Some(ph),
                    Err(why) => {
                        cx.s.push(
                            Check::BadPhone,
                            p.line,
                            1,
                            format!("전화번호로 읽을 수 없어요(값: {}): {why}", short(&value)),
                        );
                        None
                    }
                };
                c.tels.push(Tel {
                    value,
                    types: types_of(p),
                    group: p.group.clone(),
                    label: None,
                    phone,
                    line: p.line,
                });
            }
            "EMAIL" => {
                let value = un(&t, cx);
                if let Err(why) = email_ok(&value) {
                    cx.s.push(
                        Check::BadEmail,
                        p.line,
                        1,
                        format!("이메일 주소가 아니에요(값: {}): {why}", short(&value)),
                    );
                }
                c.emails.push(Email { value, types: types_of(p), group: p.group.clone(), label: None, line: p.line });
            }
            "ORG" => {
                let mut parts: Vec<String> = split_escaped(&t, ';').into_iter().map(|x| un(x, cx)).collect();
                while parts.last().is_some_and(String::is_empty) {
                    parts.pop();
                }
                if c.org.is_empty() {
                    c.org = parts;
                }
            }
            "TITLE" => {
                let x = un(&t, cx);
                if c.title.is_none() {
                    c.title = Some(x);
                }
            }
            "NOTE" => {
                let x = un(&t, cx);
                c.notes.push(x);
            }
            "BDAY" => {
                let x = un(&t, cx);
                // VALUE=text is for what is no date (`circa 1800`).
                if !value_is("text") && !bday_ok(&x) {
                    cx.s.push(
                        Check::BadBday,
                        p.line,
                        1,
                        format!(
                            "생일 날짜를 읽을 수 없어요(값: {}). 생일이 표시되지 않아요(1990-05-15 형식)",
                            short(&x)
                        ),
                    );
                }
                if c.bday.is_none() {
                    c.bday = Some(x);
                }
            }
            "CATEGORIES" => {
                for x in split_escaped(&t, ',') {
                    let x = un(x, cx);
                    if !x.is_empty() {
                        c.categories.push(x);
                    }
                }
            }
            "URL" => {
                let x = un(&t, cx);
                c.urls.push(x);
            }
            "UID" => {
                let x = un(&t, cx);
                if c.uid.is_none() {
                    c.uid = Some(x);
                }
            }
            "ADR" => {
                let parts: Vec<String> = split_escaped(&t, ';').into_iter().map(|x| un(x, cx)).collect();
                let g = |i: usize| parts.get(i).cloned().unwrap_or_default();
                c.adrs.push(Adr {
                    types: types_of(p),
                    group: p.group.clone(),
                    label: None,
                    po_box: g(0),
                    extended: g(1),
                    street: g(2),
                    locality: g(3),
                    region: g(4),
                    code: g(5),
                    country: g(6),
                    line: p.line,
                });
            }
            "PHOTO" => {
                c.photos += 1;
                // vCard 4.0 puts the picture in the value: data:image/jpeg;base64,...
                if let Some((head, data)) = t.split_once(',') {
                    let head = head.trim().to_ascii_lowercase();
                    if head.starts_with("data:") && head.ends_with(";base64") {
                        let n = data.bytes().filter(|b| !b.is_ascii_whitespace()).count() as u64 / 4 * 3;
                        photo_size(&mut c, n, p.line, cx);
                    }
                }
            }
            "X-ABLABEL" => {
                let x = un(&t, cx);
                // Apple's built-in labels are written _$!<Other>!$_.
                let x = match x.strip_prefix("_$!<").and_then(|r| r.strip_suffix(">!$_")) {
                    Some(inner) => inner.to_string(),
                    None => x,
                };
                if let Some(g) = &p.group {
                    labels.entry(g.to_ascii_lowercase()).or_insert(x);
                }
            }
            _ => {}
        }
    }
    let label = |g: &Option<String>| g.as_ref().and_then(|g| labels.get(&g.to_ascii_lowercase())).cloned();
    for t in &mut c.tels {
        t.label = label(&t.group);
    }
    for e in &mut c.emails {
        e.label = label(&e.group);
    }
    for a in &mut c.adrs {
        a.label = label(&a.group);
    }

    let has_fn = c.full_name.as_deref().is_some_and(|f| !f.trim().is_empty());
    let has_n = c.name.as_ref().is_some_and(|n| !n.is_empty());
    let has_org = c.org.iter().any(|o| !o.trim().is_empty());
    let empty = !has_fn
        && !has_n
        && !has_org
        && c.tels.is_empty()
        && c.emails.is_empty()
        && c.adrs.is_empty()
        && c.notes.is_empty()
        && c.urls.is_empty()
        && c.bday.is_none()
        && c.photos == 0
        && c.nickname.is_none()
        && c.title.is_none();
    let vs = match v {
        Ver::V21 => "2.1",
        Ver::V30 => "3.0",
        Ver::V40 => "4.0",
    };
    if empty {
        cx.s.push(
            Check::EmptyContact,
            line,
            1,
            String::from("내용이 하나도 없는 빈 연락처예요. 가져오면 빈 칸으로 생겨요"),
        );
    } else if !has_fn && !has_n && !has_org {
        let what = c.tels.first().map(|t| t.value.clone()).or_else(|| c.emails.first().map(|e| e.value.clone()));
        let tail = what.map(|w| format!("(전화·메일: {})", short(&w))).unwrap_or_default();
        cx.s.push(
            Check::NoName,
            line,
            1,
            format!("이름(FN·N)도 회사(ORG)도 없는 연락처예요{tail}. 휴대폰에서 '이름 없음'으로 보여요"),
        );
    } else {
        if v != Ver::V21 && !has_fn {
            cx.s.push(
                Check::MissingFn,
                line,
                1,
                format!("표시 이름(FN)이 없어요. vCard {vs}에서는 필수라 일부 앱이 거부하거나 이름을 비워 둬요"),
            );
        }
        if v != Ver::V40 && c.name.is_none() {
            cx.s.push(
                Check::MissingN,
                line,
                1,
                format!("이름 칸(N)이 없어요. vCard {vs}에서는 필수라 아이폰 등에서 이름이 비어 보일 수 있어요"),
            );
        }
    }
    c
}

/// `v` without spaces around it and `mailto:`.
pub(crate) fn bare_email(v: &str) -> &str {
    let v = v.trim();
    if v.len() >= 7 && v.as_bytes()[..7].eq_ignore_ascii_case(b"mailto:") { &v[7..] } else { v }
}

/// `Err` says in Korean why `v` is not an email address.
pub(crate) fn email_ok(v: &str) -> Result<(), &'static str> {
    let v = bare_email(v);
    if v.is_empty() {
        return Err("비어 있어요");
    }
    if v.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("빈칸이 있어요");
    }
    if v.contains([',', ';', ':', '<', '>', '"', '\\', '(', ')', '[', ']']) {
        return Err("주소에 쓸 수 없는 글자(, ; : < > \" \\ 또는 괄호)가 있어요");
    }
    let Some((local, domain)) = v.rsplit_once('@') else { return Err("'@'가 없어요") };
    if local.is_empty() || local.contains('@') {
        return Err("'@' 앞이 비었거나 '@'가 여러 개예요");
    }
    if domain.is_empty()
        || !domain.contains('.')
        || domain.starts_with('.')
        || domain.ends_with('.')
        || domain.contains("..")
    {
        return Err("'@' 뒤의 도메인이 틀렸어요");
    }
    Ok(())
}

fn duplicates(contacts: &[Contact], s: &mut Sink) {
    let mut by: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
    for (i, c) in contacts.iter().enumerate() {
        for t in &c.tels {
            if let Some(ph) = t.phone.as_ref().filter(|p| p.class == PhoneClass::Mobile) {
                let v = by.entry((ph.digits.as_str(), ph.ext.as_str())).or_default();
                if v.last() != Some(&i) {
                    v.push(i);
                }
            }
        }
    }
    let mut groups: Vec<(u32, &Vec<usize>, String)> = Vec::new();
    // Two numbers shared by the same contacts are one finding.
    let mut seen: BTreeSet<&Vec<usize>> = BTreeSet::new();
    for ((digits, ext), idx) in &by {
        if idx.len() < 2 || !seen.insert(idx) {
            continue;
        }
        let shown = Phone { class: PhoneClass::Mobile, digits: digits.to_string(), ext: ext.to_string() }.domestic();
        groups.push((contacts[idx[1]].line, idx, shown));
    }
    groups.sort_by_key(|g| g.0);
    for (line, idx, shown) in groups {
        let mut names: Vec<String> = idx.iter().take(3).map(|i| short(&contacts[*i].display_name())).collect();
        if idx.len() > 3 {
            names.push(format!("외 {}명", idx.len() - 3));
        }
        let n = idx.len() as u32;
        s.push(
            Check::DuplicateContact,
            line,
            n,
            format!(
                "휴대폰 번호가 같은 연락처가 {n}개예요({shown}: {}). 가져오면 같은 사람이 여러 번 생길 수 있어요",
                names.join(", ")
            ),
        );
    }
}
