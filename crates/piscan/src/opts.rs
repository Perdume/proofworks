//! Options of the WebAssembly calls: a query string (`name=…&kinds=rrn,frn&year=2026`),
//! values percent-encoded as `encodeURIComponent` writes them.

use crate::{Kind, Settings, kinds_of};

/// The options of one call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// File name or path (`name`).
    pub name: String,
    /// Kinds, year and password (`kinds`, `year`, `password`).
    pub settings: Settings,
    /// Random bytes for locking (`seed`, hex).
    pub seed: Vec<u8>,
    /// The file's size when its bytes are not sent yet (`size`): the call
    /// only tells whether to read it (see [`crate::skip_by_name`]).
    pub size: Option<u64>,
}

fn unhex(c: u8) -> Option<u8> {
    match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        b'A'..=b'F' => Some(c - b'A' + 10),
        _ => None,
    }
}

/// Percent-decoding (`+` stays `+`, as `encodeURIComponent` never writes it for a space).
pub fn decode(s: &str) -> Result<String, String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            let (Some(h), Some(l)) = (b.get(i + 1).and_then(|&c| unhex(c)), b.get(i + 2).and_then(|&c| unhex(c)))
            else {
                return Err(String::from("bad percent escape"));
            };
            out.push(h << 4 | l);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| String::from("not UTF-8"))
}

/// Kinds from a comma-separated list of ids; `default` and `all` are words too.
pub fn kinds(list: &str) -> Result<kpii::KindSet, String> {
    let mut v: Vec<Kind> = Vec::new();
    for id in list.split(',').map(str::trim).filter(|x| !x.is_empty()) {
        match id {
            "default" => v.extend(crate::DEFAULT_KINDS),
            "all" => v.extend(crate::DEFAULT_KINDS.iter().chain(crate::OPTIONAL_KINDS.iter()).copied()),
            _ => match Kind::from_id(id) {
                Some(k) if crate::DEFAULT_KINDS.contains(&k) || crate::OPTIONAL_KINDS.contains(&k) => v.push(k),
                _ => return Err(format!("unknown kind {id}")),
            },
        }
    }
    if v.is_empty() {
        return Err(String::from("no kind"));
    }
    Ok(kinds_of(&v))
}

/// Parse a query string.
pub fn parse(q: &str) -> Result<Query, String> {
    let mut o = Query::default();
    for pair in q.split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
        let v = decode(v)?;
        match k {
            "name" => o.name = v,
            "kinds" => o.settings.kinds = kinds(&v)?,
            "year" => {
                o.settings.year =
                    v.parse().ok().filter(|y| (1900..=2099).contains(y)).ok_or_else(|| format!("bad year {v}"))?
            }
            "password" => o.settings.password = (!v.is_empty()).then_some(v),
            "size" => o.size = Some(v.parse().map_err(|_| format!("bad size {v}"))?),
            "seed" => {
                if v.len() % 2 != 0 {
                    return Err(String::from("bad seed"));
                }
                o.seed = v
                    .as_bytes()
                    .chunks(2)
                    .map(|p| Some(unhex(p[0])? << 4 | unhex(p[1])?))
                    .collect::<Option<Vec<u8>>>()
                    .ok_or_else(|| String::from("bad seed"))?;
            }
            _ => return Err(format!("unknown option {k}")),
        }
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query() {
        let q = parse("name=%EB%AA%85%EB%8B%A8.xlsx&kinds=rrn,phone&year=2026&password=a%26b&seed=00ff").unwrap();
        assert_eq!(q.name, "명단.xlsx");
        assert!(q.settings.kinds.has(Kind::Phone) && !q.settings.kinds.has(Kind::Card));
        assert_eq!(
            (q.settings.year, q.settings.password.as_deref(), q.seed.as_slice()),
            (2026, Some("a&b"), &[0, 255][..])
        );
        assert!(
            parse("kinds=name").is_err()
                && parse("x=1").is_err()
                && parse("seed=0").is_err()
                && parse("name=%zz").is_err()
        );
        assert_eq!(parse("").unwrap().settings, Settings::default());
        assert_eq!(parse("size=12").unwrap().size, Some(12));
        assert!(parse("size=x").is_err());
    }
}
