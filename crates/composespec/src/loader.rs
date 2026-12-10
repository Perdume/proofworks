//! What `docker compose config` does before it binds the model to Go structs: the
//! project options (environment, `.env` files, compose file discovery, project name,
//! profiles) of docker compose v5.8.1 and compose-go's `cli` package, then compose-go's
//! `loader` pipeline per file and per YAML document (interpolation, `!reset`,
//! `extends`, merge, schema validation, canonical form), default values, path
//! resolution and normalization.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use dotenv_canon::interpolation::{DotenvError, Interpolator};

use crate::canonical;
use crate::goyaml::{self, DecodeError, YDoc};
use crate::gostd;
use crate::interp::{self, Cast, Interp, Lookup};
use crate::merge;
use crate::normalize::{self, Env};
use crate::path::Path;
use crate::paths::Resolver;
use crate::schema::Schema;
use crate::validation;
use crate::value::{Map, Value};
use crate::{Error, Fs, Options};

/// Where a variable of the project environment comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// The caller's environment (the shell).
    Shell,
    /// A `.env` / `--env-file` file.
    DotEnv(String),
    /// Set by compose itself (`COMPOSE_PROJECT_NAME`, `PWD`).
    Compose,
}

/// The loading context shared by every stage.
pub struct Ctx<'a> {
    pub fs: &'a dyn Fs,
    pub schema: &'a Schema,
    pub it: Interpolator,
    pub casts: Vec<(Path, Cast)>,
    /// `ProjectOptions.Environment` / `ConfigDetails.Environment`.
    pub env: Env,
    pub env_source: BTreeMap<String, Source>,
    /// The caller's own environment (`os.Getenv`: HOME, COMPOSE_DISABLE_ENV_FILE).
    pub shell: Env,
    pub cwd: String,
    pub warnings: Vec<String>,
    pub lookups: Vec<Lookup>,
    /// `COMPOSE_*` variables docker compose exported from the env files into `shell`.
    pub exported: BTreeMap<String, Source>,
    version_warned: BTreeSet<String>,
}

fn err(msg: impl Into<String>) -> Error {
    Error::config(msg.into())
}

impl<'a> Ctx<'a> {
    pub fn new(fs: &'a dyn Fs, schema: &'a Schema, shell: Env, cwd: String) -> Ctx<'a> {
        Ctx {
            fs,
            schema,
            it: Interpolator::with_allowance(crate::MAX_EXPANSION),
            casts: interp::casts(),
            env: Env::new(),
            env_source: BTreeMap::new(),
            shell,
            cwd,
            warnings: Vec::new(),
            lookups: Vec::new(),
            exported: BTreeMap::new(),
            version_warned: BTreeSet::new(),
        }
    }

    fn exists(&self, p: &str) -> bool {
        self.fs.is_dir(p) || self.fs.read(p).is_some()
    }

    fn read_text(&self, p: &str) -> Option<String> {
        self.fs.read(p).map(|b| String::from_utf8_lossy(&b).into_owned())
    }

    /// Interpolation over the project environment.
    pub fn interpolate(&mut self, m: Map) -> Result<Map, String> {
        let env = &self.env;
        let lookup = |k: &str| env.get(k).cloned();
        let mut ip = Interp {
            it: &mut self.it,
            env: &lookup,
            casts: &self.casts,
            warnings: &mut self.warnings,
            lookups: &mut self.lookups,
        };
        ip.interpolate(m)
    }
}

// ---------------------------------------------------------------------------------------
// Project options (docker compose v5.8.1 + compose-go cli)

/// What the project options resolve to before loading.
pub struct Prepared {
    pub config_files: Vec<String>,
    pub working_dir: String,
    pub working_dir_explicit: bool,
    pub profiles: Vec<String>,
    /// `-p` or `COMPOSE_PROJECT_NAME`, validated by the loader.
    pub name_explicit: Option<String>,
    /// The directory name, when no file names the project.
    pub name_default: Option<String>,
    pub contents: Vec<String>,
}

/// `GetWorkingDir`.
fn get_working_dir(cx: &Ctx<'_>, working_dir: &Option<String>, config_paths: &[String]) -> String {
    if let Some(wd) = working_dir {
        return gostd::abs(&cx.cwd, wd);
    }
    for p in config_paths {
        if p != "-" {
            return gostd::dir(&gostd::abs(&cx.cwd, p));
        }
    }
    cx.cwd.clone()
}

fn with_env_files(cx: &mut Ctx<'_>, given: &[String], env_files: &mut Vec<String>, working_dir: &Option<String>, config_paths: &[String]) -> Result<(), Error> {
    if !given.is_empty() {
        *env_files = given.to_vec();
        return Ok(());
    }
    if let Some(v) = cx.shell.get("COMPOSE_DISABLE_ENV_FILE") {
        match gostd::parse_bool(v) {
            Err(e) => return Err(err(e.to_string())),
            Ok(true) => return Ok(()),
            Ok(false) => {}
        }
    }
    let wd = get_working_dir(cx, working_dir, config_paths);
    let default = gostd::join(&[&wd, ".env"]);
    if !cx.exists(&default) {
        return Ok(());
    }
    if !cx.fs.is_dir(&default) {
        *env_files = alloc::vec![default];
    }
    Ok(())
}

/// `dotenv.GetEnvFromFile(current, files)`: the variables the files define and the file
/// each one last changed in. Unset variables the files reference are logged.
fn get_env_from_file(cx: &mut Ctx<'_>, current: &Env, env_files: &[String]) -> Result<(Env, BTreeMap<String, String>), Error> {
    let mut vars: Env = Env::new();
    let mut origin: BTreeMap<String, String> = BTreeMap::new();
    for f in env_files {
        let abs = gostd::abs(&cx.cwd, f);
        if !cx.exists(&abs) {
            return Err(err(format!("couldn't find env file: {abs}")));
        }
        if cx.fs.is_dir(&abs) {
            return Err(err(format!("{abs} is a directory")));
        }
        let Some(text) = cx.read_text(&abs) else { return Err(err(format!("couldn't read env file: {abs}"))) };
        let lookup = |k: &str| current.get(k).cloned();
        let (r, unset) = cx.it.parse_dotenv_into(&text, vars.clone(), &lookup, true);
        for u in unset {
            cx.warnings.push(format!("The {} variable is not set. Defaulting to a blank string.", gostd::go_quote(&u)));
        }
        match r {
            Ok(v) => {
                for (k, val) in &v {
                    if vars.get(k) != Some(val) {
                        origin.insert(k.clone(), abs.clone());
                    }
                }
                vars = v;
            }
            Err(e) => return Err(err(format!("failed to read {abs}: {}", dotenv_error(&e)))),
        }
    }
    Ok((vars, origin))
}

/// `WithDotEnv`: the env files merged under the environment.
fn with_dot_env(cx: &mut Ctx<'_>, env_files: &[String]) -> Result<(), Error> {
    let current = cx.env.clone();
    let (vars, origin) = get_env_from_file(cx, &current, env_files)?;
    for (k, v) in vars {
        if !cx.env.contains_key(&k) {
            let src = origin.get(&k).cloned().unwrap_or_default();
            cx.env_source.insert(k.clone(), Source::DotEnv(src));
            cx.env.insert(k, v);
        }
    }
    Ok(())
}

/// docker compose's `setEnvWithDotEnv` (the root command's pre-run): the env files, as
/// given on the command line, read once by `cli.NewProjectOptions(..., WithDotEnv)` and
/// once more against the caller's environment; every `COMPOSE_*` variable they define
/// that the caller's environment lacks is exported into it (`os.Setenv`).
fn set_env_with_dot_env(cx: &mut Ctx<'_>, o: &Options) -> Result<(), Error> {
    let working_dir = if o.project_dir.is_empty() { None } else { Some(gostd::abs(&cx.cwd, &o.project_dir)) };
    let mut env_files: Vec<String> = Vec::new();
    with_env_files(cx, &o.env_files, &mut env_files, &working_dir, &o.config_files)?;
    let shell = cx.shell.clone();
    get_env_from_file(cx, &shell, &env_files)?;
    let (vars, origin) = get_env_from_file(cx, &shell, &env_files)?;
    for (k, v) in vars {
        if k.starts_with("COMPOSE_") && !cx.shell.contains_key(&k) {
            let src = origin.get(&k).cloned().unwrap_or_default();
            cx.exported.insert(k.clone(), Source::DotEnv(src));
            cx.shell.insert(k, v);
        }
    }
    Ok(())
}

/// docker compose's `normalizeProjectOptions`: `--env-file` paths with `~` expanded,
/// made absolute against the working directory of the process.
fn normalize_env_files(cx: &mut Ctx<'_>, files: &[String]) -> Vec<String> {
    let home = cx.shell.get("HOME").cloned();
    files
        .iter()
        .map(|f| {
            let mut r = Resolver { working_dir: "", home: home.as_deref(), warnings: &mut cx.warnings };
            let f = r.expand_user(f);
            if gostd::is_abs(&f) {
                f
            } else {
                gostd::abs(&cx.cwd, &f)
            }
        })
        .collect()
}

pub fn dotenv_error(e: &DotenvError) -> String {
    match e {
        DotenvError::Syntax => String::from("invalid syntax"),
        DotenvError::Interpolation(d) => interp::detail_text(d),
    }
}

fn accept_compose_file(cx: &Ctx<'_>, p: &str) -> Result<String, String> {
    if p == "-" {
        return Ok(String::from(p));
    }
    let abs = gostd::abs(&cx.cwd, p);
    if cx.fs.is_dir(&abs) {
        return Err(format!("{abs} is a directory"));
    }
    if cx.fs.read(&abs).is_none() {
        return Err(format!("stat {abs}: no such file or directory"));
    }
    Ok(abs)
}

const DEFAULT_FILE_NAMES: [&str; 4] = ["compose.yaml", "compose.yml", "docker-compose.yml", "docker-compose.yaml"];
const DEFAULT_OVERRIDE_FILE_NAMES: [&str; 4] =
    ["compose.override.yml", "compose.override.yaml", "docker-compose.override.yml", "docker-compose.override.yaml"];

/// The project options of `docker compose config`, in the order docker compose applies
/// them, and the configuration files read.
pub fn prepare(cx: &mut Ctx<'_>, o: &Options) -> Result<Prepared, Error> {
    set_env_with_dot_env(cx, o)?;
    let given_env_files = normalize_env_files(cx, &o.env_files);
    let mut config_paths: Vec<String> = o.config_files.clone();
    let mut origin: BTreeMap<String, &'static str> = BTreeMap::new();
    let mut working_dir: Option<String> = None;
    // WithWorkingDirectory
    if !o.project_dir.is_empty() {
        working_dir = Some(gostd::abs(&cx.cwd, &o.project_dir));
    }
    // WithOsEnv
    for (k, v) in cx.shell.clone() {
        if !cx.env.contains_key(&k) {
            let src = cx.exported.get(&k).cloned().unwrap_or(Source::Shell);
            cx.env_source.insert(k.clone(), src);
            cx.env.insert(k, v);
        }
    }
    if !cx.shell.contains_key("PWD") {
        cx.env.insert(String::from("PWD"), cx.cwd.clone());
        cx.env_source.insert(String::from("PWD"), Source::Compose);
    }
    let mut env_files: Vec<String> = Vec::new();
    with_env_files(cx, &given_env_files, &mut env_files, &working_dir, &config_paths)?;
    with_dot_env(cx, &env_files)?;
    // WithConfigFileEnv
    if config_paths.is_empty() {
        let sep = match cx.env.get("COMPOSE_PATH_SEPARATOR") {
            Some(s) if !s.is_empty() => s.clone(),
            _ => String::from(":"),
        };
        if let Some(f) = cx.env.get("COMPOSE_FILE").cloned() {
            for entry in f.split(sep.as_str()) {
                let p = accept_compose_file(cx, entry)
                    .map_err(|e| err(format!("compose file {} set by COMPOSE_FILE environment variable is invalid: {e}", gostd::go_quote(entry))))?;
                origin.insert(p.clone(), "set by COMPOSE_FILE environment variable");
                config_paths.push(p);
            }
        }
    }
    // WithDefaultConfigPath
    if config_paths.is_empty() {
        let mut pwd = get_working_dir(cx, &working_dir, &config_paths);
        loop {
            let candidates: Vec<String> =
                DEFAULT_FILE_NAMES.iter().map(|n| gostd::join(&[&pwd, n])).filter(|f| cx.exists(f)).collect();
            if !candidates.is_empty() {
                let winner = candidates[0].clone();
                if candidates.len() > 1 {
                    cx.warnings.push(format!("Found multiple config files with supported names: {}", candidates.join(", ")));
                    cx.warnings.push(format!("Using {winner}"));
                }
                origin.insert(winner.clone(), "found by default file discovery");
                config_paths.push(winner);
                let overrides: Vec<String> =
                    DEFAULT_OVERRIDE_FILE_NAMES.iter().map(|n| gostd::join(&[&pwd, n])).filter(|f| cx.exists(f)).collect();
                if !overrides.is_empty() {
                    if overrides.len() > 1 {
                        cx.warnings.push(format!("Found multiple override files with supported names: {}", overrides.join(", ")));
                        cx.warnings.push(format!("Using {}", overrides[0]));
                    }
                    origin.insert(overrides[0].clone(), "found by default file discovery");
                    config_paths.push(overrides[0].clone());
                }
                break;
            }
            let parent = gostd::dir(&pwd);
            if parent == pwd {
                break;
            }
            pwd = parent;
        }
    }
    with_env_files(cx, &given_env_files, &mut env_files, &working_dir, &config_paths)?;
    with_dot_env(cx, &env_files)?;
    // WithDefaultProfiles
    let profiles: Vec<String> = if o.profiles.is_empty() {
        cx.env.get("COMPOSE_PROFILES").cloned().unwrap_or_default().split(',').map(|s| String::from(s.trim())).collect()
    } else {
        o.profiles.clone()
    };
    // WithName
    if !o.project_name.is_empty() && normalize_project_name(&o.project_name) != o.project_name {
        return Err(err(invalid_project_name(&o.project_name)));
    }
    // LoadProject -> prepare
    let default_dir = get_working_dir(cx, &working_dir, &config_paths);
    if config_paths.is_empty() {
        return Err(err("no configuration file provided: not found"));
    }
    let mut files = Vec::new();
    let mut contents = Vec::new();
    for p in &config_paths {
        if p == "-" {
            return Err(Error::unsupported("reading a compose file from standard input"));
        }
        let abs = gostd::abs(&cx.cwd, p);
        let text = match cx.read_text(&abs) {
            Some(t) if !cx.fs.is_dir(&abs) => t,
            _ => {
                let why = if cx.fs.is_dir(&abs) {
                    format!("{abs} is a directory")
                } else {
                    format!("open {abs}: no such file or directory")
                };
                return Err(err(match origin.get(&abs) {
                    Some(o) => format!("compose file {} {o} is invalid: {why}", gostd::go_quote(&abs)),
                    None => format!("compose file {} is invalid: {why}", gostd::go_quote(&abs)),
                }));
            }
        };
        goyaml::check_line_separators(&text)?;
        files.push(abs);
        contents.push(text);
    }
    let mut named_in_yaml = false;
    if o.project_name.is_empty() {
        for c in &contents {
            match first_doc_name(c) {
                Err(e) => return Err(err(e)),
                Ok(Some(n)) if !n.is_empty() => {
                    named_in_yaml = true;
                    break;
                }
                Ok(_) => {}
            }
        }
    }
    let mut name_explicit = None;
    let mut name_default = None;
    if !o.project_name.is_empty() {
        name_explicit = Some(o.project_name.clone());
    } else if let Some(n) = cx.env.get("COMPOSE_PROJECT_NAME").filter(|n| !n.is_empty()) {
        name_explicit = Some(n.clone());
    } else if !named_in_yaml {
        name_default = Some(normalize_project_name(&gostd::base(&default_dir)));
    }
    Ok(Prepared {
        config_files: files,
        working_dir: default_dir,
        working_dir_explicit: working_dir.is_some(),
        profiles,
        name_explicit,
        name_default,
        contents,
    })
}

/// `yaml.Unmarshal(content, &struct{Name string `yaml:"name"`})`: the first document's
/// `name` as go-yaml decodes a scalar into a string field.
fn first_doc_name(text: &str) -> Result<Option<String>, String> {
    let docs = goyaml::doc_names(text)?;
    match docs.into_iter().next() {
        None => Ok(None),
        Some(r) => r,
    }
}

pub fn normalize_project_name(s: &str) -> String {
    let lower = gostd::go_lower(s);
    let kept: String = lower.chars().filter(|c| matches!(c, 'a'..='z' | '0'..='9' | '_' | '-')).collect();
    String::from(kept.trim_start_matches(['_', '-']))
}

pub fn invalid_project_name(v: &str) -> String {
    format!(
        "invalid project name {}: must consist only of lowercase alphanumeric characters, hyphens, and underscores as well as start with a letter or number",
        gostd::go_quote(v)
    )
}

// ---------------------------------------------------------------------------------------
// The loader

/// What `load` produces: the normalized model, plus the project name.
pub struct Loaded {
    pub dict: Map,
    pub name: String,
}

#[derive(Clone, Debug)]
struct Tracker(Vec<(String, String)>);

impl Tracker {
    fn add(&self, filename: &str, service: &str) -> Result<Tracker, String> {
        let to_add = (String::from(filename), String::from(service));
        if self.0.contains(&to_add) {
            let mut lines = alloc::vec![String::from("Circular reference:"), format!("  {} in {}", self.0[0].1, self.0[0].0)];
            for (f, s) in self.0[1..].iter().chain(core::iter::once(&to_add)) {
                lines.push(format!("  extends {s} in {f}"));
            }
            return Err(lines.join("\n"));
        }
        let mut v = self.0.clone();
        v.push(to_add);
        Ok(Tracker(v))
    }
}

struct ExtendsBase {
    services: Map,
    processor: Vec<Path>,
}

/// One `loadYamlModel` call: its working directory and the extends.file cache.
struct ModelCx {
    working_dir: String,
    cache: BTreeMap<(String, String, String), ExtendsBase>,
}

/// compose-go `loadModelWithContext` + `projectName` + `load`.
pub fn load(cx: &mut Ctx<'_>, prep: &Prepared) -> Result<Loaded, Error> {
    // projectName
    let mut project = String::new();
    if let Some(n) = &prep.name_explicit {
        if normalize_project_name(n) != *n {
            cx.env.insert(String::from("COMPOSE_PROJECT_NAME"), n.clone());
            return Err(err(invalid_project_name(n)));
        }
        project = n.clone();
    } else {
        if let Some(d) = &prep.name_default {
            project = d.clone();
        }
        let mut from_files = String::new();
        for text in &prep.contents {
            if let Ok(docs) = goyaml::doc_names(text) {
                for d in docs {
                    match d {
                        Ok(Some(n)) if !n.is_empty() => from_files = n,
                        Ok(_) => {}
                        Err(_) => break,
                    }
                }
            }
        }
        let mut m = Map::new();
        m.insert(String::from("name"), Value::Str(from_files));
        let interpolated = cx.interpolate(m).map_err(|e| {
            cx.env.insert(String::from("COMPOSE_PROJECT_NAME"), project.clone());
            err(e)
        })?;
        let n = match interpolated.get("name") {
            Some(Value::Str(s)) => s.clone(),
            _ => String::new(),
        };
        let n = normalize_project_name(&n);
        if !n.is_empty() {
            project = n;
        }
    }
    cx.env.insert(String::from("COMPOSE_PROJECT_NAME"), project.clone());
    cx.env_source.insert(String::from("COMPOSE_PROJECT_NAME"), Source::Compose);

    let mut mc = ModelCx { working_dir: prep.working_dir.clone(), cache: BTreeMap::new() };
    let mut dict = Map::new();
    for (file, text) in prep.config_files.iter().zip(&prep.contents) {
        let (d, _) = load_yaml_file(cx, &mut mc, file, text, false, dict)?;
        dict = d;
    }
    dict = canonical::set_default_values(dict).map_err(err)?;
    validation::validate(&dict).map_err(err)?;
    let home = cx.shell.get("HOME").cloned();
    {
        let mut r = Resolver { working_dir: &prep.working_dir, home: home.as_deref(), warnings: &mut cx.warnings };
        r.resolve(&mut dict).map_err(err)?;
    }
    normalize::resolve_environment(&mut dict, &cx.env);

    if dict.is_empty() {
        return Err(err("empty compose file"));
    }
    if project.is_empty() {
        return Err(err("project name must not be empty"));
    }
    // docker compose's OnUnsupportedAttribute report, once on the merged model
    let swarm = crate::swarm::warnings(&dict, cx.schema.attribute_paths());
    cx.warnings.extend(swarm);
    dict.insert(String::from("name"), Value::Str(project.clone()));
    normalize::normalize(&mut dict, &cx.env, &mut cx.warnings).map_err(err)?;
    Ok(Loaded { dict, name: project })
}

/// `loadYamlFile`: the documents of one file merged over `dict`. Returns the merged model
/// and the reset paths of the last document (its `PostProcessor`). `base`: an extended
/// file (no validation, no extends).
fn load_yaml_file(cx: &mut Ctx<'_>, mc: &mut ModelCx, filename: &str, text: &str, base: bool, mut dict: Map) -> Result<(Map, Vec<Path>), Error> {
    let stream = goyaml::parse_stream_prefix(text);
    let mut processor: Vec<Path> = Vec::new();
    for raw in &stream.docs {
        // decoder.Decode(reset): the reset pass and go-yaml's decode, then loadDocument
        let d = goyaml::reset_pass(raw).map_err(|e| err(format!("failed to parse {filename}: {e}")))?;
        processor = d.reset_paths.clone();
        dict = load_document(cx, mc, filename, &d, base, dict)?;
    }
    if let Some(e) = stream.error {
        return Err(err(format!("failed to parse {filename}: {e}")));
    }
    Ok((dict, processor))
}

fn load_document(cx: &mut Ctx<'_>, mc: &mut ModelCx, filename: &str, d: &YDoc, base: bool, dict: Map) -> Result<Map, Error> {
    // prepare
    let raw = goyaml::decode(d).map_err(|e| match e {
        DecodeError::NonStringKey { prefix, key } => {
            let loc = if prefix.is_empty() { String::from("at top level") } else { format!("in {prefix}") };
            err(format!("non-string key {loc}: {key}"))
        }
        DecodeError::GoYaml(m) => err(format!("failed to parse {filename}: yaml: construct errors: line {}: {m}", goyaml::root_line(d))),
        DecodeError::Other(m) => err(m),
    })?;
    let Value::Map(cfg) = raw else { return Err(err("top-level object must be a mapping")) };
    if cfg.contains_key("jobs") {
        return Err(Error::unsupported("the top-level `jobs` attribute"));
    }
    let mut cfg = cx.interpolate(cfg).map_err(err)?;
    promote_aliases(&mut cfg).map_err(err)?;
    // ApplyInclude: a null or empty list is dropped; anything else needs other files
    match cfg.get("include") {
        None => {}
        Some(Value::Null) => {
            cfg.remove("include");
        }
        Some(Value::Seq(items)) if items.is_empty() => {
            cfg.remove("include");
        }
        Some(Value::Seq(_)) => return Err(Error::unsupported("the top-level `include` attribute")),
        Some(v) => return Err(err(format!("`include` must be a list, got {}", gostd::fmt_verb(v, 's')))),
    }
    // expand: processor.Apply(l.dict), then extends
    let mut dict = dict;
    apply_null_overrides(&mut dict, &d.reset_paths);
    if !base {
        apply_extends(cx, mc, filename, &mut cfg, &d.reset_paths)?;
    }
    // merge
    let dict = merge::merge(dict, cfg).map_err(err)?;
    let mut dict = merge::enforce_unicity(dict).map_err(err)?;
    // validate
    if !base {
        cx.schema.validate(&dict).map_err(|e| err(format!("validating {filename}: {e}")))?;
        if dict.contains_key("version") {
            if cx.version_warned.insert(String::from(filename)) {
                cx.warnings.push(format!(
                    "{filename}: the attribute `version` is obsolete, it will be ignored, please remove it to avoid potential confusion"
                ));
            }
            dict.remove("version");
        }
    }
    // canonicalize
    let dict = canonical::canonical(dict, &mut cx.warnings).map_err(err)?;
    let dict = canonical::omit_empty(dict);
    merge::enforce_unicity(dict).map_err(err)
}

/// `promoteAliases`: `x-develop` → `develop`, `x-initialSync` → `initial_sync`.
fn promote_aliases(cfg: &mut Map) -> Result<(), String> {
    let Some(Value::Map(services)) = cfg.get_mut("services") else { return Ok(()) };
    for (name, svc) in services.iter_mut() {
        let Value::Map(s) = svc else { continue };
        let p = Path::new(&["services"]).next(name);
        promote_one(s, "x-develop", "develop", &p)?;
        if let Some(Value::Map(dev)) = s.get_mut("develop") {
            if let Some(Value::Seq(watch)) = dev.get_mut("watch") {
                let wp = p.next("develop").next("watch").next("[]");
                for w in watch.iter_mut() {
                    if let Value::Map(w) = w {
                        promote_one(w, "x-initialSync", "initial_sync", &wp)?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn promote_one(v: &mut Map, from: &str, to: &str, p: &Path) -> Result<(), String> {
    let Some(ext) = v.remove(from) else { return Ok(()) };
    match v.get(to) {
        None | Some(Value::Null) => {
            v.insert(String::from(to), ext);
        }
        Some(existing) => {
            let merged = merge::merge_yaml(ext, existing.clone(), &p.next(to))?;
            v.insert(String::from(to), merged);
        }
    }
    Ok(())
}

/// `ResetProcessor.Apply`: keys matching a recorded path are deleted.
pub fn apply_null_overrides(target: &mut Map, paths: &[Path]) {
    if paths.is_empty() {
        return;
    }
    apply_map(target, &Path::root(), paths);
}

fn apply_map(m: &mut Map, p: &Path, paths: &[Path]) {
    let keys: Vec<String> = m.keys().cloned().collect();
    for k in keys {
        let next = if p.is_root() { Path::new(&[&k]) } else { p.next(&k) };
        if paths.iter().any(|pat| next.matches(pat.as_str())) {
            m.remove(&k);
            continue;
        }
        if let Some(e) = m.get_mut(&k) {
            apply_value(e, &next, paths);
        }
    }
}

fn apply_value(v: &mut Value, p: &Path, paths: &[Path]) {
    match v {
        Value::Map(m) => apply_map(m, p, paths),
        Value::Seq(items) => {
            for (i, e) in items.iter_mut().enumerate() {
                let next = p.next(&format!("[{i}]"));
                if paths.iter().any(|pat| next.matches(pat.as_str())) {
                    continue;
                }
                apply_value(e, &next, paths);
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------------------
// extends

fn apply_extends(cx: &mut Ctx<'_>, mc: &mut ModelCx, filename: &str, dict: &mut Map, post: &[Path]) -> Result<(), Error> {
    let Some(a) = dict.get_mut("services") else { return Ok(()) };
    let Value::Map(entries) = a else { return Err(err("services must be a mapping")) };
    let names: Vec<String> = entries.keys().cloned().collect();
    for name in names {
        let merged = service_extends(cx, mc, filename, "services", &name, entries, &Tracker(Vec::new()), post, post)?;
        entries.insert(name, merged.unwrap_or(Value::Null));
    }
    Ok(())
}

fn kind_of(section: &str) -> &str {
    section.strip_suffix('s').unwrap_or(section)
}

/// `applyServiceExtends`. `post` is the processor of the document being loaded (applied
/// to every base); `processor` the one of the file `services` comes from.
#[allow(clippy::too_many_arguments)]
fn service_extends(
    cx: &mut Ctx<'_>,
    mc: &mut ModelCx,
    filename: &str,
    section: &str,
    name: &str,
    services: &mut Map,
    tracker: &Tracker,
    processor: &[Path],
    post: &[Path],
) -> Result<Option<Value>, Error> {
    let s = services.get(name).cloned().unwrap_or(Value::Null);
    if s.is_null() {
        return Ok(None);
    }
    let Value::Map(service) = s else { return Err(err(format!("{section}.{name} must be a mapping"))) };
    let Some(extends) = service.get("extends").cloned() else { return Ok(Some(Value::Map(service))) };
    let mut reference = String::new();
    let mut file: Option<Value> = None;
    match &extends {
        Value::Map(v) => {
            match v.get("service") {
                Some(Value::Str(r)) => reference = r.clone(),
                _ => return Err(err(format!("extends.{name}.service is required"))),
            }
            file = v.get("file").cloned().filter(|f| !f.is_null());
        }
        Value::Str(r) => reference = r.clone(),
        _ => {}
    }
    let mut filename = String::from(filename);
    let mut base_services: Option<Map> = None;
    let mut base_processor: Vec<Path> = processor.to_vec();
    if let Some(f) = file {
        let Value::Str(ref_filename) = f else { return Err(err(format!("extends.{name}.file must be a string"))) };
        let (svcs, proc_) = extends_base_from_file(cx, mc, section, name, &reference, &filename, &ref_filename)?;
        base_services = Some(svcs);
        base_processor = proc_;
        filename = ref_filename;
    } else if !services.contains_key(&reference) {
        return Err(err(format!(
            "cannot extend {} {} in {}: {} {} not found",
            kind_of(section),
            gostd::go_quote(name),
            filename,
            kind_of(section),
            gostd::go_quote(&reference)
        )));
    }
    let tracker = tracker.add(&filename, name).map_err(err)?;
    let base = match base_services.as_mut() {
        Some(bs) => service_extends(cx, mc, &filename, section, &reference, bs, &tracker, &base_processor.clone(), &base_processor)?,
        None => service_extends(cx, mc, &filename, section, &reference, services, &tracker, &base_processor.clone(), &base_processor)?,
    };
    let Some(base) = base else { return Ok(Some(Value::Map(service))) };
    let Value::Map(source) = base else { return Ok(Some(Value::Map(service))) };
    // post.Apply({section: {name: source}})
    let mut wrapper = Map::new();
    let mut inner = Map::new();
    inner.insert(String::from(name), Value::Map(source));
    wrapper.insert(String::from(section), Value::Map(inner));
    apply_null_overrides(&mut wrapper, post);
    let source = match wrapper.remove(section) {
        Some(Value::Map(mut inner)) => match inner.remove(name) {
            Some(Value::Map(m)) => m,
            _ => Map::new(),
        },
        _ => Map::new(),
    };
    let mut merged = merge::extend_service(source, service).map_err(err)?;
    merged.remove("extends");
    let merged = Value::Map(merged);
    match base_services.as_mut() {
        Some(bs) => {
            bs.insert(String::from(name), merged.clone());
        }
        None => {
            services.insert(String::from(name), merged.clone());
        }
    }
    Ok(Some(merged))
}

fn extends_base_from_file(
    cx: &mut Ctx<'_>,
    mc: &mut ModelCx,
    section: &str,
    name: &str,
    reference: &str,
    path: &str,
    ref_path: &str,
) -> Result<(Map, Vec<Path>), Error> {
    let wd = mc.working_dir.clone();
    let local = gostd::abs(&wd, ref_path);
    // localResourceLoader.Dir
    let mut dirpath = local.clone();
    if !cx.fs.is_dir(&dirpath) {
        dirpath = gostd::abs(&wd, &gostd::dir(ref_path));
    }
    let relworkingdir = gostd::rel(&wd, &dirpath).unwrap_or(dirpath);
    let key = (local.clone(), relworkingdir.clone(), String::from(section));
    let base = match mc.cache.get(&key) {
        Some(b) => ExtendsBase { services: b.services.clone(), processor: b.processor.clone() },
        None => {
            let b = load_extends_base(cx, mc, section, name, &local, &relworkingdir)?;
            mc.cache.insert(key, ExtendsBase { services: b.services.clone(), processor: b.processor.clone() });
            b
        }
    };
    if !base.services.contains_key(reference) {
        return Err(err(format!(
            "cannot extend {} {} in {}: {} {} not found in {}",
            kind_of(section),
            gostd::go_quote(name),
            path,
            kind_of(section),
            gostd::go_quote(reference),
            ref_path
        )));
    }
    Ok((base.services, base.processor))
}

fn load_extends_base(cx: &mut Ctx<'_>, mc: &mut ModelCx, section: &str, name: &str, local: &str, relworkingdir: &str) -> Result<ExtendsBase, Error> {
    let text = match cx.fs.read(local) {
        Some(b) if !cx.fs.is_dir(local) => String::from_utf8_lossy(&b).into_owned(),
        _ => {
            if cx.fs.is_dir(local) {
                return Err(err(format!("read {local}: is a directory")));
            }
            return Err(err(format!("open {local}: no such file or directory")));
        }
    };
    goyaml::check_line_separators(&text)?;
    let (mut source, processor) = load_yaml_file(cx, mc, local, &text, true, Map::new())?;
    let Some(m) = source.get(section) else {
        return Err(err(format!("cannot extend {} {} in {local}: no {section} section", kind_of(section), gostd::go_quote(name))));
    };
    if !matches!(m, Value::Map(_)) {
        return Err(err(format!(
            "cannot extend {} {} in {local}: {section} must be a mapping",
            kind_of(section),
            gostd::go_quote(name)
        )));
    }
    let home = cx.shell.get("HOME").cloned();
    {
        let mut r = Resolver { working_dir: relworkingdir, home: home.as_deref(), warnings: &mut cx.warnings };
        r.resolve(&mut source).map_err(err)?;
    }
    let services = match source.remove(section) {
        Some(Value::Map(m)) => m,
        _ => Map::new(),
    };
    Ok(ExtendsBase { services, processor })
}

/// Boxed for the public API: keeps `Ctx` lifetimes out of it.
pub type BoxedCtx<'a> = Box<Ctx<'a>>;
