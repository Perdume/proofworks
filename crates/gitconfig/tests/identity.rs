//! Who git says made a commit, against git itself.
//!
//! research/gitconfig/identity/probe.py wrote a global and a repository
//! config (and a few environment variables) for 59 cases and made a commit
//! with git 2.43 and 2.52.0. `ident::Identity` must predict the author and
//! the committer git wrote, or git's fatal message, in every case where git
//! did not guess from the account (`GECOS`, `USER@HOST` in the records); lint
//! must report the values git dies on (BadValue) or writes otherwise
//! (IdentValue), and nothing else.

use gitconfig::ident::{IdentEnv, Identity, Person};
use gitconfig::lint::{Hazard, lint};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/identity/identity-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/identity/identity-git-2.52.tsv"),
    ),
];

/// What lint reports on the global and the repository config of each case
/// (the identity hazards; cases not listed: none).
const LINT: &[(&str, &[Hazard])] = &[
    ("empty user.email", &[Hazard::IdentValue]),
    ("empty quoted user.email", &[Hazard::IdentValue]),
    ("empty user.name", &[Hazard::BadValue]),
    ("repository empty user.email", &[Hazard::IdentValue]),
    ("repository empty user.name", &[Hazard::BadValue]),
    ("name of spaces", &[Hazard::BadValue]),
    ("name <>", &[Hazard::BadValue]),
    ("name of crud", &[Hazard::BadValue]),
    ("name with <email>", &[Hazard::IdentValue]),
    ("name with newline", &[Hazard::IdentValue]),
    ("email as name <email>", &[Hazard::IdentValue]),
    ("email of <>", &[Hazard::IdentValue]),
    ("email with newline", &[Hazard::IdentValue]),
    ("author.email as name <email>", &[Hazard::IdentValue]),
    ("useConfigOnly, empty user.email", &[Hazard::IdentValue]),
    ("two user.email, last empty", &[Hazard::IdentValue]),
];

fn text(flat: &str) -> String {
    if flat == "-" {
        String::new()
    } else {
        flat.replace(" | ", "\n") + "\n"
    }
}

fn shown(p: &Person) -> String {
    let part = |v: &Option<Vec<u8>>, guess: &str| match v {
        Some(v) => String::from_utf8_lossy(v)
            .replace('\\', "\\\\")
            .replace('\t', "\\t")
            .replace('\n', "\\n"),
        None => guess.to_string(),
    };
    format!(
        "{} <{}>",
        part(&p.name, "GECOS"),
        part(&p.email, "USER@HOST")
    )
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let (mut exact, mut guessed, mut died) = (0, 0, 0);
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let r: Vec<&str> = line.split('\t').collect();
            assert_eq!(r.len(), 7, "{line}");
            let (case, global, repo, envtext) = (r[0], text(r[1]), text(r[2]), r[3]);
            let mut entries = Vec::new();
            for file in [&global, &repo] {
                entries.extend_from_slice(gitconfig::parse(file.as_bytes()).unwrap().entries());
            }
            let id = Identity::read(&entries);
            let vars: Vec<(&str, &str)> = if envtext == "-" {
                Vec::new()
            } else {
                envtext
                    .split(' ')
                    .map(|kv| kv.split_once('=').unwrap())
                    .collect()
            };
            let get = |k: &str| {
                vars.iter()
                    .find(|(n, _)| *n == k)
                    .map(|(_, v)| v.as_bytes())
            };
            let env = IdentEnv {
                author_name: get("GIT_AUTHOR_NAME"),
                author_email: get("GIT_AUTHOR_EMAIL"),
                committer_name: get("GIT_COMMITTER_NAME"),
                committer_email: get("GIT_COMMITTER_EMAIL"),
                email: get("EMAIL"),
            };
            let predicted = id.commit(&env);
            let git = if r[4] == "ok" {
                format!("ok\t{}\t{}", r[5], r[6])
            } else {
                r[4].to_string()
            };
            let ours = match &predicted {
                Ok((a, c)) => format!("ok\t{}\t{}", shown(a), shown(c)),
                Err(d) => format!("fatal: {}", d.message()),
            };
            // git guessed from the account: its name, login and host (or
            // died because the host has no domain).
            let guess = ours.contains("GECOS") || ours.contains("USER@HOST");
            if guess {
                guessed += 1;
                let unable = git.starts_with("fatal: unable to auto-detect");
                let same_shape = git.starts_with("ok") == ours.starts_with("ok");
                assert!(
                    unable || same_shape,
                    "git {version}: {case}: git: {git}\n  ours: {ours}"
                );
                if !unable {
                    // Everything but the guessed parts is the same.
                    let fixed = |s: &str| {
                        s.replace("USER@HOST.(none)", "USER@HOST")
                            .replace("GECOS", "USER")
                    };
                    let git_fixed = fixed(&git).replace("root", "USER");
                    assert_eq!(git_fixed, fixed(&ours), "git {version}: {case}");
                }
            } else {
                assert_eq!(
                    git, ours,
                    "git {version}: {case}: global {global:?} repo {repo:?}"
                );
                exact += 1;
            }
            if predicted.is_err() {
                died += 1;
            }
            // lint, on both files.
            let mut found: Vec<Hazard> = Vec::new();
            for file in [&global, &repo] {
                for f in lint(file.as_bytes()).unwrap() {
                    if matches!(f.hazard, Hazard::BadValue | Hazard::IdentValue) {
                        found.push(f.hazard);
                    }
                }
            }
            let want = LINT
                .iter()
                .find(|(c, _)| *c == case)
                .map_or(&[][..], |(_, h)| h);
            assert_eq!(found, want, "git {version}: {case}: lint");
        }
        summary.push(format!(
            "git {version}: {exact} cases exactly as git wrote or refused them ({died} commits \
             refused), {guessed} where git guessed from the account"
        ));
    }
    for (c, _) in LINT {
        assert!(
            RECORDS[0]
                .1
                .lines()
                .any(|l| l.split('\t').next() == Some(c)),
            "no case {c}"
        );
    }
    println!("identity: {}", summary.join("; "));
}
