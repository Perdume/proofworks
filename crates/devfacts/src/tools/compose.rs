//! Docker Compose: the effective configuration `docker compose config` prints,
//! and where each part of it came from.
//!
//! - `compose_config`: the effective configuration of every service, the file
//!   and line of each key and how compose combined the files that set it, every
//!   variable interpolation used and where its value came from, unset
//!   variables, services left out by profiles, and the exact error docker
//!   compose would stop with.
//!
//! Engine: `composespec` (compose-go v2.17.0's loader and docker compose
//! v5.8.1's `config` command ported, checked against docker compose v5.8.1's
//! recorded answers on every gate run). The engine reads files only through [`RootFs`], which
//! keeps every read inside the root.

use crate::root::{read_file, Root, ROOT_DESCRIPTION};
use crate::val::{arr, b, get, get_bool, get_str, get_strings, n, null, obj, opt_s, plural, s};
use composespec::{ErrorKind, Fs, Options, Value, VarSource, WarningKind};
use mcpserve::{Json, Tool, ToolResult};
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

/// The tools of this group, in the order clients list them.
pub fn tools() -> Vec<Tool> {
    vec![compose_config()]
}

/// Most `-f` files, `--env-file` files, profiles or service names in one call.
const MAX_LIST: usize = 64;
/// Most shell variables in one call.
const MAX_ENV: usize = 1000;
/// Deepest `extends` chain followed for provenance.
const MAX_EXTENDS: usize = 32;
/// Most files the engine may read in one call (every `exists` probe counts once).
const MAX_READS: usize = 2000;

/// File names compose looks for, in its order (compose-go `DefaultFileNames`).
const DEFAULT_NAMES: &[&str] = &[
    "compose.yaml",
    "compose.yml",
    "docker-compose.yml",
    "docker-compose.yaml",
    "compose.override.yaml",
    "compose.override.yml",
    "docker-compose.override.yml",
    "docker-compose.override.yaml",
];

/// Top-level keys of a Compose file: a YAML file read with one of these is a
/// compose file (as opposed to a `.env` or `env_file` file).
const TOP_LEVEL: &[&str] = &["services", "networks", "volumes", "secrets", "configs", "models", "name", "include", "version"];

fn tool_error(message: impl Into<String>) -> ToolResult {
    ToolResult::error(message)
}

fn compose_config() -> Tool {
    let input = format!(
        r#"{{"type":"object","properties":{{
"root":{{"type":"string","description":"{ROOT_DESCRIPTION}"}},
"dir":{{"type":"string","minLength":1,"description":"The directory docker compose runs in, relative to the root (default: the root). Without files, compose looks for compose.yaml, compose.yml, docker-compose.yml or docker-compose.yaml here and then in each parent directory up to the root, plus the matching override file next to it."}},
"files":{{"type":"array","items":{{"type":"string","minLength":1}},"minItems":1,"maxItems":{MAX_LIST},"description":"Compose files, as -f gives them, in order, relative to the root. Later files are merged over earlier ones. Default: COMPOSE_FILE (from env or the project's .env), else the discovered file and its override file."}},
"env":{{"type":"object","additionalProperties":true,"description":"The shell environment docker compose is run with, as {{\"NAME\":\"value\"}} (string values). Shell variables win over .env. Default: none; the tool never reads its own process environment."}},
"env_files":{{"type":"array","items":{{"type":"string","minLength":1}},"minItems":1,"maxItems":{MAX_LIST},"description":"--env-file files, relative to the root. Default: .env in the project directory."}},
"profiles":{{"type":"array","items":{{"type":"string"}},"minItems":1,"maxItems":{MAX_LIST},"description":"--profile values. Default: COMPOSE_PROFILES. Services with profiles: are left out unless one of their profiles is enabled."}},
"project_name":{{"type":"string","minLength":1,"description":"-p. Default: COMPOSE_PROJECT_NAME, else the top-level name: of the files, else the project directory's name."}},
"project_directory":{{"type":"string","minLength":1,"description":"--project-directory, relative to the root. Default: the directory of the first compose file. Relative paths in the files (build contexts, bind mounts, env_file) resolve against it."}},
"services":{{"type":"array","items":{{"type":"string","minLength":1}},"minItems":1,"maxItems":{MAX_LIST},"description":"Report only these services (the configuration is still computed for the whole project). Default: every service."}},
"include_yaml":{{"type":"boolean","description":"Also return the exact text docker compose config prints (default false)."}}
}},"additionalProperties":false}}"#
    );
    let source_item = r#"{"type":"object","properties":{
"file":{"type":"string","description":"Root-relative path of the compose file."},
"line":{"type":"integer","description":"1-based line of the key."},
"tag":{"type":["string","null"],"enum":["!reset","!override",null],"description":"!reset: the value is discarded (the key is removed). !override: the value replaces the merged value instead of being merged with it."},
"via":{"type":["string","null"],"description":"null when the service itself sets the key in that file; otherwise how the key reaches the service, e.g. extends: base (common.yaml)."}
},"required":["file","line","tag","via"],"additionalProperties":false}"#;
    let output = format!(
        r#"{{"type":"object","properties":{{
"ok":{{"type":"boolean","description":"false when docker compose config would fail; error says why."}},
"project":{{"type":["string","null"],"description":"The project name (null when the configuration fails)."}},
"files":{{"type":"object","description":"The files compose read, root-relative.","properties":{{
"compose":{{"type":"array","items":{{"type":"string"}},"description":"The compose files: the -f, COMPOSE_FILE or discovered files in merge order, then the extends files read."}},
"env":{{"type":"array","items":{{"type":"string"}},"description":".env / --env-file files whose variables were used for interpolation, and env_file files read into services."}}
}},"required":["compose","env"],"additionalProperties":false}},
"services":{{"type":"array","description":"The services in the effective configuration (only those asked for), in name order.","items":{{"type":"object","properties":{{
"name":{{"type":"string"}},
"config":{{"type":"object","additionalProperties":true,"description":"The service exactly as docker compose config prints it, as JSON: interpolated, merged, normalized (long syntax for ports, volumes, depends_on, ...), with relative paths made absolute."}},
"keys":{{"type":"array","description":"Each key of config: where the files set it and how compose combined them.","items":{{"type":"object","properties":{{
"key":{{"type":"string"}},
"set_in":{{"type":"array","items":{source_item},"description":"Every place that sets this key for this service, in the order compose applies them. Empty when compose added the key itself."}},
"merge":{{"type":"string","description":"How compose combines this key when several files or an extends set it."}}
}},"required":["key","set_in","merge"],"additionalProperties":false}}}},
"absent_keys":{{"type":"array","description":"Keys the files set for this service that the effective configuration does not have: removed by !reset, or left empty (compose omits empty values).","items":{{"type":"object","properties":{{
"key":{{"type":"string"}},
"set_in":{{"type":"array","items":{source_item}}}
}},"required":["key","set_in"],"additionalProperties":false}}}},
"variables":{{"type":"array","items":{{"type":"string"}},"description":"Names of the variables interpolated into this service, in name order."}}
}},"required":["name","config","keys","absent_keys","variables"],"additionalProperties":false}}}},
"inactive_services":{{"type":"array","description":"Services the files define that the effective configuration leaves out because none of their profiles is enabled.","items":{{"type":"object","properties":{{
"name":{{"type":"string"}},
"profiles":{{"type":"array","items":{{"type":"string"}},"description":"The profiles that would enable it, as written."}},
"file":{{"type":"string"}},
"line":{{"type":"integer"}}
}},"required":["name","profiles","file","line"],"additionalProperties":false}}}},
"resources":{{"type":"object","additionalProperties":true,"description":"The top-level networks, volumes, secrets, configs and models of the effective configuration, as JSON (absent sections are left out)."}},
"variables":{{"type":"array","description":"Every variable interpolation looked up, once per name, in first-use order.","items":{{"type":"object","properties":{{
"name":{{"type":"string"}},
"value":{{"type":["string","null"],"description":"null when the variable is not set."}},
"source":{{"type":"string","enum":["shell","env_file","compose","unset"],"description":"shell: the env argument. env_file: a .env or --env-file file (file). compose: set by compose itself (PWD). unset: not set anywhere; the default written in the file, or an empty string, was used."}},
"file":{{"type":["string","null"],"description":"For env_file: the root-relative file."}},
"used_at":{{"type":"array","items":{{"type":"string"}},"description":"The configuration paths it was interpolated into, e.g. services.web.image."}},
"blank":{{"type":"boolean","description":"true when the variable is unset and had no default, so compose used an empty string and warned."}}
}},"required":["name","value","source","file","used_at","blank"],"additionalProperties":false}}}},
"warnings":{{"type":"array","description":"The warnings docker compose logs. swarm_only: an attribute only Swarm honors (deploy.placement, ports mode: host, ...), which docker compose up ignores.","items":{{"type":"object","properties":{{
"kind":{{"type":"string","enum":["unset_variable","obsolete_version","yaml11_boolean","swarm_only","other"]}},
"message":{{"type":"string"}},
"variable":{{"type":["string","null"]}}
}},"required":["kind","message","variable"],"additionalProperties":false}}}},
"error":{{"type":["object","null"],"description":"Why docker compose config fails (null when it succeeds).","properties":{{
"kind":{{"type":"string","enum":["config","missing_required","unsupported"],"description":"config: docker compose stops with message. missing_required: a ${{VAR:?message}} or ${{VAR?message}} variable is missing. unsupported: the configuration uses something this engine does not model (include entries, jobs, remote compose files, a raw U+2028/U+2029 in a compose file); docker compose's answer is unknown."}},
"message":{{"type":"string","description":"The message docker compose prints."}},
"variable":{{"type":["string","null"]}},
"path":{{"type":["string","null"],"description":"For missing_required: where the variable is used."}}
}},"required":["kind","message","variable","path"],"additionalProperties":false}},
"yaml":{{"type":["string","null"],"description":"With include_yaml: the exact text docker compose config prints."}},
"notes":{{"type":"array","description":"Problems with the question rather than the files: files outside the root that were not read, service names that do not exist.","items":{{"type":"object","properties":{{"id":{{"type":"string","enum":["outside-root","unreadable","unknown-service","no-shell-env"]}},"message":{{"type":"string"}}}},"required":["id","message"],"additionalProperties":false}}}}
}},"required":["ok","project","files","services","inactive_services","resources","variables","warnings","error","yaml","notes"],"additionalProperties":false}}"#
    );
    Tool::new(
        "compose_config",
        "What docker compose config resolves this project to",
        "Computes the effective Docker Compose configuration exactly as `docker compose config` prints it (docker compose v5.8.1 with compose-go v2.17.0), without Docker: variable interpolation (${VAR:-default}, ${VAR:?error}, $$), .env and --env-file precedence under the shell environment, multi-file merge with !reset and !override, extends, profiles and normalization. For each service it reports the file and line of every key and how compose combined the files that set it, every variable used and where its value came from, unset variables that became empty strings, and services left out by profiles; when the configuration is invalid it returns the error docker compose would print. Call it before writing, reviewing or debugging compose files and overrides (\"why is this environment variable empty?\", \"which port mapping wins?\", \"why is my service missing?\") instead of reasoning it out: override files append ports and volumes but replace command, environment merges by key, shell variables beat .env, and an unset variable silently becomes an empty string. Reads files only inside the project root; never runs Docker.",
        &input,
        compose_handler,
    )
    .output_schema(&output)
    .read_only()
    .idempotent()
}

// ---------------------------------------------------------------------------
// the file system the engine sees
// ---------------------------------------------------------------------------

/// The engine's view of the disk: the root and nothing outside it.
struct RootFs<'a> {
    root: &'a Root,
    /// The root as a `/`-separated absolute path, as the engine spells paths.
    base: String,
    /// Every path the engine read and found, root-relative, in first-read order.
    order: RefCell<Vec<String>>,
    /// Cache of reads by root-relative path (`None`: absent).
    cache: RefCell<BTreeMap<String, Option<Vec<u8>>>>,
    /// Paths outside the root the engine asked for (absolute).
    outside: RefCell<BTreeSet<String>>,
    /// Files that exist but could not be read, with the reason.
    unreadable: RefCell<BTreeMap<String, String>>,
    reads: RefCell<usize>,
}

impl<'a> RootFs<'a> {
    fn new(root: &'a Root, base: String) -> RootFs<'a> {
        RootFs {
            root,
            base,
            order: RefCell::new(Vec::new()),
            cache: RefCell::new(BTreeMap::new()),
            outside: RefCell::new(BTreeSet::new()),
            unreadable: RefCell::new(BTreeMap::new()),
            reads: RefCell::new(0),
        }
    }

    /// The root-relative path of an absolute engine path, or `None` (after
    /// recording it) when it is outside the root or leads out of it.
    fn inside(&self, abs: &str) -> Option<String> {
        let rest = if abs == self.base {
            ""
        } else if self.base == "/" {
            abs.strip_prefix('/')?
        } else {
            match abs.strip_prefix(self.base.as_str()).and_then(|r| r.strip_prefix('/')) {
                Some(r) => r,
                None => {
                    self.outside.borrow_mut().insert(abs.to_string());
                    return None;
                }
            }
        };
        if rest.is_empty() {
            return Some(String::new());
        }
        match self.root.resolve(rest) {
            Ok(rp) => Some(rp.rel),
            Err(_) => {
                self.outside.borrow_mut().insert(abs.to_string());
                None
            }
        }
    }

    fn abs_of(&self, rel: &str) -> std::path::PathBuf {
        if rel.is_empty() { self.root.dir.clone() } else { self.root.dir.join(rel) }
    }

    /// The bytes of a root-relative file the engine has read.
    fn cached(&self, rel: &str) -> Option<Vec<u8>> {
        self.cache.borrow().get(rel).cloned().flatten()
    }
}

impl Fs for RootFs<'_> {
    fn read(&self, abs: &str) -> Option<Vec<u8>> {
        let rel = self.inside(abs)?;
        if let Some(hit) = self.cache.borrow().get(&rel) {
            return hit.clone();
        }
        {
            let mut reads = self.reads.borrow_mut();
            *reads += 1;
            if *reads > MAX_READS {
                return None;
            }
        }
        let body = match read_file(&self.abs_of(&rel), true) {
            Ok(b) => b,
            Err(e) => {
                self.unreadable.borrow_mut().insert(rel.clone(), e.to_string());
                None
            }
        };
        if body.is_some() {
            self.order.borrow_mut().push(rel.clone());
        }
        self.cache.borrow_mut().insert(rel, body.clone());
        body
    }

    fn is_dir(&self, abs: &str) -> bool {
        match self.inside(abs) {
            Some(rel) => self.abs_of(&rel).is_dir(),
            None => false,
        }
    }
}

// ---------------------------------------------------------------------------
// where each key came from
// ---------------------------------------------------------------------------

/// One compose file, parsed for line numbers.
struct ComposeFile {
    rel: String,
    docs: Vec<yamlguard::Document>,
}

/// One place that sets a key of a service.
#[derive(Clone)]
struct Place {
    key: String,
    file: String,
    line: usize,
    tag: Option<String>,
    via: Option<String>,
}

fn parse_yaml(text: &str) -> Option<Vec<yamlguard::Document>> {
    let limits = yamlguard::Limits { libyaml_indentation: true, ..yamlguard::Limits::default() };
    yamlguard::load_with_limits(text, &limits)
        .or_else(|_| yamlguard::load(text))
        .ok()
}

/// Whether a parsed file is a compose file: some document is a mapping with a
/// compose top-level key.
fn is_compose(docs: &[yamlguard::Document]) -> bool {
    docs.iter().any(|d| TOP_LEVEL.iter().any(|k| d.get(d.root, k).is_some()))
}

/// The `services.<name>` mappings of a file, with the document they are in.
fn service_nodes<'d>(f: &'d ComposeFile, name: &str) -> Vec<(&'d yamlguard::Document, yamlguard::NodeId)> {
    let mut out = Vec::new();
    for d in &f.docs {
        if let Some(svcs) = d.get(d.root, "services") {
            if let Some(svc) = d.get(svcs, name) {
                let svc = d.resolve(svc);
                if matches!(d.node(svc).kind, yamlguard::NodeKind::Mapping { .. }) {
                    out.push((d, svc));
                }
            }
        }
    }
    out
}

/// The `(key, value)` entries of a mapping node, keys as text.
fn entries(d: &yamlguard::Document, map: yamlguard::NodeId) -> Vec<(String, yamlguard::NodeId, yamlguard::NodeId)> {
    match &d.node(d.resolve(map)).kind {
        yamlguard::NodeKind::Mapping { entries, .. } => entries
            .iter()
            .filter_map(|&(k, v)| d.scalar(k).map(|t| (t.to_string(), k, v)))
            .collect(),
        _ => Vec::new(),
    }
}

/// Every service name a file defines, with its line and its `profiles` as written.
fn defined_services(f: &ComposeFile) -> Vec<(String, usize, Vec<String>)> {
    let mut out = Vec::new();
    for d in &f.docs {
        let Some(svcs) = d.get(d.root, "services") else { continue };
        for (name, k, v) in entries(d, svcs) {
            let mut profiles = Vec::new();
            if let Some(p) = d.get(v, "profiles") {
                if let yamlguard::NodeKind::Sequence { items, .. } = &d.node(d.resolve(p)).kind {
                    profiles.extend(items.iter().filter_map(|&i| d.scalar(i).map(str::to_string)));
                }
            }
            out.push((name, d.node(k).start.line + 1, profiles));
        }
    }
    out
}

/// Joins a path relative to a root-relative directory, cleaning `.` and `..`;
/// `None` when it leaves the root.
fn join_rel(dir: &str, path: &str) -> Option<String> {
    let mut parts: Vec<&str> = if path.starts_with('/') { Vec::new() } else { dir.split('/').filter(|p| !p.is_empty()).collect() };
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

fn parent_dir(rel: &str) -> &str {
    rel.rfind('/').map_or("", |i| &rel[..i])
}

struct Provenance<'a> {
    fs: &'a RootFs<'a>,
    files: Vec<ComposeFile>,
    /// Files parsed on demand for `extends: {file: ...}` (root-relative).
    extra: RefCell<BTreeMap<String, Option<ComposeFile>>>,
}

impl<'a> Provenance<'a> {
    fn new(fs: &'a RootFs<'a>, compose: &[String]) -> Provenance<'a> {
        let mut files = Vec::new();
        for rel in compose {
            if let Some(docs) = fs.cached(rel).and_then(|b| String::from_utf8(b).ok()).and_then(|t| parse_yaml(&t)) {
                files.push(ComposeFile { rel: rel.clone(), docs });
            }
        }
        Provenance { fs, files, extra: RefCell::new(BTreeMap::new()) }
    }

    /// Every place that sets a key of `service`, in the order compose applies them.
    fn places(&self, service: &str, top: &BTreeSet<String>) -> Vec<Place> {
        let mut out = Vec::new();
        for f in &self.files {
            if !top.contains(&f.rel) {
                continue;
            }
            for (d, node) in service_nodes(f, service) {
                let mut seen = BTreeSet::new();
                seen.insert((f.rel.clone(), service.to_string()));
                self.extends(&f.rel, d, node, &mut out, &mut seen, 0);
                push_keys(&f.rel, d, node, None, &mut out);
            }
        }
        out
    }

    /// The places an `extends` of the service at `node` brings in, base first.
    fn extends(
        &self,
        file: &str,
        d: &yamlguard::Document,
        node: yamlguard::NodeId,
        out: &mut Vec<Place>,
        seen: &mut BTreeSet<(String, String)>,
        depth: usize,
    ) {
        if depth >= MAX_EXTENDS {
            return;
        }
        let Some(ext) = d.get(node, "extends") else { return };
        let (base, other) = match d.scalar(ext) {
            Some(name) => (name.to_string(), None),
            None => {
                let Some(name) = d.get(ext, "service").and_then(|n| d.scalar(n)) else { return };
                (name.to_string(), d.get(ext, "file").and_then(|n| d.scalar(n)).map(str::to_string))
            }
        };
        let base_file = match &other {
            None => file.to_string(),
            Some(p) => match join_rel(parent_dir(file), p) {
                Some(r) => r,
                None => return,
            },
        };
        if !seen.insert((base_file.clone(), base.clone())) {
            return;
        }
        let via = match &other {
            None => format!("extends: {base}"),
            Some(_) => format!("extends: {base} ({base_file})"),
        };
        let run = |cf: &ComposeFile, out: &mut Vec<Place>, seen: &mut BTreeSet<(String, String)>| {
            for (bd, bnode) in service_nodes(cf, &base) {
                let mut inner = Vec::new();
                self.extends(&cf.rel, bd, bnode, &mut inner, seen, depth + 1);
                for mut p in inner {
                    p.via = Some(format!("{via}, {}", p.via.unwrap_or_default()));
                    out.push(p);
                }
                push_keys(&cf.rel, bd, bnode, Some(&via), out);
            }
        };
        if base_file == file {
            if let Some(cf) = self.files.iter().find(|f| f.rel == file) {
                run(cf, out, seen);
                return;
            }
        }
        if let Some(cf) = self.files.iter().find(|f| f.rel == base_file) {
            run(cf, out, seen);
            return;
        }
        if !self.extra.borrow().contains_key(&base_file) {
            let parsed = self
                .fs
                .cached(&base_file)
                .and_then(|b| String::from_utf8(b).ok())
                .and_then(|t| parse_yaml(&t))
                .map(|docs| ComposeFile { rel: base_file.clone(), docs });
            self.extra.borrow_mut().insert(base_file.clone(), parsed);
        }
        let extra = self.extra.borrow();
        if let Some(Some(cf)) = extra.get(&base_file) {
            run(cf, out, seen);
        }
    }
}

/// The keys of a service mapping as places.
fn push_keys(file: &str, d: &yamlguard::Document, node: yamlguard::NodeId, via: Option<&str>, out: &mut Vec<Place>) {
    for (key, k, v) in entries(d, node) {
        if key == "extends" {
            continue;
        }
        let tag = d.node(v).tag.clone().filter(|t| t == "!reset" || t == "!override");
        out.push(Place { key, file: file.to_string(), line: d.node(k).start.line + 1, tag, via: via.map(str::to_string) });
    }
}

fn place_json(p: &Place) -> Json {
    obj(vec![("file", s(&p.file)), ("line", n(p.line)), ("tag", opt_s(p.tag.clone())), ("via", opt_s(p.via.clone()))])
}

/// How compose combines a service key that several files (or an `extends`)
/// set: compose-go's per-path mergers (`override.MergeYaml`) and the
/// de-duplication that follows them (`override.EnforceUnicity`). The contract
/// test `merge_rules_match_the_engine` checks every rule against
/// `composespec::merge`.
pub fn merge_rule(key: &str, value: &Value) -> &'static str {
    match key {
        "command" | "entrypoint" => {
            "replaced as a whole: the last file that sets it wins (lists are not appended)"
        }
        "environment" | "labels" | "annotations" | "sysctls" => {
            "merged by name: entries of every file are kept, and for the same name the later file wins (list and mapping forms mix)"
        }
        "depends_on" => {
            "merged by service name; settings for the same dependency are merged key by key, later file winning"
        }
        "networks" | "models" => {
            "merged by name (list and mapping forms mix); settings for the same name are merged key by key"
        }
        "env_file" => "appended in file order, one entry per path (a later entry for the same path replaces it in place)",
        "dns" | "dns_opt" | "dns_search" | "tmpfs" => {
            "appended: a single value becomes a list, later entries are added after earlier ones, and an entry with the same text before = replaces the earlier one in place"
        }
        "extra_hosts" | "label_file" => {
            "appended: a single value or mapping becomes a list, later entries are added after earlier ones, exact duplicates dropped"
        }
        "logging" => {
            "merged key by key when both files name the same driver (or one names none); a different driver replaces the whole block"
        }
        "build" => "merged key by key (a string is read as {context: ...} first)",
        "ulimits" => "merged by limit name; for the same limit the later file wins",
        "healthcheck" => "merged key by key; test is replaced as a whole",
        "ports" => {
            "appended: later files add mappings; only an identical mapping (same host IP, published port, target and protocol) is dropped, so a mapping is never replaced by one on the same target"
        }
        "volumes" => "appended, one per container path: a later mount on the same target replaces the earlier one in place",
        "secrets" => "appended, one per target (default /run/secrets/<name>): a later entry for the same target replaces the earlier one in place",
        "configs" => "appended, one per target (default /<name>): a later entry for the same target replaces the earlier one in place",
        "devices" => "appended, one per container path: a later entry for the same path replaces the earlier one in place",
        "cap_add" | "cap_drop" | "profiles" | "links" | "expose" => "appended, duplicates dropped",
        _ => match value {
            Value::Map(_) => "merged key by key (nested keys follow the same rules: mappings merge, lists append, single values are replaced)",
            Value::Seq(_) => "appended: later entries are added after earlier ones, exact duplicates dropped",
            _ => "replaced: the last file that sets it wins",
        },
    }
}

// ---------------------------------------------------------------------------
// values
// ---------------------------------------------------------------------------

/// A configuration value as JSON. Integers beyond 2^53 and non-finite floats
/// are given as the text docker compose prints.
fn to_json(v: &Value) -> Json {
    const EXACT: i64 = 1 << 53;
    match v {
        Value::Null => Json::Null,
        Value::Bool(x) | Value::OptOut(x) => Json::Bool(*x),
        Value::Int(i) | Value::Int64(i) if (-EXACT..=EXACT).contains(i) => Json::Number(*i as f64),
        Value::Uint(u) if *u <= EXACT as u64 => Json::Number(*u as f64),
        Value::U32(u) => Json::Number(f64::from(*u)),
        Value::Float(f) if f.is_finite() => Json::Number(*f),
        Value::Float32(_) => match v.go_sprint().parse::<f64>() {
            Ok(f) if f.is_finite() => Json::Number(f),
            _ => Json::String(v.go_sprint()),
        },
        Value::Str(t) => Json::String(t.clone()),
        Value::Time { text, .. } => Json::String(text.clone()),
        Value::Seq(items) => Json::Array(items.iter().map(to_json).collect()),
        Value::Map(m) => Json::Object(m.iter().map(|(k, v)| (k.clone(), to_json(v))).collect()),
        other => Json::String(other.go_sprint()),
    }
}

// ---------------------------------------------------------------------------
// the handler
// ---------------------------------------------------------------------------

/// A root-relative path argument as the absolute path the engine expects.
fn engine_path(root: &Root, base: &str, arg: &str, what: &str) -> Result<String, String> {
    let rp = root.resolve(arg).map_err(|e| format!("{what}: {e}"))?;
    Ok(if rp.rel.is_empty() { base.to_string() } else if base == "/" { format!("/{}", rp.rel) } else { format!("{base}/{}", rp.rel) })
}

fn shell_env(args: &Json) -> Result<BTreeMap<String, String>, String> {
    let mut env = BTreeMap::new();
    if let Some(Json::Object(pairs)) = get(args, "env") {
        if pairs.len() > MAX_ENV {
            return Err(format!("env has {} variables; at most {MAX_ENV}", pairs.len()));
        }
        for (k, v) in pairs {
            match v {
                Json::String(t) => {
                    env.insert(k.clone(), t.clone());
                }
                _ => return Err(format!("env.{k}: give the value as a string (environment variables are text)")),
            }
        }
    }
    Ok(env)
}

fn warning_kind(k: WarningKind) -> &'static str {
    match k {
        WarningKind::UnsetVariable => "unset_variable",
        WarningKind::ObsoleteVersion => "obsolete_version",
        WarningKind::Yaml11Boolean => "yaml11_boolean",
        WarningKind::SwarmOnly => "swarm_only",
        WarningKind::Other => "other",
    }
}

fn warnings_json(ws: &[composespec::Warning], base: &str) -> Vec<Json> {
    ws.iter()
        .map(|w| {
            obj(vec![
                ("kind", s(warning_kind(w.kind))),
                ("message", s(shown_paths(&w.message, base))),
                ("variable", opt_s(w.variable.clone())),
            ])
        })
        .collect()
}

/// A message with the root's absolute path left as is: docker compose prints
/// absolute paths, and so does the engine. (Kept as a hook in case the root
/// should ever be hidden.)
fn shown_paths(message: &str, _base: &str) -> String {
    message.to_string()
}

fn compose_handler(args: &Json) -> ToolResult {
    let root = match Root::from_args(args) {
        Ok(r) => r,
        Err(e) => return tool_error(e),
    };
    let Some(base) = root.dir.to_str().map(|b| b.replace('\\', "/")) else {
        return tool_error(format!("root {}: the path is not valid UTF-8", root.dir.display()));
    };
    let env = match shell_env(args) {
        Ok(e) => e,
        Err(e) => return tool_error(e),
    };
    let cwd = match get_str(args, "dir") {
        Some(d) => match engine_path(&root, &base, d, "dir") {
            Ok(p) => p,
            Err(e) => return tool_error(e),
        },
        None => base.clone(),
    };
    let paths = |key: &str| -> Result<Vec<String>, String> {
        get_strings(args, key).into_iter().map(|p| engine_path(&root, &base, p, key)).collect()
    };
    let config_files = match paths("files") {
        Ok(v) => v,
        Err(e) => return tool_error(e),
    };
    let env_files = match paths("env_files") {
        Ok(v) => v,
        Err(e) => return tool_error(e),
    };
    let project_dir = match get_str(args, "project_directory") {
        Some(d) => match engine_path(&root, &base, d, "project_directory") {
            Ok(p) => p,
            Err(e) => return tool_error(e),
        },
        None => String::new(),
    };
    let options = Options {
        cwd,
        env: env.clone(),
        config_files,
        env_files,
        profiles: get_strings(args, "profiles").into_iter().map(str::to_string).collect(),
        project_name: get_str(args, "project_name").unwrap_or_default().to_string(),
        project_dir,
    };
    let fs = RootFs::new(&root, base.clone());
    let result = composespec::config(&options, &fs);
    let include_yaml = get_bool(args, "include_yaml").unwrap_or(false);
    let wanted: Vec<&str> = get_strings(args, "services");
    report(&fs, &base, &env, result, include_yaml, &wanted)
}

/// The compose and env files among the reads, in first-read order.
fn classify(fs: &RootFs<'_>, project: Option<&composespec::Project>) -> (Vec<String>, Vec<String>) {
    let order = fs.order.borrow().clone();
    let dotenv: BTreeSet<String> = project
        .map(|p| {
            p.variables
                .iter()
                .filter_map(|v| match &v.source {
                    VarSource::DotEnv(f) => Some(f.clone()),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    let (mut compose, mut envs) = (Vec::new(), Vec::new());
    for rel in order {
        let text = fs.cached(&rel).and_then(|b| String::from_utf8(b).ok());
        let yaml = text.as_deref().and_then(parse_yaml);
        match yaml {
            Some(docs) if is_compose(&docs) && !dotenv.iter().any(|d| d.ends_with(&format!("/{rel}"))) => compose.push(rel),
            _ => envs.push(rel),
        }
    }
    (compose, envs)
}

fn rel_of(abs: &str, base: &str) -> String {
    if abs == base {
        ".".into()
    } else if base == "/" {
        abs.trim_start_matches('/').to_string()
    } else {
        abs.strip_prefix(base).and_then(|r| r.strip_prefix('/')).map_or_else(|| abs.to_string(), str::to_string)
    }
}

fn report(
    fs: &RootFs<'_>,
    base: &str,
    env: &BTreeMap<String, String>,
    result: Result<composespec::Project, composespec::Error>,
    include_yaml: bool,
    wanted: &[&str],
) -> ToolResult {
    let mut notes = Vec::new();
    let outside: Vec<String> = fs
        .outside
        .borrow()
        .iter()
        .filter(|p| !DEFAULT_NAMES.iter().any(|n| p.ends_with(&format!("/{n}"))))
        .cloned()
        .collect();
    if !outside.is_empty() {
        notes.push(obj(vec![
            ("id", s("outside-root")),
            ("message", s(format!(
                "not read because they are outside the root (docker compose would read them): {}",
                outside.join(", ")
            ))),
        ]));
    }
    for (rel, why) in fs.unreadable.borrow().iter() {
        notes.push(obj(vec![("id", s("unreadable")), ("message", s(format!("{rel}: {why}")))]));
    }
    if env.is_empty() {
        notes.push(obj(vec![
            ("id", s("no-shell-env")),
            ("message", s("no shell environment was given (env), so only .env files and defaults fill variables; docker compose run from a shell also sees the shell's variables, which win over .env")),
        ]));
    }

    let project = match result {
        Ok(p) => p,
        Err(e) => {
            let (compose, envs) = classify(fs, None);
            let (kind, variable, path) = match &e.kind {
                ErrorKind::Config => ("config", None, None),
                ErrorKind::MissingRequired { variable, path } => ("missing_required", Some(variable.clone()), Some(path.clone())),
                ErrorKind::Unsupported => ("unsupported", None, None),
            };
            let summary = match kind {
                "unsupported" => format!("cannot tell what docker compose config prints: {}", e.message),
                _ => format!("docker compose config fails: {}", e.message),
            };
            let out = obj(vec![
                ("ok", b(false)),
                ("project", null()),
                ("files", obj(vec![("compose", arr(compose.into_iter().map(s).collect())), ("env", arr(envs.into_iter().map(s).collect()))])),
                ("services", arr(vec![])),
                ("inactive_services", arr(vec![])),
                ("resources", obj(vec![])),
                ("variables", arr(vec![])),
                ("warnings", arr(warnings_json(&e.warnings, base))),
                (
                    "error",
                    obj(vec![
                        ("kind", s(kind)),
                        ("message", s(shown_paths(&e.message, base))),
                        ("variable", opt_s(variable)),
                        ("path", opt_s(path)),
                    ]),
                ),
                ("yaml", null()),
                ("notes", arr(notes)),
            ]);
            return ToolResult::ok(summary, out);
        }
    };

    let (found, envs) = classify(fs, Some(&project));
    // the -f / COMPOSE_FILE / discovered files, in merge order, then the
    // extends and include files the engine read
    let top_files: Vec<String> = project.files.iter().map(|f| rel_of(f, base)).collect();
    let top: BTreeSet<String> = top_files.iter().cloned().collect();
    let mut compose = top_files.clone();
    compose.extend(found.into_iter().filter(|f| !top.contains(f)));
    let prov = Provenance::new(fs, &compose);

    // variables, once per name
    let blank: BTreeSet<String> = project
        .warnings
        .iter()
        .filter(|w| w.kind == WarningKind::UnsetVariable)
        .filter_map(|w| w.variable.clone())
        .collect();
    let mut var_order: Vec<String> = Vec::new();
    let mut var_info: BTreeMap<String, (Option<String>, VarSource, Vec<String>)> = BTreeMap::new();
    for u in &project.variables {
        let entry = var_info.entry(u.name.clone()).or_insert_with(|| {
            var_order.push(u.name.clone());
            (u.value.clone(), u.source.clone(), Vec::new())
        });
        if !entry.2.contains(&u.path) {
            entry.2.push(u.path.clone());
        }
    }
    let variables: Vec<Json> = var_order
        .iter()
        .map(|name| {
            let (value, source, used) = &var_info[name];
            let (src, file) = match source {
                VarSource::Shell => ("shell", None),
                VarSource::DotEnv(f) => ("env_file", Some(rel_of(f, base))),
                VarSource::Compose => ("compose", None),
                VarSource::Unset => ("unset", None),
            };
            obj(vec![
                ("name", s(name)),
                ("value", opt_s(value.clone())),
                ("source", s(src)),
                ("file", opt_s(file)),
                ("used_at", arr(used.iter().map(s).collect())),
                ("blank", b(value.is_none() && blank.contains(name))),
            ])
        })
        .collect();

    // services
    let tree = project.tree.as_map();
    let services_map = tree.and_then(|m| m.get("services")).and_then(Value::as_map);
    let all_names: Vec<String> = services_map.map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let mut services = Vec::new();
    for name in &all_names {
        if !wanted.is_empty() && !wanted.contains(&name.as_str()) {
            continue;
        }
        let svc = &services_map.expect("names come from it")[name];
        let places = prov.places(name, &top);
        let keys: Vec<Json> = svc
            .as_map()
            .map(|m| {
                m.keys()
                    .map(|k| {
                        let set_in: Vec<Json> = places.iter().filter(|p| &p.key == k).map(place_json).collect();
                        obj(vec![("key", s(k)), ("set_in", arr(set_in)), ("merge", s(merge_rule(k, &m[k])))])
                    })
                    .collect()
            })
            .unwrap_or_default();
        let present: BTreeSet<&str> = svc.as_map().map(|m| m.keys().map(String::as_str).collect()).unwrap_or_default();
        let mut absent: Vec<Json> = Vec::new();
        let mut absent_seen: BTreeSet<&str> = BTreeSet::new();
        for p in &places {
            if present.contains(p.key.as_str()) || !absent_seen.insert(p.key.as_str()) {
                continue;
            }
            let set_in: Vec<Json> = places.iter().filter(|q| q.key == p.key).map(place_json).collect();
            absent.push(obj(vec![("key", s(&p.key)), ("set_in", arr(set_in))]));
        }
        let prefix = format!("services.{name}.");
        let vars: Vec<Json> = var_info
            .iter()
            .filter(|(_, info)| info.2.iter().any(|p| p.starts_with(&prefix)))
            .map(|(name, _)| s(name))
            .collect();
        services.push(obj(vec![
            ("name", s(name)),
            ("config", to_json(svc)),
            ("keys", arr(keys)),
            ("absent_keys", arr(absent)),
            ("variables", arr(vars)),
        ]));
    }

    // services the files define that the configuration leaves out
    let mut inactive: Vec<Json> = Vec::new();
    let mut inactive_names: Vec<String> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for f in &prov.files {
        for (name, line, _) in defined_services(f) {
            if all_names.contains(&name) || !seen.insert(name.clone()) {
                continue;
            }
            if !wanted.is_empty() && !wanted.contains(&name.as_str()) {
                continue;
            }
            let profiles: Vec<String> = prov
                .files
                .iter()
                .flat_map(defined_services)
                .filter(|(n, _, _)| n == &name)
                .flat_map(|(_, _, p)| p)
                .fold(Vec::new(), |mut acc, p| {
                    if !acc.contains(&p) {
                        acc.push(p);
                    }
                    acc
                });
            if profiles.is_empty() {
                continue;
            }
            inactive_names.push(name.clone());
            inactive.push(obj(vec![
                ("name", s(&name)),
                ("profiles", arr(profiles.iter().map(s).collect())),
                ("file", s(&f.rel)),
                ("line", n(line)),
            ]));
        }
    }

    for w in wanted {
        if !all_names.iter().any(|n| n == w) && !inactive_names.iter().any(|n| n == w) {
            notes.push(obj(vec![
                ("id", s("unknown-service")),
                ("message", s(format!("no service named {w:?} (services: {})", all_names.join(", ")))),
            ]));
        }
    }

    let resources: Vec<(String, Json)> = tree
        .map(|m| {
            ["networks", "volumes", "secrets", "configs", "models"]
                .iter()
                .filter_map(|k| m.get(*k).map(|v| (k.to_string(), to_json(v))))
                .collect()
        })
        .unwrap_or_default();

    let mut summary = format!(
        "docker compose config: project {}, {}",
        project.name,
        if all_names.is_empty() { "no services".to_string() } else { format!("{} ({})", plural(all_names.len(), "service", "services"), all_names.join(", ")) }
    );
    if !inactive_names.is_empty() {
        summary.push_str(&format!("; left out by profiles: {}", inactive_names.join(", ")));
    }
    let blanks: Vec<&String> = var_order.iter().filter(|v| var_info[*v].0.is_none() && blank.contains(*v)).collect();
    if !blanks.is_empty() {
        summary.push_str(&format!(
            "; {} not set and became an empty string: {}",
            plural(blanks.len(), "variable", "variables"),
            blanks.iter().map(|v| v.as_str()).collect::<Vec<_>>().join(", ")
        ));
    }
    summary.push('.');

    let out = obj(vec![
        ("ok", b(true)),
        ("project", s(&project.name)),
        ("files", obj(vec![("compose", arr(compose.iter().map(s).collect())), ("env", arr(envs.iter().map(s).collect()))])),
        ("services", arr(services)),
        ("inactive_services", arr(inactive)),
        ("resources", Json::Object(resources)),
        ("variables", arr(variables)),
        ("warnings", arr(warnings_json(&project.warnings, base))),
        ("error", null()),
        ("yaml", if include_yaml { s(&project.yaml) } else { null() }),
        ("notes", arr(notes)),
    ]);
    ToolResult::ok(summary, out)
}
