//! Misspelt keys: lint's UnknownKey and `lint::suggest`, against git.
//!
//! research/gitconfig/keys/ignored.py takes every key a command of the
//! typed-value battery dies on with `KEY=nonsense`, and every color slot git
//! dies on, misspells it (a letter dropped, two swapped, one doubled, the
//! section a letter short, a color subsection in another case or a letter
//! short), keeps the misspellings lint reports, and runs the command with
//! `-c VARIANT=nonsense`. git must die on the key and ignore every variant:
//! that is what UnknownKey claims.

use gitconfig::lint::{Hazard, lint, suggest};

const RECORDS: [(&str, &str, usize); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/keys/ignored-git-2.43.tsv"),
        820,
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/keys/ignored-git-2.52.tsv"),
        847,
    ),
];

const DOCUMENTED: [&str; 2] = [
    include_str!("../../../research/gitconfig/keys/keys-git-2.43.txt"),
    include_str!("../../../research/gitconfig/keys/keys-git-2.52.txt"),
];
const SOURCE: &str = include_str!("../../../research/gitconfig/keys/keys-source-2.52.txt");

/// A config file holding `key = nonsense`.
fn file(key: &str) -> String {
    let parts: Vec<&str> = key.split('.').collect();
    let (sec, name) = (parts[0], parts[parts.len() - 1]);
    if parts.len() > 2 {
        let sub = parts[1..parts.len() - 1].join(".");
        format!("[{sec} \"{sub}\"]\n\t{name} = nonsense\n")
    } else {
        format!("[{sec}]\n\t{name} = nonsense\n")
    }
}

/// Whether lint reports the key; `None` when it cannot be written in a
/// file (`gitweb.remote_heads`: git's parser takes no `_` in names).
fn lint_reports(key: &str) -> Option<bool> {
    let found = lint(file(key).as_bytes()).ok()?;
    Some(found.iter().any(|f| f.hazard == Hazard::UnknownKey))
}

fn reported(key: &str) -> bool {
    lint_reports(key).unwrap_or_else(|| panic!("{key}"))
}

#[test]
fn git_ignores_what_lint_reports() {
    let mut summary = Vec::new();
    for (version, record, rows) in RECORDS {
        let mut keys = std::collections::BTreeSet::new();
        let mut n = 0;
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let [key, variant, cmd, with_key, with_variant, without] = f[..] else {
                panic!("{line}");
            };
            assert!(reported(variant), "git {version}: {variant}");
            assert!(suggest(variant.as_bytes()).is_some(), "{variant}");
            assert_ne!(
                with_key, without,
                "git {version} {cmd}: {key} does not kill it"
            );
            assert_eq!(
                with_variant, without,
                "git {version} {cmd}: {variant} is not ignored"
            );
            keys.insert(key);
            n += 1;
        }
        assert_eq!(n, rows, "git {version}");
        summary.push(format!(
            "git {version} ignores all {n} misspellings of {} keys lint reports, and dies on \
             the keys",
            keys.len()
        ));
    }
    println!("key typos: {}", summary.join("; "));
}

/// A sample key for a `git help --config` line, or `None` when its name is a
/// placeholder under a section that also names its keys.
fn sample(spelled: &str) -> Option<String> {
    let parts: Vec<&str> = spelled.split('.').collect();
    let placeholder = |p: &str| p == "*" || (p.starts_with('<') && p.ends_with('>'));
    if placeholder(parts[parts.len() - 1]) && parts.len() > 2 {
        return None;
    }
    Some(
        parts
            .iter()
            .map(|p| if placeholder(p) { "sample" } else { p })
            .collect::<Vec<_>>()
            .join("."),
    )
}

#[test]
fn known_keys_are_not_reported() {
    let mut n = 0;
    for list in DOCUMENTED.iter().chain([&SOURCE]) {
        for k in list
            .lines()
            .filter(|k| k.contains('.') && !k.contains([':', ' ']))
        {
            let Some(key) = sample(k) else { continue };
            // `alias.*`-style sections take any name.
            match lint_reports(&key) {
                Some(r) => assert!(!r, "{k} ({key}) reported"),
                None => continue,
            }
            n += 1;
        }
    }
    assert!(n > 2500, "{n}");
}

#[test]
fn misspellings_of_documented_keys() {
    // Every documented key with a literal name of five letters or more, its
    // last two letters swapped and one dropped: reported, and the guess is
    // the key itself unless another key is as close.
    let (mut variants, mut exact, mut known) = (0, 0, 0);
    let mut seen = std::collections::HashSet::new();
    for k in DOCUMENTED.iter().flat_map(|l| l.lines()) {
        let Some(key) = sample(k) else { continue };
        let name = key.rsplit('.').next().unwrap();
        if name.len() < 5
            || key.contains([':', ' ', '_'])
            || !key.contains('.')
            || !seen.insert(key.to_ascii_lowercase())
        {
            continue;
        }
        let head = &key[..key.len() - name.len()];
        let n = name.as_bytes();
        let swapped = {
            let mut s = n.to_vec();
            let l = s.len();
            s.swap(l - 1, l - 2);
            String::from_utf8(s).unwrap()
        };
        for v in [
            format!("{head}{swapped}"),
            format!("{head}{}", &name[..name.len() - 1]),
        ] {
            if v.eq_ignore_ascii_case(&key) {
                continue;
            }
            match suggest(v.as_bytes()) {
                None => {
                    // The variant is itself a key git knows.
                    known += 1;
                    assert!(!reported(&v), "{v}");
                }
                Some(g) => {
                    variants += 1;
                    if k.eq_ignore_ascii_case(g) {
                        exact += 1;
                    }
                }
            }
        }
    }
    assert!(exact * 100 >= variants * 97, "{exact} of {variants}");
    println!(
        "key typos: {variants} misspellings of documented keys reported, {exact} with the \
         key itself as the guess ({known} more are keys git knows)"
    );
}

#[test]
fn examples() {
    for (typo, guess) in [
        ("user.mail", "user.email"),
        ("core.excludesFiles", "core.excludesFile"),
        ("core.autocrfl", "core.autocrlf"),
        ("pull.rebsae", "pull.rebase"),
        ("init.defaultbrnach", "init.defaultBranch"),
        ("usr.name", "user.name"),
        ("remote.url", "remote.<name>.url"),
        ("remote.origin.ulr", "remote.<name>.url"),
        ("branch.main.merg", "branch.<name>.merge"),
        ("color.Diff.meta", "color.diff.meta"),
        ("color.dif.meta", "color.diff.meta"),
        ("http.https://example.com.sslVerfy", "http.<url>.sslVerify"),
        ("includeIf.gitdir:~/work/.pth", "includeIf.<condition>.path"),
    ] {
        assert_eq!(suggest(typo.as_bytes()), Some(guess), "{typo}");
    }
    for fine in [
        "user.email",
        "alias.st",
        "remote.origin.url",
        "url.git@github.com:.insteadOf",
        "filter.lfs.required",
        "lfs.url",
        "delta.side-by-side",
        "mytool.option",
        "core.mytool",
    ] {
        assert_eq!(suggest(fine.as_bytes()), None, "{fine}");
    }
    // An unknown color.grep slot is not ignored: git dies on it.
    let found: Vec<Hazard> = lint(b"[color \"grep\"]\n\tlineNumbers = red\n")
        .unwrap()
        .into_iter()
        .map(|f| f.hazard)
        .collect();
    assert_eq!(found, [Hazard::UnknownGrepColor]);
}
