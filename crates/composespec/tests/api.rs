//! The public API (in-memory file system, variable provenance, warning and error kinds)
//! and the command-line tool.

use std::collections::BTreeMap;
use std::process::Command;

use composespec::{config, ErrorKind, MemFs, Options, VarSource, WarningKind};

fn opts(cwd: &str, env: &[(&str, &str)]) -> Options {
    Options {
        cwd: String::from(cwd),
        env: env.iter().map(|(k, v)| (String::from(*k), String::from(*v))).collect::<BTreeMap<_, _>>(),
        ..Options::default()
    }
}

const WEB: &str = "services:
  web:
    image: nginx:${TAG}
    environment:
      USER_NAME: ${USER_NAME}
      OPTIONAL: ${MISSING:-fallback}
    ports: [\"8080:80\"]
";

/// What docker compose v5.8.1 printed for WEB with TAG in .env and USER_NAME in the shell.
const WEB_YAML: &str = "name: p
services:
  web:
    environment:
      OPTIONAL: fallback
      USER_NAME: dana
    image: nginx:1.27
    networks:
      default: null
    ports:
      - mode: ingress
        target: 80
        published: \"8080\"
        protocol: tcp
networks:
  default:
    name: p_default
";

#[test]
fn in_memory_project_and_provenance() {
    let mut fs = MemFs::new();
    fs.insert("/w/p/compose.yaml", WEB);
    fs.insert("/w/p/.env", "TAG=1.27\n");
    let p = config(&opts("/w/p", &[("USER_NAME", "dana")]), &fs).expect("config");
    assert_eq!(p.yaml, WEB_YAML);
    assert_eq!(p.name, "p");
    assert_eq!(p.files, ["/w/p/compose.yaml"]);
    assert!(p.warnings.is_empty(), "{:?}", p.warnings);
    let src = |name: &str| p.variables.iter().find(|v| v.name == name).map(|v| (v.source.clone(), v.path.clone()));
    assert_eq!(src("TAG"), Some((VarSource::DotEnv(String::from("/w/p/.env")), String::from("services.web.image"))));
    assert_eq!(src("USER_NAME").map(|s| s.0), Some(VarSource::Shell));
    assert_eq!(src("MISSING").map(|s| s.0), Some(VarSource::Unset));
}

#[test]
fn warnings_and_errors_are_typed() {
    let mut fs = MemFs::new();
    fs.insert(
        "/w/a/compose.yaml",
        "version: '3'\nservices:\n  web:\n    image: x${NOPE}\n    deploy: {placement: {constraints: [a==b]}}\n",
    );
    let p = config(&opts("/w/a", &[]), &fs).expect("config");
    let kinds: Vec<WarningKind> = p.warnings.iter().map(|w| w.kind).collect();
    assert!(kinds.contains(&WarningKind::UnsetVariable), "{:?}", p.warnings);
    assert!(kinds.contains(&WarningKind::ObsoleteVersion), "{:?}", p.warnings);
    assert!(kinds.contains(&WarningKind::SwarmOnly), "{:?}", p.warnings);
    let unset = p.warnings.iter().find(|w| w.kind == WarningKind::UnsetVariable).unwrap();
    assert_eq!(unset.variable.as_deref(), Some("NOPE"));
    let swarm = p.warnings.iter().find(|w| w.kind == WarningKind::SwarmOnly).unwrap();
    assert_eq!(swarm.message, "service \"web\": deploy.placement: deploy.placement is only honored by the Swarm scheduler");

    let mut fs = MemFs::new();
    fs.insert("/w/b/compose.yaml", "services:\n  web:\n    image: ${IMAGE:?set IMAGE}\n");
    let e = config(&opts("/w/b", &[]), &fs).unwrap_err();
    assert_eq!(
        e.kind,
        ErrorKind::MissingRequired { variable: String::from("IMAGE"), path: String::from("services.web.image") }
    );
    assert_eq!(e.message, "error while interpolating services.web.image: required variable IMAGE is missing a value: set IMAGE");

    let mut o = opts("/w/b", &[]);
    o.config_files = vec![String::from("-")];
    assert_eq!(config(&o, &fs).unwrap_err().kind, ErrorKind::Unsupported);
}

#[test]
fn env_file_pre_pass_exports_compose_variables() {
    // docker compose exports COMPOSE_* from the env files into its own environment
    // before loading: COMPOSE_DISABLE_ENV_FILE there switches the .env off for the load
    let mut fs = MemFs::new();
    fs.insert("/w/c/compose.yaml", "services:\n  web:\n    image: x${FROM_DOTENV:-unset}\n");
    fs.insert("/w/c/.env", "COMPOSE_DISABLE_ENV_FILE=true\nFROM_DOTENV=1\n");
    let p = config(&opts("/w/c", &[]), &fs).expect("config");
    assert!(p.yaml.contains("image: xunset\n"), "{}", p.yaml);
    // the caller's own environment wins
    let p = config(&opts("/w/c", &[("COMPOSE_DISABLE_ENV_FILE", "false")]), &fs).expect("config");
    assert!(p.yaml.contains("image: x1\n"), "{}", p.yaml);
}

#[test]
fn raw_env_file_format() {
    let mut fs = MemFs::new();
    fs.insert(
        "/w/r/compose.yaml",
        "services:\n  web:\n    image: x\n    environment: {FROM_ENV: e}\n    env_file: [{path: raw.env, format: raw}]\n",
    );
    fs.insert("/w/r/raw.env", "\u{feff}A= kept as is ${X}\r\n# comment\n  FROM_ENV\nSHELL_V\nABSENT\n");
    let p = config(&opts("/w/r", &[("SHELL_V", "s")]), &fs).expect("config");
    assert!(p.yaml.contains("A: ' kept as is $${X}'"), "{}", p.yaml);
    assert!(p.yaml.contains("FROM_ENV: e\n") && p.yaml.contains("SHELL_V: s\n"), "{}", p.yaml);
    assert!(!p.yaml.contains("ABSENT"), "{}", p.yaml);

    use composespec::project::parse_kvfile;
    let none = |_: &str| None;
    assert_eq!(parse_kvfile(b"A=1\nB=\xff\n", &none).unwrap_err(), "invalid utf8 bytes at line 2: [66 61 255]");
    assert_eq!(parse_kvfile(b"BAD KEY=1", &none).unwrap_err(), "variable 'BAD KEY' contains whitespaces");
    assert_eq!(parse_kvfile(b"=x", &none).unwrap_err(), "no variable name on line '=x'");
    let long = vec![b'a'; 64 * 1024];
    assert_eq!(parse_kvfile(&long, &none).unwrap_err(), "bufio.Scanner: token too long");
    assert_eq!(parse_kvfile(&long[1..], &none).unwrap(), Vec::<String>::new());
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("composespec-cli-{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn cli(dir: &std::path::Path, args: &[&str], env: &[(&str, &str)]) -> (i32, String, String) {
    let mut c = Command::new(env!("CARGO_BIN_EXE_composespec"));
    c.args(args).current_dir(dir).env_clear();
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().expect("run composespec");
    (o.status.code().unwrap_or(-1), String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

#[test]
fn command_line() {
    let d = scratch("p").join("p");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("compose.yaml"), WEB).unwrap();
    std::fs::write(d.join(".env"), "TAG=1.27\n").unwrap();

    let (code, out, err) = cli(&d, &["config"], &[("USER_NAME", "dana")]);
    assert_eq!((code, out.as_str(), err.as_str()), (0, WEB_YAML, ""));

    let (code, out, err) = cli(&d, &["-f", "compose.yaml", "config"], &[]);
    assert_eq!(code, 0);
    assert_eq!(err, "composespec: warning: The \"USER_NAME\" variable is not set. Defaulting to a blank string.\n");
    assert!(out.contains("USER_NAME: \"\"\n"), "{out}");

    let (code, out, _) = cli(&d, &["config", "--json", "--file=compose.yaml"], &[]);
    assert_eq!(code, 0);
    assert_eq!(out.matches('\n').count(), 1, "{out}");
    assert!(out.starts_with("{\"input\":[\"compose.yaml\"],\"ok\":true,\"findings\":[{\"rule\":\"composespec/unset-variable\""), "{out}");
    assert!(out.contains("\"source\":\"env-file\""), "{out}");

    let (code, out, err) = cli(&d, &["config", "-f", "missing.yaml"], &[]);
    assert_eq!((code, out.as_str()), (1, ""));
    assert!(err.starts_with("composespec: compose file \""), "{err}");

    let (code, out, _) = cli(&d, &["config", "--json", "-f", "missing.yaml"], &[]);
    assert_eq!(code, 1);
    assert!(out.starts_with("{\"input\":[\"missing.yaml\"],\"ok\":false,\"findings\":[],\"error\":"), "{out}");

    let (code, _, err) = cli(&d, &["config", "--nope"], &[]);
    assert_eq!((code, err.as_str()), (2, "composespec: unknown option '--nope'\nTry 'composespec --help'.\n"));
    let (code, _, err) = cli(&d, &["build"], &[]);
    assert_eq!((code, err.as_str()), (2, "composespec: unknown command 'build'\nTry 'composespec --help'.\n"));
    let (code, _, _) = cli(&d, &["config", "-p"], &[]);
    assert_eq!(code, 2);
    let _ = std::fs::remove_dir_all(d.parent().unwrap());
}
