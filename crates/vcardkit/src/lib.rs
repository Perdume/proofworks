//! vCard (`.vcf`, versions 2.1, 3.0 and 4.0) writer, reader and checker
//! for Korean contact lists.
//!
//! `vcardkit` writes the contact files that iPhone, Android (Samsung),
//! Google, Naver and Outlook import the same way, reads any `.vcf` into
//! contacts, and reports what would make a phone refuse a file, lose or
//! duplicate contacts, or show garbled Korean, in plain Korean. (Outlook for
//! Windows imports only the first contact of a file that holds several, a
//! long-standing Outlook limit: give it one file per contact.)
//!
//! ```
//! use vcardkit::{NewCards, NewContact, PhoneKind, Version, parse_birthday};
//!
//! let mut cards = NewCards::new(Version::V30);
//! let mut c = NewContact::new("홍길동");
//! c.phones.push((PhoneKind::Cell, String::from("+82 10 1234 5678")));
//! c.org = String::from("가람초등학교");
//! c.title = String::from("교사, 1학년 담임");
//! c.birthday = parse_birthday("1990. 5. 15.");
//! c.groups = vec![String::from("학교")];
//! cards.contacts.push(c);
//! let vcf = vcardkit::write(&cards).unwrap();
//! assert!(vcf.contains("N:홍;길동;;;\r\nFN:홍길동\r\n"));
//! assert!(vcf.contains("TEL;TYPE=CELL:010-1234-5678\r\n"));
//! assert!(vcf.contains("TITLE:교사\\, 1학년 담임\r\n"));
//! assert!(vcf.contains("BDAY:1990-05-15\r\n"));
//!
//! let report = vcardkit::read(vcf.as_bytes());
//! assert!(report.findings.is_empty());
//! let back = &report.contacts[0];
//! assert_eq!(back.title.as_deref(), Some("교사, 1학년 담임"));
//! assert_eq!(back.categories, vec!["학교"]);
//! ```
//!
//! **Korean text.** A Hangul syllable is 3 octets in UTF-8. vCard 3.0 and
//! 4.0 fold lines longer than 75 octets; a writer that folds at exactly 75
//! octets cuts a syllable in two, and a reader that decodes each physical
//! line on its own shows `�`. [`fold`] cuts only between characters
//! (checked for every Hangul syllable at every offset). vCard 2.1 writes
//! Korean as `CHARSET=UTF-8;ENCODING=QUOTED-PRINTABLE`, the way Android
//! exports it; [`qp_line`] puts its soft line breaks between characters.
//! [`read`] reports files that do either the other way (`split-utf8`,
//! `qp-split-char`), and files in the legacy character sets Korean Outlook
//! and old phones use (`legacy-charset`, `not-utf8`); [`read_with`] takes a
//! decoder for those.
//!
//! **Names and numbers.** [`split_korean_name`] splits `홍길동` into 홍 +
//! 길동 and `남궁민수` into 남궁 + 민수 for the `N` value phones sort by;
//! [`parse_phone`] reads `01012345678`, `+82 10-1234-5678` or `02)123-4567`
//! and writes them one way ([`PhoneStyle`]).
//!
//! The checks are listed in [`Check`] with [`Check::about`]; each finding
//! has a line number and a Korean message ([`Finding`]).
#![no_std]
#![forbid(unsafe_code)]

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

mod date;
mod findings;
mod json;
mod line;
mod name;
mod phone;
mod qp;
mod read;
mod table;
mod text;
mod write;

pub use date::{Birthday, bday_ok, month_days, parse_birthday};
pub use findings::{Check, Finding, Severity};
pub use json::json_str;
pub use line::{Count, Eol, Layout, Logical, MAX_OCTETS, Param, Prop, fold, lossy, parse_line, scan, unfold};
pub use name::{COMPOUND_SURNAMES, NameParts, split_korean_name};
pub use phone::{Phone, PhoneClass, PhoneStyle, parse_phone};
pub use qp::{QpDecoded, qp_decode, qp_line};
pub use read::{
    Adr, Contact, Decode, Email, HUGE_PHOTO, MAX_PER_CHECK, Name, Report, Tel, looks_cp949, read, read_with,
};
pub use table::{Column, column_of, contact_from_row, is_lunar_birthday, left_out};
pub use text::{escape_list_item, escape_text, has_unescaped_separator, split_escaped, unescape_text};
pub use write::{AddressKind, NewCards, NewContact, PhoneKind, Version, WriteError, problems, stable_uid, write};
