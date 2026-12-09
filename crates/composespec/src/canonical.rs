//! compose-go `transform`: the canonical (long) syntax of every attribute
//! (`transform.Canonical`), the default values (`transform.SetDefaultValues`) and the
//! loader's `OmitEmpty`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gostd;
use crate::path::Path;
use crate::shortsyntax;
use crate::value::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum T {
    EnvFile,
    StringOrList,
    Gpus,
    StringSliceToMap,
    VolumeMount,
    DeviceMapping,
    FileMount,
    Ulimits,
    Service,
    StringOrX,
    KeyValue,
    DependsOn,
    Extends,
    Ports,
    Build,
    Ssh,
    Schedule,
    MaybeExternal,
    Include,
}

fn transformer(p: &Path) -> Option<T> {
    use T::*;
    let parts = p.parts();
    let n = parts.len();
    // container_spec prefixes: services.*, jobs.*, services.*.pre_start.*
    let container_rest: Option<&[&str]> = if n >= 2 && (parts[0] == "services" || parts[0] == "jobs") {
        if parts[0] == "services" && n >= 4 && parts[2] == "pre_start" {
            // both services.*.<attr> (attr = pre_start) and services.*.pre_start.*.<attr>
            Some(&parts[4..])
        } else {
            Some(&parts[2..])
        }
    } else {
        None
    };
    if let Some(rest) = container_rest {
        let r = match rest {
            ["env_file"] => Some(EnvFile),
            ["label_file"] | ["dns"] => Some(StringOrList),
            ["gpus"] => Some(Gpus),
            ["networks"] | ["models"] => Some(StringSliceToMap),
            ["volumes", _] => Some(VolumeMount),
            ["devices", _] => Some(DeviceMapping),
            ["secrets", _] | ["configs", _] => Some(FileMount),
            ["ulimits", _] => Some(Ulimits),
            _ => None,
        };
        if r.is_some() {
            return r;
        }
    }
    if n >= 2 && (parts[0] == "services" || parts[0] == "jobs") {
        let r = match &parts[2..] {
            [] => Some(Service),
            ["build", "secrets", _] => Some(FileMount),
            ["build", "provenance"] | ["build", "sbom"] => Some(StringOrX),
            ["build", "additional_contexts"] => Some(KeyValue),
            ["depends_on"] => Some(DependsOn),
            ["extends"] => Some(Extends),
            ["ports"] => Some(Ports),
            ["build"] => Some(Build),
            ["build", "ssh"] => Some(Ssh),
            ["build", "ulimits", _] => Some(Ulimits),
            ["triggers", "schedule", _] if parts[0] == "jobs" => Some(Schedule),
            ["develop", "watch", _, "ignore"] | ["develop", "watch", _, "include"] if parts[0] == "services" => {
                Some(StringOrList)
            }
            _ => None,
        };
        if r.is_some() {
            return r;
        }
    }
    if n == 2 && matches!(parts[0], "volumes" | "networks" | "secrets" | "configs") {
        return Some(MaybeExternal);
    }
    if n == 2 && parts[0] == "include" {
        return Some(Include);
    }
    None
}

/// `transform.Canonical(yaml, ignoreParseError)`.
pub fn canonical(m: Map, warnings: &mut Vec<String>) -> Result<Map, String> {
    let mut cx = Cx { warnings };
    match cx.transform(Value::Map(m), &Path::root())? {
        Value::Map(m) => Ok(m),
        _ => Ok(Map::new()),
    }
}

struct Cx<'w> {
    warnings: &'w mut Vec<String>,
}

impl Cx<'_> {
    fn transform(&mut self, data: Value, p: &Path) -> Result<Value, String> {
        if !p.is_root() {
            if let Some(t) = transformer(p) {
                return self.apply(t, data, p);
            }
        }
        match data {
            Value::Map(m) => Ok(Value::Map(self.mapping(m, p)?)),
            Value::Seq(s) => Ok(Value::Seq(self.sequence(s, p)?)),
            other => Ok(other),
        }
    }

    fn mapping(&mut self, m: Map, p: &Path) -> Result<Map, String> {
        let mut out = Map::new();
        for (k, e) in m {
            let np = if p.is_root() { Path::new(&[&k]) } else { p.next(&k) };
            out.insert(k, self.transform(e, &np)?);
        }
        Ok(out)
    }

    fn sequence(&mut self, s: Vec<Value>, p: &Path) -> Result<Vec<Value>, String> {
        let np = p.next("[]");
        s.into_iter().map(|e| self.transform(e, &np)).collect()
    }

    fn apply(&mut self, t: T, data: Value, p: &Path) -> Result<Value, String> {
        let pd = p.display();
        match t {
            T::StringOrList => Ok(match data {
                Value::Str(s) => Value::Seq(alloc::vec![Value::Str(s)]),
                o => o,
            }),
            T::Service => match data {
                Value::Map(m) => Ok(Value::Map(self.mapping(m, p)?)),
                o => Ok(o),
            },
            T::StringSliceToMap => match data {
                Value::Seq(items) => {
                    let mut m = Map::new();
                    for it in items {
                        let Value::Str(name) = it else {
                            return Err(format!("{pd}: invalid type {}, expected a string", it.go_type()));
                        };
                        m.insert(name, Value::Null);
                    }
                    Ok(Value::Map(m))
                }
                o => Ok(o),
            },
            T::EnvFile => match data {
                Value::Str(s) => Ok(Value::Seq(alloc::vec![env_file_value(Value::Str(s))])),
                Value::Seq(items) => Ok(Value::Seq(items.into_iter().map(env_file_value).collect())),
                o => Err(format!("{pd}: invalid type {} for env_file", o.go_type())),
            },
            T::Gpus => match data {
                Value::Seq(items) => Ok(Value::Seq(self.sequence(items, p)?)),
                Value::Str(_) => {
                    let mut m = Map::new();
                    m.insert(String::from("count"), Value::str("all"));
                    Ok(Value::Seq(alloc::vec![Value::Map(m)]))
                }
                o => Err(format!("{pd}: invalid type {} for gpus", o.go_type())),
            },
            T::VolumeMount => match data {
                Value::Map(mut v) => {
                    if let Some(Value::Map(tmpfs)) = v.get_mut("tmpfs") {
                        if let Some(Value::Str(mode)) = tmpfs.get("mode") {
                            match gostd::parse_uint(mode, 8, 32) {
                                Ok(i) => {
                                    tmpfs.insert(String::from("mode"), Value::U32(i as u32));
                                }
                                Err(_) => {
                                    return Err(format!(
                                        "{pd}.tmpfs.mode: invalid mode {}: must be an octal number that fits in 32 bits",
                                        gostd::go_quote(mode)
                                    ));
                                }
                            }
                        }
                    }
                    Ok(Value::Map(v))
                }
                Value::Str(s) => {
                    let mut vol = shortsyntax::parse_volume(&s)?;
                    if !vol.target.is_empty() {
                        vol.target = gostd::clean(&vol.target);
                    }
                    Ok(Value::Map(vol.encode()))
                }
                o => Err(format!("{pd}: invalid type {} for service volume mount", o.go_type())),
            },
            T::DeviceMapping => match data {
                Value::Map(m) => Ok(Value::Map(m)),
                Value::Str(s) => {
                    let arr: Vec<&str> = s.split(':').collect();
                    let (mut src, mut dst, mut perm) = ("", "", "rwm");
                    match arr.len() {
                        3 => {
                            perm = arr[2];
                            dst = arr[1];
                            src = arr[0];
                        }
                        2 => {
                            dst = arr[1];
                            src = arr[0];
                        }
                        1 => src = arr[0],
                        _ => return Err(format!("confusing device mapping, please use long syntax: {s}")),
                    }
                    if dst.is_empty() {
                        dst = src;
                    }
                    let mut m = Map::new();
                    m.insert(String::from("source"), Value::str(src));
                    m.insert(String::from("target"), Value::str(dst));
                    m.insert(String::from("permissions"), Value::str(perm));
                    Ok(Value::Map(m))
                }
                o => Err(format!("{pd}: invalid type {} for service volume mount", o.go_type())),
            },
            T::FileMount => match data {
                Value::Map(m) => Ok(Value::Map(m)),
                Value::Str(s) => {
                    let mut m = Map::new();
                    m.insert(String::from("source"), Value::Str(s));
                    Ok(Value::Map(m))
                }
                o => Err(format!("{pd}: unsupported type {}", o.go_type())),
            },
            T::Ulimits => match data {
                Value::Map(m) => Ok(Value::Map(m)),
                Value::Int(i) => Ok(Value::Int(i)),
                o => Err(format!("{pd}: invalid type {} for ulimits", o.go_type())),
            },
            T::StringOrX => match data {
                Value::Str(s) => Ok(Value::Str(s)),
                o => Ok(Value::Str(o.go_sprint())),
            },
            T::KeyValue => match data {
                Value::Map(m) => Ok(Value::Map(m)),
                Value::Seq(items) => {
                    let mut m = Map::new();
                    for e in items {
                        let Value::Str(entry) = e else {
                            return Err(format!("{pd}: invalid type {}, expected a key=value string", e.go_type()));
                        };
                        let Some((k, v)) = entry.split_once('=') else {
                            return Err(format!("{pd}: invalid value {entry}, expected key=value"));
                        };
                        m.insert(String::from(k), Value::str(v));
                    }
                    Ok(Value::Map(m))
                }
                o => Err(format!("{pd}: invalid type {}", o.go_type())),
            },
            T::DependsOn => match data {
                Value::Map(mut m) => {
                    let keys: Vec<String> = m.keys().cloned().collect();
                    for k in keys {
                        let Some(Value::Map(d)) = m.get_mut(&k) else {
                            let shown = gostd::fmt_verb(&Value::Map(m.clone()), 's');
                            return Err(format!("{pd}.{k}: unsupported value {shown}"));
                        };
                        d.entry(String::from("condition")).or_insert_with(|| Value::str("service_started"));
                        d.entry(String::from("required")).or_insert(Value::Bool(true));
                    }
                    Ok(Value::Map(m))
                }
                Value::Seq(items) => {
                    let mut d = Map::new();
                    for k in items {
                        let Value::Str(name) = k else {
                            return Err(format!(
                                "{pd}: invalid type {} for a depends_on entry, expected a service name",
                                k.go_type()
                            ));
                        };
                        let mut e = Map::new();
                        e.insert(String::from("condition"), Value::str("service_started"));
                        e.insert(String::from("required"), Value::Bool(true));
                        d.insert(name, Value::Map(e));
                    }
                    Ok(Value::Map(d))
                }
                o => Err(format!("{pd}: invalid type {} for depend_on", o.go_type())),
            },
            T::Extends => match data {
                Value::Map(m) => Ok(Value::Map(self.mapping(m, p)?)),
                Value::Str(s) => {
                    let mut m = Map::new();
                    m.insert(String::from("service"), Value::Str(s));
                    Ok(Value::Map(m))
                }
                o => Err(format!("{pd}: invalid type {} for extends", o.go_type())),
            },
            T::Ports => match data {
                Value::Seq(entries) => {
                    let mut ports = Vec::new();
                    for entry in entries {
                        match entry {
                            Value::Int(i) => {
                                for pc in shortsyntax::parse_ports(&gostd::itoa(i))? {
                                    ports.push(Value::Map(pc.encode()));
                                }
                            }
                            Value::Str(s) => {
                                for pc in shortsyntax::parse_ports(&s)? {
                                    ports.push(Value::Map(pc.encode()));
                                }
                            }
                            Value::Map(m) => ports.push(Value::Map(m)),
                            o => return Err(format!("{pd}: invalid type {} for port", o.go_type())),
                        }
                    }
                    Ok(Value::Seq(ports))
                }
                o => Err(format!("{pd}: invalid type {} for port", o.go_type())),
            },
            T::Build => match data {
                Value::Map(m) => Ok(Value::Map(self.mapping(m, p)?)),
                Value::Str(s) => {
                    let mut m = Map::new();
                    m.insert(String::from("context"), Value::Str(s));
                    Ok(Value::Map(m))
                }
                o => Err(format!("{pd}: invalid type {} for build", o.go_type())),
            },
            T::Ssh => match data {
                Value::Map(m) => Ok(Value::Map(m)),
                Value::Seq(items) => {
                    let mut m = Map::new();
                    for e in items {
                        let Value::Str(s) = e else {
                            return Err(format!("invalid ssh key type {}", e.go_type()));
                        };
                        match s.split_once('=') {
                            Some((id, path)) => {
                                m.insert(String::from(id), Value::str(path));
                            }
                            None => {
                                if s != "default" {
                                    return Err(format!("invalid ssh key {}", gostd::go_quote(&s)));
                                }
                                m.insert(s, Value::Null);
                            }
                        }
                    }
                    Ok(Value::Map(m))
                }
                o => Err(format!("{pd}: invalid type {} for ssh", o.go_type())),
            },
            T::MaybeExternal => {
                let resource = match data {
                    Value::Null => return Ok(Value::Null),
                    Value::Map(m) => self.mapping(m, p)?,
                    _ => return Err(format!("{pd}: must be a mapping")),
                };
                let mut resource = resource;
                if let Some(Value::Map(external)) = resource.get("external").cloned() {
                    resource.insert(String::from("external"), Value::Bool(true));
                    if let Some(extname) = external.get("name") {
                        self.warnings.push(format!("{pd}: external.name is deprecated. Please set name and external: true"));
                        match resource.get("name") {
                            Some(name) => {
                                if !extname.deep_equal(name) {
                                    return Err(format!("{pd}: name and external.name conflict; only use name"));
                                }
                            }
                            None => {
                                resource.insert(String::from("name"), extname.clone());
                            }
                        }
                    }
                }
                Ok(Value::Map(resource))
            }
            // jobs and include are refused before canonicalization
            T::Schedule | T::Include => Ok(data),
        }
    }
}

fn env_file_value(v: Value) -> Value {
    match v {
        Value::Str(s) => {
            let mut m = Map::new();
            m.insert(String::from("path"), Value::Str(s));
            m.insert(String::from("required"), Value::Bool(true));
            Value::Map(m)
        }
        Value::Map(mut m) => {
            m.entry(String::from("required")).or_insert(Value::Bool(true));
            Value::Map(m)
        }
        _ => Value::Null,
    }
}

// ---------------------------------------------------------------------------------------
// SetDefaultValues

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum D {
    BuildContext,
    SecretMount,
    Port,
    DeviceRequest,
    VolumeBind,
}

fn default_for(p: &Path) -> Option<D> {
    let parts = p.parts();
    let n = parts.len();
    if n >= 3 && (parts[0] == "services" || parts[0] == "jobs") {
        let rest: &[&str] = if parts[0] == "services" && n >= 5 && parts[2] == "pre_start" { &parts[4..] } else { &parts[2..] };
        let r = match rest {
            ["build"] => Some(D::BuildContext),
            ["secrets", _] => Some(D::SecretMount),
            ["ports", _] => Some(D::Port),
            ["gpus", _] => Some(D::DeviceRequest),
            ["volumes", _, "bind"] => Some(D::VolumeBind),
            _ => None,
        };
        if r.is_some() {
            return r;
        }
        // with a pre_start prefix the plain services.* rules still apply to parts[2..]
        if parts[0] == "services" && n >= 5 && parts[2] == "pre_start" {
            return None;
        }
    }
    if p.matches("services.*.deploy.resources.reservations.devices.*") {
        return Some(D::DeviceRequest);
    }
    None
}

/// `transform.SetDefaultValues`.
pub fn set_default_values(m: Map) -> Result<Map, String> {
    match set_defaults(Value::Map(m), &Path::root())? {
        Value::Map(m) => Ok(m),
        _ => Ok(Map::new()),
    }
}

fn set_defaults(data: Value, p: &Path) -> Result<Value, String> {
    if !p.is_root() {
        if let Some(d) = default_for(p) {
            return apply_default(d, data, p);
        }
    }
    match data {
        Value::Map(m) => {
            let mut out = Map::new();
            for (k, e) in m {
                let np = if p.is_root() { Path::new(&[&k]) } else { p.next(&k) };
                out.insert(k, set_defaults(e, &np)?);
            }
            Ok(Value::Map(out))
        }
        Value::Seq(s) => {
            let np = p.next("[]");
            Ok(Value::Seq(s.into_iter().map(|e| set_defaults(e, &np)).collect::<Result<_, _>>()?))
        }
        o => Ok(o),
    }
}

fn apply_default(d: D, data: Value, p: &Path) -> Result<Value, String> {
    let pd = p.display();
    match d {
        D::BuildContext => Ok(match data {
            Value::Map(mut m) => {
                m.entry(String::from("context")).or_insert_with(|| Value::str("."));
                Value::Map(m)
            }
            o => o,
        }),
        D::SecretMount => match data {
            Value::Map(mut m) => {
                if !m.contains_key("target") {
                    let src = gostd::fmt_verb(m.get("source").unwrap_or(&Value::Null), 's');
                    m.insert(String::from("target"), Value::Str(format!("/run/secrets/{src}")));
                }
                Ok(Value::Map(m))
            }
            o => Err(format!("{pd}: unsupported type {}", o.go_type())),
        },
        D::Port => Ok(match data {
            Value::Map(mut m) => {
                m.entry(String::from("protocol")).or_insert_with(|| Value::str("tcp"));
                m.entry(String::from("mode")).or_insert_with(|| Value::str("ingress"));
                Value::Map(m)
            }
            o => o,
        }),
        D::DeviceRequest => match data {
            Value::Map(mut m) => {
                if !m.contains_key("count") && !m.contains_key("device_ids") {
                    m.insert(String::from("count"), Value::str("all"));
                }
                Ok(Value::Map(m))
            }
            _ => Err(format!("{pd}: invalid type map[string]interface {{}} for device request")),
        },
        D::VolumeBind => match data {
            Value::Map(mut m) => {
                m.entry(String::from("create_host_path")).or_insert(Value::Bool(true));
                Ok(Value::Map(m))
            }
            o => Err(format!("{pd}: invalid type {} for service volume bind", o.go_type())),
        },
    }
}

// ---------------------------------------------------------------------------------------
// OmitEmpty

/// The loader's `OmitEmpty`: empty `dns` entries are dropped.
pub fn omit_empty(m: Map) -> Map {
    match omit(Value::Map(m), &Path::root()) {
        Value::Map(m) => m,
        _ => Map::new(),
    }
}

fn is_empty(v: &Value) -> bool {
    matches!(v, Value::Null) || matches!(v, Value::Str(s) if s.is_empty())
}

fn must_omit(p: &Path) -> bool {
    p.matches("services.*.dns") || p.matches("jobs.*.dns")
}

fn omit(data: Value, p: &Path) -> Value {
    match data {
        Value::Map(m) => {
            let mut out = Map::new();
            let mo = !p.is_root() && must_omit(p);
            for (k, e) in m {
                if is_empty(&e) && mo {
                    continue;
                }
                let np = if p.is_root() { Path::new(&[&k]) } else { p.next(&k) };
                out.insert(k, omit(e, &np));
            }
            Value::Map(out)
        }
        Value::Seq(s) => {
            let mo = must_omit(p);
            let np = p.next("[]");
            Value::Seq(s.into_iter().filter(|e| !(is_empty(e) && mo)).map(|e| omit(e, &np)).collect())
        }
        o => o,
    }
}
