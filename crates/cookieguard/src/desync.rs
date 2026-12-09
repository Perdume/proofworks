//! Detecting `Cookie` headers that server parsers read differently.
//!
//! A request often crosses several parsers: a CDN or WAF, a proxy, the
//! framework, and sometimes a second service behind it. When two of them read
//! the same `Cookie` header differently, a cookie can be hidden from one of
//! them (a WAF that does not see the payload, a CSRF check that does not see
//! the token), a value can change on the way, or an attacker's cookie can win
//! over the real one. [`analyze`] runs every modeled stack
//! ([`crate::models`], each byte-identical to the real parser on the corpus
//! in `tests/data`) and compares what each one gives the application with the
//! reading of [`crate::request::audit`], which inverts what browsers send.
//!
//! Comparison is by what an application sees: for every name, the value that
//! `cookies[name]` returns in that stack ([`Model::get`]).

use alloc::vec::Vec;

use crate::models::{Model, Output};
use crate::request::{Audit, audit};

/// How a stack's reading differs from the header's cookies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    /// The stack does not see a cookie that the header carries.
    Hidden,
    /// The stack sees a name that no cookie in the header has.
    Phantom,
    /// The stack sees the cookie with another value.
    Value,
    /// The name occurs more than once and the stack returns a later one than
    /// the first (browsers send the most specific cookie first).
    Resolution,
    /// The stack rejects the whole header.
    Rejected,
}

impl Kind {
    /// Short description.
    pub fn describe(self) -> &'static str {
        match self {
            Kind::Hidden => "cookie hidden from the application",
            Kind::Phantom => "application sees a cookie the header does not carry",
            Kind::Value => "application sees another value",
            Kind::Resolution => "application picks another cookie of the same name",
            Kind::Rejected => "whole header rejected",
        }
    }
}

/// One difference between a stack and the header's cookies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Difference {
    /// The stack.
    pub model: Model,
    /// What kind of difference.
    pub kind: Kind,
    /// The cookie name (empty for [`Kind::Rejected`], and for a nameless
    /// cookie).
    pub name: Vec<u8>,
    /// The value in the header (the first one, for a repeated name).
    pub expected: Option<Vec<u8>>,
    /// What the stack returns for the name (`Some(None)` for a name without a
    /// value, as in Rack).
    pub got: Option<Option<Vec<u8>>>,
}

/// The result of [`analyze`].
#[derive(Clone, Debug)]
pub struct Report<'a> {
    /// The header read as browsers write it.
    pub audit: Audit<'a>,
    /// What every stack made of it.
    pub outputs: Vec<(Model, Output)>,
    /// Every difference, by stack, in header order of names.
    pub differences: Vec<Difference>,
}

/// What `cookies[name]` gives for every name a stack sees, sorted by name.
pub type View = Vec<(Vec<u8>, Option<Vec<u8>>)>;

impl Report<'_> {
    /// Every stack reads the header as the browser wrote it.
    pub fn consistent(&self) -> bool {
        self.differences.is_empty()
    }

    /// The stacks that differ from the header's cookies.
    pub fn affected(&self) -> Vec<Model> {
        let mut m: Vec<Model> = self.differences.iter().map(|d| d.model).collect();
        m.dedup();
        m
    }

    /// The output of one stack (when it was analyzed).
    pub fn output(&self, model: Model) -> Option<&Output> {
        self.outputs.iter().find(|(m, _)| *m == model).map(|(_, o)| o)
    }

    /// What an application on `model` sees: `cookies[name]` for every name.
    /// `None` when the stack rejects the header or was not analyzed.
    pub fn view(&self, model: Model) -> Option<View> {
        match self.output(model)? {
            Output::Err(_) => None,
            out => Some(view(model, out)),
        }
    }

    /// Two stacks give the application different cookies (or one of them
    /// rejects the header).
    pub fn split(&self, a: Model, b: Model) -> bool {
        self.view(a) != self.view(b)
    }
}

/// What `cookies[name]` gives on `model`, for every name in `out`.
pub fn view(model: Model, out: &Output) -> View {
    let mut names: Vec<&[u8]> = out.pairs().iter().map(|(n, _)| n.as_slice()).collect();
    names.sort_unstable();
    names.dedup();
    names
        .into_iter()
        .map(|n| {
            let v = model.get(out, n).expect("name is present");
            (n.to_vec(), v.map(<[u8]>::to_vec))
        })
        .collect()
}

/// Compare every modeled stack with the header's cookies.
pub fn analyze(header: &[u8]) -> Report<'_> {
    analyze_with(header, &Model::ALL)
}

/// Compare the given stacks with the header's cookies.
pub fn analyze_with<'h>(header: &'h [u8], models: &[Model]) -> Report<'h> {
    let a = audit(header);
    let outputs: Vec<(Model, Output)> = models.iter().map(|&m| (m, m.parse(header))).collect();
    let mut differences = Vec::new();
    // The header's names, in order of first occurrence.
    let mut names: Vec<&[u8]> = Vec::new();
    for p in &a.pieces {
        if !names.contains(&p.name) {
            names.push(p.name);
        }
    }
    for (m, out) in &outputs {
        let m = *m;
        if let Output::Err(_) = out {
            differences.push(Difference {
                model: m,
                kind: Kind::Rejected,
                name: Vec::new(),
                expected: None,
                got: None,
            });
            continue;
        }
        for &n in &names {
            let values: Vec<&[u8]> = a.get_all(n).collect();
            let expected = values[0];
            let got = m.get(out, n);
            let kind = match got {
                None => Some(Kind::Hidden),
                Some(Some(v)) if v == expected => None,
                Some(Some(v)) if values.contains(&v) => Some(Kind::Resolution),
                Some(_) => Some(Kind::Value),
            };
            if let Some(kind) = kind {
                differences.push(Difference {
                    model: m,
                    kind,
                    name: n.to_vec(),
                    expected: Some(expected.to_vec()),
                    got: got.map(|v| v.map(<[u8]>::to_vec)),
                });
            }
        }
        let mut seen: Vec<&[u8]> = Vec::new();
        for (n, _) in out.pairs() {
            if names.contains(&n.as_slice()) || seen.contains(&n.as_slice()) {
                continue;
            }
            seen.push(n);
            let got = m.get(out, n).map(|v| v.map(<[u8]>::to_vec));
            differences.push(Difference { model: m, kind: Kind::Phantom, name: n.clone(), expected: None, got });
        }
    }
    Report { audit: a, outputs, differences }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(h: &[u8], m: Model) -> Vec<(Kind, &'static str)> {
        let r = analyze(h);
        r.differences
            .iter()
            .filter(|d| d.model == m)
            .map(|d| (d.kind, alloc::string::String::from_utf8(d.name.clone()).unwrap().leak() as &'static str))
            .collect()
    }

    #[test]
    fn browser_header_is_consistent() {
        let r = analyze(b"sid=abc123; theme=dark; __Host-csrf=Zm9v");
        assert!(r.consistent(), "{:?}", r.differences);
        assert!(r.audit.findings.is_empty());
    }

    #[test]
    fn python_hides_after_empty_piece() {
        // CANDIDATES-14: http.cookies stops at the empty piece.
        assert_eq!(kinds(b"a=b; ; c=d", Model::Python), [(Kind::Hidden, "c")]);
        assert!(kinds(b"a=b; ; c=d", Model::Go).is_empty());
        assert!(analyze(b"a=b; ; c=d").split(Model::Go, Model::Python));
    }

    #[test]
    fn quoted_values_split_go_and_python() {
        let r = analyze(b"a=\"b\"");
        assert!(r.split(Model::Go, Model::Python) || !r.consistent());
        assert_eq!(kinds(b"a=\"b\"", Model::Go), [(Kind::Value, "a")]);
    }

    #[test]
    fn duplicate_resolution() {
        let r = analyze(b"sid=real; sid=planted");
        assert!(r.differences.iter().any(|d| d.model == Model::Python && d.kind == Kind::Resolution));
        assert!(!r.differences.iter().any(|d| d.model == Model::Go));
    }
}
