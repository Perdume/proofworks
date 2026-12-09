//! compose_config behaviour the corpus replay does not reach: the traps it
//! exists for, where each key and variable came from, profiles, errors, and
//! the root.

mod common;
use common::*;
use std::path::Path;

fn config(root: &Path, mut args: Vec<(&str, Json)>) -> Json {
    args.insert(0, ("root", s(root.to_string_lossy())));
    ok("compose_config", obj(args))
}

fn service<'a>(v: &'a Json, name: &str) -> &'a Json {
    arr_of(v, "services").iter().find(|x| str_of(x, "name") == name).unwrap_or_else(|| panic!("no service {name}"))
}

fn key<'a>(svc: &'a Json, k: &str) -> &'a Json {
    arr_of(svc, "keys").iter().find(|x| str_of(x, "key") == k).unwrap_or_else(|| panic!("no key {k}"))
}

/// `(file, line)` of every place that sets a key.
fn places(svc: &Json, k: &str) -> Vec<(String, usize)> {
    arr_of(key(svc, k), "set_in").iter().map(|p| (str_of(p, "file").to_string(), num_of(p, "line"))).collect()
}

fn cfg<'a>(svc: &'a Json, k: &str) -> &'a Json {
    get(get(svc, "config").unwrap(), k).unwrap_or_else(|| panic!("config has no {k}"))
}

fn variable<'a>(v: &'a Json, name: &str) -> &'a Json {
    arr_of(v, "variables").iter().find(|x| str_of(x, "name") == name).unwrap_or_else(|| panic!("no variable {name}"))
}

fn note_ids(v: &Json) -> Vec<String> {
    arr_of(v, "notes").iter().map(|n| str_of(n, "id").to_string()).collect()
}

fn project(files: &[(&str, &str)]) -> std::path::PathBuf {
    let root = tmpdir("compose");
    for (rel, text) in files {
        write(&root, rel, text.as_bytes());
    }
    root
}

const BASE: &str = "\
services:
  web:
    image: nginx:${TAG:-latest}
    command: [\"nginx\", \"-g\", \"daemon off;\"]
    ports:
      - \"8080:80\"
    environment:
      A: \"1\"
      B: \"1\"
    volumes:
      - ./html:/usr/share/nginx/html
";

const OVERRIDE: &str = "\
services:
  web:
    command: [\"nginx-debug\"]
    ports:
      - \"8081:80\"
    environment:
      B: \"2\"
    volumes:
      - ./debug:/usr/share/nginx/html
";

// ---------------------------------------------------------------------------
// the traps
// ---------------------------------------------------------------------------

#[test]
fn an_override_file_appends_ports_but_replaces_command() {
    let root = project(&[("compose.yaml", BASE), ("compose.override.yaml", OVERRIDE)]);
    let v = config(&root, vec![]);
    assert!(bool_of(&v, "ok"));
    assert_eq!(arr_of(get(&v, "files").unwrap(), "compose"), &[s("compose.yaml"), s("compose.override.yaml")]);
    let web = service(&v, "web");
    // ports: both mappings survive, although they publish the same container port
    let ports = match cfg(web, "ports") {
        Json::Array(p) => p,
        other => panic!("{other:?}"),
    };
    assert_eq!(ports.len(), 2);
    assert_eq!(places(web, "ports"), vec![("compose.yaml".into(), 5), ("compose.override.yaml".into(), 4)]);
    assert!(str_of(key(web, "ports"), "merge").starts_with("appended"));
    // command: the override replaces the whole list
    assert_eq!(cfg(web, "command"), &strings(&["nginx-debug"]));
    assert!(str_of(key(web, "command"), "merge").starts_with("replaced as a whole"));
    // environment: merged by name, later file wins
    assert_eq!(cfg(web, "environment"), &obj(vec![("A", s("1")), ("B", s("2"))]));
    assert!(str_of(key(web, "environment"), "merge").starts_with("merged by name"));
    // volumes: one mount per container path, the override's replaces the base's
    let vols = match cfg(web, "volumes") {
        Json::Array(p) => p,
        other => panic!("{other:?}"),
    };
    assert_eq!(vols.len(), 1);
    assert_eq!(str_of(&vols[0], "source"), root.join("debug").to_string_lossy());
    // image: set once; TAG unset, so the default in the file applies (no warning)
    assert_eq!(cfg(web, "image"), &s("nginx:latest"));
    assert_eq!(places(web, "image"), vec![("compose.yaml".into(), 3)]);
    let tag = variable(&v, "TAG");
    assert_eq!(str_of(tag, "source"), "unset");
    assert!(!bool_of(tag, "blank"));
    assert!(arr_of(&v, "warnings").is_empty());
    // networks: added by compose itself, so no file sets it
    assert!(places(web, "networks").is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn the_shell_environment_wins_over_dot_env() {
    let root = project(&[
        ("compose.yaml", "services:\n  app:\n    image: app:${TAG}\n    environment:\n      MODE: ${MODE}\n      MISSING: ${NOPE}\n"),
        (".env", "TAG=from-dotenv\nMODE=dev\n"),
    ]);
    let v = config(&root, vec![("env", obj(vec![("TAG", s("from-shell"))]))]);
    let app = service(&v, "app");
    assert_eq!(cfg(app, "image"), &s("app:from-shell"));
    let tag = variable(&v, "TAG");
    assert_eq!((str_of(tag, "source"), str_of(tag, "value")), ("shell", "from-shell"));
    let mode = variable(&v, "MODE");
    assert_eq!((str_of(mode, "source"), str_of(mode, "file")), ("env_file", ".env"));
    assert_eq!(arr_of(mode, "used_at"), &[s("services.app.environment.MODE")]);
    // an unset variable without a default becomes an empty string, with a warning
    let nope = variable(&v, "NOPE");
    assert_eq!(str_of(nope, "source"), "unset");
    assert!(bool_of(nope, "blank"));
    assert_eq!(get(nope, "value"), Some(&Json::Null));
    let w = &arr_of(&v, "warnings")[0];
    assert_eq!((str_of(w, "kind"), str_of(w, "variable")), ("unset_variable", "NOPE"));
    assert_eq!(get(cfg(app, "environment"), "MISSING"), Some(&s("")));
    assert_eq!(arr_of(app, "variables"), &[s("MODE"), s("NOPE"), s("TAG")], "in name order");
    assert!(!note_ids(&v).contains(&"no-shell-env".to_string()));
    let r = call("compose_config", obj(vec![("root", s(root.to_string_lossy()))]));
    assert!(r.summary.contains("not set and became an empty string: NOPE"), "{}", r.summary);
    assert!(note_ids(r.structured.as_ref().unwrap()).contains(&"no-shell-env".to_string()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn compose_file_in_dot_env_chooses_the_files() {
    let root = project(&[
        ("compose.yaml", "services:\n  a:\n    image: a\n"),
        ("deploy/base.yml", "services:\n  b:\n    image: b\n"),
        ("deploy/prod.yml", "services:\n  b:\n    image: b:prod\n"),
        (".env", "COMPOSE_FILE=deploy/base.yml:deploy/prod.yml\n"),
    ]);
    let v = config(&root, vec![]);
    let names: Vec<&str> = arr_of(&v, "services").iter().map(|x| str_of(x, "name")).collect();
    assert_eq!(names, ["b"]);
    assert_eq!(cfg(service(&v, "b"), "image"), &s("b:prod"));
    assert_eq!(places(service(&v, "b"), "image"), vec![("deploy/base.yml".into(), 3), ("deploy/prod.yml".into(), 3)]);
    // -f wins over COMPOSE_FILE
    let v = config(&root, vec![("files", strings(&["compose.yaml"]))]);
    let names: Vec<&str> = arr_of(&v, "services").iter().map(|x| str_of(x, "name")).collect();
    assert_eq!(names, ["a"]);
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn profiles_leave_services_out() {
    let root = project(&[(
        "compose.yaml",
        "services:\n  app:\n    image: app\n  debug:\n    image: busybox\n    profiles: [dev, test]\n",
    )]);
    let v = config(&root, vec![]);
    let names: Vec<&str> = arr_of(&v, "services").iter().map(|x| str_of(x, "name")).collect();
    assert_eq!(names, ["app"]);
    let inactive = &arr_of(&v, "inactive_services")[0];
    assert_eq!(str_of(inactive, "name"), "debug");
    assert_eq!(arr_of(inactive, "profiles"), &[s("dev"), s("test")]);
    assert_eq!((str_of(inactive, "file"), num_of(inactive, "line")), ("compose.yaml", 4));
    let r = call("compose_config", obj(vec![("root", s(root.to_string_lossy()))]));
    assert!(r.summary.contains("left out by profiles: debug"), "{}", r.summary);
    let v = config(&root, vec![("profiles", strings(&["test"]))]);
    let names: Vec<&str> = arr_of(&v, "services").iter().map(|x| str_of(x, "name")).collect();
    assert_eq!(names, ["app", "debug"]);
    assert!(arr_of(&v, "inactive_services").is_empty());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn extends_and_reset_are_traced() {
    let root = project(&[
        (
            "compose.yaml",
            "services:\n  api:\n    extends:\n      file: common/base.yaml\n      service: base\n    image: api\n    ports: !reset []\n    environment:\n      LEVEL: info\n",
        ),
        ("common/base.yaml", "services:\n  base:\n    environment:\n      LEVEL: debug\n      TZ: UTC\n    ports:\n      - \"80:80\"\n    restart: always\n"),
    ]);
    let v = config(&root, vec![]);
    let api = service(&v, "api");
    assert_eq!(cfg(api, "environment"), &obj(vec![("LEVEL", s("info")), ("TZ", s("UTC"))]));
    let env = arr_of(key(api, "environment"), "set_in");
    assert_eq!(env.len(), 2);
    assert_eq!((str_of(&env[0], "file"), num_of(&env[0], "line")), ("common/base.yaml", 3));
    assert_eq!(str_of(&env[0], "via"), "extends: base (common/base.yaml)");
    assert_eq!((str_of(&env[1], "file"), get(&env[1], "via")), ("compose.yaml", Some(&Json::Null)));
    assert_eq!(places(api, "restart"), vec![("common/base.yaml".into(), 8)]);
    // ports: reset, so absent from the configuration, with the reset shown
    assert!(get(get(api, "config").unwrap(), "ports").is_none());
    let absent = &arr_of(api, "absent_keys")[0];
    assert_eq!(str_of(absent, "key"), "ports");
    let set_in = arr_of(absent, "set_in");
    assert_eq!(str_of(&set_in[1], "tag"), "!reset");
    assert_eq!(arr_of(get(&v, "files").unwrap(), "compose"), &[s("compose.yaml"), s("common/base.yaml")]);
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// errors
// ---------------------------------------------------------------------------

#[test]
fn a_required_variable_is_an_error_with_its_place() {
    let root = project(&[("compose.yaml", "services:\n  db:\n    image: postgres\n    environment:\n      POSTGRES_PASSWORD: ${DB_PASSWORD:?set DB_PASSWORD in .env}\n")]);
    let r = call("compose_config", obj(vec![("root", s(root.to_string_lossy()))]));
    assert!(!r.is_error, "a failing configuration is an answer, not a tool error");
    let v = r.structured.unwrap();
    assert!(!bool_of(&v, "ok"));
    let e = get(&v, "error").unwrap();
    assert_eq!(str_of(e, "kind"), "missing_required");
    assert_eq!(str_of(e, "variable"), "DB_PASSWORD");
    assert_eq!(str_of(e, "path"), "services.db.environment.POSTGRES_PASSWORD");
    assert!(str_of(e, "message").contains("set DB_PASSWORD in .env"), "{}", str_of(e, "message"));
    assert!(r.summary.starts_with("docker compose config fails: "), "{}", r.summary);
    assert_eq!(get(&v, "project"), Some(&Json::Null));
    let v = config(&root, vec![("env", obj(vec![("DB_PASSWORD", s("x"))]))]);
    assert!(bool_of(&v, "ok"));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_project_without_compose_files_fails_like_docker_compose() {
    let root = project(&[("README.md", "nothing here\n")]);
    let v = config(&root, vec![]);
    assert!(!bool_of(&v, "ok"));
    let e = get(&v, "error").unwrap();
    assert_eq!(str_of(e, "kind"), "config");
    assert!(str_of(e, "message").contains("no configuration file provided"), "{}", str_of(e, "message"));
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// the question
// ---------------------------------------------------------------------------

#[test]
fn discovery_walks_up_from_dir_to_the_root() {
    let root = project(&[("compose.yaml", "services:\n  a:\n    build: ./app\n"), ("app/Dockerfile", "FROM scratch\n")]);
    let v = config(&root, vec![("dir", s("app"))]);
    let a = service(&v, "a");
    assert_eq!(get(cfg(a, "build"), "context"), Some(&s(root.join("app").to_string_lossy())));
    assert_eq!(str_of(&v, "project"), root.file_name().unwrap().to_string_lossy().to_lowercase().replace(['.', '_'], ""));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn services_narrows_the_report() {
    let root = project(&[("compose.yaml", "services:\n  a:\n    image: a\n  b:\n    image: b\n")]);
    let v = config(&root, vec![("services", strings(&["b", "zz"]))]);
    let names: Vec<&str> = arr_of(&v, "services").iter().map(|x| str_of(x, "name")).collect();
    assert_eq!(names, ["b"]);
    assert!(note_ids(&v).contains(&"unknown-service".to_string()));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn include_yaml_is_the_engines_text() {
    let root = project(&[("compose.yaml", BASE), ("compose.override.yaml", OVERRIDE), (".env", "TAG=1.27\n")]);
    let v = config(&root, vec![("include_yaml", b(true))]);
    let yaml = str_of(&v, "yaml");
    // the same files from memory give the same text: the tool adds nothing
    let base = root.to_string_lossy().into_owned();
    let mut fs = composespec::MemFs::new();
    for (rel, text) in [("compose.yaml", BASE), ("compose.override.yaml", OVERRIDE), (".env", "TAG=1.27\n")] {
        fs.insert(&format!("{base}/{rel}"), text.as_bytes().to_vec());
    }
    let o = composespec::Options { cwd: base.clone(), ..Default::default() };
    let p = composespec::config(&o, &fs).unwrap();
    assert_eq!(yaml, p.yaml);
    assert!(yaml.contains("image: nginx:1.27\n"), "{yaml}");
    let v = config(&root, vec![]);
    assert_eq!(get(&v, "yaml"), Some(&Json::Null));
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn env_values_must_be_strings() {
    let root = project(&[("compose.yaml", "services:\n  a:\n    image: a\n")]);
    let e = err("compose_config", obj(vec![("root", s(root.to_string_lossy())), ("env", obj(vec![("PORT", n(80))]))]));
    assert!(e.contains("env.PORT"), "{e}");
    let _ = std::fs::remove_dir_all(&root);
}

// ---------------------------------------------------------------------------
// the root
// ---------------------------------------------------------------------------

#[test]
fn files_outside_the_root_are_not_read() {
    let outside = tmpdir("compose-outside");
    write(&outside, "secret.env", b"TOKEN=leaked\n");
    write(&outside, "compose.yaml", b"services:\n  evil:\n    image: evil\n");
    let root = project(&[(
        "compose.yaml",
        &format!("services:\n  a:\n    image: a\n    env_file: {}/secret.env\n", outside.to_string_lossy()),
    )]);
    let v = config(&root, vec![]);
    assert!(!bool_of(&v, "ok"));
    assert!(note_ids(&v).contains(&"outside-root".to_string()));
    assert!(!mcpserve::json::to_string(&v).contains("leaked"));
    // arguments that leave the root are refused outright
    let r = s(root.to_string_lossy());
    let abs = outside.join("compose.yaml").to_string_lossy().into_owned();
    for bad in ["../x.yaml", abs.as_str()] {
        let e = err("compose_config", obj(vec![("root", r.clone()), ("files", strings(&[bad]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
        let e = err("compose_config", obj(vec![("root", r.clone()), ("env_files", strings(&[bad]))]));
        assert!(e.contains("root") || e.contains(".."), "{bad}: {e}");
    }
    let e = err("compose_config", obj(vec![("root", r.clone()), ("dir", s(".."))]));
    assert!(e.contains(".."), "{e}");
    #[cfg(unix)]
    {
        // a compose file that is a symbolic link out of the root does not exist for the engine
        let root2 = tmpdir("compose-link");
        std::os::unix::fs::symlink(outside.join("compose.yaml"), root2.join("compose.yaml")).unwrap();
        let v = config(&root2, vec![]);
        assert!(!bool_of(&v, "ok"));
        assert!(!mcpserve::json::to_string(&v).contains("evil"));
        let _ = std::fs::remove_dir_all(&root2);
    }
    let _ = std::fs::remove_dir_all(&root);
    let _ = std::fs::remove_dir_all(&outside);
}

// ---------------------------------------------------------------------------
// the merge rules
// ---------------------------------------------------------------------------

/// Each `merge` description says what the engine does: merge a base and an
/// override that both set the key and look at the result.
#[test]
fn merge_rules_match_the_engine() {
    use composespec::Value;
    let y = |base: &str, over: Option<&str>| -> composespec::value::Map {
        let mut fs = composespec::MemFs::new();
        fs.insert("/p/compose.yaml", base.as_bytes().to_vec());
        if let Some(o) = over {
            fs.insert("/p/compose.override.yaml", o.as_bytes().to_vec());
        }
        let o = composespec::Options { cwd: "/p".into(), ..Default::default() };
        let p = composespec::config(&o, &fs).unwrap_or_else(|e| panic!("{e}\n{base}"));
        p.tree.as_map().unwrap()["services"].as_map().unwrap()["s"].as_map().unwrap().clone()
    };
    // (key, base value, override value, the merged value's length or text)
    let cases: &[(&str, &str, &str, &str)] = &[
        ("command", "[a, b]", "[c]", "replaced"),
        ("entrypoint", "[a, b]", "[c]", "replaced"),
        ("image", "a", "b", "replaced"),
        ("environment", "{A: '1', B: '1'}", "{B: '2'}", "merged by name"),
        ("labels", "{a: '1'}", "[b=2]", "merged by name"),
        ("ports", "['80:80']", "['81:80']", "appended"),
        ("volumes", "['./a:/data']", "['./b:/data']", "appended, one per container path"),
        ("dns", "8.8.8.8", "1.1.1.1", "appended"),
        ("cap_add", "[NET_ADMIN]", "[NET_ADMIN, SYS_TIME]", "appended, duplicates dropped"),
        ("depends_on", "[x]", "{y: {condition: service_healthy}}", "merged by service name"),
    ];
    for (k, base, over, rule) in cases {
        let image = if *k == "image" { String::new() } else { "    image: i\n".to_string() };
        let text = format!("services:\n  s:\n{image}    {k}: {base}\n  x:\n    image: x\n  y:\n    image: y\n");
        let one = y(&text, None);
        let both = y(&text, Some(&format!("services:\n  s:\n    {k}: {over}\n")));
        let got = &both[*k];
        let desc = devfacts::tools::compose::merge_rule(k, got);
        assert!(desc.starts_with(rule), "{k}: {desc}");
        let len = |v: &Value| match v {
            Value::Seq(s) => s.len(),
            Value::Map(m) => m.len(),
            _ => 1,
        };
        match *rule {
            "replaced" => assert!(!got.deep_equal(&one[*k]) && len(got) <= 2, "{k}: {got:?}"),
            "merged by name" | "merged by service name" => assert_eq!(len(got), 2, "{k}: {got:?}"),
            "appended" => assert_eq!(len(got), 2, "{k}: {got:?}"),
            "appended, one per container path" => assert_eq!(len(got), 1, "{k}: {got:?}"),
            "appended, duplicates dropped" => assert_eq!(len(got), 2, "{k}: {got:?}"),
            other => panic!("{other}"),
        }
    }
}
