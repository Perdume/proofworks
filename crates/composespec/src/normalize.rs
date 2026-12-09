//! compose-go `loader.Normalize` (default network, build defaults, implicit dependencies,
//! resource names), `carryRestartPolicy`, `ResolveEnvironment`, and
//! `resolvePreStartHooks`.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::gostd;
use crate::merge;
use crate::value::{Map, Value};

pub type Env = BTreeMap<String, String>;

fn expect_mapping(v: Value, where_: &str) -> Result<Map, String> {
    match v {
        Value::Map(m) => Ok(m),
        _ => Err(format!("{where_} must be a mapping")),
    }
}

const CONTAINER_SPEC_ATTRIBUTES: &[&str] = &[
    "annotations", "blkio_config", "cap_add", "cap_drop", "cgroup", "cgroup_parent", "command", "configs", "cpu_count",
    "cpu_percent", "cpu_period", "cpu_quota", "cpu_rt_period", "cpu_rt_runtime", "cpu_shares", "cpus", "cpuset",
    "credential_spec", "device_cgroup_rules", "devices", "dns", "dns_opt", "dns_search", "domainname", "entrypoint",
    "env_file", "environment", "extra_hosts", "gpus", "group_add", "hostname", "image", "init", "ipc", "isolation",
    "label_file", "labels", "log_driver", "log_opt", "logging", "mac_address", "mem_limit", "mem_reservation",
    "mem_swappiness", "memswap_limit", "models", "network_mode", "networks", "oom_kill_disable", "oom_score_adj", "pid",
    "pids_limit", "platform", "privileged", "pull_policy", "pull_refresh_after", "read_only", "runtime", "secrets",
    "security_opt", "shm_size", "stop_grace_period", "stop_signal", "storage_opt", "sysctls", "tmpfs", "ulimits", "umask",
    "use_api_socket", "user", "userns_mode", "uts", "volume_driver", "volumes", "volumes_from", "working_dir",
];

/// `loader.Normalize(dict, env)`; `dict["name"]` holds the project name.
pub fn normalize(dict: &mut Map, env: &Env, warnings: &mut Vec<String>) -> Result<(), String> {
    normalize_networks(dict)?;
    for key in ["services", "jobs"] {
        let Some(d) = dict.remove(key) else { continue };
        let mut containers = expect_mapping(d, key)?;
        let names: Vec<String> = containers.keys().cloned().collect();
        for name in names {
            let where_ = format!("{key}.{name}");
            let s = containers.remove(&name).unwrap_or(Value::Null);
            let mut container = expect_mapping(s, &where_)?;
            normalize_container(&mut container, env, &where_)?;
            if key == "services" {
                carry_restart_policy(&name, &mut container, warnings);
            }
            containers.insert(name, Value::Map(container));
        }
        dict.insert(String::from(key), Value::Map(containers));
    }
    set_name_from_key(dict)
}

fn implicit_dependency(restart: bool) -> Value {
    let mut m = Map::new();
    m.insert(String::from("condition"), Value::str("service_started"));
    m.insert(String::from("restart"), Value::Bool(restart));
    m.insert(String::from("required"), Value::Bool(true));
    Value::Map(m)
}

fn normalize_container(c: &mut Map, env: &Env, where_: &str) -> Result<(), String> {
    if c.get("pull_policy") == Some(&Value::str("if_not_present")) {
        c.insert(String::from("pull_policy"), Value::str("missing"));
    }
    if let Some(b) = c.remove("build") {
        let mut build = expect_mapping(b, &format!("{where_}.build"))?;
        if build.get("context").is_none_or(Value::is_null) {
            build.insert(String::from("context"), Value::str("."));
        }
        if build.get("dockerfile").is_none_or(Value::is_null) && build.get("dockerfile_inline").is_none_or(Value::is_null) {
            build.insert(String::from("dockerfile"), Value::str("Dockerfile"));
        }
        if let Some(a) = build.remove("args") {
            build.insert(String::from("args"), resolve(a, env, false).0);
        }
        c.insert(String::from("build"), Value::Map(build));
    }
    if let Some(e) = c.remove("environment") {
        c.insert(String::from("environment"), resolve(e, env, true).0);
    }
    let mut depends_on = Map::new();
    if let Some(d) = c.remove("depends_on") {
        depends_on = expect_mapping(d, &format!("{where_}.depends_on"))?;
    }
    // addLinksDependencies
    if let Some(l) = c.get("links") {
        let Value::Seq(links) = l else { return Err(format!("{where_}.links must be a list")) };
        for (i, e) in links.iter().enumerate() {
            let Value::Str(link) = e else { return Err(format!("{where_}.links[{i}] must be a string")) };
            let parts: Vec<&str> = link.split(':').collect();
            let link = if parts.len() == 2 { parts[0] } else { link.as_str() };
            if !depends_on.contains_key(link) {
                depends_on.insert(String::from(link), implicit_dependency(true));
            }
        }
    }
    // addNamespaceDependencies
    for ns in ["network_mode", "ipc", "pid", "uts", "cgroup"] {
        let Some(n) = c.get(ns) else { continue };
        let Value::Str(r) = n else { return Err(format!("{where_}.{ns} must be a string")) };
        if let Some(shared) = r.strip_prefix("service:") {
            if !depends_on.contains_key(shared) {
                depends_on.insert(String::from(shared), implicit_dependency(true));
            }
        }
    }
    // cleanVolumeTargets
    if let Some(v) = c.get_mut("volumes") {
        let Value::Seq(volumes) = v else { return Err(format!("{where_}.volumes must be a list")) };
        for (i, vol) in volumes.iter_mut().enumerate() {
            let vp = format!("{where_}.volumes[{i}]");
            let Value::Map(m) = vol else { return Err(format!("{vp} must be a mapping")) };
            let Some(Value::Str(t)) = m.get("target") else { return Err(format!("{vp}.target must be a string")) };
            let cleaned = gostd::clean(t);
            m.insert(String::from("target"), Value::Str(cleaned));
        }
    }
    // addVolumesFromDependencies
    if let Some(n) = c.get("volumes_from") {
        let Value::Seq(vf) = n else { return Err(format!("{where_}.volumes_from must be a list")) };
        for (i, v) in vf.iter().enumerate() {
            let Value::Str(vol) = v else { return Err(format!("{where_}.volumes_from[{i}] must be a string")) };
            if vol.starts_with("container:") {
                continue;
            }
            let spec0 = vol.split(':').next().unwrap_or("");
            if !depends_on.contains_key(spec0) {
                depends_on.insert(String::from(spec0), implicit_dependency(false));
            }
        }
    }
    if !depends_on.is_empty() {
        c.insert(String::from("depends_on"), Value::Map(depends_on));
    }
    resolve_pre_start_hooks(c)
}

fn resolve_pre_start_hooks(service: &mut Map) -> Result<(), String> {
    let Some(Value::Seq(hooks)) = service.get("pre_start") else { return Ok(()) };
    if hooks.is_empty() {
        return Ok(());
    }
    let mut base = Map::new();
    for (k, v) in service.iter() {
        if k == "volumes" || !CONTAINER_SPEC_ATTRIBUTES.contains(&k.as_str()) {
            continue;
        }
        base.insert(k.clone(), v.clone());
    }
    let hooks = hooks.clone();
    let mut out = Vec::with_capacity(hooks.len());
    for h in hooks {
        let Value::Map(hook) = h else {
            out.push(h);
            continue;
        };
        let wrap = |m: Map| {
            let mut s = Map::new();
            s.insert(String::from("hook"), Value::Map(m));
            let mut d = Map::new();
            d.insert(String::from("services"), Value::Map(s));
            d
        };
        let merged = merge::merge(wrap(base.clone()), wrap(hook)).map_err(|e| format!("resolving pre_start hook specification: {e}"))?;
        let h = merged.get("services").and_then(|s| s.as_map()).and_then(|s| s.get("hook")).cloned().unwrap_or(Value::Null);
        out.push(h);
    }
    service.insert(String::from("pre_start"), Value::Seq(out));
    Ok(())
}

fn connect_to_default_network(c: &mut Map, where_: &str) -> Result<bool, String> {
    let default_only = || {
        let mut m = Map::new();
        m.insert(String::from("default"), Value::Null);
        Value::Map(m)
    };
    match c.get("networks") {
        None => {
            c.insert(String::from("networks"), default_only());
            Ok(true)
        }
        Some(Value::Map(n)) => {
            if n.is_empty() {
                c.insert(String::from("networks"), default_only());
                return Ok(true);
            }
            Ok(n.contains_key("default"))
        }
        Some(_) => Err(format!("{where_}.networks must be a mapping")),
    }
}

fn normalize_networks(dict: &mut Map) -> Result<(), String> {
    let mut networks = match dict.remove("networks") {
        Some(n) => expect_mapping(n, "networks")?,
        None => Map::new(),
    };
    let mut uses_default = false;
    for key in ["services", "jobs"] {
        let Some(s) = dict.remove(key) else { continue };
        let mut containers = expect_mapping(s, key)?;
        let names: Vec<String> = containers.keys().cloned().collect();
        for name in names {
            let where_ = format!("{key}.{name}");
            let se = containers.remove(&name).unwrap_or(Value::Null);
            let mut c = expect_mapping(se, &where_)?;
            if !c.contains_key("provider") && !c.contains_key("network_mode") {
                let on = connect_to_default_network(&mut c, &where_)?;
                uses_default = uses_default || on;
            }
            containers.insert(name, Value::Map(c));
        }
        dict.insert(String::from(key), Value::Map(containers));
    }
    if !networks.contains_key("default") && uses_default {
        networks.insert(String::from("default"), Value::Null);
    }
    if !networks.is_empty() {
        dict.insert(String::from("networks"), Value::Map(networks));
    }
    Ok(())
}

/// `resolve(a, fn, keepEmpty)`.
pub fn resolve(a: Value, env: &Env, keep_empty: bool) -> (Value, bool) {
    match a {
        Value::Seq(items) => {
            let mut out = Vec::new();
            for v in items {
                let (r, ok) = resolve(v, env, keep_empty);
                if ok {
                    out.push(r);
                }
            }
            (Value::Seq(out), true)
        }
        Value::Map(m) => {
            let mut out = Map::new();
            for (k, v) in m {
                if !v.is_null() {
                    out.insert(k, v);
                    continue;
                }
                if let Some(s) = env.get(&k) {
                    out.insert(k, Value::str(s));
                } else if keep_empty {
                    out.insert(k, Value::Null);
                }
            }
            (Value::Map(out), true)
        }
        Value::Str(v) => {
            if !v.contains('=') {
                if let Some(val) = env.get(&v) {
                    return (Value::Str(format!("{v}={val}")), true);
                }
                if keep_empty {
                    return (Value::Str(v), true);
                }
                return (Value::str(""), false);
            }
            (Value::Str(v), true)
        }
        o => (o, false),
    }
}

fn set_name_from_key(dict: &mut Map) -> Result<(), String> {
    let project = dict.get("name").cloned().unwrap_or(Value::Null);
    for kind in ["networks", "volumes", "configs", "secrets"] {
        let Some(a) = dict.remove(kind) else { continue };
        let mut top = expect_mapping(a, kind)?;
        let keys: Vec<String> = top.keys().cloned().collect();
        for key in keys {
            let r = top.remove(&key).unwrap_or(Value::Null);
            let mut res = if r.is_null() { Map::new() } else { expect_mapping(r, &format!("{kind}.{key}"))? };
            if res.get("name").is_none_or(Value::is_null) {
                let ext = res.get("external").is_some_and(is_true);
                let name = if ext { key.clone() } else { format!("{}_{key}", gostd::fmt_verb(&project, 's')) };
                res.insert(String::from("name"), Value::Str(name));
            }
            top.insert(key, Value::Map(res));
        }
        dict.insert(String::from(kind), Value::Map(top));
    }
    Ok(())
}

/// normalize.go `isTrue`.
fn is_true(x: &Value) -> bool {
    if let Value::Str(s) = x {
        if matches!(s.to_lowercase().as_str(), "true" | "y" | "yes" | "on") {
            return true;
        }
    }
    gostd::parse_bool(&x.go_sprint()).unwrap_or(false)
}

// ---------------------------------------------------------------------------------------
// restart policy

fn restart_policy_name(name: &str) -> Option<&'static str> {
    match name {
        "no" | "none" => Some("no"),
        "always" | "any" => Some("always"),
        "on-failure" => Some("on-failure"),
        "unless-stopped" => Some("unless-stopped"),
        _ => None,
    }
}

fn parse_retries(v: &str, present: bool) -> Option<u64> {
    if !present {
        return None;
    }
    gostd::parse_uint(v, 10, 64).ok()
}

fn merge_restart(restart: &str, condition: &str, max_attempts: Option<u64>) -> (String, bool) {
    let mut name = String::new();
    let (rname, rcount, has_count) = match restart.split_once(':') {
        Some((a, b)) => (a, b, true),
        None => (restart, "", false),
    };
    if !restart.is_empty() {
        match restart_policy_name(rname) {
            Some(n) => name = String::from(n),
            None => return (String::new(), false),
        }
    }
    let mut retries = parse_retries(rcount, has_count);
    if has_count && retries.is_none() {
        return (String::new(), false);
    }
    let mut conflict = false;
    if !condition.is_empty() {
        let Some(cn) = restart_policy_name(condition) else { return (String::new(), false) };
        if !name.is_empty() && name != cn {
            conflict = true;
            retries = None;
        }
        name = String::from(cn);
    }
    if let Some(ma) = max_attempts {
        if ma != 0 || name == "on-failure" {
            if name == "on-failure" {
                if retries.is_some_and(|r| r != ma) {
                    conflict = true;
                }
                retries = Some(ma);
            } else if !restart.is_empty() {
                conflict = true;
            } else if !name.is_empty() {
                return (String::new(), false);
            }
        }
    }
    if name.is_empty() {
        return (String::new(), false);
    }
    if let Some(r) = retries {
        name.push(':');
        name.push_str(&r.to_string());
    }
    (name, conflict)
}

/// `attempts(value)`: `Ok(None)` for nil, `Err(())` when unusable.
fn attempts(v: Option<&Value>) -> Result<Option<u64>, ()> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Int(i)) | Some(Value::Int64(i)) => {
            if *i < 0 {
                Err(())
            } else {
                Ok(Some(*i as u64))
            }
        }
        Some(Value::Uint(u)) => Ok(Some(*u)),
        Some(Value::Float(f)) => {
            if *f < 0.0 || *f != libm_trunc(*f) || *f >= 18446744073709551616.0 {
                Err(())
            } else {
                Ok(Some(*f as u64))
            }
        }
        Some(Value::Str(s)) => parse_retries(s, true).map(Some).ok_or(()),
        _ => Err(()),
    }
}

fn libm_trunc(f: f64) -> f64 {
    if f.is_nan() || f.is_infinite() || f.abs() >= 4503599627370496.0 {
        return f;
    }
    (f as i64) as f64
}

fn carry_restart_policy(name: &str, service: &mut Map, warnings: &mut Vec<String>) {
    let Some(Value::Map(deploy)) = service.get("deploy") else { return };
    let Some(Value::Map(policy)) = deploy.get("restart_policy") else { return };
    let Ok(max) = attempts(policy.get("max_attempts")) else { return };
    let restart = match service.get("restart") {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let condition = match policy.get("condition") {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    };
    let (merged, conflict) = merge_restart(&restart, &condition, max);
    if merged.is_empty() {
        return;
    }
    if conflict {
        let mut attrs = Vec::new();
        if !condition.is_empty() {
            attrs.push(format!("condition: {condition}"));
        }
        if let Some(m) = max {
            attrs.push(format!("max_attempts: {m}"));
        }
        warnings.push(format!(
            "services.{name}: 'restart' ({restart}) and 'deploy.restart_policy' ({}) disagree: 'deploy.restart_policy' takes precedence, the restart policy is {merged}",
            attrs.join(", ")
        ));
    }
    service.insert(String::from("restart"), Value::Str(merged));
}

// ---------------------------------------------------------------------------------------
// ResolveEnvironment

/// `loader.ResolveEnvironment(dict, environment)`.
pub fn resolve_environment(dict: &mut Map, env: &Env) {
    for key in ["services", "jobs"] {
        let Some(Value::Map(containers)) = dict.get_mut(key) else { continue };
        for (_, cfg) in containers.iter_mut() {
            let Value::Map(config) = cfg else { continue };
            let Some(Value::Seq(list)) = config.get("environment") else { continue };
            let mut envs = Vec::new();
            for e in list {
                let Value::Str(v) = e else { continue };
                match env.get(v) {
                    Some(found) => envs.push(Value::Str(format!("{v}={found}"))),
                    None => envs.push(Value::Str(v.clone())),
                }
            }
            config.insert(String::from("environment"), Value::Seq(envs));
        }
    }
    if let Some(Value::Map(secrets)) = dict.get_mut("secrets") {
        for (_, cfg) in secrets.iter_mut() {
            let Value::Map(secret) = cfg else { continue };
            let Some(Value::Str(e)) = secret.get("environment") else { continue };
            if let Some(found) = env.get(e) {
                let found = found.clone();
                secret.insert(String::from("x-#value"), Value::Str(found));
            }
        }
    }
    if let Some(Value::Map(configs)) = dict.get_mut("configs") {
        for (_, cfg) in configs.iter_mut() {
            let Value::Map(config) = cfg else { continue };
            let Some(Value::Str(e)) = config.get("environment") else { continue };
            if let Some(found) = env.get(e) {
                let found = found.clone();
                config.insert(String::from("content"), Value::Str(found));
            }
        }
    }
}
