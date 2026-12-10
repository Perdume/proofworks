//! Models of real email address parsers and validators.
//!
//! Each model reproduces what one library, at a pinned version, returns for a
//! string: the address it accepts (as the library hands it to the caller), or
//! a rejection. `tests/models.rs` checks every model against the real library
//! on the whole corpus (research/emailguard/oracles).
use alloc::string::String;

pub mod django;
pub mod email_validator;
pub mod go;
pub mod jakarta;
pub mod php;
pub mod python;
pub mod validatorjs;

/// What a library makes of one string.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Reading {
    /// Accepted; the address the library returns (validators return their
    /// input unchanged).
    Accept(String),
    /// Rejected.
    Reject,
    /// Outside the model's verified scope (see [`Model::scope`]).
    Unmodeled,
}

impl Reading {
    /// The accepted address, if any.
    pub fn address(&self) -> Option<&str> {
        match self {
            Reading::Accept(a) => Some(a),
            _ => None,
        }
    }
}

/// Whether a library parses addresses out of header text or only says yes or no.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Extracts an address from a header-like string (display names, comments,
    /// angle brackets): what a mailer hands to SMTP.
    Parser,
    /// Answers whether the string is an acceptable address.
    Validator,
}

/// A modeled library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Model {
    /// Python `email.utils.parseaddr(s)` (CPython 3.13, strict).
    Python,
    /// Python `email.utils.parseaddr(s, strict=False)`: CPython before the
    /// CVE-2023-27043 fix.
    PythonLegacy,
    /// Python `email-validator` 2.4.0 `validate_email(s).normalized`.
    EmailValidator,
    /// Django 6.1 `EmailValidator()`.
    Django,
    /// Go 1.24 `net/mail.ParseAddress(s).Address`.
    Go,
    /// validator.js 13.15 `isEmail(s)`.
    ValidatorJs,
    /// PHP 8.3 `filter_var($s, FILTER_VALIDATE_EMAIL)`.
    Php,
    /// PHP 8.3 `filter_var($s, FILTER_VALIDATE_EMAIL, FILTER_FLAG_EMAIL_UNICODE)`.
    PhpUnicode,
    /// Jakarta Mail 2.1 `new InternetAddress(s).getAddress()`.
    Jakarta,
    /// Jakarta Mail 2.1 `new InternetAddress(s)` then `validate()`.
    JakartaValidate,
    /// Ruby 3.3 `URI::MailTo::EMAIL_REGEXP.match?(s)`.
    Ruby,
    /// Chromium 158 `<input type=email>`: the value a form submits when valid.
    Chromium,
}

impl Model {
    /// Every model, in report order.
    pub const ALL: [Model; 12] = [
        Model::Python,
        Model::PythonLegacy,
        Model::EmailValidator,
        Model::Django,
        Model::Go,
        Model::ValidatorJs,
        Model::Php,
        Model::PhpUnicode,
        Model::Jakarta,
        Model::JakartaValidate,
        Model::Ruby,
        Model::Chromium,
    ];

    /// Short identifier (also the oracle file name).
    pub fn id(self) -> &'static str {
        match self {
            Model::Python => "python",
            Model::PythonLegacy => "python-legacy",
            Model::EmailValidator => "email-validator",
            Model::Django => "django",
            Model::Go => "go",
            Model::ValidatorJs => "validator-js",
            Model::Php => "php",
            Model::PhpUnicode => "php-unicode",
            Model::Jakarta => "jakarta",
            Model::JakartaValidate => "jakarta-validate",
            Model::Ruby => "ruby",
            Model::Chromium => "chromium",
        }
    }

    /// The model with this identifier.
    pub fn from_id(id: &str) -> Option<Model> {
        Model::ALL.into_iter().find(|m| m.id() == id)
    }

    /// The call that is modeled, with the pinned version.
    pub fn call(self) -> &'static str {
        match self {
            Model::Python => "Python 3.13 email.utils.parseaddr(s)",
            Model::PythonLegacy => "Python 3.13 email.utils.parseaddr(s, strict=False) (= Python <= 3.12.5)",
            Model::EmailValidator => "email-validator 2.4.0 validate_email(s).normalized",
            Model::Django => "Django 6.1.4 EmailValidator()(s)",
            Model::Go => "Go 1.24 net/mail.ParseAddress(s).Address",
            Model::ValidatorJs => "validator.js 13.15.35 isEmail(s)",
            Model::Php => "PHP 8.3 filter_var(s, FILTER_VALIDATE_EMAIL)",
            Model::PhpUnicode => "PHP 8.3 filter_var(s, FILTER_VALIDATE_EMAIL, FILTER_FLAG_EMAIL_UNICODE)",
            Model::Jakarta => "Jakarta Mail 2.1.5 new InternetAddress(s).getAddress()",
            Model::JakartaValidate => "Jakarta Mail 2.1.5 new InternetAddress(s).validate()",
            Model::Ruby => "Ruby 3.3 URI::MailTo::EMAIL_REGEXP.match?(s)",
            Model::Chromium => "Chromium 158 <input type=email> value",
        }
    }

    /// Parser or validator.
    pub fn kind(self) -> Kind {
        match self {
            Model::Python | Model::PythonLegacy | Model::Go | Model::Jakarta | Model::JakartaValidate => Kind::Parser,
            _ => Kind::Validator,
        }
    }

    /// Inputs the model does not cover, if any.
    pub fn scope(self) -> Option<&'static str> {
        match self {
            Model::EmailValidator => {
                Some("ASCII inputs without \"xn--\" (Unicode input goes through NFC and IDNA 2008)")
            }
            Model::Python | Model::PythonLegacy => Some(
                "comments and groups nested at most 100 deep (CPython raises RecursionError past its recursion limit)",
            ),
            _ => None,
        }
    }

    /// What the library makes of `s`.
    pub fn read(self, s: &str) -> Reading {
        let r = match self {
            Model::Python | Model::PythonLegacy => {
                let read = if self == Model::Python { python::parseaddr(s) } else { python::parseaddr_legacy(s) };
                match read {
                    Ok(address) => address,
                    Err(python::TooDeep) => return Reading::Unmodeled,
                }
            }
            Model::EmailValidator => {
                if !email_validator::in_scope(s) {
                    return Reading::Unmodeled;
                }
                email_validator::validate(s)
            }
            Model::Django => django::is_valid(s).then(|| s.into()),
            Model::Go => go::parse_address(s),
            Model::ValidatorJs => validatorjs::is_email(s).then(|| s.into()),
            Model::Php => php::validate(s, false).then(|| s.into()),
            Model::PhpUnicode => php::validate(s, true).then(|| s.into()),
            Model::Jakarta => jakarta::internet_address(s),
            Model::JakartaValidate => jakarta::internet_address_validated(s),
            Model::Ruby => crate::html::is_valid_email(s).then(|| s.into()),
            Model::Chromium => crate::html::input_value(s),
        };
        match r {
            Some(a) => Reading::Accept(a),
            None => Reading::Reject,
        }
    }
}
