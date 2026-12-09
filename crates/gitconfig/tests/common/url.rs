//! `--get-urlmatch` cases: every short URL against a fixed set of config
//! keys, every short config key URL against a few URLs, and random configs.
#![allow(dead_code)]

use gitconfig::urlmatch::{Url, git_may_realloc_in_path};

use super::{Case, DIALECT, Op, Outcome, Rng, format_value};

/// One byte per class URL normalization distinguishes: letters (lower and
/// upper case), a digit, the delimiters, `%` escapes, `*` globs, `[` of IPv6
/// literals and `~` (unreserved, but not a host character).
pub const URL_ALPHABET: &[u8] = b"aA0.:/@%*[?#~";

/// Config keys the exhaustive query family is matched against.
pub const QUERY_DOC: &[u8] = b"[http]\n\tplain = 1\n\tbest = plain\n\
[http \"http://a\"]\n\tp01\n\tbest = host\n\
[http \"http://a/\"]\n\tp02\n\
[http \"http://A:80\"]\n\tp03\n\
[http \"http://a:8\"]\n\tp04\n\
[http \"http://*\"]\n\tp05\n\tbest = glob\n\
[http \"http://*.a\"]\n\tp06\n\
[http \"http://a.a\"]\n\tp07\n\
[http \"http://a/a\"]\n\tp08\n\tbest = path\n\
[http \"http://a/%41\"]\n\tp09\n\
[http \"http://a@a\"]\n\tp10\n\tbest = user\n\
[http \"http://@a\"]\n\tp11\n\
[http \"http://a:@a/\"]\n\tp12\n\
[http \"http://a/a/\"]\n\tp13\n\
[http \"http://a/./a/../a\"]\n\tp14\n\
[http \"http://[a]\"]\n\tp15\n\
[http \"http://a?#\"]\n\tp16\n\
[http \"http://~\"]\n\tp17\n\
[https \"http://a\"]\n\tp18\n\
[http \"file:///\"]\n\tp19\n\
[http \"http://a/.\"]\n\tp20\n\
[http \"http://a:0\"]\n\tp21\n\
[http \"http://*.*\"]\n\tp22\n\tbest = glob2\n";

/// `git config --get-urlmatch http http://<s>`.
pub fn query_case(s: &[u8]) -> Case {
    Case {
        doc: Some(QUERY_DOC.to_vec()),
        op: Op::UrlMatch {
            name: b"http".to_vec(),
            url: [&b"http://"[..], s].concat(),
            ty: None,
            nul: true,
        },
    }
}

/// URLs the exhaustive pattern family is asked about; `{}` is the pattern's
/// own text (so a valid pattern is asked about the URL it names, and about
/// URLs below it).
pub const PATTERN_QUERIES: &[&str] = &[
    "http://a/",
    "http://{}",
    "http://{}/a/",
    "http://a@{}",
    "http://a.a/a/a",
    "http://a/a/a/",
];

/// `[http "http://<s>"] k = hit` after two glob keys it has to outrank,
/// asked about one of [`PATTERN_QUERIES`].
pub fn pattern_case(s: &[u8], q: usize) -> Case {
    let (pre, post) = PATTERN_QUERIES[q]
        .split_once("{}")
        .unwrap_or((PATTERN_QUERIES[q], ""));
    let url = if PATTERN_QUERIES[q].contains("{}") {
        [pre.as_bytes(), s, post.as_bytes()].concat()
    } else {
        pre.as_bytes().to_vec()
    };
    let mut doc = b"[http]\n\tk = plain\n[http \"http://*/a/\"]\n\tk = glob1\n\
                    [http \"http://*.*\"]\n\tk = glob2\n[http \"http://"
        .to_vec();
    doc.extend_from_slice(s);
    doc.extend_from_slice(b"\"]\n\tk = hit\n");
    Case {
        doc: Some(doc),
        op: Op::UrlMatch {
            name: b"http.k".to_vec(),
            url,
            ty: None,
            nul: false,
        },
    }
}

fn pick(r: &mut Rng, xs: &[&str]) -> Vec<u8> {
    r.pick(xs).as_bytes().to_vec()
}

/// A random URL: mostly well-formed ones of the shapes people write in
/// `http.<url>.*`, sometimes [`messy_url`].
fn rand_url(r: &mut Rng, glob: bool) -> Vec<u8> {
    if r.chance(30) {
        return messy_url(r, glob);
    }
    loop {
        let mut u = pick(r, &["https://", "https://", "http://", "HTTPS://"]);
        if r.chance(20) {
            u.extend(pick(r, &["user@", "User@", "user:pw@", "bot@"]));
        }
        let hosts: &[&str] = if glob {
            &[
                "example.com",
                "*.example.com",
                "git.example.com",
                "api.example.com",
                "*.com",
                "Example.com",
                "a.example.com",
                "*",
            ]
        } else {
            &[
                "example.com",
                "git.example.com",
                "api.example.com",
                "a.example.com",
                "GIT.example.com",
                "b.git.example.com",
            ]
        };
        u.extend(pick(r, hosts));
        if r.chance(15) {
            u.extend(pick(r, &[":443", ":8443", ":80", ":0443"]));
        }
        for _ in 0..r.below(4) {
            u.push(b'/');
            u.extend(pick(
                r,
                &["team", "repo.git", "a", "Team", "%7euser", "x y"],
            ));
        }
        if r.chance(25) {
            u.push(b'/');
        }
        if !git_may_realloc_in_path(&u, glob) {
            return u;
        }
    }
}

/// A random URL built from parts, many of them malformed.
fn messy_url(r: &mut Rng, glob: bool) -> Vec<u8> {
    loop {
        let mut u = pick(
            r,
            &[
                "http", "http", "https", "https", "HTTP", "Https", "ftp", "file", "git+ssh", "h",
            ],
        );
        u.extend_from_slice(if r.chance(97) { b"://" } else { b":/" });
        if r.chance(25) {
            u.extend(pick(
                r,
                &[
                    "user", "User", "us%65r", "user:pw", "user:", ":pw", "", "a b", "u%3a", "u@x",
                ],
            ));
            u.push(b'@');
        }
        let hosts: &[&str] = if glob {
            &[
                "example.com",
                "Example.COM",
                "*.example.com",
                "*.com",
                "*",
                "*.*.com",
                "a.example.com",
                "api.example.com",
                "example.com.",
                "[::1]",
                "host_1",
                "ex*ample.com",
                "",
            ]
        } else {
            &[
                "example.com",
                "Example.COM",
                "a.example.com",
                "api.example.com",
                "b.api.example.com",
                "example.com.",
                "[::1]",
                "host_1",
                "",
                "ex%61mple.com",
                "ex ample",
            ]
        };
        u.extend(pick(r, hosts));
        if r.chance(25) {
            u.extend(pick(
                r,
                &[
                    ":80", ":443", ":0443", ":8080", ":", ":0", ":65535", ":65536", ":8x",
                    ":000080",
                ],
            ));
        }
        let segs = r.below(4);
        for _ in 0..segs {
            u.push(b'/');
            u.extend(pick(
                r,
                &[
                    "repo", "repo.git", "a", "A", ".", "..", "", "%7euser", "%2f", "%zz", "x y",
                    "%41", "répo", "a\"b", "{x}",
                ],
            ));
        }
        if r.chance(15) {
            u.push(b'/');
        }
        if r.chance(10) {
            u.extend(pick(r, &["?q=1", "#frag", "?a b", "?%2F#x"]));
        }
        // Avoid the URLs whose result in git depends on the allocator
        // (FINDINGS.md §6); they are covered by a dedicated test.
        if !git_may_realloc_in_path(&u, glob) {
            return u;
        }
    }
}

fn quote_sub(b: &[u8]) -> Vec<u8> {
    let mut o = Vec::new();
    for &c in b {
        if c == b'"' || c == b'\\' {
            o.push(b'\\');
        }
        o.push(c);
    }
    o
}

/// A config key URL derived from `url`: same parts with the host's first
/// component globbed, a path prefix (on a `/` boundary or not), the user
/// added or dropped, case changed.
fn derive(r: &mut Rng, url: &[u8]) -> Vec<u8> {
    let Ok(u) = Url::parse(url) else {
        return rand_url(r, true);
    };
    let mut o = u.scheme().to_vec();
    if r.chance(20) {
        o = o.to_ascii_uppercase();
    }
    o.extend_from_slice(b"://");
    match (u.user(), r.below(8)) {
        (Some(user), 0..=3) => {
            o.extend_from_slice(user);
            o.push(b'@');
        }
        (_, 4) => o.extend_from_slice(b"other@"),
        _ => {}
    }
    let host = u.host();
    if r.chance(30) {
        match host.iter().position(|&c| c == b'.') {
            Some(d) => {
                o.push(b'*');
                o.extend_from_slice(&host[d..]);
            }
            None => o.push(b'*'),
        }
    } else if r.chance(15) {
        o.extend_from_slice(&host.to_ascii_uppercase());
    } else {
        o.extend_from_slice(host);
    }
    if let Some(p) = u.port() {
        o.push(b':');
        o.extend_from_slice(p);
    } else if r.chance(10) {
        o.extend_from_slice(if u.scheme() == b"https" {
            b":443"
        } else {
            b":80"
        });
    }
    let path = u.path();
    let cut = match r.below(4) {
        0 => 0,
        1 => path.len(),
        _ => r.below(path.len() + 1),
    };
    o.extend_from_slice(&path[..cut]);
    if r.chance(20) {
        o.push(b'/');
    }
    if git_may_realloc_in_path(&o, true) {
        return rand_url(r, true);
    }
    o
}

/// Random configs with `http`, `https` and `credential` sections keyed by
/// URLs (half of them derived from the URL asked about), asked about one
/// URL.
pub fn random_case(r: &mut Rng) -> Case {
    let mut doc = Vec::new();
    let keys = ["proxy", "sslVerify", "k", "K", "extraHeader"];
    let url = if r.chance(85) {
        rand_url(r, false)
    } else {
        rand_url(r, true)
    };
    for _ in 0..2 + r.below(7) {
        let section = *r.pick(&[
            "http",
            "http",
            "http",
            "http",
            "https",
            "credential",
            "HTTP",
        ]);
        match r.below(10) {
            0 => doc.extend_from_slice(format!("[{section}]\n").as_bytes()),
            1 => doc.extend_from_slice(format!("[{section}.example.com]\n").as_bytes()),
            2 | 3 => {
                doc.extend_from_slice(format!("[{section} \"").as_bytes());
                doc.extend(quote_sub(&rand_url(r, true)));
                doc.extend_from_slice(b"\"]\n");
            }
            _ => {
                doc.extend_from_slice(format!("[{section} \"").as_bytes());
                doc.extend(quote_sub(&derive(r, &url)));
                doc.extend_from_slice(b"\"]\n");
            }
        }
        for _ in 0..1 + r.below(3) {
            let k = *r.pick(&keys);
            match r.below(8) {
                0 => doc.extend_from_slice(format!("\t{k}\n").as_bytes()),
                1 => doc.extend_from_slice(
                    format!(
                        "\t{k} = {}\n",
                        r.pick(&["true", "false", "yes", "0", "10k", "-1", "x"])
                    )
                    .as_bytes(),
                ),
                _ => doc.extend_from_slice(format!("\t{k} = v{}\n", r.below(100)).as_bytes()),
            }
        }
    }
    if r.chance(3) {
        doc.extend_from_slice(b"[broken\n");
    }
    let name = pick(
        r,
        &[
            "http.k",
            "http.k",
            "http.k",
            "http.proxy",
            "HTTP.SslVerify",
            "http",
            "http",
            "http",
            "https",
            "credential.k",
            "http.x.k",
            "",
            "http.",
            "credential",
        ],
    );
    let ty = match r.below(10) {
        0 => Some("bool"),
        1 => Some("int"),
        2 => Some("bool-or-int"),
        _ => None,
    };
    Case {
        doc: if r.chance(3) { None } else { Some(doc) },
        op: Op::UrlMatch {
            name,
            url,
            ty,
            nul: r.chance(30),
        },
    }
}

/// The URL error messages git dies with, as they appear after "fatal: ".
pub const URL_ERRORS: &[&str] = &[
    "invalid URL scheme name or missing '://' suffix",
    "invalid %XX escape sequence",
    "missing host and scheme is not 'file:'",
    "a 'file:' URL may not have a port number",
    "invalid characters in host name",
    "invalid port number",
    "invalid '..' path segment",
];

pub fn predict_urlmatch(
    doc: Option<&[u8]>,
    name: &[u8],
    url: &[u8],
    ty: Option<&str>,
    nul: bool,
    unchanged: Option<Vec<u8>>,
) -> Outcome {
    let out =
        |status: i32, stdout: Vec<u8>, bad_line: Option<usize>, url_err: Option<String>| Outcome {
            status,
            stdout,
            file: unchanged.clone(),
            bad_line,
            url_err,
        };
    if let Err(e) = Url::parse(url) {
        return out(128, Vec::new(), None, Some(e.to_string()));
    }
    let cfg = match gitconfig::parse_with(doc.unwrap_or_default(), DIALECT) {
        Ok(c) => c,
        Err(e) => return out(128, Vec::new(), Some(e.line()), None),
    };
    let m = cfg.get_urlmatch(name, url).unwrap();
    if m.is_empty() {
        return out(1, Vec::new(), None, None);
    }
    let show_keys = !name.contains(&b'.');
    let (delim, term) = if nul { (b'\n', 0u8) } else { (b' ', b'\n') };
    let mut stdout = Vec::new();
    for x in m.iter() {
        let mut buf = Vec::new();
        if show_keys {
            buf.extend_from_slice(x.key);
        }
        let v = match ty {
            Some(_) => match format_value(x.entry.value(), ty) {
                Some(v) => Some(v),
                None => return out(128, stdout, None, None),
            },
            None => x.entry.value().map(<[u8]>::to_vec),
        };
        if let Some(v) = v {
            if show_keys {
                buf.push(delim);
            }
            buf.extend_from_slice(&v);
        }
        buf.push(term);
        stdout.extend_from_slice(&buf);
    }
    out(0, stdout, None, None)
}
