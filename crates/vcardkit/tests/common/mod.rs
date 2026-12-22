//! Shared by the vcardkit tests: a seeded generator of contacts and the
//! contact lines research/vcardkit/oracle.py prints.
#![allow(dead_code)]

use vcardkit::{AddressKind, Birthday, Contact, NewCards, NewContact, PhoneKind, PhoneStyle, Report, Version};

/// SplitMix64.
pub struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }

    pub fn chance(&mut self, per_mille: u64) -> bool {
        self.below(1000) < per_mille
    }

    pub fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

/// Text that breaks careless writers: Hangul (3 octets), NFD jamo, emoji
/// (4 octets), every TEXT escape, line breaks, quotes, a colon, `|`.
pub const PIECES: &[&str] = &[
    "가",
    "한",
    "글",
    "똠",
    "뷁",
    "학부모",
    "가람초등학교",
    "1학년 2반",
    "\u{1112}\u{1161}\u{11ab}",
    "😀",
    "🎄",
    "é",
    "a",
    "Z",
    "0",
    " ",
    ",",
    ";",
    "\\",
    ":",
    "\"",
    "\n",
    "\r\n",
    "(",
    ")",
    "~",
    "·",
    "–",
    "|",
    "=",
    "👨\u{200d}👩\u{200d}👧",
];

pub fn text(rng: &mut Rng, max: u64) -> String {
    let n = 1 + rng.below(max);
    let s: String = (0..n).map(|_| *rng.pick(PIECES)).collect();
    let t = s.trim().to_string();
    if t.is_empty() { String::from("글") } else { t }
}

pub const FAMILY: &[&str] = &["김", "이", "박", "최", "남궁", "황보", "제갈", "Smith", "선우"];
pub const GIVEN: &[&str] = &["민수", "서연", "지우", "하늘", "John", "길동", "예린"];

/// Numbers as people type them; every one is a number.
pub const PHONES: &[&str] = &[
    "010-1234-5678",
    "01098765432",
    "+82 10-2222-3333",
    "+82 (0)10 4444 5555",
    "02)123-4567",
    "02-1234-5678",
    "031-987-6543",
    "064 123 4567",
    "1588-1234",
    "+1 202-555-0123",
    "070.1234.5678",
    "0505-123-4567",
    "011-234-5678",
    "02-123-4567 내선 12",
    "119",
    "０１０－１２３４－５６７８",
];

pub fn phone(rng: &mut Rng) -> String {
    if rng.chance(500) {
        return rng.pick(PHONES).to_string();
    }
    let d: String = (0..8).map(|_| char::from(b'0' + rng.below(10) as u8)).collect();
    let sep = *rng.pick(&["-", " ", ".", ""]);
    format!("010{sep}{}{sep}{}", &d[..4], &d[4..])
}

/// A random contact; `i` keeps UIDs and addresses apart.
pub fn contact(rng: &mut Rng, i: usize) -> NewContact {
    let mut c = NewContact::default();
    match rng.below(4) {
        0 => {
            c.name = format!("{}{}", rng.pick(FAMILY), rng.pick(GIVEN));
        }
        1 => {
            c.name = text(rng, 10);
        }
        2 => {
            c.family = Some(text(rng, 3));
            c.given = Some(text(rng, 4));
            if rng.chance(500) {
                c.name = text(rng, 6);
            }
        }
        _ => {
            c.org = text(rng, 8);
        }
    }
    for _ in 0..rng.below(4) {
        let kind = *rng.pick(&[PhoneKind::Cell, PhoneKind::Home, PhoneKind::Work, PhoneKind::Fax, PhoneKind::Other]);
        c.phones.push((kind, phone(rng)));
    }
    for k in 0..rng.below(3) {
        c.emails.push(
            rng.pick(&["u{}.{}@example.com", "홍길동{}.{}@회사.한국", "a.b+{}x{}@mail.example.co.kr"])
                .replacen("{}", &i.to_string(), 1)
                .replacen("{}", &k.to_string(), 1),
        );
    }
    if rng.chance(500) {
        c.org = text(rng, 8);
    }
    if rng.chance(300) {
        c.department = text(rng, 5);
    }
    if rng.chance(400) {
        c.title = text(rng, 6);
    }
    // Second addresses and links come with every third `i`, not from `rng`:
    // the seeds of the committed corpus keep giving the same contacts.
    if rng.chance(400) {
        c.addresses.push((AddressKind::Home, text(rng, 20)));
        if i % 3 == 0 {
            c.addresses.push((AddressKind::Work, format!("가람시 나래로 {i}; 3층")));
        }
    }
    if rng.chance(600) {
        c.note = text(rng, 120);
    }
    if rng.chance(400) {
        let year = if rng.chance(800) { Some(1940 + rng.below(80) as u16) } else { None };
        let month = 1 + rng.below(12) as u8;
        let day = 1 + rng.below(u64::from(vcardkit::month_days(year, month))) as u8;
        c.birthday = Birthday::new(year, month, day);
    }
    if rng.chance(400) {
        c.groups = (0..1 + rng.below(3)).map(|_| text(rng, 4)).collect();
    }
    if rng.chance(300) {
        c.urls.push(format!("https://example.com/경로/{i}?q=1,2&x=a;b"));
        if i % 3 == 0 {
            c.urls.push(format!("https://example.org/{i}"));
        }
    }
    if rng.chance(150) {
        c.uid = Some(format!("vk-{i};{}", text(rng, 3).replace(['\n', '\r'], " ")));
    }
    c
}

/// A random file of contacts: version, phone style and UIDs drawn too.
pub fn cards(rng: &mut Rng, i: usize) -> NewCards {
    let version = *rng.pick(&[Version::V21, Version::V30, Version::V30, Version::V40]);
    let mut cards = NewCards::new(version);
    cards.phone_style = if rng.chance(200) { PhoneStyle::International } else { PhoneStyle::Domestic };
    cards.uids = rng.chance(800);
    for j in 0..1 + rng.below(4) {
        cards.contacts.push(contact(rng, i * 10 + j as usize));
    }
    cards
}

/// The escaping of oracle.py: backslash, tab, CR, LF, `|` and `:`.
pub fn e(s: &str) -> String {
    s.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\\', "\\\\")
        .replace('\t', "\\t")
        .replace('\n', "\\n")
        .replace('|', "\\p")
        .replace(':', "\\c")
}

/// One line per contact, the format of `oracle.py read`.
pub fn contact_line(file: &str, c: &Contact) -> String {
    let n = c.name.clone().unwrap_or_default();
    let tels: Vec<String> = c
        .tels
        .iter()
        .map(|t| format!("{}:{}:{}", t.types.join(","), e(t.label.as_deref().unwrap_or("")), e(&t.value)))
        .collect();
    let mails: Vec<String> = c
        .emails
        .iter()
        .map(|m| format!("{}:{}:{}", m.types.join(","), e(m.label.as_deref().unwrap_or("")), e(&m.value)))
        .collect();
    let adrs: Vec<String> = c
        .adrs
        .iter()
        .map(|a| {
            let parts = [&a.po_box, &a.extended, &a.street, &a.locality, &a.region, &a.code, &a.country];
            let p: Vec<String> = parts.iter().map(|x| e(x)).collect();
            format!("{}:{}:{}", a.types.join(","), e(a.label.as_deref().unwrap_or("")), p.join(":"))
        })
        .collect();
    let list = |v: &[String]| v.iter().map(|x| e(x)).collect::<Vec<_>>().join("|");
    let opt = |s: &Option<String>| e(s.as_deref().unwrap_or(""));
    [
        file.to_string(),
        opt(&c.version),
        opt(&c.full_name),
        e(&n.family),
        e(&n.given),
        e(&n.additional),
        e(&n.prefix),
        e(&n.suffix),
        tels.join("|"),
        mails.join("|"),
        list(&c.org),
        opt(&c.title),
        list(&c.notes),
        opt(&c.bday),
        list(&c.categories),
        list(&c.urls),
        opt(&c.uid),
        adrs.join("|"),
        c.photos.to_string(),
    ]
    .join("\t")
}

pub fn report_lines(file: &str, r: &Report) -> Vec<String> {
    r.contacts.iter().map(|c| contact_line(file, c)).collect()
}

/// The crate's test data directory.
pub fn data(rel: &str) -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(rel)
}

/// Files with extension `ext` in `dir`, sorted by name.
pub fn files_in(dir: &std::path::Path, ext: &str) -> Vec<std::path::PathBuf> {
    let mut v: Vec<_> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == ext)).collect()
        })
        .unwrap_or_default();
    v.sort();
    v
}

/// Brackets outside strings balance and strings close (a cheap JSON check).
pub fn balanced(j: &str) -> bool {
    let mut depth: Vec<char> = Vec::new();
    let mut in_str = false;
    let mut esc = false;
    for c in j.chars() {
        if in_str {
            match (esc, c) {
                (true, _) => esc = false,
                (false, '\\') => esc = true,
                (false, '"') => in_str = false,
                (false, c) if (c as u32) < 0x20 => return false,
                _ => {}
            }
            continue;
        }
        let open = match c {
            '"' => {
                in_str = true;
                continue;
            }
            '{' | '[' => {
                depth.push(c);
                continue;
            }
            '}' => '{',
            ']' => '[',
            _ => continue,
        };
        if depth.pop() != Some(open) {
            return false;
        }
    }
    !in_str && depth.is_empty()
}
