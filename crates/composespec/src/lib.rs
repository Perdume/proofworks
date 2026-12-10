#![no_std]
#![forbid(unsafe_code)]
//! composespec: the effective configuration `docker compose config` prints, computed
//! without Docker. A port of docker compose v5.8.1's `config` command and of the
//! compose-go v2.17.0 loader it embeds: interpolation, `.env` and `env_file`
//! precedence, multi-file merge with `!reset` / `!override`, `extends`, profiles,
//! defaults, normalization, the warnings docker compose logs and the exact YAML
//! output.
//!
//! The file system is a callback ([`Fs`]), so the engine also runs in `no_std` and
//! WebAssembly hosts; [`MemFs`] is an in-memory implementation.
//!
//! ```
//! use composespec::{config, MemFs, Options, VarSource};
//!
//! let mut fs = MemFs::new();
//! fs.insert("/srv/app/compose.yaml", "services:\n  web:\n    image: nginx:${TAG}\n");
//! fs.insert("/srv/app/.env", "TAG=1.27\n");
//! let o = Options { cwd: "/srv/app".into(), ..Options::default() };
//! let p = config(&o, &fs).unwrap();
//! assert!(p.yaml.contains("image: nginx:1.27"));
//! assert_eq!(p.variables[0].source, VarSource::DotEnv("/srv/app/.env".into()));
//! ```

extern crate alloc;
#[cfg(feature = "std")]
extern crate std;

pub mod canonical;
pub mod emit;
pub mod gostd;
pub mod gotypes;
pub mod goyaml;
pub mod interp;
pub mod loader;
pub mod merge;
pub mod normalize;
pub mod path;
pub mod paths;
pub mod project;
pub mod schema;
pub mod shortsyntax;
pub mod swarm;
pub mod typed;
pub mod validation;
pub mod value;

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

pub use value::Value;

/// Read access to the files of a project. Paths are absolute, `/`-separated.
pub trait Fs {
    /// The bytes of a regular file, `None` when it does not exist (or is not a file).
    fn read(&self, abs_path: &str) -> Option<Vec<u8>>;
    /// Whether the path is a directory.
    fn is_dir(&self, abs_path: &str) -> bool;
}

/// An in-memory file system.
#[derive(Clone, Debug, Default)]
pub struct MemFs {
    files: BTreeMap<String, Vec<u8>>,
    dirs: BTreeSet<String>,
}

impl MemFs {
    pub fn new() -> MemFs {
        let mut fs = MemFs::default();
        fs.dirs.insert(String::from("/"));
        fs
    }

    /// Adds a file (and its parent directories).
    pub fn insert(&mut self, abs_path: &str, content: impl Into<Vec<u8>>) {
        let p = gostd::clean(abs_path);
        self.add_parents(&p);
        self.files.insert(p, content.into());
    }

    /// Adds a directory (and its parents).
    pub fn mkdir(&mut self, abs_path: &str) {
        let p = gostd::clean(abs_path);
        self.add_parents(&p);
        self.dirs.insert(p);
    }

    fn add_parents(&mut self, p: &str) {
        let mut d = gostd::dir(p);
        loop {
            self.dirs.insert(d.clone());
            let parent = gostd::dir(&d);
            if parent == d {
                break;
            }
            d = parent;
        }
    }
}

impl Fs for MemFs {
    fn read(&self, abs_path: &str) -> Option<Vec<u8>> {
        self.files.get(&gostd::clean(abs_path)).cloned()
    }

    fn is_dir(&self, abs_path: &str) -> bool {
        self.dirs.contains(&gostd::clean(abs_path))
    }
}

/// The host file system (`std` feature).
#[cfg(feature = "std")]
#[derive(Clone, Copy, Debug, Default)]
pub struct StdFs;

#[cfg(feature = "std")]
impl Fs for StdFs {
    fn read(&self, abs_path: &str) -> Option<Vec<u8>> {
        let md = std::fs::metadata(abs_path).ok()?;
        if md.is_dir() {
            return None;
        }
        std::fs::read(abs_path).ok()
    }

    fn is_dir(&self, abs_path: &str) -> bool {
        std::fs::metadata(abs_path).map(|m| m.is_dir()).unwrap_or(false)
    }
}

/// What `docker compose [-f …] [--env-file …] [--profile …] [-p …]
/// [--project-directory …] config` is given.
#[derive(Clone, Debug, Default)]
pub struct Options {
    /// The current directory (absolute).
    pub cwd: String,
    /// The process environment (the shell).
    pub env: BTreeMap<String, String>,
    /// `-f` files, in order (relative to `cwd`). Empty: `COMPOSE_FILE`, then discovery.
    pub config_files: Vec<String>,
    /// `--env-file` files. Empty: `<project dir>/.env`.
    pub env_files: Vec<String>,
    /// `--profile`. Empty: `COMPOSE_PROFILES`.
    pub profiles: Vec<String>,
    /// `-p` (empty: `COMPOSE_PROJECT_NAME`, the files' `name`, the directory name).
    pub project_name: String,
    /// `--project-directory` (empty: the first file's directory).
    pub project_dir: String,
}

/// How many bytes of variable values the references of one project may fetch in all: its
/// `.env` and `env_file` files and every string of its compose files. Beyond that the
/// result is [`ErrorKind::Unsupported`].
///
/// docker compose has no such limit. A reference copies a value, and a value may refer to
/// an earlier one, so a few lines of `.env` can ask for gigabytes (compose-go was measured
/// to build 100 MB from 392 bytes), and a compose file that names one long variable in
/// every string asks for a copy each time.
pub const MAX_EXPANSION: usize = 16 << 20;

/// What went wrong.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    /// docker compose would fail with the same message.
    Config,
    /// `${VAR:?err}` / `${VAR?err}` with the variable missing (also a `Config` error
    /// for docker compose): the variable and the model path.
    MissingRequired { variable: String, path: String },
    /// A feature this engine does not implement (`include`, `jobs`, stdin, …), or a project
    /// beyond what it follows ([`MAX_EXPANSION`]): nothing is said about docker compose.
    Unsupported,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Error {
    pub kind: ErrorKind,
    /// The message docker compose prints (for `Config` / `MissingRequired`).
    pub message: String,
    /// Warnings logged before the error.
    pub warnings: Vec<Warning>,
}

impl Error {
    pub fn config(message: String) -> Error {
        let kind = missing_required(&message).unwrap_or(ErrorKind::Config);
        Error { kind, message, warnings: Vec::new() }
    }

    pub fn unsupported(what: &str) -> Error {
        Error { kind: ErrorKind::Unsupported, message: alloc::format!("unsupported: {what}"), warnings: Vec::new() }
    }
}

fn missing_required(msg: &str) -> Option<ErrorKind> {
    let rest = msg.strip_prefix("error while interpolating ")?;
    let (path, detail) = rest.split_once(": ")?;
    let detail = detail.strip_prefix("required variable ")?;
    let variable = detail.split(' ').next()?;
    Some(ErrorKind::MissingRequired { variable: String::from(variable), path: String::from(path) })
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

/// Where the value of an interpolated variable came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum VarSource {
    /// The process environment.
    Shell,
    /// A `.env` / `--env-file` file (absolute path).
    DotEnv(String),
    /// Set by compose itself (`COMPOSE_PROJECT_NAME`, `PWD`).
    Compose,
    /// Not set: the template's default (or an empty string) was used.
    Unset,
}

/// One variable lookup made by interpolation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VarUse {
    pub name: String,
    pub value: Option<String>,
    pub source: VarSource,
    /// The model path of the interpolated value (`services.web.image`).
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WarningKind {
    /// `The "X" variable is not set. Defaulting to a blank string.`
    UnsetVariable,
    /// `the attribute `version` is obsolete`
    ObsoleteVersion,
    /// A YAML 1.1 boolean (`yes`, `on`, …) cast to a boolean.
    Yaml11Boolean,
    /// An attribute only Swarm honors (`deploy.placement`, `ports[].mode: host`, …).
    SwarmOnly,
    Other,
}

/// A warning docker compose logs (`level=warning`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub kind: WarningKind,
    pub message: String,
    pub variable: Option<String>,
}

fn warning(message: String) -> Warning {
    if let Some(rest) = message.strip_prefix("The \"") {
        if let Some(end) = rest.find("\" variable is not set") {
            let variable = Some(String::from(&rest[..end]));
            return Warning { kind: WarningKind::UnsetVariable, message, variable };
        }
    }
    let kind = if message.contains("the attribute `version` is obsolete") {
        WarningKind::ObsoleteVersion
    } else if message.contains("for boolean is not supported by YAML 1.2") {
        WarningKind::Yaml11Boolean
    } else if swarm::is_swarm_warning(&message) {
        WarningKind::SwarmOnly
    } else {
        WarningKind::Other
    };
    Warning { kind, message, variable: None }
}

/// The effective configuration.
#[derive(Clone, Debug)]
pub struct Project {
    pub name: String,
    /// The compose files read, in order (absolute paths; `-f`, `COMPOSE_FILE` or found).
    pub files: Vec<String>,
    /// Exactly what `docker compose config` prints.
    pub yaml: String,
    /// The same document as a value tree (scalars resolved as YAML 1.2 core would).
    pub tree: Value,
    /// Every variable lookup interpolation made, in order.
    pub variables: Vec<VarUse>,
    pub warnings: Vec<Warning>,
}

/// `docker compose config`.
pub fn config(o: &Options, fs: &dyn Fs) -> Result<Project, Error> {
    let schema = schema::Schema::new();
    let mut cx = loader::Ctx::new(fs, &schema, o.env.clone(), o.cwd.clone());
    let mut warnings = Vec::new();
    let r = run(&mut cx, o, fs, &mut warnings);
    // A limit of the interpolation model is not an error of docker compose, and what the
    // model did not follow is not a result either.
    let r = match cx.it.beyond_model() {
        Some(limit) => Err(Error::unsupported(interp::limit_text(limit))),
        None => r,
    };
    warnings.append(&mut cx.warnings);
    let warnings: Vec<Warning> = warnings.into_iter().map(warning).collect();
    match r {
        Ok(mut p) => {
            p.warnings = warnings;
            Ok(p)
        }
        Err(mut e) => {
            e.warnings = warnings;
            Err(e)
        }
    }
}

fn run(cx: &mut loader::Ctx<'_>, o: &Options, fs: &dyn Fs, warnings: &mut Vec<String>) -> Result<Project, Error> {
    let prep = loader::prepare(cx, o)?;
    let loaded = loader::load(cx, &prep)?;
    warnings.append(&mut cx.warnings);
    let mut p = project::bind(loaded.dict, &loaded.name, warnings).map_err(Error::config)?;
    p.with_profiles(&prep.profiles);
    p.check_consistency().map_err(Error::config)?;
    {
        let mut er = project::EnvResolver { fs, it: &mut cx.it, env: &cx.env, warnings };
        er.services_environment(&mut p, true).map_err(Error::config)?;
        er.services_labels(&mut p).map_err(Error::config)?;
        // docker compose: postProcessProject + runConfigInterpolate
        p.prune();
        er.services_environment(&mut p, true).map_err(Error::config)?;
    }
    p.check_container_names().map_err(Error::config)?;
    let node = p.marshal();
    let yaml = project::escape_dollars(&emit::emit(&node));
    let tree = node_value(&node);
    let variables = cx
        .lookups
        .iter()
        .map(|l| {
            let source = match (&l.value, cx.env_source.get(&l.name)) {
                (None, _) => VarSource::Unset,
                (Some(_), Some(loader::Source::DotEnv(f))) => VarSource::DotEnv(f.clone()),
                (Some(_), Some(loader::Source::Compose)) => VarSource::Compose,
                (Some(_), _) => VarSource::Shell,
            };
            VarUse { name: l.name.clone(), value: l.value.clone(), source, path: l.path.clone() }
        })
        .collect();
    Ok(Project { name: p.name.clone(), files: prep.config_files.clone(), yaml, tree, variables, warnings: Vec::new() })
}

fn node_value(n: &emit::Node) -> Value {
    match n {
        emit::Node::Scalar(s, emit::Style::Plain) => {
            goyaml::scalar_plain(s).unwrap_or_else(|_| Value::Str(s.clone()))
        }
        emit::Node::Scalar(s, _) => Value::Str(s.clone()),
        emit::Node::Seq(items) => Value::Seq(items.iter().map(node_value).collect()),
        emit::Node::Map(entries) => {
            let mut m = value::Map::new();
            for (k, v) in entries {
                let key = match k {
                    emit::Node::Scalar(s, _) => s.clone(),
                    _ => continue,
                };
                m.insert(key, node_value(v));
            }
            Value::Map(m)
        }
    }
}
