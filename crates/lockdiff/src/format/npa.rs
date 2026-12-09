//! The part of `npm-package-arg` and `hosted-git-info` that npm needs to read
//! a lockfileVersion 1 entry, whose `version` field may hold a version, an
//! `npm:` alias, a git URL, a `file:` path or a tarball URL.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

/// What a specifier names (npm-package-arg `type`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spec {
    /// `npm:<name>@<spec>`
    Alias { name: String, sub: String },
    /// A git repository; `resolved` is npm's `consistentResolve` form.
    Git { resolved: String },
    /// A tarball on disk (`file:x.tgz`); path relative to the project root.
    File { path: String },
    /// A directory (`file:packages/x`); path relative to the project root.
    Directory { path: String },
    /// A tarball URL.
    Remote { url: String },
    /// An exact version (registry).
    Version(String),
    /// A range (registry).
    Range(String),
    /// A dist-tag (registry).
    Tag(String),
}

impl Spec {
    /// npm-package-arg's `registry` flag.
    pub fn registry(&self) -> bool {
        matches!(
            self,
            Spec::Alias { .. } | Spec::Version(_) | Spec::Range(_) | Spec::Tag(_)
        )
    }
}

fn is_posix_file(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    b[0] == b'.'
        || b[0] == b'/'
        || s.starts_with("~/")
        || (b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
}

fn is_file_type(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.ends_with(".tgz") || l.ends_with(".tar.gz") || l.ends_with(".tar")
}

fn is_url(s: &str) -> bool {
    // /^(?:git[+])?[a-z]+:/i
    let b = s.as_bytes();
    let mut i = 0;
    if b.len() >= 4 && b[..4].eq_ignore_ascii_case(b"git+") {
        i = 4;
    }
    let start = i;
    while i < b.len() && b[i].is_ascii_alphabetic() {
        i += 1;
    }
    i > start && i < b.len() && b[i] == b':'
}

/// npm-package-arg `resolve(name, spec, root)` for the spec kinds a lockfile
/// holds. `None` where npa would throw.
pub fn resolve(spec: &str) -> Option<Spec> {
    let lower = spec.to_ascii_lowercase();
    if lower.starts_with("file:") || is_posix_file(spec) {
        return Some(from_file(spec));
    }
    if lower.starts_with("npm:") {
        let rest = &spec[4..];
        // name@spec, where a scoped name starts with '@'
        let at = if let Some(r) = rest.strip_prefix('@') {
            r.find('@').map(|i| i + 1)
        } else {
            rest.find('@')
        };
        let (name, sub) = match at {
            Some(i) => (&rest[..i], &rest[i + 1..]),
            None => (rest, ""),
        };
        return Some(Spec::Alias {
            name: name.to_string(),
            sub: sub.trim().to_string(),
        });
    }
    if let Some(h) = Hosted::from_url(spec) {
        return Some(Spec::Git {
            resolved: h.consistent(),
        });
    }
    if is_url(spec) {
        return from_url(spec);
    }
    if spec.contains('/') || is_file_type(spec) {
        return Some(from_file(spec));
    }
    let t = spec.trim();
    if t.is_empty() || t == "*" {
        return Some(Spec::Range(t.to_string()));
    }
    if crate::source::normalized_semver(t).is_some() {
        return Some(Spec::Version(t.to_string()));
    }
    if semverreq::valid_range(t) {
        return Some(Spec::Range(t.to_string()));
    }
    Some(Spec::Tag(t.to_string()))
}

fn from_file(spec: &str) -> Spec {
    let mut p = spec;
    if p.get(..5).is_some_and(|x| x.eq_ignore_ascii_case("file:")) {
        p = &p[5..];
        // file:// URLs and file:/abs keep their absolute path; strip the
        // extra slashes of file:/// the way npa does.
        while p.starts_with("//") {
            p = &p[1..];
        }
    }
    let path = normalize(p);
    if is_file_type(spec) {
        Spec::File { path }
    } else {
        Spec::Directory { path }
    }
}

fn from_url(spec: &str) -> Option<Spec> {
    let lower = spec.to_ascii_lowercase();
    let scheme = &lower[..lower.find(':')?];
    match scheme {
        // consistentResolve keeps a non-hosted git spec as written (saveSpec)
        "git" | "git+http" | "git+https" | "git+rsync" | "git+ftp" | "git+file" | "git+ssh" => {
            Some(Spec::Git {
                resolved: spec.to_string(),
            })
        }
        "http" | "https" => {
            urlguard::Url::parse(spec).ok()?;
            Some(Spec::Remote {
                url: spec.to_string(),
            })
        }
        _ => None,
    }
}

/// Normalize a `/`-separated path relative to the project root: drop `.`
/// and empty segments, fold `..` (keeping leading `..` that leave the root).
pub fn normalize(p: &str) -> String {
    let abs = p.starts_with('/');
    let mut out: Vec<&str> = Vec::new();
    for seg in p.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                if matches!(out.last(), Some(s) if *s != "..") {
                    out.pop();
                } else if !abs {
                    out.push("..");
                }
            }
            s => out.push(s),
        }
    }
    let j = out.join("/");
    if abs { format!("/{j}") } else { j }
}

/// `path.relative(from, to)` for root-relative `/`-separated paths.
pub fn relpath(from: &str, to: &str) -> String {
    let f: Vec<&str> = from.split('/').filter(|s| !s.is_empty()).collect();
    let t: Vec<&str> = to.split('/').filter(|s| !s.is_empty()).collect();
    let mut i = 0;
    while i < f.len() && i < t.len() && f[i] == t[i] {
        i += 1;
    }
    let mut parts: Vec<&str> = alloc::vec![".."; f.len() - i];
    parts.extend_from_slice(&t[i..]);
    parts.join("/")
}

/// A repository on a host `hosted-git-info` knows (GitHub, GitLab, Bitbucket).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hosted {
    domain: &'static str,
    user: String,
    project: String,
    committish: String,
    auth: String,
    https_default: bool,
}

const HOSTS: [(&str, &str); 3] = [
    ("github", "github.com"),
    ("gitlab", "gitlab.com"),
    ("bitbucket", "bitbucket.org"),
];

fn domain_of(host: &str) -> Option<&'static str> {
    let h = host.strip_prefix("www.").unwrap_or(host);
    HOSTS.iter().find(|(_, d)| *d == h).map(|(_, d)| *d)
}

fn decode_committish(s: &str) -> String {
    String::from_utf8_lossy(&urlguard::percent::decode(s.as_bytes())).into_owned()
}

impl Hosted {
    /// `hosted-git-info` `fromUrl` for GitHub, GitLab and Bitbucket.
    pub fn from_url(spec: &str) -> Option<Hosted> {
        let (body, committish) = match spec.split_once('#') {
            Some((b, c)) => (b, decode_committish(c)),
            None => (spec, String::new()),
        };
        // provider shortcuts: github:user/project
        for (p, d) in HOSTS {
            if let Some(rest) = body.strip_prefix(p).and_then(|r| r.strip_prefix(':')) {
                let (user, project) = rest.split_once('/')?;
                if user.is_empty() || project.is_empty() || project.contains('/') {
                    return None;
                }
                return Some(Hosted {
                    domain: d,
                    user: user.to_string(),
                    project: project.strip_suffix(".git").unwrap_or(project).to_string(),
                    committish,
                    auth: String::new(),
                    https_default: false,
                });
            }
        }
        // GitHub shorthand: user/project
        if is_github_shorthand(spec) {
            let (user, project) = body.split_once('/')?;
            return Some(Hosted {
                domain: "github.com",
                user: user.to_string(),
                project: project.strip_suffix(".git").unwrap_or(project).to_string(),
                committish,
                auth: String::new(),
                https_default: false,
            });
        }
        // scp-like git@host:user/project
        if let Some(rest) = body.strip_prefix("git@") {
            let (host, path) = rest.split_once(':')?;
            let domain = domain_of(&host.to_ascii_lowercase())?;
            return Self::from_path(domain, path, committish, String::new(), false);
        }
        let lower = body.to_ascii_lowercase();
        let scheme = &lower[..lower.find(':')?];
        let (https_default, allows_auth) = match scheme {
            "git+ssh" | "ssh" => (false, false),
            "git+https" | "https" => (true, true),
            "git" | "http" | "git+http" => (false, true),
            _ => return None,
        };
        // git+ssh://git@host:user/project (scp inside a URL)
        if scheme == "git+ssh" || scheme == "ssh" {
            let after = body[scheme.len()..].strip_prefix("://").unwrap_or("");
            if let Some((hostpart, path)) = after.split_once(':') {
                if !path.starts_with(|c: char| c.is_ascii_digit()) && !hostpart.contains('/') {
                    let host = hostpart.rsplit('@').next().unwrap_or(hostpart);
                    if let Some(domain) = domain_of(&host.to_ascii_lowercase()) {
                        return Self::from_path(domain, path, committish, String::new(), false);
                    }
                }
            }
        }
        let u = urlguard::Url::parse(body).ok()?;
        let domain = domain_of(&u.hostname())?;
        let auth = if allows_auth && !u.username().is_empty() {
            if u.password().is_empty() {
                u.username().to_string()
            } else {
                format!("{}:{}", u.username(), u.password())
            }
        } else {
            String::new()
        };
        Self::from_path(domain, &u.pathname(), committish, auth, https_default)
    }

    fn from_path(
        domain: &'static str,
        path: &str,
        committish: String,
        auth: String,
        https_default: bool,
    ) -> Option<Hosted> {
        let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segs.len() < 2 {
            return None;
        }
        let (user, project) = (segs[0], segs[1]);
        match domain {
            // github.com/user/project[/tree/committish]
            "github.com" => {
                if segs.len() > 2 && segs[2] != "tree" {
                    return None;
                }
            }
            "bitbucket.org" => {
                if segs.len() > 2 && segs[2] != "src" {
                    return None;
                }
            }
            _ => {
                if segs.len() > 2 && segs[2] != "-" && segs[2] != "tree" {
                    return None;
                }
            }
        }
        let user = user.strip_prefix('~').unwrap_or(user);
        let project = project.strip_suffix(".git").unwrap_or(project);
        if user.is_empty() || project.is_empty() {
            return None;
        }
        Some(Hosted {
            domain,
            user: user.to_string(),
            project: project.to_string(),
            committish,
            auth,
            https_default,
        })
    }

    /// npm's `consistentResolve` for a hosted repository: the https form when
    /// the spec carried credentials or was written as https, else the ssh form.
    pub fn consistent(&self) -> String {
        let c = if self.committish.is_empty() {
            String::new()
        } else {
            format!("#{}", self.committish)
        };
        if !self.auth.is_empty() || self.https_default {
            let auth = if self.auth.is_empty() {
                String::new()
            } else {
                format!("{}@", self.auth)
            };
            format!(
                "git+https://{auth}{}/{}/{}.git{c}",
                self.domain, self.user, self.project
            )
        } else {
            format!(
                "git+ssh://git@{}/{}/{}.git{c}",
                self.domain, self.user, self.project
            )
        }
    }
}

/// `/^[^@%/\s.-][^:@%/\s]*\/[^@\s/%]+(?:#.*)?$/`
fn is_github_shorthand(s: &str) -> bool {
    let (body, _) = s.split_once('#').unwrap_or((s, ""));
    let Some((user, project)) = body.split_once('/') else {
        return false;
    };
    let bad = |c: char| c == '@' || c == '%' || c == '/' || c.is_whitespace();
    let Some(first) = user.chars().next() else {
        return false;
    };
    if bad(first) || first == '.' || first == '-' {
        return false;
    }
    if user.chars().any(|c| bad(c) || c == ':') {
        return false;
    }
    !project.is_empty() && !project.chars().any(bad)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hosted_forms() {
        let r = |s: &str| match resolve(s) {
            Some(Spec::Git { resolved }) => resolved,
            other => panic!("{s}: {other:?}"),
        };
        assert_eq!(r("github:u/r#abc"), "git+ssh://git@github.com/u/r.git#abc");
        assert_eq!(r("u/r#abc"), "git+ssh://git@github.com/u/r.git#abc");
        assert_eq!(
            r("git+https://github.com/u/r.git#abc"),
            "git+https://github.com/u/r.git#abc"
        );
        assert_eq!(
            r("git+ssh://git@github.com/u/r.git#abc"),
            "git+ssh://git@github.com/u/r.git#abc"
        );
        assert_eq!(
            r("git://github.com/u/r.git#abc"),
            "git+ssh://git@github.com/u/r.git#abc"
        );
        assert_eq!(
            r("git+https://example.com/u/r.git#abc"),
            "git+https://example.com/u/r.git#abc"
        );
    }

    #[test]
    fn kinds() {
        assert_eq!(
            resolve("npm:string-width@4.2.3"),
            Some(Spec::Alias {
                name: "string-width".into(),
                sub: "4.2.3".into()
            })
        );
        assert_eq!(
            resolve("npm:@s/p@^1"),
            Some(Spec::Alias {
                name: "@s/p".into(),
                sub: "^1".into()
            })
        );
        assert_eq!(
            resolve("file:packages/x"),
            Some(Spec::Directory {
                path: "packages/x".into()
            })
        );
        assert_eq!(
            resolve("file:./vendor/x-1.0.0.tgz"),
            Some(Spec::File {
                path: "vendor/x-1.0.0.tgz".into()
            })
        );
        assert_eq!(resolve("1.2.3"), Some(Spec::Version("1.2.3".into())));
        assert_eq!(resolve("^1.2.3"), Some(Spec::Range("^1.2.3".into())));
        assert_eq!(resolve("latest"), Some(Spec::Tag("latest".into())));
        assert!(matches!(
            resolve("https://example.com/x-1.0.0.tgz"),
            Some(Spec::Remote { .. })
        ));
    }

    #[test]
    fn paths() {
        assert_eq!(normalize("./a/../b//c/."), "b/c");
        assert_eq!(normalize("../x"), "../x");
        assert_eq!(relpath("node_modules", "packages/a"), "../packages/a");
        assert_eq!(relpath("packages/a/node_modules", "packages/b"), "../../b");
    }
}
