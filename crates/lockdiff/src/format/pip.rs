//! pip requirements files, read the way pip 24 reads them
//! (`pip._internal.req.req_file`: `preprocess`, `break_args_options`, the
//! optparse line parser, `handle_option_line`).
//!
//! * Lines are split like Python's `str.splitlines`; a line ending in `\`
//!   joins the next (a comment line ends the join); `#` at the start or after
//!   whitespace starts a comment; blank lines are dropped.
//! * A line is split at the first space-separated token that starts with
//!   `-`: before it the requirement, after it options, split like
//!   `shlex.split` and read with pip's option set (long options may be
//!   abbreviated to a unique prefix, as optparse allows). An unknown option is
//!   an error, and so is a `--hash` that is not `sha256`, `sha384` or `sha512`
//!   followed by `:`.
//! * Option lines set the indexes: `--index-url` replaces every index so far,
//!   `--extra-index-url` and `--find-links` add one, `--no-index` drops them.
//!   pip applies the final set to every requirement, and so does lockdiff:
//!   a requirement from an index has the index as `resolved` (none for PyPI)
//!   and the extra indexes and find-links locations as alternates.
//!
//! A requirement pinned with `==V` (or `===V`) has version `V`; any other
//! specifier set is kept as the version text (so a range change shows as
//! `changed`). Its `--hash` values are its integrity. `-r` and `-c` files are
//! not followed (a note says so).
//!
//! Direct dependencies: pip-compile and `uv pip compile` annotate each pin
//! with `# via` comments; a pin whose annotation names `-r <file>` is direct.
//! A file without any `# via` annotation is hand-written, and every line in
//! it is direct.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use super::python::{
    canonical_name, err, python_file_name, reject_conflict_markers, url_file_name, utf8,
};
use crate::{Declared, DepKind, Format, Lockfile, Package, ParseError, Source};

/// `pip`'s default `--index-url`.
const PYPI_SIMPLE: &str = "https://pypi.org/simple";

/// Python's `str.splitlines()` boundaries.
fn splitlines(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        let is_break = matches!(
            c,
            '\n' | '\r'
                | '\u{0b}'
                | '\u{0c}'
                | '\u{1c}'
                | '\u{1d}'
                | '\u{1e}'
                | '\u{85}'
                | '\u{2028}'
                | '\u{2029}'
        );
        if is_break {
            out.push(&s[start..i]);
            let mut end = i + c.len_utf8();
            if c == '\r' {
                if let Some(&(j, '\n')) = it.peek() {
                    it.next();
                    end = j + 1;
                }
            }
            start = end;
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn is_py_space(c: char) -> bool {
    c.is_whitespace() || matches!(c, '\u{1c}'..='\u{1f}')
}

/// `COMMENT_RE.match(line)`: the line starts with (optional whitespace and) `#`.
fn comment_line(line: &str) -> bool {
    line.trim_start_matches(is_py_space).starts_with('#')
}

/// `COMMENT_RE.sub("", line)`: drop from the first `#` at the start of the
/// line or after whitespace, with that whitespace.
fn strip_comment(line: &str) -> &str {
    let mut prev_space = true; // `^` counts as a boundary
    for (i, c) in line.char_indices() {
        if c == '#' && prev_space {
            // the match starts at the whitespace run before the `#`
            let head = &line[..i];
            return head.trim_end_matches(is_py_space);
        }
        prev_space = is_py_space(c);
    }
    line
}

/// `join_lines` then `ignore_comments`: (first line number, logical line).
fn logical_lines(text: &str) -> Vec<(usize, String)> {
    let mut joined: Vec<(usize, String)> = Vec::new();
    let mut primary = 0;
    let mut pending: Option<String> = None;
    for (k, line) in splitlines(text).into_iter().enumerate() {
        let n = k + 1;
        if !line.ends_with('\\') || comment_line(line) {
            let line = if comment_line(line) {
                format!(" {line}")
            } else {
                line.to_string()
            };
            match pending.take() {
                Some(mut p) => {
                    p.push_str(&line);
                    joined.push((primary, p));
                }
                None => joined.push((n, line)),
            }
        } else {
            let part = line.trim_matches('\\');
            match &mut pending {
                Some(p) => p.push_str(part),
                None => {
                    primary = n;
                    pending = Some(part.to_string());
                }
            }
        }
    }
    if let Some(p) = pending {
        joined.push((primary, p));
    }
    joined
        .into_iter()
        .filter_map(|(n, l)| {
            let l = strip_comment(&l).trim_matches(is_py_space).to_string();
            if l.is_empty() { None } else { Some((n, l)) }
        })
        .collect()
}

/// `shlex.split` (POSIX mode, comments off): quotes and backslashes.
fn shlex_split(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_word = false;
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ' ' | '\t' | '\n' | '\r' => {
                if in_word {
                    out.push(core::mem::take(&mut cur));
                    in_word = false;
                }
            }
            '\'' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('\'') => break,
                        Some(x) => cur.push(x),
                        None => return Err(String::from("No closing quotation")),
                    }
                }
            }
            '"' => {
                in_word = true;
                loop {
                    match chars.next() {
                        Some('"') => break,
                        Some('\\') => match chars.peek() {
                            Some(&n) if n == '"' || n == '\\' => {
                                cur.push(n);
                                chars.next();
                            }
                            Some(_) => cur.push('\\'),
                            None => return Err(String::from("No closing quotation")),
                        },
                        Some(x) => cur.push(x),
                        None => return Err(String::from("No closing quotation")),
                    }
                }
            }
            '\\' => {
                in_word = true;
                match chars.next() {
                    Some(n) => cur.push(n),
                    None => return Err(String::from("No escaped character")),
                }
            }
            c => {
                in_word = true;
                cur.push(c);
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    Ok(out)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Opt {
    IndexUrl,
    ExtraIndexUrl,
    NoIndex,
    Constraint,
    Requirement,
    Editable,
    FindLinks,
    NoBinary,
    OnlyBinary,
    PreferBinary,
    RequireHashes,
    Pre,
    TrustedHost,
    UseFeature,
    GlobalOption,
    Hash,
    ConfigSettings,
}

/// pip's options on a requirements line: (long names, short name, takes a value).
const OPTIONS: &[(Opt, &[&str], Option<char>, bool)] = &[
    (
        Opt::IndexUrl,
        &["--index-url", "--pypi-url"],
        Some('i'),
        true,
    ),
    (Opt::ExtraIndexUrl, &["--extra-index-url"], None, true),
    (Opt::NoIndex, &["--no-index"], None, false),
    (Opt::Constraint, &["--constraint"], Some('c'), true),
    (Opt::Requirement, &["--requirement"], Some('r'), true),
    (Opt::Editable, &["--editable"], Some('e'), true),
    (Opt::FindLinks, &["--find-links"], Some('f'), true),
    (Opt::NoBinary, &["--no-binary"], None, true),
    (Opt::OnlyBinary, &["--only-binary"], None, true),
    (Opt::PreferBinary, &["--prefer-binary"], None, false),
    (Opt::RequireHashes, &["--require-hashes"], None, false),
    (Opt::Pre, &["--pre"], None, false),
    (Opt::TrustedHost, &["--trusted-host"], None, true),
    (Opt::UseFeature, &["--use-feature"], None, true),
    (Opt::GlobalOption, &["--global-option"], None, true),
    (Opt::Hash, &["--hash"], None, true),
    (Opt::ConfigSettings, &["--config-settings"], Some('C'), true),
];

#[derive(Default)]
struct LineOpts {
    index_url: Option<String>,
    extra_index_urls: Vec<String>,
    no_index: bool,
    requirements: Vec<String>,
    constraints: Vec<String>,
    editables: Vec<String>,
    find_links: Vec<String>,
    /// algorithm -> digests, in order
    hashes: Vec<(String, Vec<String>)>,
}

fn optparse(args: &[String]) -> Result<LineOpts, String> {
    let mut o = LineOpts::default();
    let mut i = 0;
    let apply = |opt: Opt,
                 name: &str,
                 value: Option<String>,
                 o: &mut LineOpts|
     -> Result<(), String> {
        match opt {
            Opt::IndexUrl => o.index_url = value,
            Opt::ExtraIndexUrl => o.extra_index_urls.extend(value),
            Opt::NoIndex => o.no_index = true,
            Opt::Constraint => o.constraints.extend(value),
            Opt::Requirement => o.requirements.extend(value),
            Opt::Editable => o.editables.extend(value),
            Opt::FindLinks => o.find_links.extend(value),
            Opt::Hash => {
                let v = value.unwrap_or_default();
                let Some((alg, digest)) = v.split_once(':') else {
                    return Err(format!(
                        "Arguments to {name} must be a hash name followed by a value, like --hash=sha256:abcde..."
                    ));
                };
                if !matches!(alg, "sha256" | "sha384" | "sha512") {
                    return Err(format!(
                        "Allowed hash algorithms for {name} are sha256, sha384, sha512."
                    ));
                }
                match o.hashes.iter_mut().find(|(a, _)| a == alg) {
                    Some((_, ds)) => ds.push(digest.to_string()),
                    None => o
                        .hashes
                        .push((alg.to_string(), alloc::vec![digest.to_string()])),
                }
            }
            _ => {}
        }
        Ok(())
    };
    while i < args.len() {
        let a = &args[i];
        i += 1;
        if a == "--" {
            break; // the rest are positional arguments, which pip ignores here
        }
        if let Some(long) = a.strip_prefix("--") {
            let (name, inline) = match long.split_once('=') {
                Some((n, v)) => (n, Some(v.to_string())),
                None => (long, None),
            };
            let full = format!("--{name}");
            // exact match, else a unique prefix
            let exact = OPTIONS
                .iter()
                .find(|(_, longs, _, _)| longs.contains(&full.as_str()));
            let found = match exact {
                Some(x) => x,
                None => {
                    let cands: Vec<&(Opt, &[&str], Option<char>, bool)> = OPTIONS
                        .iter()
                        .filter(|(_, longs, _, _)| longs.iter().any(|l| l.starts_with(&full)))
                        .collect();
                    match cands.len() {
                        0 => return Err(format!("no such option: {full}")),
                        1 => cands[0],
                        _ => return Err(format!("ambiguous option: {full}")),
                    }
                }
            };
            let (opt, longs, _, takes) = *found;
            let canonical = longs
                .iter()
                .find(|l| l.starts_with(&full))
                .copied()
                .unwrap_or(longs[0]);
            let value = if takes {
                match inline {
                    Some(v) => Some(v),
                    None => {
                        let v = args
                            .get(i)
                            .cloned()
                            .ok_or_else(|| format!("{canonical} option requires 1 argument"))?;
                        i += 1;
                        Some(v)
                    }
                }
            } else {
                if inline.is_some() {
                    return Err(format!("{canonical} option does not take a value"));
                }
                None
            };
            apply(opt, canonical, value, &mut o)?;
        } else if a.len() > 1 && a.starts_with('-') {
            // short options, possibly with the value attached
            for (k, c) in a[1..].char_indices() {
                let Some(&(opt, _, short, takes)) = OPTIONS.iter().find(|x| x.2 == Some(c)) else {
                    return Err(format!("no such option: -{c}"));
                };
                let name = format!("-{}", short.unwrap_or(c));
                if takes {
                    let rest = &a[1 + k + c.len_utf8()..];
                    let value = if !rest.is_empty() {
                        rest.to_string()
                    } else {
                        let v = args
                            .get(i)
                            .cloned()
                            .ok_or_else(|| format!("{name} option requires 1 argument"))?;
                        i += 1;
                        v
                    };
                    apply(opt, &name, Some(value), &mut o)?;
                    break;
                }
                apply(opt, &name, None, &mut o)?;
            }
        }
        // positional arguments are ignored by pip's line parser
    }
    Ok(o)
}

/// A requirement string: (name, version text, URL or path, extras-free name text).
struct Req {
    name: String,
    version: String,
    link: Option<String>,
    marker: bool,
}

fn is_url(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    ["http:", "https:", "file:", "ftp:"]
        .iter()
        .any(|p| l.starts_with(p))
        || ["git+", "hg+", "svn+", "bzr+"]
            .iter()
            .any(|p| l.starts_with(p))
}

fn egg_name(url: &str) -> Option<String> {
    let frag = url.split_once('#')?.1;
    for part in frag.split('&') {
        if let Some(n) = part.strip_prefix("egg=") {
            let n = n.split('[').next().unwrap_or(n);
            if !n.is_empty() {
                return Some(canonical_name(n));
            }
        }
    }
    None
}

/// The specifier set as `packaging` prints it: each specifier without spaces,
/// sorted, joined by `,`.
fn spec_text(s: &str) -> String {
    let mut parts: Vec<String> = s
        .split(',')
        .map(|p| p.chars().filter(|c| !c.is_whitespace()).collect::<String>())
        .filter(|p| !p.is_empty())
        .collect();
    parts.sort();
    parts.join(",")
}

fn parse_req(s: &str) -> Result<Req, String> {
    let s = s.trim();
    if is_url(s) || s.starts_with('.') || s.starts_with('/') {
        let (url, marker) = match s.split_once("; ") {
            Some((u, _)) => (u.trim(), true),
            None => (s, false),
        };
        let name = egg_name(url)
            .or_else(|| python_file_name(&url_file_name(url)).map(|(n, _)| canonical_name(&n)))
            .unwrap_or_else(|| url.to_string());
        let version = python_file_name(&url_file_name(url))
            .map(|(_, v)| v)
            .unwrap_or_default();
        return Ok(Req {
            name,
            version,
            link: Some(url.to_string()),
            marker,
        });
    }
    let (body, marker) = match s.split_once(';') {
        Some((b, _)) => (b.trim(), true),
        None => (s, false),
    };
    // name
    let end = body
        .find(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.'))
        .unwrap_or(body.len());
    let raw_name = &body[..end];
    if raw_name.is_empty()
        || !raw_name.starts_with(|c: char| c.is_ascii_alphanumeric())
        || !raw_name.ends_with(|c: char| c.is_ascii_alphanumeric())
    {
        return Err(format!("Invalid requirement: {s:?}"));
    }
    let mut rest = body[end..].trim_start();
    if let Some(r) = rest.strip_prefix('[') {
        let close = r
            .find(']')
            .ok_or_else(|| format!("Invalid requirement: {s:?}"))?;
        rest = r[close + 1..].trim_start();
    }
    if let Some(url) = rest.strip_prefix('@') {
        let url = url.trim();
        return Ok(Req {
            name: canonical_name(raw_name),
            version: String::new(),
            link: Some(url.to_string()),
            marker,
        });
    }
    let spec = rest.trim();
    let spec = spec
        .strip_prefix('(')
        .and_then(|x| x.strip_suffix(')'))
        .unwrap_or(spec);
    if !spec.is_empty() && verdiff::pep440::SpecifierSet::parse(spec).is_err() {
        return Err(format!("Invalid requirement: {s:?}"));
    }
    let text = spec_text(spec);
    let version = match text.strip_prefix("===").or_else(|| text.strip_prefix("==")) {
        Some(v) if !text.contains(',') && !v.ends_with(".*") => v.to_string(),
        _ => text,
    };
    Ok(Req {
        name: canonical_name(raw_name),
        version,
        link: None,
        marker,
    })
}

/// Read a requirements file.
pub fn parse(bytes: &[u8]) -> Result<Lockfile, ParseError> {
    let text = utf8(bytes)?;
    reject_conflict_markers(text)?;

    // pip-compile annotations: the requirement line each `# via` block follows
    let mut via: BTreeMap<usize, bool> = BTreeMap::new(); // line -> names `-r`
    let mut annotated = false;
    {
        let raw = splitlines(text);
        let mut last_req: Option<usize> = None;
        let mut in_via = false;
        for (k, line) in raw.iter().enumerate() {
            let t = line.trim();
            if let Some(c) = t.strip_prefix('#') {
                let c = c.trim();
                if let Some(v) = c.strip_prefix("via") {
                    annotated = true;
                    in_via = true;
                    if v.trim_start().starts_with("-r ") {
                        if let Some(r) = last_req {
                            via.insert(r, true);
                        }
                    }
                } else if in_via && c.starts_with("-r ") {
                    if let Some(r) = last_req {
                        via.insert(r, true);
                    }
                }
                continue;
            }
            in_via = false;
            let requirement = !t.is_empty()
                && !t.starts_with('-')
                && !raw
                    .get(k.wrapping_sub(1))
                    .is_some_and(|p| p.trim_end().ends_with('\\'));
            if requirement || t.starts_with("-e ") || t.starts_with("--editable") {
                last_req = Some(k + 1);
            }
        }
    }

    struct Line {
        lineno: usize,
        req: Req,
        editable: bool,
        hashes: Vec<(String, Vec<String>)>,
    }
    let mut reqs: Vec<Line> = Vec::new();
    // pip's default index (`--index-url` replaces it, `--no-index` drops it)
    let mut index_url: Option<String> = Some(String::from(PYPI_SIMPLE));
    let mut extra: Vec<String> = Vec::new();
    let mut find_links: Vec<String> = Vec::new();
    let mut no_index = false;
    let mut nested: Vec<String> = Vec::new();
    for (lineno, line) in logical_lines(text) {
        let tokens: Vec<&str> = line.split(' ').collect();
        let cut = tokens
            .iter()
            .position(|t| t.starts_with('-'))
            .unwrap_or(tokens.len());
        let args = tokens[..cut].join(" ");
        let options = tokens[cut..].join(" ");
        let opts = shlex_split(&options)
            .and_then(|o| optparse(&o))
            .map_err(|m| err(format!("line {lineno}: invalid requirement: {line}: {m}")))?;
        if !args.is_empty() || !opts.editables.is_empty() {
            let editable = args.is_empty();
            let req_text = if editable {
                opts.editables[0].clone()
            } else {
                args
            };
            let req = parse_req(&req_text).map_err(|m| err(format!("line {lineno}: {m}")))?;
            reqs.push(Line {
                lineno,
                req,
                editable,
                hashes: if editable { Vec::new() } else { opts.hashes },
            });
            continue;
        }
        if opts.no_index {
            no_index = true;
            index_url = None;
            extra.clear();
        }
        if let Some(u) = opts.index_url {
            if !no_index {
                index_url = Some(u);
                extra.clear();
            }
        }
        if !no_index {
            extra.extend(opts.extra_index_urls);
        }
        if let Some(f) = opts.find_links.into_iter().next() {
            find_links.push(f);
        }
        for r in opts.requirements {
            nested.push(format!("-r {r}"));
        }
        for c in opts.constraints {
            nested.push(format!("-c {c}"));
        }
    }

    let mut notes = Vec::new();
    if !nested.is_empty() {
        notes.push(format!(
            "{} not read: lockdiff compares one file",
            nested.join(", ")
        ));
    }
    if no_index && find_links.is_empty() {
        notes.push(String::from("--no-index: pip uses no index at all"));
    }

    let mut count: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for r in &reqs {
        *count.entry((&r.req.name, &r.req.version)).or_default() += 1;
    }
    let mut alternates = extra.clone();
    alternates.extend(find_links.iter().cloned());
    let mut packages = Vec::with_capacity(reqs.len());
    let mut declared = Vec::new();
    for r in &reqs {
        let base = if r.req.version.is_empty() {
            r.req.name.clone()
        } else {
            format!("{}@{}", r.req.name, r.req.version)
        };
        let id = if count[&(r.req.name.as_str(), r.req.version.as_str())] > 1 {
            format!("{base} (line {})", r.lineno)
        } else {
            base
        };
        let (origin, resolved, alts) = match &r.req.link {
            Some(l) => {
                let lower = l.to_ascii_lowercase();
                let o = if ["git+", "hg+", "svn+", "bzr+"]
                    .iter()
                    .any(|p| lower.starts_with(p))
                {
                    Source::Git
                } else if lower.starts_with("http:")
                    || lower.starts_with("https:")
                    || lower.starts_with("ftp:")
                {
                    Source::Tarball
                } else {
                    Source::Local
                };
                (o, Some(l.clone()), Vec::new())
            }
            None => (Source::Registry, index_url.clone(), alternates.clone()),
        };
        let integrity = if r.hashes.is_empty() {
            None
        } else {
            let mut toks = Vec::new();
            for (alg, ds) in &r.hashes {
                for d in ds {
                    toks.push(format!("{alg}:{d}"));
                }
            }
            Some(toks.join(" "))
        };
        let _ = r.req.marker;
        let _ = r.editable;
        packages.push(Package {
            id: id.clone(),
            name: r.req.name.clone(),
            version: r.req.version.clone(),
            resolved,
            integrity,
            origin: Some(origin),
            alternates: alts,
            ..Package::default()
        });
        let direct = if annotated {
            via.get(&r.lineno).copied().unwrap_or(false)
        } else {
            true
        };
        if direct {
            declared.push(Declared {
                from: String::new(),
                name: r.req.name.clone(),
                spec: String::new(),
                kind: DepKind::Prod,
                resolved_id: Some(id),
            });
        }
    }
    packages.sort_by(|a, b| a.id.cmp(&b.id));

    Ok(Lockfile {
        format: Format::Pip,
        schema: 1,
        packages,
        declared,
        records_direct: true,
        records_install_scripts: false,
        hazards: Vec::new(),
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines() {
        let t = "a==1 \\\n    --hash=sha256:00 \\\n    --hash=sha256:11\n    # via -r req.in\n# c\nb>=2  # note\n";
        let l = logical_lines(t);
        assert_eq!(l.len(), 2);
        assert_eq!(l[0].0, 1);
        assert_eq!(l[0].1, "a==1     --hash=sha256:00     --hash=sha256:11");
        assert_eq!(l[1].1, "b>=2");
    }

    #[test]
    fn options() {
        let o = optparse(&["--hash=sha256:aa".into(), "--ha".into(), "sha256:bb".into()]).unwrap();
        assert_eq!(
            o.hashes,
            alloc::vec![(
                "sha256".to_string(),
                alloc::vec!["aa".to_string(), "bb".to_string()]
            )]
        );
        assert!(optparse(&["--hash=md5:aa".into()]).is_err());
        assert!(optparse(&["--bogus".into()]).is_err());
        let o = optparse(&["-ihttps://x/simple".into()]).unwrap();
        assert_eq!(o.index_url.as_deref(), Some("https://x/simple"));
    }
}
