//! Korean personal-data finder and masker.
//!
//! `kpii` finds Korean personal data in text with hand-written scanners and
//! validators (no regex engine), and masks it three ways: display-limit
//! (`홍*동`, `010-****-5678`, `900101-1******`), full (`[주민번호]`) and
//! reversible pseudonyms (`[이름_1]`, the same value always gets the same
//! token). [`restore`] turns pseudonyms back into the original values and
//! accepts the variants a chat assistant tends to produce (`[이름 1]`,
//! `［이름_1］`, `[NAME_1]`).
//!
//! ```
//! use kpii::{scan, mask, restore, Options, Style};
//! let text = "고객 홍길동님 연락처 010-1234-5678, 주민번호 900101-1234568";
//! let found = scan(text, &Options::default());
//! let partial = mask(text, &found, Style::Partial);
//! assert_eq!(partial.text, "고객 홍*동님 연락처 010-****-5678, 주민번호 900101-1******");
//! let tokens = mask(text, &found, Style::Token);
//! assert_eq!(tokens.text, "고객 [이름_1]님 연락처 [전화번호_1], 주민번호 [주민번호_1]");
//! assert_eq!(restore(&tokens.text, &tokens.table).text, text);
//! ```
//!
//! Every finding carries its kind, a confidence and the rule that fired
//! ([`Reason`]), so a user interface can explain itself in plain words.
//! Numbers that only look like personal data (Korean EAN-13 barcodes starting
//! with `880`, ISBNs, tracking and order numbers, dates, amounts) are rejected
//! by validation and by context words such as `주문번호` or `운송장`.
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod addr;
mod chars;
mod check;
mod context;
mod csv;
mod fold;
mod mask;
mod name;
mod scan;

pub use check::{bizno_ok, ean13_ok, luhn_ok, rrn_check_ok, valid_date};
pub use csv::{cells, header_kind, scan_cell, scan_csv, CsvCell, CsvLayout};
pub use mask::{mask, mask_one, mask_with, restore, Entry, Masked, Restored, Style, Table};

use alloc::vec::Vec;

/// What a finding is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(u8)]
pub enum Kind {
    /// 주민등록번호 (resident registration number).
    Rrn = 0,
    /// 외국인등록번호 (foreigner registration number).
    Frn = 1,
    /// 전화번호: mobile, landline, VoIP and safe numbers, `+82` forms.
    Phone = 2,
    /// 이메일.
    Email = 3,
    /// 카드번호 (Luhn + issuer range).
    Card = 4,
    /// 계좌번호 (bank formats, needs a context word).
    Account = 5,
    /// 사업자등록번호 (check digit). Off by default.
    BizNo = 6,
    /// 여권번호.
    Passport = 7,
    /// 운전면허번호.
    License = 8,
    /// 차량번호.
    Plate = 9,
    /// IPv4 / IPv6 address.
    Ip = 10,
    /// 도로명·지번 주소.
    Address = 11,
    /// 이름 (labels, honorifics, titles, table headers).
    Name = 12,
}

impl Kind {
    /// Every kind, in token order.
    pub const ALL: [Kind; 13] = [
        Kind::Rrn,
        Kind::Frn,
        Kind::Phone,
        Kind::Email,
        Kind::Card,
        Kind::Account,
        Kind::BizNo,
        Kind::Passport,
        Kind::License,
        Kind::Plate,
        Kind::Ip,
        Kind::Address,
        Kind::Name,
    ];

    /// Stable ASCII id (`rrn`, `phone`, ...), used by the CLI and the WASM API.
    pub fn id(self) -> &'static str {
        match self {
            Kind::Rrn => "rrn",
            Kind::Frn => "frn",
            Kind::Phone => "phone",
            Kind::Email => "email",
            Kind::Card => "card",
            Kind::Account => "account",
            Kind::BizNo => "bizno",
            Kind::Passport => "passport",
            Kind::License => "license",
            Kind::Plate => "plate",
            Kind::Ip => "ip",
            Kind::Address => "address",
            Kind::Name => "name",
        }
    }

    /// Kind for an id from [`Kind::id`].
    pub fn from_id(id: &str) -> Option<Kind> {
        Kind::ALL.iter().copied().find(|k| k.id() == id)
    }

    /// Korean name for a user interface.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Rrn => "주민등록번호",
            Kind::Frn => "외국인등록번호",
            Kind::Phone => "전화번호",
            Kind::Email => "이메일",
            Kind::Card => "카드번호",
            Kind::Account => "계좌번호",
            Kind::BizNo => "사업자등록번호",
            Kind::Passport => "여권번호",
            Kind::License => "운전면허번호",
            Kind::Plate => "차량번호",
            Kind::Ip => "IP 주소",
            Kind::Address => "주소",
            Kind::Name => "이름",
        }
    }

    /// The word inside tokens: `[주민번호]`, `[이름_1]`.
    pub fn token_label(self) -> &'static str {
        match self {
            Kind::Rrn => "주민번호",
            Kind::Frn => "외국인번호",
            Kind::Phone => "전화번호",
            Kind::Email => "이메일",
            Kind::Card => "카드번호",
            Kind::Account => "계좌번호",
            Kind::BizNo => "사업자번호",
            Kind::Passport => "여권번호",
            Kind::License => "면허번호",
            Kind::Plate => "차량번호",
            Kind::Ip => "IP",
            Kind::Address => "주소",
            Kind::Name => "이름",
        }
    }

    fn bit(self) -> u32 {
        1 << (self as u8)
    }
}

/// How sure the scanner is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Confidence {
    /// The shape fits but nothing else supports it (shown as a suggestion).
    Low = 1,
    /// The shape and its validation fit.
    Medium = 2,
    /// Validation and context agree (check digit, context word, label).
    High = 3,
}

impl Confidence {
    /// `low`, `medium`, `high`.
    pub fn id(self) -> &'static str {
        match self {
            Confidence::Low => "low",
            Confidence::Medium => "medium",
            Confidence::High => "high",
        }
    }
    /// Parse [`Confidence::id`].
    pub fn from_id(s: &str) -> Option<Confidence> {
        match s {
            "low" => Some(Confidence::Low),
            "medium" => Some(Confidence::Medium),
            "high" => Some(Confidence::High),
            _ => None,
        }
    }
}

/// The rule that produced a finding.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Reason {
    /// Date, sex digit and check digit all valid.
    RrnChecksum,
    /// Date and sex digit valid, check digit does not match (numbers issued
    /// since October 2020 have no check digit).
    RrnNoChecksum,
    /// A spreadsheet dropped the leading zero; the table header says what it is.
    ExcelZero,
    /// Korean mobile number (010, 011, 016-019).
    Mobile,
    /// Landline with an area code, 070 or a 050x safe number.
    Landline,
    /// `+82` international form.
    Intl,
    /// E-mail address.
    Email,
    /// Card issuer range and Luhn check digit.
    CardLuhn,
    /// A known bank account layout next to an account word or bank name.
    AccountBank,
    /// Digits next to an account word or bank name.
    AccountContext,
    /// Business registration number check digit.
    BizChecksum,
    /// Passport number shape (old `M12345678` or new `M123A4567`).
    Passport,
    /// Driver licence: region code and layout.
    License,
    /// Vehicle plate: digits, the use letter, four digits.
    Plate,
    /// IPv4 dotted quad.
    Ipv4,
    /// IPv6 address.
    Ipv6,
    /// Road-name address (도로명 + building number).
    AddressRoad,
    /// Lot-number address (동·리 + 번지).
    AddressJibun,
    /// Name after a label such as `성명:`.
    NameLabel,
    /// Name before `님` or `씨`.
    NameHonorific,
    /// Name before a title such as `과장` or `고객님`.
    NameTitle,
    /// The table column header says what the cell is.
    Header,
    /// Only the shape fits.
    FormatOnly,
}

impl Reason {
    /// Stable ASCII code.
    pub fn code(self) -> &'static str {
        match self {
            Reason::RrnChecksum => "rrn-checksum",
            Reason::RrnNoChecksum => "rrn-no-checksum",
            Reason::ExcelZero => "excel-zero",
            Reason::Mobile => "mobile",
            Reason::Landline => "landline",
            Reason::Intl => "intl",
            Reason::Email => "email",
            Reason::CardLuhn => "card-luhn",
            Reason::AccountBank => "account-bank",
            Reason::AccountContext => "account-context",
            Reason::BizChecksum => "bizno-checksum",
            Reason::Passport => "passport",
            Reason::License => "license",
            Reason::Plate => "plate",
            Reason::Ipv4 => "ipv4",
            Reason::Ipv6 => "ipv6",
            Reason::AddressRoad => "address-road",
            Reason::AddressJibun => "address-jibun",
            Reason::NameLabel => "name-label",
            Reason::NameHonorific => "name-honorific",
            Reason::NameTitle => "name-title",
            Reason::Header => "header",
            Reason::FormatOnly => "format-only",
        }
    }

    /// Plain-Korean explanation for a user interface.
    pub fn ko(self) -> &'static str {
        match self {
            Reason::RrnChecksum => "생년월일·성별 자리가 맞고 끝자리 검증숫자도 맞아요",
            Reason::RrnNoChecksum => {
                "생년월일·성별 자리가 맞아요 (2020년 10월 이후 번호는 끝자리 검증숫자가 없어요)"
            }
            Reason::ExcelZero => "엑셀이 앞자리 0을 지운 값이에요 (열 이름 기준)",
            Reason::Mobile => "휴대전화 번호 형식이에요",
            Reason::Landline => "지역번호가 있는 전화번호 형식이에요",
            Reason::Intl => "+82 국제 전화번호 형식이에요",
            Reason::Email => "이메일 주소 형식이에요",
            Reason::CardLuhn => "카드사 번호대이고 카드번호 검증숫자가 맞아요",
            Reason::AccountBank => "은행 계좌번호 자릿수 형식이고 근처에 계좌·은행 말이 있어요",
            Reason::AccountContext => "근처에 계좌·은행 말이 있는 숫자예요",
            Reason::BizChecksum => "사업자등록번호 검증숫자가 맞아요",
            Reason::Passport => "여권번호 형식이에요",
            Reason::License => "지역번호로 시작하는 운전면허번호 형식이에요",
            Reason::Plate => "자동차 번호판 형식이에요",
            Reason::Ipv4 => "IP 주소 형식이에요",
            Reason::Ipv6 => "IPv6 주소 형식이에요",
            Reason::AddressRoad => "도로명과 건물번호가 있는 주소예요",
            Reason::AddressJibun => "동·리와 번지가 있는 주소예요",
            Reason::NameLabel => "'성명·이름' 같은 항목 뒤에 나온 이름이에요",
            Reason::NameHonorific => "'님·씨' 앞에 나온 이름이에요",
            Reason::NameTitle => "직함·호칭 앞에 나온 이름이에요",
            Reason::Header => "표의 열 이름으로 판단했어요",
            Reason::FormatOnly => "형식만 맞아요 (확인이 필요해요)",
        }
    }
}

/// One finding: a byte range of the scanned text.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Finding {
    /// Byte offset of the first byte (on a char boundary).
    pub start: usize,
    /// Byte offset one past the last byte (on a char boundary).
    pub end: usize,
    /// What it is.
    pub kind: Kind,
    /// How sure.
    pub confidence: Confidence,
    /// Which rule fired.
    pub reason: Reason,
    /// For display-limit masking of addresses: bytes from `start` to the
    /// building or lot number, the part that gets hidden. 0 otherwise.
    pub detail: usize,
}

/// A set of kinds.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct KindSet(pub u32);

impl KindSet {
    /// No kind.
    pub const EMPTY: KindSet = KindSet(0);
    /// Every kind.
    pub fn all() -> KindSet {
        KindSet(Kind::ALL.iter().fold(0, |a, k| a | k.bit()))
    }
    /// Every kind but [`Kind::BizNo`] (business numbers are usually public).
    pub fn default_set() -> KindSet {
        KindSet(KindSet::all().0 & !Kind::BizNo.bit())
    }
    /// Is `k` in the set?
    pub fn has(self, k: Kind) -> bool {
        self.0 & k.bit() != 0
    }
    /// The set with `k` added.
    pub fn with(self, k: Kind) -> KindSet {
        KindSet(self.0 | k.bit())
    }
    /// The set with `k` removed.
    pub fn without(self, k: Kind) -> KindSet {
        KindSet(self.0 & !k.bit())
    }
}

/// Scanner options.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Options {
    /// Kinds to look for.
    pub kinds: KindSet,
    /// Lowest confidence to report.
    pub min_confidence: Confidence,
    /// Birth years after this are impossible (resident numbers with sex digit
    /// 3, 4, 7, 8 are born 2000-2099). The CLI and the app pass the current
    /// year; a library user without a clock can leave 2099.
    pub latest_birth_year: u16,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            kinds: KindSet::default_set(),
            min_confidence: Confidence::Medium,
            latest_birth_year: 2099,
        }
    }
}

/// Find personal data in `text`. Findings are sorted by start and never overlap.
pub fn scan(text: &str, opts: &Options) -> Vec<Finding> {
    scan::scan_region(text, 0, text.len(), "", opts)
}

/// Like [`scan`], with an extra context word list `hint` (for example a table
/// column header) that is consulted when the text itself has no context word.
pub fn scan_with_hint(text: &str, hint: &str, opts: &Options) -> Vec<Finding> {
    scan::scan_region(text, 0, text.len(), hint, opts)
}
