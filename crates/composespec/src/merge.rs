//! compose-go `override`: merging a model over another (`MergeYaml` with its per-path
//! rules), the unicity of sequence entries (`EnforceUnicity`), and `ExtendService`.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gostd::{fmt_verb, itoa};
use crate::path::Path;
use crate::shortsyntax;
use crate::value::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Merger {
    Ipam,
    KeyValue,
    Build,
    ToSequence,
    Override,
    DependsOn,
    Logging,
    AsMapping,
    Ulimit,
}

fn merger_for(p: &Path) -> Option<Merger> {
    use Merger::*;
    let parts = p.parts();
    let m = |pat: &str| p.matches(pat);
    if parts.len() >= 2 && (parts[0] == "services" || parts[0] == "jobs") {
        let rest: &[&str] = &parts[2..];
        let r = match rest {
            ["annotations"] => Some(KeyValue),
            ["build"] => Some(Build),
            ["build", "args"] | ["build", "additional_contexts"] | ["build", "labels"] => Some(KeyValue),
            ["build", "extra_hosts"] => Some(ToSequence),
            ["command"] | ["entrypoint"] => Some(Override),
            ["healthcheck", "test"] => Some(Override),
            ["depends_on"] => Some(DependsOn),
            ["dns"] | ["dns_opt"] | ["dns_search"] | ["env_file"] | ["label_file"] | ["extra_hosts"] | ["tmpfs"] => {
                Some(ToSequence)
            }
            ["environment"] | ["labels"] | ["sysctls"] => Some(KeyValue),
            ["volumes", _, "volume", "labels"] => Some(KeyValue),
            ["logging"] => Some(Logging),
            ["models"] | ["networks"] => Some(AsMapping),
            ["ulimits", _] => Some(Ulimit),
            ["deploy", "labels"] if parts[0] == "services" => Some(KeyValue),
            _ => None,
        };
        if r.is_some() {
            return r;
        }
    }
    if m("networks.*.ipam.config") {
        return Some(Ipam);
    }
    if m("networks.*.labels") || m("volumes.*.labels") || m("secrets.*.labels") || m("configs.*.labels") {
        return Some(KeyValue);
    }
    None
}

/// `override.Merge(right, left)`: `left` merged over `right`.
pub fn merge(right: Map, left: Map) -> Result<Map, String> {
    match merge_yaml(Value::Map(right), Value::Map(left), &Path::root())? {
        Value::Map(m) => Ok(m),
        _ => Ok(Map::new()),
    }
}

/// `override.ExtendService(base, override)`.
pub fn extend_service(base: Map, over: Map) -> Result<Map, String> {
    match merge_yaml(Value::Map(base), Value::Map(over), &Path::new(&["services.x"]))? {
        Value::Map(m) => Ok(m),
        _ => Ok(Map::new()),
    }
}

/// `override.MergeYaml(e, o, p)`.
pub fn merge_yaml(e: Value, o: Value, p: &Path) -> Result<Value, String> {
    if let Some(m) = merger_for(p) {
        return apply_merger(m, e, o, p);
    }
    if o.is_null() {
        return Ok(e);
    }
    match e {
        Value::Map(mapping) => match o {
            Value::Map(other) => Ok(Value::Map(merge_mappings(mapping, other, p)?)),
            _ => Err(format!("cannot override {}", p.display())),
        },
        Value::Seq(base) => match o {
            Value::Seq(other) => Ok(Value::Seq(append_without_duplicates(base, other))),
            _ => Err(format!("cannot override {}", p.display())),
        },
        _ => Ok(o),
    }
}

fn merge_mappings(mut mapping: Map, other: Map, p: &Path) -> Result<Map, String> {
    for (k, v) in other {
        match mapping.remove(&k) {
            None => {
                mapping.insert(k, v);
            }
            Some(e) => {
                let next = p.next(&k);
                let merged = merge_yaml(e, v, &next)?;
                mapping.insert(k, merged);
            }
        }
    }
    Ok(mapping)
}

fn apply_merger(m: Merger, e: Value, o: Value, p: &Path) -> Result<Value, String> {
    match m {
        Merger::Override => Ok(o),
        Merger::Logging => {
            let Value::Map(base) = e else {
                return Err(format!("{}: cannot merge logging: expected a mapping, got {}", p.display(), e.go_type()));
            };
            let Value::Map(over) = o else {
                return Err(format!("{}: cannot merge logging: expected a mapping, got {}", p.display(), o.go_type()));
            };
            let d = over.get("driver");
            let bd = base.get("driver");
            let same = match (d, bd) {
                (Some(a), Some(b)) => go_iface_eq(a, b),
                _ => true,
            };
            if same { Ok(Value::Map(merge_mappings(base, over, p)?)) } else { Ok(Value::Map(over)) }
        }
        Merger::Build => {
            let to_build = |c: Value| -> Option<Map> {
                match c {
                    Value::Str(s) => {
                        let mut m = Map::new();
                        m.insert(String::from("context"), Value::Str(s));
                        Some(m)
                    }
                    Value::Map(m) => Some(m),
                    _ => None,
                }
            };
            match (to_build(e), to_build(o)) {
                (Some(a), Some(b)) => Ok(Value::Map(merge_mappings(a, b, p)?)),
                (Some(a), None) => Ok(Value::Map(a)),
                // merging into a nil map panics in Go
                (None, Some(b)) if b.is_empty() => Ok(Value::Null),
                (None, Some(_)) => Err(format!("{}: assignment to entry in nil map", p.display())),
                (None, None) => Ok(Value::Null),
            }
        }
        Merger::DependsOn => {
            let mut d = Map::new();
            d.insert(String::from("condition"), Value::str("service_started"));
            d.insert(String::from("required"), Value::Bool(true));
            merge_as_mapping(e, o, Some(&d), p)
        }
        Merger::AsMapping => merge_as_mapping(e, o, None, p),
        Merger::ToSequence => {
            let r = convert_into_sequence(e);
            let l = convert_into_sequence(o);
            Ok(Value::Seq(append_without_duplicates(r, l)))
        }
        Merger::KeyValue => {
            let mut all = convert_into_sequence(e);
            all.extend(convert_into_sequence(o));
            Ok(Value::Seq(unique_entries(all, Indexer::KeyValue, p)?))
        }
        Merger::Ulimit => match (e, o) {
            (Value::Map(base), Value::Map(over)) => Ok(Value::Map(merge_mappings(base, over, p)?)),
            (_, o) => Ok(o),
        },
        Merger::Ipam => merge_ipam(e, o, p),
    }
}

/// Go `==` on two `any` values holding scalars (maps/slices would panic; treated unequal).
fn go_iface_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Map(_) | Value::Seq(_), _) | (_, Value::Map(_) | Value::Seq(_)) => false,
        _ => a.deep_equal(b),
    }
}

fn merge_as_mapping(e: Value, o: Value, defaults: Option<&Map>, p: &Path) -> Result<Value, String> {
    let r = convert_into_mapping(null_as_empty(e), defaults, p)?;
    let l = convert_into_mapping(null_as_empty(o), defaults, p)?;
    Ok(Value::Map(merge_mappings(r, l, p)?))
}

fn null_as_empty(v: Value) -> Value {
    if v.is_null() { Value::Map(Map::new()) } else { v }
}

fn convert_into_mapping(a: Value, defaults: Option<&Map>, p: &Path) -> Result<Map, String> {
    match a {
        Value::Map(m) => Ok(m),
        Value::Str(s) => {
            let mut m = Map::new();
            m.insert(s, defaults.map(|d| Value::Map(d.clone())).unwrap_or(Value::Null));
            Ok(m)
        }
        Value::Seq(items) => {
            let mut m = Map::new();
            for s in items {
                let Value::Str(k) = s else {
                    return Err(format!("{}: cannot use {} as a mapping key", p.display(), s.go_type()));
                };
                m.insert(k, defaults.map(|d| Value::Map(d.clone())).unwrap_or(Value::Null));
            }
            Ok(m)
        }
        other => Err(format!("{}: cannot convert {} into a mapping", p.display(), other.go_type())),
    }
}

/// `convertIntoSequence`.
pub fn convert_into_sequence(v: Value) -> Vec<Value> {
    match v {
        Value::Map(m) => {
            let mut seq: Vec<String> = Vec::new();
            for (k, val) in m {
                match val {
                    Value::Null => seq.push(k),
                    Value::Seq(items) => {
                        for it in items {
                            seq.push(format!("{k}={}", it.go_sprint()));
                        }
                    }
                    other => seq.push(format!("{k}={}", other.go_sprint())),
                }
            }
            seq.sort();
            seq.into_iter().map(Value::Str).collect()
        }
        Value::Seq(items) => items,
        Value::Str(s) => alloc::vec![Value::Str(s)],
        _ => Vec::new(),
    }
}

/// `appendWithoutDuplicates`.
pub fn append_without_duplicates(mut base: Vec<Value>, over: Vec<Value>) -> Vec<Value> {
    for v in over {
        if !base.iter().any(|x| x.deep_equal(&v)) {
            base.push(v);
        }
    }
    base
}

fn merge_ipam(e: Value, o: Value, p: &Path) -> Result<Value, String> {
    let Value::Seq(configs) = e else { return Err(format!("{}: unexpected type {}", p.display(), e.go_type())) };
    let Value::Seq(overrides) = o else { return Err(format!("{}: unexpected type {}", p.display(), o.go_type())) };
    let mut out: Vec<Map> = Vec::new();
    let subnet = |m: &Map| m.get("subnet").cloned().unwrap_or(Value::Null);
    for original in configs {
        let right = convert_into_mapping(original, None, p)?;
        for ov in &overrides {
            let left = convert_into_mapping(ov.clone(), None, p)?;
            if !go_iface_eq(&subnet(&left), &subnet(&right)) && !out.iter().any(|a| go_iface_eq(&subnet(a), &subnet(&left))) {
                out.push(left);
                continue;
            }
            let merged = merge_mappings(right.clone(), left, p)?;
            let ms = subnet(&merged);
            match out.iter().position(|a| go_iface_eq(&subnet(a), &ms)) {
                Some(i) => out[i] = merged,
                None => out.push(merged),
            }
        }
    }
    Ok(Value::Seq(out.into_iter().map(Value::Map).collect()))
}

// ---------------------------------------------------------------------------------------
// EnforceUnicity

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indexer {
    KeyValue,
    Volume,
    Device,
    Expose,
    Mount(&'static str),
    Port,
    EnvFile,
}

fn indexer_for(p: &Path) -> Option<Indexer> {
    use Indexer::*;
    let parts = p.parts();
    if parts.len() >= 3 && (parts[0] == "services" || parts[0] == "jobs") {
        let r = match &parts[2..] {
            ["annotations"]
            | ["build", "args"]
            | ["build", "additional_contexts"]
            | ["build", "platform"]
            | ["build", "tags"]
            | ["build", "labels"]
            | ["cap_add"]
            | ["cap_drop"]
            | ["dns"]
            | ["dns_opt"]
            | ["dns_search"]
            | ["environment"]
            | ["labels"]
            | ["networks", _, "aliases"]
            | ["networks", _, "link_local_ips"]
            | ["profiles"]
            | ["sysctls"]
            | ["tmpfs"] => Some(KeyValue),
            ["configs"] => Some(Mount("")),
            ["secrets"] => Some(Mount("/run/secrets")),
            ["env_file"] => Some(EnvFile),
            ["expose"] => Some(Expose),
            ["ports"] => Some(Port),
            ["volumes"] => Some(Volume),
            ["devices"] => Some(Device),
            ["deploy", "labels"] | ["links"] if parts[0] == "services" => Some(KeyValue),
            _ => None,
        };
        if r.is_some() {
            return r;
        }
    }
    if p.matches("networks.*.labels") || p.matches("networks.*.ipam.options") {
        return Some(KeyValue);
    }
    None
}

/// `override.EnforceUnicity`.
pub fn enforce_unicity(m: Map) -> Result<Map, String> {
    let mut out = Map::new();
    for (k, v) in m {
        let p = Path::new(&[&k]);
        out.insert(k, unicity(v, &p)?);
    }
    Ok(out)
}

fn unicity(v: Value, p: &Path) -> Result<Value, String> {
    match v {
        Value::Map(m) => {
            let mut out = Map::new();
            for (k, e) in m {
                let np = p.next(&k);
                out.insert(k, unicity(e, &np)?);
            }
            Ok(Value::Map(out))
        }
        Value::Seq(items) => match indexer_for(p) {
            Some(ix) => Ok(Value::Seq(unique_entries(items, ix, p)?)),
            None => Ok(Value::Seq(items)),
        },
        other => Ok(other),
    }
}

/// `uniqueEntries`: the last entry for a key takes effect, at the position of the first.
pub fn unique_entries(entries: Vec<Value>, ix: Indexer, p: &Path) -> Result<Vec<Value>, String> {
    let mut seq: Vec<Value> = Vec::new();
    let mut keys: alloc::collections::BTreeMap<String, usize> = alloc::collections::BTreeMap::new();
    for (i, entry) in entries.into_iter().enumerate() {
        let key = index(&entry, ix, &p.next(&format!("[{i}]")))?;
        match keys.get(&key) {
            Some(&j) => seq[j] = entry,
            None => {
                seq.push(entry);
                keys.insert(key, seq.len() - 1);
            }
        }
    }
    Ok(seq)
}

fn index(v: &Value, ix: Indexer, p: &Path) -> Result<String, String> {
    match ix {
        Indexer::KeyValue => match v {
            Value::Str(s) => Ok(String::from(s.split_once('=').map(|(k, _)| k).unwrap_or(s))),
            other => Err(format!("{}: unexpected type {}", p.display(), other.go_type())),
        },
        Indexer::Volume => match v {
            Value::Map(m) => match m.get("target") {
                Some(Value::Str(t)) => Ok(t.clone()),
                _ => Err(format!("service volume {} is missing a mount target", p.display())),
            },
            Value::Str(s) => shortsyntax::parse_volume(s).map(|v| v.target),
            _ => Ok(String::new()),
        },
        Indexer::Device => match v {
            Value::Map(m) => match m.get("target") {
                Some(Value::Str(t)) => Ok(t.clone()),
                _ => Err(format!("service device {} is missing a mount target", p.display())),
            },
            Value::Str(s) => {
                let arr: Vec<&str> = s.split(':').collect();
                Ok(String::from(if arr.len() == 1 { arr[0] } else { arr[1] }))
            }
            _ => Ok(String::new()),
        },
        Indexer::Expose => match v {
            Value::Str(s) => Ok(s.clone()),
            Value::Int(i) => Ok(itoa(*i)),
            other => Err(format!("{}: unsupported expose value {}", p.display(), fmt_verb(other, 's'))),
        },
        Indexer::Mount(default) => match v {
            Value::Str(s) => Ok(format!("{default}/{s}")),
            Value::Map(m) => match m.get("target") {
                Some(Value::Str(t)) => Ok(t.clone()),
                Some(t) => Err(format!("{}: unexpected type {} for target", p.display(), t.go_type())),
                None => Ok(format!("{default}/{}", fmt_verb(m.get("source").unwrap_or(&Value::Null), 'v'))),
            },
            other => Err(format!("{}: unsupported expose value {}", p.display(), fmt_verb(other, 's'))),
        },
        Indexer::Port => match v {
            Value::Int(i) => Ok(itoa(*i)),
            Value::Map(m) => {
                let Some(target) = m.get("target") else {
                    return Err(format!("service ports {} is missing a target port", p.display()));
                };
                let published = m.get("published").cloned().unwrap_or(Value::Null);
                let host = m.get("host_ip").cloned().unwrap_or(Value::str("0.0.0.0"));
                let proto = m.get("protocol").cloned().unwrap_or(Value::str("tcp"));
                Ok(format!(
                    "{}:{}:{}/{}",
                    fmt_verb(&host, 's'),
                    fmt_verb(&published, 's'),
                    fmt_verb(target, 'd'),
                    fmt_verb(&proto, 's')
                ))
            }
            Value::Str(s) => Ok(s.clone()),
            _ => Ok(String::new()),
        },
        Indexer::EnvFile => match v {
            Value::Str(s) => Ok(s.clone()),
            Value::Map(m) => match m.get("path") {
                Some(Value::Str(s)) => Ok(s.clone()),
                Some(o) => Err(format!("{}: unexpected type {} for path", p.display(), o.go_type())),
                None => Err(format!("environment path attribute {} is missing", p.display())),
            },
            _ => Ok(String::new()),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn y(s: &str) -> Value {
        let docs = crate::goyaml::load_documents(s).unwrap();
        crate::goyaml::decode(&docs[0]).unwrap()
    }

    #[test]
    fn merges() {
        let a = y("services:\n  web:\n    environment: {A: 1, B: x}\n    ports: ['80:80']\n    command: a b\n");
        let b = y("services:\n  web:\n    environment: [B=y, C]\n    ports: ['80:80', '81:81']\n    command: [c]\n");
        let (Value::Map(a), Value::Map(b)) = (a, b) else { panic!() };
        let m = enforce_unicity(merge(a, b).unwrap()).unwrap();
        let web = &m["services"].as_map().unwrap()["web"];
        let env = web.as_map().unwrap()["environment"].as_seq().unwrap();
        assert_eq!(env, &alloc::vec![Value::str("A=1"), Value::str("B=y"), Value::str("C")]);
        assert_eq!(web.as_map().unwrap()["ports"].as_seq().unwrap().len(), 2);
        assert_eq!(web.as_map().unwrap()["command"], Value::Seq(alloc::vec![Value::str("c")]));
    }
}
