//! Passwords and tokens in plain text: lint reports them, and the CLI
//! never prints them.

use gitconfig::lint::{Hazard, lint};

const BIN: &str = env!("CARGO_BIN_EXE_gitconfig");

fn found(text: &str) -> Vec<(usize, Hazard)> {
    lint(text.as_bytes())
        .unwrap()
        .into_iter()
        .filter(|f| {
            matches!(
                f.hazard,
                Hazard::PlaintextPassword | Hazard::PlaintextSecret
            )
        })
        .map(|f| (f.line, f.hazard))
        .collect()
}

#[test]
fn reported() {
    use Hazard::{PlaintextPassword as Url, PlaintextSecret as Secret};
    // actions/checkout writes the first form into .git/config.
    assert_eq!(
        found(
            "[http \"https://github.com/\"]\n\
             \textraheader = AUTHORIZATION: basic eC1hY2Nlc3MtdG9rZW46Z2hzX3h4eA==\n\
             [http]\n\textraHeader = Private-Token: glpat-abc\n\
             \textraHeader = proxy-authorization:Basic Zm9vOmJhcg==\n"
        ),
        [(2, Secret), (4, Secret), (5, Secret)]
    );
    assert_eq!(
        found(
            "[sendemail]\n\tsmtpPass = s3cret\n[imap]\n\tpass = s3cret\n\
             [gitcvs \"ext\"]\n\tdbPass = s3cret\n[github]\n\ttoken = ghp_abc\n\
             [hub]\n\toauthtoken = abc\n"
        ),
        [
            (2, Secret),
            (4, Secret),
            (6, Secret),
            (8, Secret),
            (10, Secret)
        ]
    );
    // A password in a proxy URL, as in a remote's URL.
    assert_eq!(
        found(
            "[http]\n\tproxy = http://me:hunter2@proxy.corp:3128\n\
             [http \"https://x.example\"]\n\tproxy = socks5h://u:p@127.0.0.1:1080\n\
             [remote \"origin\"]\n\turl = https://u:tok@git.example/r.git\n\
             \tproxy = http://u:p@proxy.corp\n"
        ),
        [(2, Url), (4, Url), (6, Url), (7, Url)]
    );
}

#[test]
fn not_reported() {
    // No credentials, a variable git sends as its name, an empty value,
    // a proxy with a user but no password (git asks), git's own token
    // that is a number, and a key that only mentions passwords.
    assert_eq!(
        found(
            "[http]\n\textraHeader = X-Trace: 1\n\textraHeader = Authorization: Bearer $TOKEN\n\
             \textraHeader = Authorization:\n\textraHeader =\n\textraHeader = no colon\n\
             \tproxy = http://me@proxy.corp:3128\n[imap]\n\tpass =\n[github]\n\ttoken = $GH\n\
             [fetch]\n\tbundleCreationToken = 12\n[http]\n\tsslCertPasswordProtected = true\n\
             [core]\n\tgitProxy = http://u:p@x for example.com\n"
        ),
        []
    );
}

#[test]
fn cli_never_prints_them() {
    let dir = std::env::temp_dir().join(format!("gitconfig-secrets-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("config");
    std::fs::write(
        &file,
        "[http \"https://github.com/\"]\n\textraheader = AUTHORIZATION: basic SECRET1\n\
         [sendemail]\n\tsmtpPass = SECRET2\n",
    )
    .unwrap();
    for format in ["text", "json", "github"] {
        let out = std::process::Command::new(BIN)
            .args(["lint", "--format", format])
            .arg(&file)
            .output()
            .unwrap();
        let text = String::from_utf8(out.stdout).unwrap();
        assert_eq!(
            text.matches("PlaintextSecret").count(),
            2,
            "{format}: {text}"
        );
        assert!(!text.contains("SECRET"), "{format}: {text}");
        assert!(text.contains("'AUTHORIZATION' header"), "{format}: {text}");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
