//! Signing setups, against git itself.
//!
//! research/gitconfig/signing/probe.py ran `git commit` with
//! `commit.gpgSign = true` (and `git tag` with `tag.gpgSign`) under each
//! signing setup, with PATH limited to the programs the case installs, on
//! git 2.43 and 2.52.0: real GnuPG with a fresh key, and a stand-in
//! ssh-keygen that logs its arguments.
//!
//! lint must report BadValue at exactly the `gpg.format` values git
//! refused when it signed, and the texts doctor quotes for signing that
//! cannot work must be git's own.

use gitconfig::lint::{Hazard, lint, suggest_value};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/signing/signing-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/signing/signing-git-2.52.tsv"),
    ),
];

struct Row<'a> {
    case: &'a str,
    config: &'a str,
    status: &'a str,
    first: &'a str,
    made: &'a str,
}

fn rows(record: &str) -> impl Iterator<Item = Row<'_>> {
    record.lines().filter(|l| !l.starts_with('#')).map(|l| {
        let f: Vec<&str> = l.split('\t').collect();
        Row {
            case: f[0],
            config: f[1],
            status: f[4],
            first: f[5],
            made: f[7],
        }
    })
}

fn bad_format(value: &str) -> bool {
    lint(format!("[gpg]\n\tformat = {value}\n").as_bytes())
        .unwrap()
        .iter()
        .any(|f| f.hazard == Hazard::BadValue)
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let (mut cases, mut formats) = (0, 0);
        let row = |case: &str| {
            rows(record)
                .find(|r| r.case == case)
                .unwrap_or_else(|| panic!("git {version}: no case {case}"))
        };
        for r in rows(record) {
            cases += 1;
            let signs = r.config.contains("gpgSign=true");
            let Some(format) = r
                .config
                .split(' ')
                .find_map(|c| c.strip_prefix("gpg.format="))
            else {
                continue;
            };
            formats += 1;
            let refused = r.first.contains("invalid value for 'gpg.format'");
            if signs {
                assert_eq!(bad_format(format), refused, "git {version}: {}", r.case);
            } else {
                // git reads gpg.format only to sign.
                assert_eq!(r.status, "0", "git {version}: {}", r.case);
            }
        }
        // What doctor quotes.
        assert_eq!(
            row("openpgp-no-gpg").first,
            "error: cannot run gpg: No such file or directory"
        );
        assert_eq!(
            row("ssh-no-keygen").first,
            "error: cannot run ssh-keygen: No such file or directory"
        );
        assert_eq!(
            row("x509-no-gpgsm").first,
            "error: cannot run gpgsm: No such file or directory"
        );
        assert_eq!(
            row("ssh-no-key").first,
            "fatal: either user.signingkey or gpg.ssh.defaultKeyCommand needs to be configured"
        );
        for case in [
            "ssh-literal",
            "ssh-key-prefix",
            "ssh-file",
            "ssh-default-key-command",
        ] {
            assert_eq!(row(case).status, "0", "git {version}: {case}");
        }
        // git keeps one openpgp program, the last of gpg.program and
        // gpg.openpgp.program.
        assert_eq!(row("gpg.program-then-openpgp").status, "0");
        assert_ne!(row("openpgp-then-gpg.program").status, "0");
        // tag.gpgSign makes `git tag NAME` an annotated, signed tag.
        assert_eq!(row("tag-gpgSign-lightweight").made, "tag");
        assert_eq!(row("tag-lightweight").made, "commit");
        assert_ne!(row("tag-gpgSign-lightweight-no-gpg").status, "0");
        summary.push(format!(
            "git {version}: {cases} setups, {formats} with gpg.format as lint says"
        ));
    }
    println!("signing: {}", summary.join("; "));
}

#[test]
fn formats() {
    for ok in ["openpgp", "x509", "ssh"] {
        assert!(!bad_format(ok), "{ok}");
    }
    for bad in ["SSH", "OpenPGP", "gpg", "\"ssh \"", "\"\""] {
        assert!(bad_format(bad), "{bad}");
    }
    assert_eq!(suggest_value(b"gpg.format", b"SSH"), Some("ssh"));
    assert_eq!(suggest_value(b"gpg.format", b"x059"), Some("x509"));
    assert_eq!(suggest_value(b"gpg.format", b"ssh"), None);
}
