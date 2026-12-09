//! http.sslCAInfo, sslCert, sslKey, sslBackend, the proxy's TLS files,
//! pinnedPubkey and cookieFile, against git itself.
//!
//! research/gitconfig/ssl/probe.py ran `git ls-remote` against a local
//! HTTPS server (and a plain HTTP one) that answers 404, under 72
//! configurations, on git 2.43 (Ubuntu's, whose libcurl uses GnuTLS) and
//! git 2.52.0 (built against libcurl with OpenSSL). "reached" means git got
//! through TLS to the 404 (through an HTTPS proxy, or with a cookie, where
//! the row says so).
//!
//! lint::path_key must hold the three files git dies on when they are
//! missing, empty or a directory, quoting the TLS library's own message;
//! what rescues them (http.sslVerify = false for the CA file, the
//! environment, no certificate for the key) must be what doctor skips;
//! lint must report an empty CA file or certificate and every
//! http.sslBackend, as BadValue where no git takes it. The proxy's files
//! are read as plain strings (`~/` and `:(optional)` stay as written):
//! PathKey::literal, and lint's LiteralPath. http.pinnedPubkey dies on a
//! missing file, http.cookieFile is ignored without a word.

use gitconfig::lint::{Hazard, SSL_BACKENDS, lint, path_key};

const RECORDS: [(&str, &str, &str); 2] = [
    (
        "2.43",
        "GnuTLS",
        include_str!("../../../research/gitconfig/ssl/ssl-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        "OpenSSL",
        include_str!("../../../research/gitconfig/ssl/ssl-git-2.52.tsv"),
    ),
];

struct Row<'a> {
    case: &'a str,
    config: &'a str,
    scheme: &'a str,
    message: &'a str,
    reached: bool,
    via_proxy: bool,
    cookie: bool,
}

fn rows(record: &str) -> Vec<Row<'_>> {
    record
        .lines()
        .filter(|l| !l.starts_with('#'))
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            assert_eq!(f.len(), 7, "{l}");
            assert_eq!(
                f[4], "128",
                "{l}: ls-remote of a missing repository exits 128"
            );
            Row {
                case: f[0],
                config: f[1],
                scheme: f[3],
                message: f[5],
                reached: f[6].starts_with("reached"),
                via_proxy: f[6] == "reached via proxy",
                cookie: f[6] == "reached with cookie",
            }
        })
        .collect()
}

/// The configuration as a file (the probe joined its lines with "; ").
fn file(config: &str) -> String {
    config
        .split("; ")
        .map(|l| {
            if l.starts_with('[') {
                format!("{l}\n")
            } else {
                format!("\t{l}\n")
            }
        })
        .collect()
}

/// The TLS library's words in git's message: after the URL, without the
/// file name, as `PathKey::effect` quotes them.
fn words(message: &str) -> &str {
    let m = message.strip_prefix("fatal: ").unwrap_or(message);
    let m = m
        .split_once("' with http.pinnedPubkey configuration: ")
        .or_else(|| m.split_once("': "))
        .map_or(m, |(_, rest)| rest);
    // OpenSSL's message ends with the file name as git passed it.
    const NAMED: &str = "error setting certificate file";
    if m.starts_with(NAMED) {
        return NAMED;
    }
    m
}

fn hazards(config: &str) -> Vec<Hazard> {
    lint(file(config).as_bytes())
        .unwrap()
        .into_iter()
        .map(|f| f.hazard)
        .collect()
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, library, record) in RECORDS {
        let rows = rows(record);
        let get = |case: &str, scheme: &str| {
            rows.iter()
                .find(|r| r.case == case && r.scheme == scheme)
                .unwrap_or_else(|| panic!("git {version}: no case {case} over {scheme}"))
        };
        let https = |case: &str| get(case, "https");
        let nothing = https("nothing");
        let dies_as = |case: &str, key: &str| {
            let r = https(case);
            assert!(!r.reached, "git {version}: {case}");
            let k = path_key(key.as_bytes()).unwrap();
            assert!(k.dies && !k.directory, "{key}");
            assert!(
                k.effect.contains(words(r.message)),
                "git {version}: {case}: '{}' is not in {key}'s effect",
                words(r.message)
            );
        };
        assert!(
            !nothing.reached,
            "git {version}: the probe's CA is not trusted by default"
        );
        for case in [
            "cainfo",
            "cainfo ~",
            "cert",
            "cert with key inside",
            "no verify",
        ] {
            assert!(https(case).reached, "git {version}: control {case}");
        }

        // A file that is missing, empty or a directory: git dies, in the
        // words path_key's effect quotes.
        let mut dies = 0;
        for (case, key) in [
            ("cainfo missing", "http.sslCAInfo"),
            ("cainfo directory", "http.sslCAInfo"),
            ("cainfo empty", "http.sslCAInfo"),
            ("cainfo missing, this URL", "http.sslCAInfo"),
            ("cainfo, then missing for this URL", "http.sslCAInfo"),
            ("cainfo missing, no verify for other URL", "http.sslCAInfo"),
            ("cert missing", "http.sslCert"),
            ("cert empty", "http.sslCert"),
            ("cert missing, no verify", "http.sslCert"),
            ("key missing", "http.sslKey"),
            ("key empty", "http.sslKey"),
        ] {
            dies_as(case, key);
            assert!(
                path_key(key.as_bytes()).unwrap().effect.contains(library),
                "{key}"
            );
            dies += 1;
        }
        // lint reports the empty CA file and certificate; an empty key
        // only matters with a certificate, which doctor sees.
        assert!(hazards(https("cainfo empty").config).contains(&Hazard::BadValue));
        assert!(hazards(https("cert empty").config).contains(&Hazard::BadValue));
        assert!(!hazards(https("key empty").config).contains(&Hazard::BadValue));
        for case in ["cainfo missing", "cert missing", "key missing"] {
            assert!(hazards(https(case).config).is_empty(), "{case}");
        }

        // What rescues them, as doctor assumes.
        let mut rescued = 0;
        for case in [
            "cainfo missing, no verify",
            "cainfo missing, no verify for this URL",
            "cainfo missing, GIT_SSL_CAINFO",
            "cainfo missing, GIT_SSL_NO_VERIFY",
            "cert missing, GIT_SSL_CERT",
            "key missing, GIT_SSL_KEY",
            "key missing, no cert",
        ] {
            assert!(https(case).reached, "git {version}: {case}");
            rescued += 1;
        }
        assert!(
            path_key(b"http.sslKey")
                .unwrap()
                .effect
                .starts_with("with http.sslCert set")
        );
        assert!(
            path_key(b"http.sslCAInfo")
                .unwrap()
                .effect
                .contains("unless http.sslVerify is false")
        );
        // http.sslVerify = false does not save a missing certificate.
        assert!(!https("cert missing, no verify").reached);
        // The environment's own missing file dies like the config's.
        assert!(!https("nothing, GIT_SSL_CAINFO missing").reached);
        // A missing CA file for another URL changes nothing.
        assert_eq!(https("cainfo missing, other URL").message, nothing.message);
        // http.<url>.* keys are path keys too, in any case.
        assert_eq!(
            path_key(b"HTTP.https://127.0.0.1.SSLCAINFO"),
            path_key(b"http.sslCAInfo")
        );
        // Plain http:// reads none of the files.
        for case in ["cainfo missing", "cert missing"] {
            assert!(get(case, "http").reached, "git {version}: {case} over http");
        }

        // http.sslCAPath naming nothing: as if unset, and nothing at all
        // beside a CA file; not a path key.
        assert_eq!(https("capath missing").message, nothing.message);
        assert!(https("capath missing, cainfo").reached);
        assert!(https("capath empty dir, cainfo").reached);
        assert!(path_key(b"http.sslCAPath").is_none());

        // `:(optional)`: git 2.52 skips a missing file; 2.43 takes the
        // prefix for part of the path. lint reports the prefix.
        let optional = [
            "cainfo :(optional) missing",
            "cainfo :(optional)",
            "cert :(optional) missing",
        ];
        for case in optional {
            assert!(
                hazards(https(case).config).contains(&Hazard::OptionalPath),
                "{case}"
            );
        }
        if version == "2.52.0" {
            assert_eq!(https(optional[0]).message, nothing.message);
            assert!(https(optional[1]).reached && https(optional[2]).reached);
        } else {
            assert!(optional.iter().all(|c| !https(c).reached));
        }

        // http.sslBackend: one library's names, in any case; every other
        // name and the empty value die, over http:// too, though git's
        // documentation says the option is then ignored.
        let mut accepted = Vec::new();
        for r in rows.iter().filter(|r| r.case.starts_with("backend ")) {
            let name = r.config.rsplit_once("sslBackend =").unwrap().1.trim();
            if r.reached {
                accepted.push(name);
            } else {
                assert!(
                    r.message
                        .starts_with(&format!("fatal: Unsupported SSL backend '{name}'.")),
                    "git {version}: {}",
                    r.message
                );
            }
            let found = hazards(r.config);
            if name.is_empty() {
                assert_eq!(found, [Hazard::BadValue], "{}", r.config);
            } else {
                assert!(SSL_BACKENDS.iter().any(|b| b.eq_ignore_ascii_case(name)));
                assert_eq!(found, [Hazard::SslBackend], "{}", r.config);
            }
        }
        // The HTTPS proxy's files: git passes them to libcurl as written,
        // so `~/` and `:(optional)` name no file, on both releases; the
        // documentation calls them pathnames.
        assert!(https("proxy CA").via_proxy && https("client proxy cert").via_proxy);
        assert!(!https("proxy, no proxy CA").reached && !https("client proxy, no cert").reached);
        for (case, key) in [
            ("proxy CA ~", "http.proxySSLCAInfo"),
            ("proxy CA :(optional)", "http.proxySSLCAInfo"),
            ("proxy CA missing", "http.proxySSLCAInfo"),
            ("proxy CA missing, no verify", "http.proxySSLCAInfo"),
            ("client proxy cert ~", "http.proxySSLCert"),
            ("client proxy key ~", "http.proxySSLKey"),
            ("client proxy cert missing", "http.proxySSLCert"),
            ("proxy cert missing, not asked", "http.proxySSLCert"),
        ] {
            dies_as(case, key);
            assert!(path_key(key.as_bytes()).unwrap().literal, "{key}");
            let literal = case.contains('~') || case.contains(":(optional)");
            assert_eq!(
                hazards(https(case).config).contains(&Hazard::LiteralPath),
                literal,
                "{case}"
            );
            dies += 1;
        }
        if library == "OpenSSL" {
            assert!(https("proxy CA ~").message.ends_with(": ~/ca.pem"));
        }
        assert!(
            path_key(b"http.proxySSLCAInfo")
                .unwrap()
                .effect
                .contains("even with http.sslVerify false")
        );
        assert!(https("proxy key missing, no cert").via_proxy);
        assert!(https("proxy CA missing, GIT_PROXY_SSL_CAINFO").via_proxy);
        for case in ["proxy CA", "client proxy cert"] {
            assert!(hazards(https(case).config).is_empty(), "{case}");
        }
        // http.pinnedPubkey: a file (expanded) or sha256// hashes; a file
        // that is not there fails like the wrong key, sslVerify or not.
        for case in ["pinned file", "pinned ~", "pinned hash"] {
            assert!(https(case).reached, "git {version}: {case}");
            assert!(hazards(https(case).config).is_empty(), "{case}");
        }
        for case in [
            "pinned missing",
            "pinned other key",
            "pinned wrong hash",
            "pinned missing, no verify",
        ] {
            dies_as(case, "http.pinnedPubkey");
            dies += 1;
        }
        let pinned = https("pinned :(optional) missing");
        assert!(hazards(pinned.config).contains(&Hazard::OptionalPath));
        assert_eq!(pinned.reached, version == "2.52.0");
        // http.cookieFile: ~ expanded; a missing file or a directory is
        // ignored without a word.
        assert!(https("cookie file").cookie && https("cookie ~").cookie);
        assert!(get("cookie file over http", "http").cookie);
        let cookies = path_key(b"http.cookieFile").unwrap();
        assert!(!cookies.dies && !cookies.literal);
        let mut silent = 0;
        for case in ["cookie missing", "cookie missing, save", "cookie directory"] {
            let r = https(case);
            assert!(r.reached && !r.cookie, "git {version}: {case}");
            silent += 1;
        }

        accepted.sort_unstable();
        accepted.dedup();
        let lower = library.to_ascii_lowercase();
        let expect: Vec<&str> = match library {
            "GnuTLS" => vec!["GnuTLS", "gnutls"],
            _ => vec!["OpenSSL", "openssl"],
        };
        assert_eq!(accepted, expect, "git {version}");
        assert!(
            get("backend schannel", "http")
                .message
                .contains("Unsupported SSL backend")
        );
        assert_eq!(get("backend openssl", "http").reached, lower == "openssl");
        summary.push(format!(
            "git {version} ({library}): {} cases, {dies} files git dies on, {silent} it ignores, \
             {rescued} rescues, http.sslBackend takes only {lower}",
            rows.len()
        ));
    }
    println!("tls files: {}", summary.join("; "));
}

#[test]
fn lint_values() {
    let found = |text: &str| -> Vec<Hazard> {
        lint(text.as_bytes())
            .unwrap()
            .into_iter()
            .map(|f| f.hazard)
            .collect()
    };
    assert_eq!(found("[http]\n\tsslCAInfo =\n"), [Hazard::BadValue]);
    assert_eq!(
        found("[http]\n\tsslCAInfo = \"\"\n"),
        [Hazard::QuotedOrEscaped, Hazard::BadValue]
    );
    assert_eq!(
        found("[http \"https://x\"]\n\tSSLCERT =\n"),
        [Hazard::BadValue]
    );
    assert_eq!(found("[http]\n\tsslKey =\n"), []);
    assert_eq!(found("[http]\n\tsslCAInfo = /etc/ssl/corp.pem\n"), []);
    assert_eq!(
        found("[http]\n\tsslBackend = opensll\n"),
        [Hazard::BadValue]
    );
    assert_eq!(
        found("[http]\n\tsslBackend = SChannel\n"),
        [Hazard::SslBackend]
    );
    assert_eq!(
        found("[http \"https://x\"]\n\tsslBackend = rustls\n"),
        [Hazard::SslBackend]
    );
    // No value: git sets no backend.
    assert_eq!(found("[http]\n\tsslBackend\n"), [Hazard::Valueless]);
    // The proxy's files are not expanded; the server's are.
    assert_eq!(
        found("[http]\n\tproxySSLCAInfo = ~/ca.pem\n\tproxySSLKey = %(prefix)/k\n"),
        [Hazard::LiteralPath, Hazard::LiteralPath]
    );
    assert_eq!(
        found("[http \"https://x\"]\n\tproxySSLCert = :(optional)/c.pem\n"),
        [Hazard::LiteralPath]
    );
    assert_eq!(found("[http]\n\tproxySSLCAInfo = /etc/ca.pem\n"), []);
    assert_eq!(found("[http]\n\tsslCAInfo = ~/ca.pem\n"), []);
    assert_eq!(found("[http]\n\tpinnedPubkey = sha256//AAAA\n"), []);
}
