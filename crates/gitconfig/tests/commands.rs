//! Commands that are not installed, against git itself.
//!
//! research/gitconfig/commands/probe.py ran, for each key whose value git
//! runs as a command, the git command that runs it with a control script
//! (proof that git runs it), with a command that does not exist, and with
//! that command followed by an argument (which git hands to the shell), on
//! git 2.43 and 2.52.0; pagers on a pseudo-terminal.
//!
//! lint::command_key must hold exactly the keys where some release dies,
//! stops with a conflict or loses the output, with `needs_required` for
//! filters (which only warn unless `filter.<driver>.required`), and its
//! effects must say what the records show for the direct and the shell
//! form. Its `launch` must say what the records show for a control with an
//! argument after it (run unless git runs the whole value as one program)
//! and as `~/bin/<control>` (run by the shell, and by git where it expands
//! the value as a path).

use gitconfig::lint::{Launch, command_key, command_program, literal_program};

const RECORDS: [(&str, &str); 2] = [
    (
        "2.43",
        include_str!("../../../research/gitconfig/commands/commands-git-2.43.tsv"),
    ),
    (
        "2.52.0",
        include_str!("../../../research/gitconfig/commands/commands-git-2.52.tsv"),
    ),
];

/// The key a record row stands for (the lfs rows set all of
/// `filter.lfs.{clean,smudge,process}`; `x` is the driver).
fn keys(row: &str) -> Vec<String> {
    match row {
        "filter.lfs" => vec!["filter.lfs.process".into()],
        k => vec![k.replace(".x.", ".driver.")],
    }
}

#[test]
fn records() {
    let mut summary = Vec::new();
    for (version, record) in RECORDS {
        let (mut rows, mut breaking, mut launches) = (0, 0, 0);
        for line in record.lines().filter(|l| !l.starts_with('#')) {
            let f: Vec<&str> = line.split('\t').collect();
            let (key, what, control, direct, shell) = (f[0], f[1], f[2], f[3], f[4]);
            assert_ne!(control, "not-run", "git {version}: {line}");
            rows += 1;
            let breaks = |o: &str| o == "dies" || o == "loses-output" || o == "conflicts";
            let required = what.contains("filter.x.required") || key == "filter.lfs";
            for k in keys(key) {
                let entry = command_key(k.as_bytes());
                if !breaks(direct) && !breaks(shell) {
                    // Warns only: not a key, or a filter without `required`.
                    assert!(
                        entry.is_none() || entry.is_some_and(|e| e.needs_required && !required),
                        "git {version}: {line}"
                    );
                    continue;
                }
                breaking += 1;
                let e = entry.unwrap_or_else(|| panic!("{k} is not in lint::command_key"));
                assert_eq!(e.needs_required, key.starts_with("filter."), "{k}");
                for (outcome, effect) in [(direct, e.effect), (shell, e.shell_effect)] {
                    match outcome {
                        "dies" if version == "2.52.0" && key.contains("pager") => {
                            assert!(effect.contains("2.52.0 dies"), "{k}: {effect}")
                        }
                        "dies" => assert!(effect.contains("die"), "{k}: {effect}"),
                        "loses-output" => assert!(effect.contains("nothing but"), "{k}: {effect}"),
                        "warns" => assert!(effect.contains("prints an error"), "{k}: {effect}"),
                        "conflicts" => assert!(effect.contains("conflict"), "{k}: {effect}"),
                        o => panic!("{k}: {o}"),
                    }
                }
                let (with_arg, tilde) = (f[6], f[7]);
                if with_arg == "-" {
                    continue;
                }
                launches += 1;
                let older = |since: &str| {
                    let v = |s: &str| -> Vec<u32> {
                        s.split('.').map(|n| n.parse().unwrap()).collect()
                    };
                    v(version) < v(since)
                };
                let (arg_runs, tilde_runs) = match e.launch {
                    Launch::Shell => (true, true),
                    Launch::Words => (true, false),
                    Launch::Program { tilde_since } => {
                        (false, tilde_since.is_some_and(|s| !older(s)))
                    }
                };
                assert_eq!(with_arg == "ran", arg_runs, "git {version}: {k}: {line}");
                assert_eq!(tilde == "ran", tilde_runs, "git {version}: {k}: {line}");
            }
        }
        summary.push(format!(
            "git {version}: {rows} cases, {breaking} where a missing command stops git or \
             loses its output, each in lint::command_key, {launches} launches as measured"
        ));
    }
    println!("commands: {}", summary.join("; "));
}

#[test]
fn programs() {
    assert_eq!(command_program(b"nvim"), Some((&b"nvim"[..], false)));
    assert_eq!(
        command_program(b"delta --dark"),
        Some((&b"delta"[..], true))
    );
    assert_eq!(
        command_program(b"git-lfs filter-process"),
        Some((&b"git-lfs"[..], true))
    );
    assert_eq!(
        command_program(b"~/bin/editor -w"),
        Some((&b"~/bin/editor"[..], true))
    );
    for opaque in [
        "\"$EDITOR\"",
        "exec vim",
        "f() { vim; }; f",
        "VAR=1 vim",
        "'code' --wait",
        "",
    ] {
        assert_eq!(command_program(opaque.as_bytes()), None, "{opaque}");
    }
    assert!(command_key(b"core.editor").is_some());
    assert!(command_key(b"pager.log").is_some());
    assert!(command_key(b"diff.jupyter.textconv").is_some());
    assert!(command_key(b"filter.lfs.smudge").is_some());
    assert!(command_key(b"credential.helper").is_none());
    assert!(command_key(b"core.pager.x").is_none());
    assert!(command_key(b"gpg.ssh.program").is_some());
    assert!(
        command_key(b"gpg.SSH.program").is_none(),
        "subsections keep their case"
    );
    assert!(command_key(b"merge.ours.driver").is_some());
    assert!(command_key(b"core.fsmonitor").is_none(), "only warns");
}

#[test]
fn literal() {
    use gitconfig::lint::Literal::{Arguments, Tilde};
    let cases: [(&str, &str, Option<gitconfig::lint::Literal>); 9] = [
        ("gpg.program", "gpg2 --batch", Some(Arguments(b"gpg2"))),
        (
            "gpg.ssh.program",
            "ssh-keygen\t-v",
            Some(Arguments(b"ssh-keygen")),
        ),
        ("gpg.program", "~/bin/gpg", Some(Tilde(Some("2.51")))),
        (
            "core.gitproxy",
            "~/bin/proxy for example.com",
            Some(Tilde(None)),
        ),
        (
            "core.gitproxy",
            "proxy -v for example.com",
            Some(Arguments(b"proxy")),
        ),
        ("gpg.ssh.defaultkeycommand", "~/bin/key", Some(Tilde(None))),
        ("gpg.ssh.defaultkeycommand", "ssh-add -L", None),
        (
            "gpg.program",
            "C:/Program Files (x86)/GnuPG/bin/gpg.exe",
            None,
        ),
        ("core.sshcommand", "ssh -i ~/.ssh/id", None),
    ];
    for (key, value, want) in cases {
        assert_eq!(
            literal_program(key.as_bytes(), value.as_bytes()),
            want,
            "{key} = {value}"
        );
    }
    let lints = |text: &str| {
        gitconfig::lint::lint(text.as_bytes())
            .unwrap()
            .iter()
            .any(|f| f.hazard == gitconfig::lint::Hazard::LiteralProgram)
    };
    assert!(lints("[gpg]\n\tprogram = gpg2 --batch\n"));
    assert!(lints("[core]\n\taskPass = ~/bin/askpass\n"));
    assert!(!lints("[core]\n\tgitProxy = none for example.com\n"));
    assert!(!lints("[core]\n\teditor = ~/bin/vim -f\n"));
}
