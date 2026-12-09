//! Where a package comes from: classifying a lockfile's `resolved` value.

use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// Where a package is fetched from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// A registry tarball (`https://<registry>/<name>/-/<name>-<version>.tgz`).
    Registry,
    /// A git repository (`git+ssh://…`, `git+https://…`, `github:user/repo`).
    Git,
    /// A tarball URL that is not in registry form.
    Tarball,
    /// A local file: a `file:` tarball, or a Yarn 2+ `exec:` script.
    Local,
    /// A package from the project's own tree: a symlink (npm workspaces and
    /// directories, `link:`, `portal:`, `workspace:`) or a `file:` directory.
    Link,
    /// Another module's code under this module's name (a Go `replace`
    /// directive that points at a different module path or version).
    Replaced,
    /// Nothing recorded (bundled packages, some npm v1 entries).
    Unknown,
}

impl Source {
    /// Short name used in output.
    pub fn name(self) -> &'static str {
        match self {
            Source::Registry => "registry",
            Source::Git => "git",
            Source::Tarball => "tarball",
            Source::Local => "local",
            Source::Link => "link",
            Source::Replaced => "replaced",
            Source::Unknown => "unknown",
        }
    }
}

/// Registry hosts every npm lockfile may use without a signal.
pub const DEFAULT_REGISTRY_HOSTS: [&str; 2] = ["registry.npmjs.org", "registry.yarnpkg.com"];

/// The two spellings of the crates.io source in `Cargo.lock`.
pub const CRATES_IO_SOURCES: [&str; 2] = [
    "registry+https://github.com/rust-lang/crates.io-index",
    "sparse+https://index.crates.io/",
];

/// The host [`host`] reports for [`CRATES_IO_SOURCES`].
pub const CRATES_IO: &str = "crates.io";

/// PyPI: its index and the host that serves its files.
pub const PYPI_HOSTS: [&str; 2] = ["pypi.org", "files.pythonhosted.org"];

const HOSTED_SHORTCUTS: [(&str, &str); 5] = [
    ("github:", "github.com"),
    ("gitlab:", "gitlab.com"),
    ("bitbucket:", "bitbucket.org"),
    ("gist:", "gist.github.com"),
    ("sourcehut:", "git.sr.ht"),
];

fn is_git(r: &str) -> bool {
    r.starts_with("git+")
        || r.starts_with("git://")
        || r.starts_with("git@")
        || HOSTED_SHORTCUTS.iter().any(|(p, _)| r.starts_with(p))
}

fn is_http(r: &str) -> bool {
    let l = r.as_bytes();
    (l.len() >= 7 && l[..7].eq_ignore_ascii_case(b"http://"))
        || (l.len() >= 8 && l[..8].eq_ignore_ascii_case(b"https://"))
}

/// Classify a `resolved` value (for Yarn 2+, the locator's reference:
/// `npm:1.0.0` is the registry, `workspace:` a link, `link:`, `portal:` and
/// `exec:` local, an `https://…/repo.git#commit=…` URL git).
pub fn classify(resolved: Option<&str>) -> Source {
    let Some(r) = resolved else {
        return Source::Unknown;
    };
    if r.is_empty() {
        return Source::Unknown;
    }
    if r.starts_with("npm:") {
        return Source::Registry;
    }
    if r.starts_with("workspace:") || r.starts_with("link:") || r.starts_with("portal:") {
        return Source::Link;
    }
    if let Some(path) = r.strip_prefix("file:") {
        // Yarn 2+ appends `#<path>::hash=…&locator=…`, Yarn 1 `#<sha1>`
        let end = path.find(['#', '?']).unwrap_or(path.len());
        let path = &path[..path[..end].find("::").unwrap_or(end)];
        let p = path.trim_end_matches('/').to_ascii_lowercase();
        let archive = [".tgz", ".tar.gz", ".tar", ".tar.bz2", ".tar.xz", ".zip"]
            .iter()
            .any(|x| p.ends_with(x));
        return if archive { Source::Local } else { Source::Link };
    }
    if r.starts_with("exec:") {
        return Source::Local;
    }
    if is_git(r) {
        return Source::Git;
    }
    if is_http(r) && r.split('#').next().unwrap_or(r).ends_with(".git") {
        return Source::Git;
    }
    if is_http(r) {
        if registry_tarball(r).is_some() || is_registry_download(r) {
            return Source::Registry;
        }
        return Source::Tarball;
    }
    if r.starts_with('.') || r.starts_with('/') || !r.contains(':') {
        return Source::Local;
    }
    Source::Unknown
}

/// The same git commit however a package manager spells it, for comparing
/// sources across lockfile formats: `git+ssh://git@github.com/u/r.git#c` (npm,
/// pnpm 8), `git+https://github.com/u/r.git#c` (Yarn 1, pnpm 10) and
/// `https://github.com/u/r.git#commit=c` (Yarn 2+) are one
/// `git:github.com/u/r#c`. Anything else is returned as it is.
pub fn source_key(resolved: &str) -> String {
    if classify(Some(resolved)) != Source::Git {
        return resolved.to_string();
    }
    let url = resolved.strip_prefix("git+").unwrap_or(resolved);
    let (url, frag) = url.split_once('#').unwrap_or((url, ""));
    let Ok(u) = urlguard::Url::parse(url) else {
        return resolved.to_string();
    };
    let host = u.hostname();
    if host.is_empty() {
        return resolved.to_string();
    }
    let path = u.pathname();
    let path = path.strip_suffix(".git").unwrap_or(&path);
    // Yarn 2+: `commit=<sha>` among `&`-separated parameters
    let commit = frag
        .split('&')
        .find_map(|p| p.strip_prefix("commit="))
        .unwrap_or(if frag.contains('=') { "" } else { frag });
    alloc::format!("git:{host}{path}#{commit}")
}

/// GitHub Packages serves npm tarballs at `https://npm.pkg.github.com/download/…`.
fn is_registry_download(r: &str) -> bool {
    match host(r) {
        Some(h) => h == "npm.pkg.github.com",
        None => false,
    }
}

/// The host a `resolved` value fetches from: the WHATWG URL host for URLs
/// (so `https://registry.npmjs.org@evil.example/…` is `evil.example`), the
/// host of an scp-style `git@host:path`, and the service host of a hosted git
/// shortcut (`github:u/r` is `github.com`). `None` for local paths.
pub fn host(resolved: &str) -> Option<String> {
    // Cargo names crates.io by its index, a git repository on github.com or
    // the sparse index; both are the crates.io registry.
    if CRATES_IO_SOURCES.contains(&resolved) {
        return Some(String::from(CRATES_IO));
    }
    for (prefix, h) in HOSTED_SHORTCUTS {
        if resolved.starts_with(prefix) {
            return Some(h.to_string());
        }
    }
    if let Some(rest) = resolved.strip_prefix("git@") {
        let h = rest.split([':', '/']).next().unwrap_or("");
        return if h.is_empty() {
            None
        } else {
            Some(h.to_ascii_lowercase())
        };
    }
    if resolved.starts_with("file:") {
        return None;
    }
    let u = urlguard::Url::parse(resolved).ok()?;
    let h = u.hostname();
    if h.is_empty() { None } else { Some(h) }
}

/// The URL scheme (`https`, `http`, `git+ssh`, …) of a URL-shaped value.
pub fn scheme(resolved: &str) -> Option<String> {
    let i = resolved.find(':')?;
    let s = &resolved[..i];
    if !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'-' || b == b'.')
    {
        Some(s.to_ascii_lowercase())
    } else {
        None
    }
}

/// For a registry-form tarball URL, the package name and version its path
/// names: `/<name>/-/<name>-<version>.tgz`, `/@scope/name/-/name-<version>.tgz`,
/// `/@scope%2fname/-/…`, registries mounted below the root, and GitLab's
/// `/-/@scope/name-<version>.tgz`. The version is node-semver normalized
/// (`v` and build metadata dropped). This is the pattern npm's own
/// `version-from-tgz` recognizes.
pub fn registry_tarball(resolved: &str) -> Option<(String, String)> {
    if !is_http(resolved) {
        return None;
    }
    let u = urlguard::Url::parse(resolved).ok()?;
    let path = u.pathname();
    let path = path.strip_prefix('/').unwrap_or(&path);
    let base = path.rsplit('/').next()?;
    if !base.ends_with(".tgz") {
        return None;
    }
    let parts: Vec<&str> = path.split("/-/").collect();
    if parts.len() < 2 {
        return None;
    }
    let after = parts[parts.len() - 1];
    let pre = parts[parts.len() - 2];
    if after != base
        && !(after.starts_with('@') && after.split_once('/').map(|x| x.1) == Some(base))
    {
        return None;
    }
    let segs = split_slash_or_2f(pre);
    let project = *segs.last()?;
    let scope = if segs.len() >= 2 {
        Some(segs[segs.len() - 2])
    } else {
        None
    };
    let rest = base.strip_prefix(project)?.strip_prefix('-')?;
    let ver = &rest[..rest.len() - 4];
    let v = normalized_semver(ver)?;
    let name = match scope {
        Some(s) if s.starts_with('@') => {
            let mut n = String::from(s);
            n.push('/');
            n.push_str(project);
            n
        }
        _ => project.to_string(),
    };
    Some((name, v))
}

fn split_slash_or_2f(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let b = s.as_bytes();
    let mut start = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'/' {
            out.push(&s[start..i]);
            i += 1;
            start = i;
        } else if b[i] == b'%' && i + 2 < b.len() && b[i + 1] == b'2' && (b[i + 2] | 0x20) == b'f' {
            out.push(&s[start..i]);
            i += 3;
            start = i;
        } else {
            i += 1;
        }
    }
    out.push(&s[start..]);
    out
}

/// node-semver's `parse(v).version`: strict SemVer with an optional leading
/// `v`, printed without build metadata. `None` if not a valid version.
pub fn normalized_semver(v: &str) -> Option<String> {
    let s = verdiff::parse(v)?;
    let mut out = alloc::format!("{}.{}.{}", s.major, s.minor, s.patch);
    if !s.pre.is_empty() {
        out.push('-');
        out.push_str(&s.pre.join("."));
    }
    Some(out)
}

/// `(algorithm, digest)` pairs of a whitespace-separated hash list whose
/// tokens are `algorithm<sep>digest` (npm SRI `sha512-… sha1-…` uses `-`, its
/// options after `?` dropped; Cargo, Python and Go hashes are written
/// `sha256:…`, `h1:…`).
///
/// With `sep` `-` (the npm, yarn and pnpm family) a Yarn 2+ checksum
/// (`<cacheKey>/<hex>`, or bare hex from old lockfiles) is one digest whose
/// algorithm is `yarn:<cacheKey>`: the cache key names the archive format the
/// hash is over, so checksums under different keys are not comparable.
pub fn digests(s: &str, sep: char) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for tok in s.split_ascii_whitespace() {
        if sep == '-' {
            let sri = tok.split_once('-').is_some_and(|(alg, _)| {
                (alg.starts_with("sha") || alg == "md5")
                    && alg.bytes().all(|b| b.is_ascii_alphanumeric())
            });
            if !sri {
                match tok.rsplit_once('/') {
                    Some((key, hex))
                        if !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()) =>
                    {
                        out.push((alloc::format!("yarn:{key}"), hex.to_ascii_lowercase()));
                        continue;
                    }
                    None if tok.bytes().all(|b| b.is_ascii_hexdigit()) => {
                        out.push((String::from("yarn:"), tok.to_ascii_lowercase()));
                        continue;
                    }
                    _ => {}
                }
            }
        }
        if let Some((alg, rest)) = tok.split_once(sep) {
            let digest = rest.split('?').next().unwrap_or("");
            if !alg.is_empty() && !digest.is_empty() {
                out.push((alg.to_ascii_lowercase(), digest.to_string()));
            }
        }
    }
    out
}

/// Whether two hash lists name different content.
///
/// npm (`sep` `-`): some algorithm present in both has a different digest.
/// The other formats (`sep` `:`) may list several acceptable digests per
/// algorithm (pip accepts any `--hash` of a requirement): the content changed
/// when, for an algorithm in both, the old and new digest sets differ and
/// neither contains the other. A list that only gains digests (a wheel for a
/// new platform) or only loses some is not a change of content.
pub fn hashes_differ(x: &str, y: &str, sep: char) -> bool {
    let dx = digests(x, sep);
    let dy = digests(y, sep);
    if sep == '-' {
        return dx
            .iter()
            .any(|(alg, d)| dy.iter().any(|(alg2, d2)| alg == alg2 && d != d2));
    }
    for (alg, _) in &dx {
        let a: Vec<&str> = dx
            .iter()
            .filter(|(g, _)| g == alg)
            .map(|(_, d)| d.as_str())
            .collect();
        let b: Vec<&str> = dy
            .iter()
            .filter(|(g, _)| g == alg)
            .map(|(_, d)| d.as_str())
            .collect();
        if b.is_empty() {
            continue;
        }
        let a_in_b = a.iter().all(|d| b.contains(d));
        let b_in_a = b.iter().all(|d| a.contains(d));
        if !a_in_b && !b_in_a {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tarball_names() {
        let t = |u: &str| registry_tarball(u).map(|(a, b)| alloc::format!("{a}@{b}"));
        assert_eq!(
            t("https://registry.npmjs.org/ms/-/ms-2.1.3.tgz").as_deref(),
            Some("ms@2.1.3")
        );
        assert_eq!(
            t("https://registry.npmjs.org/@babel/core/-/core-7.0.0.tgz").as_deref(),
            Some("@babel/core@7.0.0")
        );
        assert_eq!(
            t("https://registry.yarnpkg.com/@babel%2fcore/-/core-7.0.0.tgz").as_deref(),
            Some("@babel/core@7.0.0")
        );
        assert_eq!(
            t("https://r.example/api/npm/npm/a-b/-/a-b-1.0.0-rc.1.tgz").as_deref(),
            Some("a-b@1.0.0-rc.1")
        );
        assert_eq!(
            t("https://gitlab.example/api/v4/projects/1/packages/npm/@s/p/-/@s/p-1.2.3.tgz")
                .as_deref(),
            Some("@s/p@1.2.3")
        );
        assert_eq!(t("https://registry.npmjs.org/ms/-/ms-latest.tgz"), None);
        assert_eq!(t("https://example.com/ms-2.1.3.tgz"), None);
    }

    #[test]
    fn hosts() {
        assert_eq!(
            host("https://registry.npmjs.org@evil.example/ms/-/ms-1.0.0.tgz").as_deref(),
            Some("evil.example")
        );
        assert_eq!(
            host("https://REGISTRY.npmjs.org/x").as_deref(),
            Some("registry.npmjs.org")
        );
        assert_eq!(
            host("git+ssh://git@github.com/u/r.git#abc").as_deref(),
            Some("github.com")
        );
        assert_eq!(
            host("git@github.com:u/r.git").as_deref(),
            Some("github.com")
        );
        assert_eq!(host("github:u/r#abc").as_deref(), Some("github.com"));
        assert_eq!(host("file:../x"), None);
    }

    #[test]
    fn sources() {
        assert_eq!(
            classify(Some("https://registry.npmjs.org/ms/-/ms-2.1.3.tgz")),
            Source::Registry
        );
        assert_eq!(
            classify(Some("https://codeload.github.com/u/r/tar.gz/abc")),
            Source::Tarball
        );
        assert_eq!(
            classify(Some("git+ssh://git@github.com/u/r.git#abc")),
            Source::Git
        );
        assert_eq!(classify(Some("file:vendor/x-1.0.0.tgz")), Source::Local);
        assert_eq!(classify(None), Source::Unknown);
        assert_eq!(classify(Some("npm:2.1.3")), Source::Registry);
        assert_eq!(classify(Some("workspace:packages/a")), Source::Link);
        assert_eq!(
            classify(Some("https://github.com/u/r.git#commit=abc")),
            Source::Git
        );
        assert_eq!(
            classify(Some("portal:../x::locator=a%40workspace%3A.")),
            Source::Link
        );
        assert_eq!(classify(Some("file:local")), Source::Link);
        assert_eq!(
            classify(Some(
                "file:./local#./local::hash=84c23b&locator=f%40workspace%3A."
            )),
            Source::Link
        );
        assert_eq!(
            classify(Some(
                "file:./vendor/x-1.0.0.tgz#./vendor/x-1.0.0.tgz::hash=48dab2&locator=f%40workspace%3A."
            )),
            Source::Local
        );
        assert_eq!(
            classify(Some(
                "file:./vendor/x-1.0.0.tgz#0ec073680b6ef7043435f53f7136ad5ad50e9205"
            )),
            Source::Local
        );
        assert_eq!(classify(Some("exec:./gen.js")), Source::Local);
        assert_eq!(
            classify(Some("patch:ms@npm%3A2.1.3#./p.patch")),
            Source::Unknown
        );
    }

    #[test]
    fn source_keys() {
        use alloc::format;
        let c = "a9ee72ebc8fe3975f1b0c7aeb3a8f2a806a432eb";
        let want = format!("git:github.com/isaacs/abbrev-js#{c}");
        for r in [
            format!("git+ssh://git@github.com/isaacs/abbrev-js.git#{c}"),
            format!("git+https://github.com/isaacs/abbrev-js.git#{c}"),
            format!("https://github.com/isaacs/abbrev-js.git#commit={c}"),
        ] {
            assert_eq!(source_key(&r), want, "{r}");
        }
        assert_ne!(
            source_key(&format!(
                "git+https://evil.example/isaacs/abbrev-js.git#{c}"
            )),
            want
        );
        assert_eq!(
            source_key("https://r.example/x/-/x-1.0.0.tgz"),
            "https://r.example/x/-/x-1.0.0.tgz"
        );
    }

    #[test]
    fn sri_and_yarn_digests() {
        assert_eq!(
            digests("sha512-ab/c+d== sha1-xyz", '-'),
            [
                (String::from("sha512"), String::from("ab/c+d==")),
                (String::from("sha1"), String::from("xyz"))
            ]
        );
        assert_eq!(
            digests("10c0/ABCdef", '-'),
            [(String::from("yarn:10c0"), String::from("abcdef"))]
        );
        assert_eq!(
            digests("abcdef01", '-'),
            [(String::from("yarn:"), String::from("abcdef01"))]
        );
    }
}
