//! Run every model on one string and report when they disagree about which
//! mailbox it names.
//!
//! The danger is a string that one component validates as `x@good.example`
//! and another delivers to `x@evil.example`. Each accepting model's reading is
//! split into a local part and a domain:
//!
//! - a validator (Django, validator.js, PHP, Ruby, Chromium, email-validator)
//!   accepts the string itself (Chromium: after `<input>` sanitization,
//!   email-validator: normalized); its domain is the text after the last `@`,
//!   which is where every one of them splits, and its local part's value is
//!   the text before it with complete quoted strings unquoted;
//! - Go returns `local@domain` with the local part already unquoted, so its
//!   domain is also after the last `@` and its local part is taken as is;
//! - Python and Jakarta Mail return the address in its quoted form; the domain
//!   is after the last `@` outside quotes and brackets.
//!
//! Domains are compared ASCII case-insensitively, local parts by value, so
//! `"a b"@x` (Python) and `a b@x` (Go) agree.
use alloc::string::String;
use alloc::vec::Vec;

use crate::models::{Kind, Model, Reading};

/// One model's reading of the input.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct View {
    /// The model.
    pub model: Model,
    /// What it returned.
    pub reading: Reading,
    /// The local part's value, when it accepted.
    pub local: Option<String>,
    /// The domain, when it accepted and there is one (ASCII lowercase).
    pub domain: Option<String>,
    /// For a parser that accepted: whether parsing the address it returned
    /// gives the same mailbox again (an application that stores the result and
    /// parses it later must get the same mailbox). `None` for a validator, and
    /// for a parser whose model does not cover the address it returned.
    pub stable: Option<bool>,
}

/// How the accepting models relate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// No model accepts the string.
    Rejected,
    /// Every accepting model reads the same mailbox.
    Agree,
    /// The same domain everywhere, but different local parts.
    LocalSplit,
    /// Two models read different domains (or one a domain and the other none,
    /// so that the mailer appends its own).
    DomainSplit,
}

impl Verdict {
    /// A short lowercase name.
    pub fn name(self) -> &'static str {
        match self {
            Verdict::Rejected => "rejected",
            Verdict::Agree => "agree",
            Verdict::LocalSplit => "local-split",
            Verdict::DomainSplit => "domain-split",
        }
    }
}

/// A mailbox as [`Analysis::mailboxes`] groups it: local part value and domain.
pub type MailboxKey<'a> = (&'a str, Option<&'a str>);

/// Every model's reading of one string.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analysis {
    /// One view per model, in [`Model::ALL`] order.
    pub views: Vec<View>,
}

/// Run all models on `s`.
pub fn analyze(s: &str) -> Analysis {
    let mailbox = |model: Model, a: &str| {
        let (l, d) = split(a, form(model));
        let l = if form(model) == Form::Unquoted { String::from(l) } else { local_value(l) };
        (l, d.map(|d| d.to_ascii_lowercase()))
    };
    let views = Model::ALL
        .iter()
        .map(|&model| {
            let reading = model.read(s);
            let (local, domain, stable) = match reading.address() {
                Some(a) => {
                    let (l, d) = mailbox(model, a);
                    let stable = match model.kind() {
                        Kind::Validator => None,
                        Kind::Parser => match model.read(a) {
                            Reading::Accept(again) => Some(mailbox(model, &again) == (l.clone(), d.clone())),
                            Reading::Reject => Some(false),
                            Reading::Unmodeled => None,
                        },
                    };
                    (Some(l), d, stable)
                }
                None => (None, None, None),
            };
            View { model, reading, local, domain, stable }
        })
        .collect();
    Analysis { views }
}

impl Analysis {
    /// The accepting views.
    pub fn accepting(&self) -> impl Iterator<Item = &View> {
        self.views.iter().filter(|v| v.local.is_some())
    }

    /// The distinct domains read by accepting models (`None`: no domain), each
    /// with the models that read it, in order of first appearance.
    pub fn domains(&self) -> Vec<(Option<&str>, Vec<Model>)> {
        let mut out: Vec<(Option<&str>, Vec<Model>)> = Vec::new();
        for v in self.accepting() {
            let d = v.domain.as_deref();
            match out.iter_mut().find(|(k, _)| *k == d) {
                Some((_, ms)) => ms.push(v.model),
                None => out.push((d, alloc::vec![v.model])),
            }
        }
        out
    }

    /// The distinct mailboxes (local value, domain) read by accepting models.
    pub fn mailboxes(&self) -> Vec<(MailboxKey<'_>, Vec<Model>)> {
        let mut out: Vec<(MailboxKey<'_>, Vec<Model>)> = Vec::new();
        for v in self.accepting() {
            let k = (v.local.as_deref().unwrap_or(""), v.domain.as_deref());
            match out.iter_mut().find(|(x, _)| *x == k) {
                Some((_, ms)) => ms.push(v.model),
                None => out.push((k, alloc::vec![v.model])),
            }
        }
        out
    }

    /// Parsers whose returned address reads differently when parsed again.
    pub fn unstable(&self) -> Vec<Model> {
        self.views.iter().filter(|v| v.stable == Some(false)).map(|v| v.model).collect()
    }

    /// Models that did not read the string because it is outside what they
    /// cover ([`Model::scope`]). The verdict is that of the others: it says
    /// nothing about what these libraries make of the string.
    pub fn unmodeled(&self) -> Vec<Model> {
        self.views.iter().filter(|v| v.reading == Reading::Unmodeled).map(|v| v.model).collect()
    }

    /// The overall verdict.
    pub fn verdict(&self) -> Verdict {
        if self.accepting().next().is_none() {
            return Verdict::Rejected;
        }
        if self.domains().len() > 1 {
            return Verdict::DomainSplit;
        }
        if self.mailboxes().len() > 1 { Verdict::LocalSplit } else { Verdict::Agree }
    }
}

/// How a model hands back the address it accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// The input as written (validators).
    Input,
    /// `local@domain` with the local part unquoted (Go).
    Unquoted,
    /// The address with its quotes (Python, Jakarta Mail).
    Quoted,
}

/// The [`Form`] of a model's accepted address.
pub fn form(m: Model) -> Form {
    match (m, m.kind()) {
        (Model::Go, _) => Form::Unquoted,
        (_, Kind::Parser) => Form::Quoted,
        (_, Kind::Validator) => Form::Input,
    }
}

/// Split an accepted address into local part and domain (see the module
/// documentation).
pub fn split(a: &str, form: Form) -> (&str, Option<&str>) {
    let at = match form {
        Form::Input | Form::Unquoted => a.rfind('@'),
        Form::Quoted => {
            let (mut quoted, mut esc, mut bracket, mut last) = (false, false, false, None);
            for (i, c) in a.char_indices() {
                if esc {
                    esc = false;
                } else if quoted {
                    match c {
                        '\\' => esc = true,
                        '"' => quoted = false,
                        _ => {}
                    }
                } else {
                    match c {
                        '"' => quoted = true,
                        '\\' => esc = true,
                        '[' => bracket = true,
                        ']' => bracket = false,
                        '@' if !bracket => last = Some(i),
                        _ => {}
                    }
                }
            }
            last
        }
    };
    match at {
        Some(i) => (&a[..i], Some(&a[i + 1..])),
        None => (a, None),
    }
}

/// The value of a local part: each complete quoted string replaced by its
/// content with quoted pairs resolved. A quote that is never closed is kept as
/// a character (`"@example.com` has the local part `"`).
pub fn local_value(l: &str) -> String {
    let mut out = String::new();
    let mut rest = l;
    while let Some(q) = rest.find('"') {
        out.push_str(&rest[..q]);
        let body = &rest[q + 1..];
        let mut esc = false;
        let mut close = None;
        for (i, c) in body.char_indices() {
            if esc {
                esc = false;
            } else if c == '\\' {
                esc = true;
            } else if c == '"' {
                close = Some(i);
                break;
            }
        }
        match close {
            Some(i) => {
                let mut esc = false;
                for c in body[..i].chars() {
                    if !esc && c == '\\' {
                        esc = true;
                    } else {
                        out.push(c);
                        esc = false;
                    }
                }
                rest = &body[i + 1..];
            }
            None => {
                out.push_str(&rest[q..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_address_agrees() {
        assert_eq!(analyze("user@example.com").verdict(), Verdict::Agree);
        assert_eq!(analyze("").verdict(), Verdict::Rejected);
    }

    #[test]
    fn quoted_at_is_one_mailbox() {
        let a = analyze("\"a@b\"@c.com");
        for v in a.accepting() {
            assert_eq!(v.domain.as_deref(), Some("c.com"), "{:?}", v.model);
            assert_eq!(v.local.as_deref(), Some("a@b"), "{:?}", v.model);
        }
    }

    #[test]
    fn split_rules() {
        assert_eq!(split("\"a@b\"@c", Form::Quoted), ("\"a@b\"", Some("c")));
        assert_eq!(split("a@[x@y]", Form::Quoted), ("a", Some("[x@y]")));
        assert_eq!(split("\"@x", Form::Input), ("\"", Some("x")));
        assert_eq!(split("a@b@c", Form::Unquoted), ("a@b", Some("c")));
        assert_eq!(split("abc", Form::Quoted), ("abc", None));
        assert_eq!(local_value("\"a\\\"b\".c"), "a\"b.c");
        assert_eq!(local_value("\""), "\"");
        assert_eq!(local_value("a\"b"), "a\"b");
    }
}
