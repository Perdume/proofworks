//! # lockkit
//!
//! Open and lock files **whose password you know**, with zero dependencies,
//! `#![no_std]` + `alloc` and `#![forbid(unsafe_code)]`; it builds for
//! `wasm32-unknown-unknown` as is.
//!
//! | module | what |
//! |---|---|
//! | [`office`] | `.xlsx`/`.docx`/`.pptx` with a password (MS-OFFCRYPTO): open Agile and Standard, lock with Agile (AES-256, SHA-512 x 100,000, HMAC) |
//! | [`zipaes`] | zip entries: open and lock WinZip AES (AE-1/AE-2, AES-128/192/256), open the old ZipCrypto |
//! | [`pdf`] | PDF standard security handler R2-R6: file key from a password, string/stream decrypt and encrypt hooks, new AES-256 (or AES-128) encryption |
//! | [`aes`], [`hash`], [`mac`] | AES (ECB, CBC, little-endian CTR), MD5, SHA-1, SHA-256/384/512, HMAC, PBKDF2, RC4, constant-time compare, HMAC_DRBG |
//!
//! **What it does not do**: guess, try lists of, or recover passwords, or
//! remove a PDF's permission restrictions without its owner password. Every
//! entry point takes the password the user typed and answers "right" or
//! [`Error::WrongPassword`]; nothing loops over candidates.
//!
//! The containers around the encrypted bytes are other engines' work: the
//! Compound File holding Office streams (`cfbkit`), the zip archive
//! (`zipkit`), the PDF object structure (`pdfpages`, whose `open_with` and
//! `assemble_with` take [`pdf::object_decryptor`] and
//! [`pdf::Encryptor::hook`]). The engine has no entropy source: whoever
//! locks a file passes random bytes to [`mac::Rng::new`].
//!
//! ```
//! use lockkit::{mac::Rng, zipaes};
//! let mut rng = Rng::new(&[7u8; 32]).unwrap(); // use real random bytes
//! let (raw, extra) = zipaes::encrypt(b"stored bytes", 0, 3, b"900101", &mut rng).unwrap();
//! assert_eq!(zipaes::decrypt(&raw, &extra, b"900101").unwrap(), (0, b"stored bytes".to_vec()));
//! assert_eq!(zipaes::decrypt(&raw, &extra, b"000000"), Err(lockkit::Error::WrongPassword));
//! ```
#![no_std]
#![forbid(unsafe_code)]
#![warn(missing_docs)]

extern crate alloc;

pub mod aes;
pub mod b64;
pub mod hash;
pub mod mac;
pub mod office;
pub mod pdf;
pub mod zipaes;

/// Why an operation failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// The password does not match.
    WrongPassword,
    /// The password check passed but the data's authentication code did
    /// not: the file was changed or damaged after it was locked.
    Integrity,
    /// A valid file using something this engine does not implement.
    Unsupported(&'static str),
    /// The input is not what the format says it must be.
    Malformed(&'static str),
    /// A request the engine refuses (empty password, bad option).
    Usage(&'static str),
}

impl Error {
    /// A stable kebab-case code for messages and JSON.
    pub fn code(&self) -> &'static str {
        match self {
            Error::WrongPassword => "wrong-password",
            Error::Integrity => "integrity",
            Error::Unsupported(_) => "unsupported",
            Error::Malformed(_) => "malformed",
            Error::Usage(_) => "usage",
        }
    }
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Error::WrongPassword => f.write_str("wrong password"),
            Error::Integrity => {
                f.write_str("the data does not match its authentication code (changed or damaged)")
            }
            Error::Unsupported(s) => write!(f, "not supported: {s}"),
            Error::Malformed(s) => write!(f, "malformed: {s}"),
            Error::Usage(s) => f.write_str(s),
        }
    }
}

/// Result with [`Error`].
pub type R<T> = core::result::Result<T, Error>;
