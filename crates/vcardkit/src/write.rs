//! Writing contacts as vCard 3.0 (the default), 2.1 or 4.0.
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::date::Birthday;
use crate::line::fold;
use crate::name::split_korean_name;
use crate::phone::{Phone, PhoneStyle, parse_phone};
use crate::qp::qp_line;
use crate::read::{bare_email, email_ok};
use crate::text::{escape_list_item, escape_text};

/// The vCard version to write.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Version {
    /// vCard 2.1: old phones and Outlook. Korean text is written
    /// `CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE`, as Android exports it.
    V21,
    /// vCard 3.0 (RFC 2426): what iPhone, Android, Google and Naver all
    /// import. The default.
    #[default]
    V30,
    /// vCard 4.0 (RFC 6350).
    V40,
}

impl Version {
    pub fn as_str(self) -> &'static str {
        match self {
            Version::V21 => "2.1",
            Version::V30 => "3.0",
            Version::V40 => "4.0",
        }
    }

    /// `2.1`, `3.0` or `4.0` (also `2`, `3`, `4`).
    pub fn from_name(s: &str) -> Option<Version> {
        match s.trim() {
            "2.1" | "2" => Some(Version::V21),
            "3.0" | "3" => Some(Version::V30),
            "4.0" | "4" => Some(Version::V40),
            _ => None,
        }
    }
}

/// What a phone number is, for its TYPE.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PhoneKind {
    /// 휴대폰 (`TYPE=CELL`).
    #[default]
    Cell,
    /// 집 (`TYPE=HOME`).
    Home,
    /// 직장 (`TYPE=WORK`).
    Work,
    /// 팩스 (`TYPE=WORK,FAX`).
    Fax,
    /// No TYPE.
    Other,
}

/// Whose address it is, for its TYPE.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AddressKind {
    /// 집 (`TYPE=HOME`).
    #[default]
    Home,
    /// 직장·학교 (`TYPE=WORK`).
    Work,
}

/// One contact to write. Empty strings are left out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewContact {
    /// The name as people write it (`홍길동`): FN, and N split from it by
    /// [`split_korean_name`] unless `family` or `given` is set.
    pub name: String,
    pub family: Option<String>,
    pub given: Option<String>,
    /// Numbers as people type them; each is checked and written in one form
    /// ([`PhoneStyle`]).
    pub phones: Vec<(PhoneKind, String)>,
    pub emails: Vec<String>,
    /// Organization (회사·학교) and unit (부서): `ORG:org;department`.
    pub org: String,
    pub department: String,
    /// 직책.
    pub title: String,
    /// Addresses as written, each put in the street part of its ADR.
    pub addresses: Vec<(AddressKind, String)>,
    pub note: String,
    pub birthday: Option<Birthday>,
    /// Groups (CATEGORIES): 가족, 학부모, 1반, ...
    pub groups: Vec<String>,
    pub urls: Vec<String>,
    /// `None`: [`stable_uid`] of the contact when [`NewCards::uids`] is set.
    pub uid: Option<String>,
}

impl NewContact {
    pub fn new(name: &str) -> NewContact {
        NewContact { name: name.to_string(), ..NewContact::default() }
    }
}

/// Contacts to write as one `.vcf` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewCards {
    pub version: Version,
    pub phone_style: PhoneStyle,
    /// Give each contact without a UID one made from its name, first number
    /// and first email ([`stable_uid`]): the same contact gets the same UID
    /// every time the file is made. On by default.
    pub uids: bool,
    pub contacts: Vec<NewContact>,
}

impl NewCards {
    pub fn new(version: Version) -> NewCards {
        NewCards { version, phone_style: PhoneStyle::Domestic, uids: true, contacts: Vec::new() }
    }
}

/// Why a contact could not be written: its index and the reason in Korean.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WriteError {
    pub contact: usize,
    pub message: String,
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv(seed: u64, parts: &[&str]) -> u64 {
    let mut h = seed;
    for p in parts {
        for b in p.bytes().chain(core::iter::once(0xff)) {
            h ^= u64::from(b);
            h = h.wrapping_mul(FNV_PRIME);
        }
    }
    h
}

/// A UID made from `parts` (RFC 9562 version 8 UUID form, FNV-1a): the same
/// parts give the same UID.
///
/// ```
/// let a = vcardkit::stable_uid(&["홍길동", "01012345678", "", "0"]);
/// assert_eq!(a, vcardkit::stable_uid(&["홍길동", "01012345678", "", "0"]));
/// assert_ne!(a, vcardkit::stable_uid(&["홍길동", "01012345678", "", "1"]));
/// assert_eq!(a.len(), 36);
/// ```
pub fn stable_uid(parts: &[&str]) -> String {
    let hi = fnv(FNV_OFFSET, parts);
    let lo = fnv(FNV_OFFSET ^ 0x9e37_79b9_7f4a_7c15, parts);
    let mut b = [0u8; 16];
    b[..8].copy_from_slice(&hi.to_be_bytes());
    b[8..].copy_from_slice(&lo.to_be_bytes());
    b[6] = (b[6] & 0x0f) | 0x80; // version 8
    b[8] = (b[8] & 0x3f) | 0x80; // variant 10
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Control characters other than line breaks and tabs removed.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\r' || *c == '\t').collect()
}

/// One line: control characters removed, line breaks and tabs made spaces,
/// trimmed.
fn one_line(s: &str) -> String {
    let c: String = clean(s).chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    c.trim().to_string()
}

/// Multi-line text: control characters removed, line breaks made LF, trimmed.
fn multi_line(s: &str) -> String {
    clean(s).replace("\r\n", "\n").replace('\r', "\n").trim().to_string()
}

fn hangul(s: &str) -> bool {
    s.chars().any(|c| ('\u{ac00}'..='\u{d7a3}').contains(&c))
}

/// Writes `cards` as one vCard file: CRLF lines, folded at 75 octets without
/// splitting a character (3.0 and 4.0) or QUOTED-PRINTABLE with soft line
/// breaks between characters (2.1), phone numbers in one form, a UID for
/// every contact (unless [`NewCards::uids`] is off). The same input always
/// gives the same bytes. `Err` lists every contact that cannot be written
/// (no name, a value that is not a phone number, a bad email address).
///
/// ```
/// use vcardkit::{NewCards, NewContact, PhoneKind, Version};
/// let mut cards = NewCards::new(Version::V30);
/// let mut c = NewContact::new("남궁민수");
/// c.phones.push((PhoneKind::Cell, String::from("01012345678")));
/// c.org = String::from("가람초등학교");
/// c.groups.push(String::from("학부모"));
/// cards.contacts.push(c);
/// let vcf = vcardkit::write(&cards).unwrap();
/// assert!(vcf.contains("N:남궁;민수;;;\r\nFN:남궁민수\r\n"));
/// assert!(vcf.contains("TEL;TYPE=CELL:010-1234-5678\r\n"));
/// assert!(vcardkit::read(vcf.as_bytes()).findings.is_empty());
///
/// cards.version = Version::V21;
/// let old = vcardkit::write(&cards).unwrap();
/// assert!(old.contains("N;CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE:=EB=82=A8=EA=B6=81;=EB=AF=BC=\r\n=EC=88=98;;;\r\n"));
/// let r = vcardkit::read(old.as_bytes());
/// assert!(r.findings.is_empty());
/// assert_eq!(r.contacts[0].name.as_ref().unwrap().given, "민수");
/// ```
pub fn write(cards: &NewCards) -> Result<String, Vec<WriteError>> {
    let mut errors = Vec::new();
    let mut out = String::with_capacity(cards.contacts.len() * 300);
    let mut seen: BTreeMap<String, u32> = BTreeMap::new();
    for (i, c) in cards.contacts.iter().enumerate() {
        match card(c, cards, &mut seen) {
            Ok(s) => out.push_str(&s),
            Err(msgs) => errors.extend(msgs.into_iter().map(|message| WriteError { contact: i, message })),
        }
    }
    if errors.is_empty() { Ok(out) } else { Err(errors) }
}

struct Out {
    s: String,
    v: Version,
}

impl Out {
    /// `head:value`, `value` already escaped.
    fn prop(&mut self, head: &str, value: &str) {
        if self.v == Version::V21 {
            let qp = !value.is_ascii() || value.chars().any(char::is_control) || head.len() + 1 + value.len() > 75;
            if qp {
                let h = if value.is_ascii() {
                    format!("{head};ENCODING=QUOTED-PRINTABLE")
                } else {
                    format!("{head};CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE")
                };
                qp_line(&mut self.s, &h, value);
            } else {
                self.s.push_str(head);
                self.s.push(':');
                self.s.push_str(value);
                self.s.push_str("\r\n");
            }
        } else {
            fold(&mut self.s, &format!("{head}:{value}"));
        }
    }

    /// `NAME;TYPE=...` for this version (`TEL;CELL` in 2.1, lower case in 4.0).
    fn typed(&self, name: &str, types: &[&str]) -> String {
        if types.is_empty() {
            return name.to_string();
        }
        match self.v {
            Version::V21 => format!("{name};{}", types.join(";")),
            Version::V30 => format!("{name};TYPE={}", types.join(",")),
            Version::V40 => format!("{name};TYPE={}", types.join(",").to_ascii_lowercase()),
        }
    }

    fn esc(&self, s: &str) -> String {
        escape_text(s, self.v == Version::V21)
    }
}

/// A contact's name, numbers and addresses, read and checked.
struct Checked {
    family: String,
    given: String,
    full: String,
    org: String,
    dept: String,
    phones: Vec<(PhoneKind, Phone)>,
    emails: Vec<String>,
    urls: Vec<String>,
}

/// What [`write`] refuses in a contact, in Korean, in the order of the
/// fields: no name and no organization, a number [`parse_phone`] cannot
/// read, an email address that is not one, a link with a space or a
/// backslash. Empty when the contact can be written.
///
/// ```
/// use vcardkit::{NewContact, PhoneKind, problems};
/// let mut c = NewContact::new("홍길동");
/// c.phones.push((PhoneKind::Cell, String::from("010-1234-567")));
/// c.emails.push(String::from("hong@example"));
/// assert_eq!(
///     problems(&c),
///     [
///         "전화번호로 읽을 수 없어요(값: 010-1234-567): 010 휴대폰 번호는 11자리여야 해요",
///         "이메일 주소가 아니에요(값: hong@example): '@' 뒤의 도메인이 틀렸어요",
///     ]
/// );
/// assert!(problems(&NewContact::new("홍길동")).is_empty());
/// ```
pub fn problems(c: &NewContact) -> Vec<String> {
    checked(c).err().unwrap_or_default()
}

fn checked(c: &NewContact) -> Result<Checked, Vec<String>> {
    let mut errs = Vec::new();
    let name = one_line(&c.name);
    let family = c.family.as_deref().map(one_line);
    let given = c.given.as_deref().map(one_line);
    let org = one_line(&c.org);
    let dept = one_line(&c.department);
    let (family, given) = match (family, given) {
        (None, None) => match split_korean_name(&name) {
            Some(p) => (p.family, p.given),
            None => (String::new(), name.clone()),
        },
        (f, g) => (f.unwrap_or_default(), g.unwrap_or_default()),
    };
    let full = if !name.is_empty() {
        name.clone()
    } else if !family.is_empty() || !given.is_empty() {
        if hangul(&family) || hangul(&given) || family.is_empty() || given.is_empty() {
            format!("{family}{given}")
        } else {
            format!("{given} {family}")
        }
    } else if !org.is_empty() {
        org.clone()
    } else {
        errs.push(String::from("이름이 없어요(이름이나 회사를 적어 주세요)"));
        String::new()
    };
    let mut phones = Vec::new();
    for (kind, raw) in &c.phones {
        let raw = one_line(raw);
        if raw.is_empty() {
            continue;
        }
        match parse_phone(&raw) {
            Ok(p) => phones.push((*kind, p)),
            Err(why) => errs.push(format!("전화번호로 읽을 수 없어요(값: {raw}): {why}")),
        }
    }
    let mut emails = Vec::new();
    for e in &c.emails {
        let e = one_line(e);
        if e.is_empty() {
            continue;
        }
        match email_ok(&e) {
            Ok(()) => emails.push(bare_email(&e).to_string()),
            Err(why) => errs.push(format!("이메일 주소가 아니에요(값: {e}): {why}")),
        }
    }
    let urls: Vec<String> = c.urls.iter().map(|u| one_line(u)).filter(|u| !u.is_empty()).collect();
    for u in &urls {
        if u.contains(char::is_whitespace) || u.contains('\\') {
            errs.push(format!("링크(URL)에 빈칸이나 역슬래시가 있어요(값: {u})"));
        }
    }
    if !errs.is_empty() {
        return Err(errs);
    }
    Ok(Checked { family, given, full, org, dept, phones, emails, urls })
}

fn card(c: &NewContact, cards: &NewCards, seen: &mut BTreeMap<String, u32>) -> Result<String, Vec<String>> {
    let v = cards.version;
    let Checked { family, given, full, org, dept, phones, emails, urls } = checked(c)?;
    let mut groups: Vec<String> = Vec::new();
    for g in &c.groups {
        let g = one_line(g);
        if !g.is_empty() && !groups.contains(&g) {
            groups.push(g);
        }
    }
    let title = one_line(&c.title);
    let note = multi_line(&c.note);

    let mut o = Out { s: String::with_capacity(400), v };
    o.s.push_str("BEGIN:VCARD\r\n");
    o.s.push_str(&format!("VERSION:{}\r\n", v.as_str()));
    if v != Version::V21 {
        o.prop("PRODID", &format!("-//proofworks//vcardkit {}//KO", env!("CARGO_PKG_VERSION")));
    }
    let n = format!("{};{};;;", o.esc(&family), o.esc(&given));
    o.prop("N", &n);
    let f = o.esc(&full);
    o.prop("FN", &f);
    if !org.is_empty() || !dept.is_empty() {
        let value = if dept.is_empty() { o.esc(&org) } else { format!("{};{}", o.esc(&org), o.esc(&dept)) };
        o.prop("ORG", &value);
    }
    if !title.is_empty() {
        let t = o.esc(&title);
        o.prop("TITLE", &t);
    }
    for (kind, p) in &phones {
        let types: &[&str] = match kind {
            PhoneKind::Cell => &["CELL"],
            PhoneKind::Home => &["HOME"],
            PhoneKind::Work => &["WORK"],
            PhoneKind::Fax => &["WORK", "FAX"],
            PhoneKind::Other => &[],
        };
        let head = o.typed("TEL", types);
        // The comma before an extension is escaped like any other.
        let value = o.esc(&p.format(cards.phone_style));
        o.prop(&head, &value);
    }
    for e in &emails {
        let head = if v == Version::V40 { String::from("EMAIL") } else { o.typed("EMAIL", &["INTERNET"]) };
        o.prop(&head, e);
    }
    for (kind, a) in &c.addresses {
        let a = multi_line(a);
        if a.is_empty() {
            continue;
        }
        let types: &[&str] = match kind {
            AddressKind::Home => &["HOME"],
            AddressKind::Work => &["WORK"],
        };
        let head = o.typed("ADR", types);
        let value = format!(";;{};;;;", o.esc(&a));
        o.prop(&head, &value);
    }
    if !note.is_empty() {
        let value = o.esc(&note);
        o.prop("NOTE", &value);
    }
    if let Some(b) = &c.birthday {
        let value = if v == Version::V40 { b.basic() } else { b.extended() };
        o.prop("BDAY", &value);
    }
    if !groups.is_empty() {
        let items: Vec<String> = groups.iter().map(|g| escape_list_item(g, v == Version::V21)).collect();
        o.prop("CATEGORIES", &items.join(","));
    }
    for u in &urls {
        o.prop("URL", u);
    }
    let uid = match &c.uid {
        Some(u) => Some(one_line(u)),
        None if cards.uids => {
            let first = phones.first().map(|(_, p)| p.digits.clone()).unwrap_or_default();
            let mail = emails.first().cloned().unwrap_or_default();
            let key = format!("{full}\u{1f}{first}\u{1f}{mail}");
            let k = seen.entry(key).or_insert(0);
            let n = *k;
            *k += 1;
            let id = stable_uid(&[&full, &first, &mail, &n.to_string()]);
            Some(if v == Version::V40 { format!("urn:uuid:{id}") } else { id })
        }
        None => None,
    };
    if let Some(u) = uid.filter(|u| !u.is_empty()) {
        let value = o.esc(&u);
        o.prop("UID", &value);
    }
    o.s.push_str("END:VCARD\r\n");
    Ok(o.s)
}
