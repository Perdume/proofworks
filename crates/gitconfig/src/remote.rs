//! A remote's URLs as git computes them: `url.<base>.insteadOf` and
//! `url.<base>.pushInsteadOf` rewriting (`alias_url` in git's remote.c)
//! and the fetch and push URLs of a remote (`git remote get-url --all`,
//! `git remote get-url --push --all`, `git ls-remote --get-url`), measured
//! against git 2.43 and 2.52.0 on 20,000 random cases each
//! (research/gitconfig/insteadof).
//!
//! git's rules:
//!
//! - A rule rewrites a URL that starts with its prefix (byte for byte, case
//!   included) into its base followed by the rest of the URL. The longest
//!   matching prefix wins; among equal ones, the first base git met, then
//!   the first prefix of that base. A URL is rewritten once: the result is
//!   not matched again.
//! - An empty prefix matches every URL: `[url "git@github.com:"]
//!   insteadOf =` sends every fetch, clone and push there.
//! - Fetch URLs go through `insteadOf`. Push URLs are the `pushurl` lines,
//!   rewritten with `insteadOf`; when there are none, the fetch URLs, each
//!   rewritten with `pushInsteadOf` if a prefix matches, else with
//!   `insteadOf`.
//! - A remote with no URL at all (only other settings) takes its name for
//!   one.
//! - An empty `url` or `pushurl` value clears the list before it on git
//!   2.46 and later ([`EmptyUrl::Resets`]); older git keeps it as a URL.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::Config;

/// A setting with no `=` that git dies on while reading remotes
/// (`fatal: missing value for 'url.x.insteadof'`): `url.<base>.insteadOf`,
/// `url.<base>.pushInsteadOf`, `remote.<name>.url` or `.pushurl`, in any
/// remote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissingValue {
    /// The key as git names it (`url.x.insteadof`).
    pub key: Vec<u8>,
}

/// What an empty `remote.<name>.url` or `pushurl` value does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EmptyUrl {
    /// git 2.46 and later: it clears the URLs before it.
    #[default]
    Resets,
    /// git 2.45 and earlier: it is a URL, the empty string.
    Kept,
}

/// The rewrite rules of a configuration, in git's order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rewrites {
    fetch: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
    push: Vec<(Vec<u8>, Vec<Vec<u8>>)>,
}

fn add(rules: &mut Vec<(Vec<u8>, Vec<Vec<u8>>)>, base: &[u8], prefix: &[u8]) {
    match rules.iter_mut().find(|(b, _)| b == base) {
        Some((_, p)) => p.push(prefix.to_vec()),
        None => rules.push((base.to_vec(), alloc::vec![prefix.to_vec()])),
    }
}

/// The rule that rewrites `url`: its base and prefix.
fn winner<'r>(rules: &'r [(Vec<u8>, Vec<Vec<u8>>)], url: &[u8]) -> Option<(&'r [u8], &'r [u8])> {
    let mut best: Option<(&[u8], &[u8])> = None;
    for (base, prefixes) in rules {
        for p in prefixes {
            if url.starts_with(p) && best.is_none_or(|(_, b)| b.len() < p.len()) {
                best = Some((base, p));
            }
        }
    }
    best
}

fn alias(rules: &[(Vec<u8>, Vec<Vec<u8>>)], url: &[u8]) -> Option<Vec<u8>> {
    let (base, prefix) = winner(rules, url)?;
    let mut out = base.to_vec();
    out.extend_from_slice(&url[prefix.len()..]);
    Some(out)
}

/// git's key for an entry, for [`MissingValue`].
fn key_of(e: &crate::Entry) -> Vec<u8> {
    e.key().to_vec()
}

impl Rewrites {
    /// The `url.<base>.insteadOf` and `url.<base>.pushInsteadOf` rules in
    /// `cfg`. A `[url]` section without a base is ignored, as git does.
    ///
    /// ```
    /// use gitconfig::{parse, remote::Rewrites};
    /// let cfg = parse(b"[url \"git@github.com:\"]\n\tinsteadOf = https://github.com/\n").unwrap();
    /// let r = Rewrites::new(&cfg).unwrap();
    /// assert_eq!(
    ///     r.rewrite(b"https://github.com/o/r").as_deref(),
    ///     Some(&b"git@github.com:o/r"[..])
    /// );
    /// assert_eq!(r.rewrite(b"https://gitlab.com/o/r"), None);
    /// ```
    pub fn new(cfg: &Config) -> Result<Rewrites, MissingValue> {
        let mut r = Rewrites::default();
        for e in cfg.entries() {
            let (b"url", Some(base)) = (e.section(), e.subsection()) else {
                continue;
            };
            let rules = match e.name() {
                b"insteadof" => &mut r.fetch,
                b"pushinsteadof" => &mut r.push,
                _ => continue,
            };
            let Some(prefix) = e.value() else {
                return Err(MissingValue { key: key_of(e) });
            };
            add(rules, base, prefix);
        }
        Ok(r)
    }

    /// `url` rewritten by `insteadOf`, or `None` when no rule matches.
    pub fn rewrite(&self, url: &[u8]) -> Option<Vec<u8>> {
        alias(&self.fetch, url)
    }

    /// `url` rewritten by `pushInsteadOf`, or `None` when no rule matches.
    pub fn rewrite_push(&self, url: &[u8]) -> Option<Vec<u8>> {
        alias(&self.push, url)
    }

    /// The rule [`rewrite`](Self::rewrite) (`push` false) or
    /// [`rewrite_push`](Self::rewrite_push) (`push` true) applies to `url`:
    /// its base and the prefix that matched, or `None` when no rule
    /// matches. The first `url.<base>.insteadOf` (or `pushInsteadOf`)
    /// entry with that base and that prefix is the one that decided.
    ///
    /// ```
    /// use gitconfig::{parse, remote::Rewrites};
    /// let cfg = parse(
    ///     b"[url \"git@github.com:\"]\n\tinsteadOf = https://github.com/\n\
    ///       [url \"git@github.com:corp/\"]\n\tinsteadOf = https://github.com/corp/\n",
    /// )
    /// .unwrap();
    /// let r = Rewrites::new(&cfg).unwrap();
    /// assert_eq!(
    ///     r.rule(b"https://github.com/corp/x", false),
    ///     Some((&b"git@github.com:corp/"[..], &b"https://github.com/corp/"[..]))
    /// );
    /// assert_eq!(r.rule(b"https://github.com/corp/x", true), None);
    /// ```
    pub fn rule(&self, url: &[u8], push: bool) -> Option<(&[u8], &[u8])> {
        winner(if push { &self.push } else { &self.fetch }, url)
    }

    /// The rules: each base with its prefixes, `insteadOf` when `push` is
    /// false, else `pushInsteadOf`, in git's order.
    pub fn rules(&self, push: bool) -> &[(Vec<u8>, Vec<Vec<u8>>)] {
        if push { &self.push } else { &self.fetch }
    }
}

/// A remote's URLs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Remote {
    /// The fetch URLs (`git remote get-url --all`).
    pub urls: Vec<Vec<u8>>,
    /// The push URLs (`git remote get-url --push --all`).
    pub push_urls: Vec<Vec<u8>>,
}

fn add_url(list: &mut Vec<Vec<u8>>, url: Vec<u8>, empty: EmptyUrl) {
    if url.is_empty() && empty == EmptyUrl::Resets {
        list.clear();
    } else {
        list.push(url);
    }
}

/// The URLs of the remote `name` (a remote git knows, or any name or URL,
/// which git takes for the URL), as `git remote get-url` prints them. `None`
/// when git finds none (`error: No such remote`; for a name no setting
/// mentions, `git remote get-url` says so too, while `git fetch NAME`
/// takes the name for a URL: see [`fetch_url`]).
///
/// ```
/// use gitconfig::{parse, remote::{remote, EmptyUrl}};
/// let cfg = parse(
///     b"[url \"git@github.com:\"]\n\tpushInsteadOf = https://github.com/\n\
///       [remote \"origin\"]\n\turl = https://github.com/o/r\n",
/// )
/// .unwrap();
/// let r = remote(&cfg, b"origin", EmptyUrl::Resets).unwrap().unwrap();
/// assert_eq!(r.urls, [b"https://github.com/o/r".to_vec()]);
/// assert_eq!(r.push_urls, [b"git@github.com:o/r".to_vec()]);
/// ```
pub fn remote(cfg: &Config, name: &[u8], empty: EmptyUrl) -> Result<Option<Remote>, MissingValue> {
    check_remotes(cfg)?;
    let rewrites = Rewrites::new(cfg)?;
    let (mut urls, mut push, mut configured) = (Vec::new(), Vec::new(), false);
    for e in cfg.entries() {
        if (e.section(), e.subsection()) != (b"remote", Some(name)) || name.first() == Some(&b'/') {
            continue;
        }
        configured = true;
        match (e.name(), e.value()) {
            (b"url", Some(v)) => add_url(&mut urls, v.to_vec(), empty),
            (b"pushurl", Some(v)) => add_url(&mut push, v.to_vec(), empty),
            _ => {}
        }
    }
    // alias_all_urls
    for p in push.iter_mut() {
        if let Some(a) = rewrites.rewrite(p) {
            *p = a;
        }
    }
    let push_aliases = push.is_empty();
    for u in urls.iter_mut() {
        if push_aliases {
            if let Some(a) = rewrites.rewrite_push(u) {
                add_url(&mut push, a, empty);
            }
        }
        if let Some(a) = rewrites.rewrite(u) {
            *u = a;
        }
    }
    if !configured {
        return Ok(None);
    }
    // A remote without a URL takes its name (add_url_alias).
    if urls.is_empty() {
        add_url(
            &mut urls,
            rewrites.rewrite(name).unwrap_or_else(|| name.to_vec()),
            empty,
        );
        if let Some(a) = rewrites.rewrite_push(name) {
            add_url(&mut push, a, empty);
        }
    }
    if urls.is_empty() {
        return Ok(None);
    }
    let push_urls = if push.is_empty() { urls.clone() } else { push };
    Ok(Some(Remote { urls, push_urls }))
}

/// git reads every remote's settings and dies on a `url` or `pushurl`
/// with no value in any of them (remote names that start with `/` are
/// skipped with a warning).
fn check_remotes(cfg: &Config) -> Result<(), MissingValue> {
    for e in cfg.entries().iter().filter(|e| e.value().is_none()) {
        let dies = match (e.section(), e.subsection(), e.name()) {
            (b"url", Some(_), b"insteadof" | b"pushinsteadof") => true,
            (b"remote", Some(sub), b"url" | b"pushurl") => sub.first() != Some(&b'/'),
            _ => false,
        };
        if dies {
            return Err(MissingValue { key: key_of(e) });
        }
    }
    Ok(())
}

/// The URL `git fetch URL` and `git ls-remote --get-url URL` use for a URL
/// that is not a remote's name: `url` rewritten by `insteadOf`. `None`
/// when the rewrite is empty (git: "bad repository").
pub fn fetch_url(
    cfg: &Config,
    url: &[u8],
    empty: EmptyUrl,
) -> Result<Option<Vec<u8>>, MissingValue> {
    check_remotes(cfg)?;
    let rewrites = Rewrites::new(cfg)?;
    let u = rewrites.rewrite(url).unwrap_or_else(|| url.to_vec());
    Ok((!u.is_empty() || empty == EmptyUrl::Kept).then_some(u))
}

/// Rules git never applies: an `insteadOf` (or `pushInsteadOf`) prefix
/// that another base has too, where git met that other base first (equal
/// prefixes go to the base git met first, whatever the order of the
/// lines). Each is the index in `entries` of the rule git never applies
/// and of the rule that wins. Repeats under one base are not reported.
///
/// ```
/// use gitconfig::{parse, remote::shadowed_rules};
/// let cfg = parse(
///     b"[url \"git@github.com:\"]\n\tinsteadOf = https://github.com/\n\
///       [url \"https://github.com/\"]\n\tinsteadOf = https://github.com/\n",
/// )
/// .unwrap();
/// assert_eq!(shadowed_rules(cfg.entries()), [(1, 0)]);
/// ```
pub fn shadowed_rules(entries: &[crate::Entry]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for name in [&b"insteadof"[..], b"pushinsteadof"] {
        // (index, base, prefix) of each rule, and each base's place in
        // git's order (the order it first appears in).
        let mut rules: Vec<(usize, &[u8], &[u8])> = Vec::new();
        let mut rank: BTreeMap<&[u8], usize> = BTreeMap::new();
        for (i, e) in entries.iter().enumerate() {
            let (b"url", Some(base), n, Some(prefix)) =
                (e.section(), e.subsection(), e.name(), e.value())
            else {
                continue;
            };
            if n != name {
                continue;
            }
            let next = rank.len();
            rank.entry(base).or_insert(next);
            rules.push((i, base, prefix));
        }
        // Each prefix's winner: the rule of the earliest base, then the
        // earliest line, as (rank, index, base).
        let mut winners: BTreeMap<&[u8], (usize, usize, &[u8])> = BTreeMap::new();
        for &(j, base, prefix) in &rules {
            let key = (rank[base], j, base);
            winners
                .entry(prefix)
                .and_modify(|w| {
                    if (key.0, key.1) < (w.0, w.1) {
                        *w = key;
                    }
                })
                .or_insert(key);
        }
        for &(i, base, prefix) in &rules {
            let (_, j, b) = winners[prefix];
            if b != base {
                out.push((i, j));
            }
        }
    }
    out.sort();
    out
}
