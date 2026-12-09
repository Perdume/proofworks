//! compose-go `ModelToProject` (extensions, binding, profiles, consistency checks,
//! service environment and labels) and docker compose's `config` post-processing
//! (unused resources pruned, environment resolved again, container name unicity),
//! then the YAML output.

use alloc::collections::BTreeSet;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use dotenv_canon::interpolation::{DotenvError, Interpolator};

use crate::emit::{self, Node};
use crate::gotypes::{CONFIGS, MODELS, NETWORKS, SECRETS, SERVICES, VOLUMES};
use crate::interp;
use crate::normalize::Env;
use crate::path::Path;
use crate::typed::{self, Decoder, Ty};
use crate::value::{Map, Value};
use crate::Fs;

const INVALID: &str = "invalid compose project";

/// The bound project.
#[derive(Clone, Debug, Default)]
pub struct Project {
    pub name: String,
    pub services: Map,
    pub disabled: Map,
    pub networks: Map,
    pub volumes: Map,
    pub secrets: Map,
    pub configs: Map,
    pub models: Map,
    pub extensions: Map,
}

const USER_DEFINED_KEYS: [&str; 6] = ["services", "services.*.depends_on", "volumes", "networks", "secrets", "configs"];

/// `processExtensions`: every `x-*` key outside a user-named mapping moves to the
/// `#extensions` of its parent.
pub fn process_extensions(dict: Map, p: &Path) -> Map {
    let skip = USER_DEFINED_KEYS.iter().any(|uk| p.matches(uk));
    let mut extras = Map::new();
    let mut out = Map::new();
    for (key, value) in dict {
        if !skip && key.starts_with("x-") {
            extras.insert(key, value);
            continue;
        }
        let v = match value {
            Value::Map(m) => Value::Map(process_extensions(m, &p.next(&key))),
            Value::Seq(items) => {
                let np = p.next(&key);
                Value::Seq(
                    items
                        .into_iter()
                        .enumerate()
                        .map(|(i, e)| match e {
                            Value::Map(m) => Value::Map(process_extensions(m, &np.next(&i.to_string()))),
                            o => o,
                        })
                        .collect(),
                )
            }
            o => o,
        };
        out.insert(key, v);
    }
    if !extras.is_empty() {
        out.insert(String::from("#extensions"), Value::Map(extras));
    }
    out
}

fn field<'a>(m: &'a Map, k: &str) -> Option<&'a Value> {
    m.get(k)
}

fn str_of<'a>(m: &'a Map, k: &str) -> &'a str {
    m.get(k).and_then(|v| v.as_str()).unwrap_or("")
}

fn map_of<'a>(m: &'a Map, k: &str) -> Option<&'a Map> {
    m.get(k).and_then(|v| v.as_map())
}

fn seq_of<'a>(m: &'a Map, k: &str) -> &'a [Value] {
    m.get(k).and_then(|v| v.as_seq()).map(|s| s.as_slice()).unwrap_or(&[])
}

fn int_of(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Int(i)) | Some(Value::Int64(i)) => Some(*i),
        Some(Value::Uint(u)) => Some(*u as i64),
        _ => None,
    }
}

/// `Transform(dict, project)`.
pub fn bind(dict: Map, name: &str, warnings: &mut Vec<String>) -> Result<Project, String> {
    let mut dict = dict;
    dict.remove("name");
    let dict = process_extensions(dict, &Path::root());
    let mut d = Decoder { errs: Vec::new(), warnings };
    let mut p = Project { name: String::from(name), ..Default::default() };
    // types.Project fields, in order
    if let Some(v) = dict.get("services") {
        // nameServices
        let v = match v {
            Value::Map(m) => {
                let mut named = Map::new();
                for (k, s) in m {
                    let s = match s {
                        Value::Map(sm) => {
                            let mut sm = sm.clone();
                            sm.insert(String::from("name"), Value::Str(k.clone()));
                            Value::Map(sm)
                        }
                        Value::Null => {
                            let mut sm = Map::new();
                            sm.insert(String::from("name"), Value::Str(k.clone()));
                            Value::Map(sm)
                        }
                        o => o.clone(),
                    };
                    named.insert(k.clone(), s);
                }
                Value::Map(named)
            }
            o => o.clone(),
        };
        if let Some(Value::Map(m)) = d.decode("services", &v, &SERVICES, "types.Services") {
            p.services = m;
        }
    }
    let sections: [(&str, &'static Ty, &str); 5] = [
        ("networks", &NETWORKS, "types.Networks"),
        ("volumes", &VOLUMES, "types.Volumes"),
        ("secrets", &SECRETS, "types.Secrets"),
        ("configs", &CONFIGS, "types.Configs"),
        ("models", &MODELS, "types.Models"),
    ];
    for (key, ty, tn) in sections {
        let Some(v) = dict.get(key) else { continue };
        if let Some(Value::Map(m)) = d.decode(key, v, ty, tn) {
            match key {
                "networks" => p.networks = m,
                "volumes" => p.volumes = m,
                "secrets" => p.secrets = m,
                "configs" => p.configs = m,
                _ => p.models = m,
            }
        }
    }
    if let Some(v) = dict.get("#extensions") {
        if let Some(Value::Map(m)) = d.decode("#extensions", v, &Ty::Ext, "types.Extensions") {
            p.extensions = m;
        }
    }
    if !d.errs.is_empty() {
        return Err(format!("decoding failed due to the following error(s):\n\n{}", d.errs.join("\n")));
    }
    Ok(p)
}

fn matches_profiles(declared: &[Value], active: &[String]) -> bool {
    if declared.is_empty() {
        return true;
    }
    for p in active {
        if p == "*" {
            return true;
        }
        if declared.iter().any(|d| d.as_str() == Some(p.as_str())) {
            return true;
        }
    }
    false
}

impl Project {
    /// `WithProfiles`.
    pub fn with_profiles(&mut self, profiles: &[String]) {
        let mut all = core::mem::take(&mut self.services);
        all.append(&mut core::mem::take(&mut self.disabled));
        for (name, s) in all {
            let declared = s.as_map().map(|m| seq_of(m, "profiles").to_vec()).unwrap_or_default();
            if matches_profiles(&declared, profiles) {
                self.services.insert(name, s);
            } else {
                self.disabled.insert(name, s);
            }
        }
    }

    fn get_service(&self, name: &str) -> Result<&Map, bool> {
        match self.services.get(name) {
            Some(Value::Map(m)) => Ok(m),
            _ => Err(self.disabled.contains_key(name)),
        }
    }

    /// `checkConsistency`.
    pub fn check_consistency(&mut self) -> Result<(), String> {
        let names: Vec<String> = self.services.keys().cloned().collect();
        for name in &names {
            self.check_service(name)?;
        }
        let mut secrets: Vec<(&String, &Value)> = self.secrets.iter().collect();
        secrets.sort_by(|a, b| a.0.cmp(b.0));
        for (name, s) in secrets {
            let Some(m) = s.as_map() else { continue };
            if matches!(m.get("external"), Some(Value::Bool(true))) {
                continue;
            }
            if str_of(m, "file").is_empty() && str_of(m, "environment").is_empty() {
                return Err(format!("secret {} must declare either `file` or `environment`: {INVALID}", quote(name)));
            }
        }
        self.check_cycle()
    }

    fn check_service(&mut self, key: &str) -> Result<(), String> {
        let s = match self.services.get(key) {
            Some(Value::Map(m)) => m.clone(),
            _ => Map::new(),
        };
        let sname = str_of(&s, "name").to_string();
        let qn = quote(&sname);
        if field(&s, "build").is_none() && str_of(&s, "image").is_empty() && field(&s, "provider").is_none() {
            return Err(format!("service {qn} has neither an image nor a build context specified: {INVALID}"));
        }
        if let Some(build) = map_of(&s, "build") {
            if !str_of(build, "dockerfile_inline").is_empty() && !str_of(build, "dockerfile").is_empty() {
                return Err(format!("service {qn} declares mutually exclusive dockerfile and dockerfile_inline: {INVALID}"));
            }
            if let Some(ac) = map_of(build, "additional_contexts") {
                for (add, c) in ac {
                    let Some(target) = c.as_str().and_then(|c| c.strip_prefix("service:")) else { continue };
                    let t = match self.services.get(target).or_else(|| self.disabled.get(target)) {
                        Some(Value::Map(t)) => t,
                        _ => {
                            return Err(format!(
                                "service {} declares unknown service {} as additional contexts {add}: {INVALID}",
                                quote(key),
                                quote(target)
                            ))
                        }
                    };
                    if t.get("build").is_none() {
                        return Err(format!(
                            "service {} declares non-buildable service {} as additional contexts {add}: {INVALID}",
                            quote(key),
                            quote(target)
                        ));
                    }
                }
            }
            let platforms = seq_of(build, "platforms");
            let platform = str_of(&s, "platform");
            if !platforms.is_empty() && !platform.is_empty() && !platforms.iter().any(|p| p.as_str() == Some(platform)) {
                return Err(format!("service.build.platforms MUST include service.platform {}: {INVALID}", quote(platform)));
            }
        }
        let networks = map_of(&s, "networks");
        if !str_of(&s, "network_mode").is_empty() && networks.is_some_and(|n| !n.is_empty()) {
            return Err(format!("service {sname} declares mutually exclusive `network_mode` and `networks`: {INVALID}"));
        }
        if let Some(nets) = networks {
            for n in nets.keys() {
                if !self.networks.contains_key(n) {
                    return Err(format!("service {qn} refers to undefined network {n}: {INVALID}"));
                }
            }
        }
        if let Some(hc) = map_of(&s, "healthcheck") {
            if let Some(first) = seq_of(hc, "test").first() {
                if !matches!(first.as_str(), Some("CMD" | "CMD-SHELL" | "NONE")) {
                    return Err(format!("healthcheck.test must start either by \"CMD\", \"CMD-SHELL\" or \"NONE\": {INVALID}"));
                }
            }
        }
        if let Some(deps) = map_of(&s, "depends_on") {
            for (dep, cfg) in deps {
                if let Err(disabled) = self.get_service(dep) {
                    let required = cfg.as_map().map(|c| matches!(c.get("required"), Some(Value::Bool(true)))).unwrap_or(false);
                    if disabled && !required {
                        continue;
                    }
                    return Err(format!("service {qn} depends on undefined service {}: {INVALID}", quote(dep)));
                }
            }
        }
        if let Some(target) = str_of(&s, "network_mode").strip_prefix("service:") {
            if let Err(disabled) = self.get_service(target) {
                return Err(if disabled {
                    format!("service {qn} declares disabled service {} for network_mode: {INVALID}", quote(target))
                } else {
                    format!("service {qn} declares unknown service {} for network_mode: {INVALID}", quote(target))
                });
            }
        }
        for v in seq_of(&s, "volumes") {
            let Some(v) = v.as_map() else { continue };
            if str_of(v, "type") == "volume" && !str_of(v, "source").is_empty() && !self.volumes.contains_key(str_of(v, "source")) {
                return Err(format!("service {qn} refers to undefined volume {}: {INVALID}", str_of(v, "source")));
            }
        }
        if let Some(build) = map_of(&s, "build") {
            for sec in seq_of(build, "secrets") {
                let src = sec.as_map().map(|m| str_of(m, "source")).unwrap_or("");
                if !self.secrets.contains_key(src) {
                    return Err(format!("service {qn} refers to undefined build secret {src}: {INVALID}"));
                }
            }
        }
        for c in seq_of(&s, "configs") {
            let src = c.as_map().map(|m| str_of(m, "source")).unwrap_or("");
            if !self.configs.contains_key(src) {
                return Err(format!("service {qn} refers to undefined config {src}: {INVALID}"));
            }
        }
        if let Some(models) = map_of(&s, "models") {
            for m in models.keys() {
                if !self.models.contains_key(m) {
                    return Err(format!("service {qn} refers to undefined model {m}: {INVALID}"));
                }
            }
        }
        for c in seq_of(&s, "secrets") {
            let src = c.as_map().map(|m| str_of(m, "source")).unwrap_or("");
            if !self.secrets.contains_key(src) {
                return Err(format!("service {qn} refers to undefined secret {src}: {INVALID}"));
            }
        }
        // checkServiceScale (writes deploy.replicas through the shared pointer)
        let scale = int_of(s.get("scale"));
        let mut s = s;
        if let (Some(sc), Some(Value::Map(deploy))) = (scale, s.get_mut("deploy")) {
            if let Some(r) = int_of(deploy.get("replicas")) {
                if r != sc {
                    return Err(format!("services.{sname}: can't set distinct values on 'scale' and 'deploy.replicas': {INVALID}"));
                }
            }
            deploy.insert(String::from("replicas"), Value::Int(sc));
            if let Some(Value::Map(stored)) = self.services.get_mut(key) {
                stored.insert(String::from("deploy"), Value::Map(deploy.clone()));
            }
        }
        if scale.is_some_and(|x| x < 0) {
            return Err(format!("services.{sname}.scale: must be greater than or equal to 0: {INVALID}"));
        }
        let deploy = map_of(&s, "deploy");
        if let Some(r) = deploy.and_then(|d| int_of(d.get("replicas"))) {
            if r < 0 {
                return Err(format!("services.{sname}.deploy.replicas: must be greater than or equal to 0: {INVALID}"));
            }
        }
        // checkServiceResources
        if let Some(d) = deploy {
            let limits = map_of(d, "resources").and_then(|r| map_of(r, "limits"));
            let reservations = map_of(d, "resources").and_then(|r| map_of(r, "reservations"));
            let f32_of = |v: Option<&Value>| match v {
                Some(Value::Float32(f)) => *f,
                Some(Value::Float(f)) => *f as f32,
                _ => 0.0,
            };
            let cpus = f32_of(s.get("cpus"));
            if cpus != 0.0 {
                if let Some(l) = limits {
                    if f32_of(l.get("cpus")) != cpus {
                        return Err(format!("services.{sname}: can't set distinct values on 'cpus' and 'deploy.resources.limits.cpus': {INVALID}"));
                    }
                }
            }
            let mem = int_of(s.get("mem_limit")).unwrap_or(0);
            if mem != 0 {
                if let Some(l) = limits {
                    if int_of(l.get("memory")).unwrap_or(0) != mem {
                        return Err(format!("services.{sname}: can't set distinct values on 'mem_limit' and 'deploy.resources.limits.memory': {INVALID}"));
                    }
                }
            }
            let memr = int_of(s.get("mem_reservation")).unwrap_or(0);
            if memr != 0 {
                if let Some(r) = reservations {
                    if int_of(r.get("memory")).unwrap_or(0) != memr {
                        return Err(format!(
                            "services.{sname}: can't set distinct values on 'mem_reservation' and 'deploy.resources.reservations.memory': {INVALID}"
                        ));
                    }
                }
            }
            let pids = int_of(s.get("pids_limit")).unwrap_or(0);
            if pids != 0 {
                if let Some(l) = limits {
                    if int_of(l.get("pids")).unwrap_or(0) != pids {
                        return Err(format!("services.{sname}: can't set distinct values on 'pids_limit' and 'deploy.resources.limits.pids': {INVALID}"));
                    }
                }
            }
        }
        // checkServiceContainerName
        let get_scale = scale.or_else(|| deploy.and_then(|d| int_of(d.get("replicas")))).unwrap_or(1);
        if get_scale > 1 && !str_of(&s, "container_name").is_empty() {
            let attr = if scale.is_none() { "deploy.replicas" } else { "scale" };
            return Err(format!("services.{sname}: can't set container_name and {attr} as container name must be unique: {INVALID}"));
        }
        // checkServiceDevelop
        if let Some(dev) = map_of(&s, "develop") {
            for w in seq_of(dev, "watch") {
                let Some(w) = w.as_map() else { continue };
                let action = str_of(w, "action");
                if str_of(w, "target").is_empty() && action != "rebuild" && action != "restart" {
                    return Err(format!("services.{sname}.develop.watch: target is required for non-rebuild actions: {INVALID}"));
                }
            }
        }
        // checkServiceMounts
        let mut mounts: Vec<(String, String)> = Vec::new();
        for (i, t) in seq_of(&s, "tmpfs").iter().enumerate() {
            let loc = format!("services.{sname}.tmpfs[{i}]");
            let t = t.as_str().unwrap_or("");
            let path = t.split(':').next().unwrap_or("").to_string();
            if let Some((_, p)) = mounts.iter().find(|(m, _)| *m == path) {
                return Err(format!("{loc}: target {path} already mounted as {p}: {INVALID}"));
            }
            mounts.push((path, loc));
        }
        for (i, v) in seq_of(&s, "volumes").iter().enumerate() {
            let loc = format!("services.{sname}.volumes[{i}]");
            let target = v.as_map().map(|m| str_of(m, "target")).unwrap_or("").to_string();
            if let Some((_, p)) = mounts.iter().find(|(m, _)| *m == target) {
                return Err(format!("{loc}: target {target} already mounted as {p}: {INVALID}"));
            }
            mounts.push((target, loc));
        }
        Ok(())
    }

    /// `graph.CheckCycle` (with `newGraph`'s own checks).
    fn check_cycle(&self) -> Result<(), String> {
        let mut children: alloc::collections::BTreeMap<String, Vec<String>> = alloc::collections::BTreeMap::new();
        for name in self.services.keys() {
            children.insert(name.clone(), Vec::new());
        }
        for (name, s) in &self.services {
            let Some(deps) = s.as_map().and_then(|m| map_of(m, "depends_on")) else { continue };
            for (dep, cond) in deps {
                if !self.services.contains_key(dep) {
                    let required = cond.as_map().map(|c| matches!(c.get("required"), Some(Value::Bool(true)))).unwrap_or(false);
                    if required {
                        if let Some(Value::Map(ds)) = self.disabled.get(dep) {
                            let profiles: Vec<String> = seq_of(ds, "profiles").iter().map(|p| p.as_str().unwrap_or("").to_string()).collect();
                            return Err(format!(
                                "service {} is required by {} but is disabled. Can be enabled by profiles [{}]",
                                quote(dep),
                                quote(name),
                                profiles.join(" ")
                            ));
                        }
                        return Err(format!("service {} depends on unknown service {}", quote(name), quote(dep)));
                    }
                    continue;
                }
                if let Some(c) = children.get_mut(name) {
                    c.push(dep.clone());
                }
            }
        }
        fn search(path: &mut Vec<String>, v: &str, children: &alloc::collections::BTreeMap<String, Vec<String>>) -> Result<(), String> {
            let mut names = children.get(v).cloned().unwrap_or_default();
            names.sort();
            names.dedup();
            for name in names {
                if let Some(i) = path.iter().position(|p| *p == name) {
                    return Err(format!("dependency cycle detected: {} -> {}", path[i..].join(" -> "), name));
                }
                path.push(name.clone());
                search(path, &name, children)?;
                path.pop();
            }
            Ok(())
        }
        for name in children.keys() {
            let mut path = alloc::vec![name.clone()];
            search(&mut path, name, &children)?;
        }
        Ok(())
    }

    /// `WithoutUnnecessaryResources`.
    pub fn prune(&mut self) {
        let mut nets = BTreeSet::new();
        let mut vols = BTreeSet::new();
        let mut secs = BTreeSet::new();
        let mut cfgs = BTreeSet::new();
        let mut models = BTreeSet::new();
        for s in self.services.values() {
            let Some(s) = s.as_map() else { continue };
            if let Some(n) = map_of(s, "networks") {
                nets.extend(n.keys().cloned());
            }
            for v in seq_of(s, "volumes") {
                let Some(v) = v.as_map() else { continue };
                if str_of(v, "type") != "volume" || str_of(v, "source").is_empty() {
                    continue;
                }
                vols.insert(str_of(v, "source").to_string());
            }
            for v in seq_of(s, "secrets") {
                secs.insert(v.as_map().map(|m| str_of(m, "source")).unwrap_or("").to_string());
            }
            if let Some(b) = map_of(s, "build") {
                for v in seq_of(b, "secrets") {
                    secs.insert(v.as_map().map(|m| str_of(m, "source")).unwrap_or("").to_string());
                }
            }
            for v in seq_of(s, "configs") {
                cfgs.insert(v.as_map().map(|m| str_of(m, "source")).unwrap_or("").to_string());
            }
            if let Some(m) = map_of(s, "models") {
                models.extend(m.keys().cloned());
            }
        }
        fn keep(m: &mut Map, keys: &BTreeSet<String>) {
            m.retain(|k, _| keys.contains(k));
        }
        keep(&mut self.networks, &nets);
        keep(&mut self.volumes, &vols);
        keep(&mut self.secrets, &secs);
        keep(&mut self.configs, &cfgs);
        keep(&mut self.models, &models);
    }

    /// `CheckContainerNameUnicity`.
    pub fn check_container_names(&self) -> Result<(), String> {
        let mut seen: Vec<(String, String)> = Vec::new();
        for (name, s) in &self.services {
            let cn = s.as_map().map(|m| str_of(m, "container_name")).unwrap_or("");
            if cn.is_empty() {
                continue;
            }
            if let Some((_, existing)) = seen.iter().find(|(c, _)| c == cn) {
                return Err(format!("services.{name}: container name {} is already in use by service {existing}\"", quote(cn)));
            }
            seen.push((cn.to_string(), name.clone()));
        }
        Ok(())
    }

    /// The `docker compose config` YAML (before `$` is escaped).
    pub fn marshal(&self) -> Node {
        let mut entries = Vec::new();
        if !self.name.is_empty() {
            entries.push((Node::str("name"), Node::str(&self.name)));
        }
        entries.push((Node::str("services"), typed::marshal(Some(&Value::Map(self.services.clone())), &SERVICES)));
        let sections: [(&str, &Map, &'static Ty); 5] = [
            ("networks", &self.networks, &NETWORKS),
            ("volumes", &self.volumes, &VOLUMES),
            ("secrets", &self.secrets, &SECRETS),
            ("configs", &self.configs, &CONFIGS),
            ("models", &self.models, &MODELS),
        ];
        for (k, m, ty) in sections {
            if !m.is_empty() {
                entries.push((Node::str(k), typed::marshal(Some(&Value::Map(m.clone())), ty)));
            }
        }
        let mut ext: Vec<(String, Node)> = self.extensions.iter().map(|(k, v)| (k.clone(), typed::marshal_any(v))).collect();
        ext.sort_by(|a, b| emit::key_cmp(&a.0, &b.0));
        for (k, n) in ext {
            entries.push((Node::str(&k), n));
        }
        Node::Map(entries)
    }
}

fn quote(s: &str) -> String {
    crate::gostd::go_quote(s)
}

/// Reads environment and label files for the service environments.
pub struct EnvResolver<'a> {
    pub fs: &'a dyn Fs,
    pub it: &'a mut Interpolator,
    pub env: &'a Env,
    /// compose's template substitution logs every unset variable an env or label file
    /// interpolates.
    pub warnings: &'a mut Vec<String>,
}

/// docker/cli `kvfile.ParseFromReader`: `KEY=VALUE` lines kept as written, `KEY` lines
/// completed by `lookup` (or dropped).
pub fn parse_kvfile(bytes: &[u8], lookup: &dyn Fn(&str) -> Option<String>) -> Result<Vec<String>, String> {
    // bufio.Scanner with ScanLines: '\n'-separated, one trailing '\r' dropped, no empty
    // final token, at most bufio.MaxScanTokenSize bytes buffered per line
    const MAX_TOKEN: usize = 64 * 1024;
    let mut out = Vec::new();
    let mut rest = bytes;
    let mut line_no = 0usize;
    while !rest.is_empty() {
        line_no += 1;
        let (mut line, next) = match rest.iter().position(|&b| b == b'\n') {
            Some(i) if i < MAX_TOKEN => (&rest[..i], &rest[i + 1..]),
            Some(_) => return Err(String::from("bufio.Scanner: token too long")),
            None if rest.len() >= MAX_TOKEN => return Err(String::from("bufio.Scanner: token too long")),
            None => (rest, &rest[rest.len()..]),
        };
        rest = next;
        if let [head @ .., b'\r'] = line {
            line = head;
        }
        let Ok(text) = core::str::from_utf8(line) else {
            let bytes: Vec<String> = line.iter().map(|b| format!("{b}")).collect();
            return Err(format!("invalid utf8 bytes at line {line_no}: [{}]", bytes.join(" ")));
        };
        let text = if line_no == 1 { text.strip_prefix('\u{feff}').unwrap_or(text) } else { text };
        let text = text.trim_start();
        if text.is_empty() || text.starts_with('#') {
            continue;
        }
        let (key, has_value) = match text.split_once('=') {
            Some((k, _)) => (k, true),
            None => (text, false),
        };
        if key.is_empty() {
            return Err(format!("no variable name on line '{text}'"));
        }
        if key.contains([' ', '\t']) {
            return Err(format!("variable '{key}' contains whitespaces"));
        }
        if has_value {
            out.push(String::from(text));
        } else if let Some(v) = lookup(text) {
            out.push(format!("{key}={v}"));
        }
    }
    Ok(out)
}

fn dotenv_err(path: &str, e: &DotenvError) -> String {
    format!("failed to read {path}: {}", crate::loader::dotenv_error(e))
}

impl EnvResolver<'_> {
    fn exists(&self, p: &str) -> bool {
        self.fs.is_dir(p) || self.fs.read(p).is_some()
    }

    fn read(&self, p: &str) -> Result<String, String> {
        if self.fs.is_dir(p) {
            return Err(format!("failed to read {p}: read {p}: is a directory"));
        }
        match self.fs.read(p) {
            Some(b) => {
                let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF][..]).unwrap_or(&b).to_vec();
                Ok(String::from_utf8_lossy(&b).into_owned())
            }
            None => Err(format!("open {p}: no such file or directory")),
        }
    }

    fn warn_unset(&mut self, unset: Vec<String>) {
        for u in unset {
            self.warnings.push(format!("The {} variable is not set. Defaulting to a blank string.", crate::gostd::go_quote(&u)));
        }
    }

    /// `resolveEnvironment` on one container spec (a typed service or pre_start hook).
    pub fn resolve_environment(&mut self, spec: &mut Map, discard: bool) -> Result<(), String> {
        let mut environment = match spec.remove("environment") {
            Some(Value::Map(m)) => m,
            _ => Map::new(),
        };
        for (k, v) in environment.iter_mut() {
            if v.is_null() {
                if let Some(found) = self.env.get(k) {
                    *v = Value::Str(found.clone());
                }
            }
        }
        // ToMapping
        let mut mapping: alloc::collections::BTreeMap<String, String> =
            environment.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), String::from(s)))).collect();
        for ef in seq_of(spec, "env_file").to_vec() {
            let Some(ef) = ef.as_map() else { continue };
            let path = str_of(ef, "path").to_string();
            let required = !matches!(ef.get("required"), Some(Value::Bool(false)));
            if !self.exists(&path) {
                if required {
                    return Err(format!("env file {path} not found: stat {path}: no such file or directory"));
                }
                continue;
            }
            let format = str_of(ef, "format");
            if format == "raw" {
                // docker compose's `rawEnv`: docker/cli's kvfile parser, no interpolation
                if self.fs.is_dir(&path) {
                    return Err(format!("failed to parse env_file {path}: read {path}: is a directory"));
                }
                let bytes = self.fs.read(&path).unwrap_or_default();
                let env = self.env;
                let envref = &environment;
                let lookup = |k: &str| -> Option<String> {
                    if let Some(v) = env.get(k) {
                        return Some(v.clone());
                    }
                    envref.get(k).and_then(|v| v.as_str()).map(String::from)
                };
                let lines = parse_kvfile(&bytes, &lookup).map_err(|e| format!("failed to parse env_file {path}: {e}"))?;
                for line in lines {
                    let (k, v) = line.split_once('=').unwrap_or((line.as_str(), ""));
                    mapping.insert(String::from(k), String::from(v));
                }
                continue;
            }
            if !format.is_empty() && format != ".env" {
                return Err(format!("unsupported env_file format {}", quote(format)));
            }
            let text = self.read(&path)?;
            let env = self.env;
            let envref = &environment;
            let lookup = |k: &str| -> Option<String> {
                if let Some(v) = env.get(k) {
                    return Some(v.clone());
                }
                envref.get(k).and_then(|v| v.as_str()).map(String::from)
            };
            let (r, unset) = self.it.parse_dotenv_into(&text, mapping.clone(), &lookup, false);
            self.warn_unset(unset);
            mapping = r.map_err(|e| dotenv_err(&path, &e))?;
        }
        let mut out: Map = mapping.into_iter().map(|(k, v)| (k, Value::Str(v))).collect();
        for (k, v) in environment {
            out.insert(k, v);
        }
        spec.insert(String::from("environment"), Value::Map(out));
        if discard {
            spec.remove("env_file");
        }
        Ok(())
    }

    /// `resolveLabels`.
    pub fn resolve_labels(&mut self, spec: &mut Map) -> Result<(), String> {
        let mut labels: alloc::collections::BTreeMap<String, String> = alloc::collections::BTreeMap::new();
        for lf in seq_of(spec, "label_file").to_vec() {
            let path = lf.as_str().unwrap_or("").to_string();
            if !self.exists(&path) {
                return Err(format!("label file {path} not found: stat {path}: no such file or directory"));
            }
            let text = self.read(&path)?;
            let snapshot = labels.clone();
            let lookup = |k: &str| snapshot.get(k).cloned();
            let (r, unset) = self.it.parse_dotenv_into(&text, alloc::collections::BTreeMap::new(), &lookup, false);
            self.warn_unset(unset);
            let vars = r.map_err(|e| dotenv_err(&path, &e))?;
            labels.extend(vars);
        }
        if let Some(Value::Map(own)) = spec.get("labels") {
            for (k, v) in own {
                labels.insert(k.clone(), String::from(v.as_str().unwrap_or("")));
            }
        }
        if !labels.is_empty() {
            spec.insert(String::from("labels"), Value::Map(labels.into_iter().map(|(k, v)| (k, Value::Str(v))).collect()));
        }
        Ok(())
    }

    /// `WithServicesEnvironmentResolved`.
    pub fn services_environment(&mut self, p: &mut Project, discard: bool) -> Result<(), String> {
        for (_, s) in p.services.iter_mut() {
            let Value::Map(s) = s else { continue };
            self.resolve_environment(s, discard)?;
            if let Some(Value::Seq(hooks)) = s.get_mut("pre_start") {
                for h in hooks.iter_mut() {
                    let Value::Map(h) = h else { continue };
                    let has_env = map_of(h, "environment").is_some_and(|m| !m.is_empty());
                    let has_files = !seq_of(h, "env_file").is_empty();
                    if !has_env && !has_files {
                        continue;
                    }
                    self.resolve_environment(h, discard)?;
                }
            }
        }
        Ok(())
    }

    /// `WithServicesLabelsResolved(false)`.
    pub fn services_labels(&mut self, p: &mut Project) -> Result<(), String> {
        for (_, s) in p.services.iter_mut() {
            let Value::Map(s) = s else { continue };
            self.resolve_labels(s)?;
            if let Some(Value::Seq(hooks)) = s.get_mut("pre_start") {
                for h in hooks.iter_mut() {
                    if let Value::Map(h) = h {
                        self.resolve_labels(h)?;
                    }
                }
            }
        }
        Ok(())
    }
}

/// `$` → `$$` (`runConfig`).
pub fn escape_dollars(s: &str) -> String {
    s.replace('$', "$$")
}

#[allow(dead_code)]
fn unused(_: &interp::Cast) {}
