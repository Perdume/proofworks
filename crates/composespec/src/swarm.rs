//! docker compose's Swarm-only attribute warnings (`internal/projectloader/
//! unsupported_attributes.go` over compose-go's `detectUnsupportedAttributes`).
//!
//! The scan runs once on the fully merged, canonical model, before normalization. An
//! attribute is reported when a value-conditional pattern flags it (`ports[].mode: host`,
//! `volumes[].type: cluster`) or when it is neither declared by the compose-spec schema
//! minus the Swarm-only paths nor an ancestor of a declared path. `x-` keys are never
//! screened by the allowlist.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gostd::fmt_verb;
use crate::value::{Map, Value};

const GENERIC: &str = "not honored by this runtime outside Swarm mode";

/// `presenceUnsupportedAttributes`.
const PRESENCE: &[(&[&str], &str)] = &[
    (&["services", "*", "deploy", "mode"], "deploy.mode is only honored in Swarm mode"),
    (&["services", "*", "deploy", "labels"], "deploy.labels are only applied to Swarm services"),
    (&["services", "*", "deploy", "update_config"], "deploy.update_config only applies to rolling updates in Swarm mode"),
    (&["services", "*", "deploy", "rollback_config"], "deploy.rollback_config only applies to rolling updates in Swarm mode"),
    (&["services", "*", "deploy", "endpoint_mode"], "deploy.endpoint_mode only applies to Swarm's routing mesh"),
    (&["services", "*", "deploy", "placement"], "deploy.placement is only honored by the Swarm scheduler"),
    (&["services", "*", "credential_spec"], "credential_spec is only supported when running Windows containers under Swarm"),
    (&["configs", "*", "labels"], "configs[].labels are only applied to Swarm config objects"),
    (&["secrets", "*", "driver_opts"], "secrets[].driver_opts is only honored by Swarm secret drivers"),
    (&["secrets", "*", "labels"], "secrets[].labels are only applied to Swarm secret objects"),
];

const PORTS_REASON: &str = "ports[].mode: host is only honored by the Swarm routing mesh";
const VOLUMES_REASON: &str = "volumes[].type: cluster (CSI) volumes are only supported in Swarm mode";

/// Whether `message` is one of the warnings [`warnings`] produces.
pub fn is_swarm_warning(message: &str) -> bool {
    let reasons = PRESENCE.iter().map(|(_, r)| *r).chain([GENERIC, PORTS_REASON, VOLUMES_REASON]);
    reasons.into_iter().any(|r| message.ends_with(&format!(": {r}")))
}

const PORTS: &[&str] = &["services", "*", "ports", "[]"];
const VOLUMES: &[&str] = &["services", "*", "volumes", "[]"];

fn match_parts<P: AsRef<str>>(pattern: &[P], parts: &[String]) -> bool {
    parts.iter().zip(pattern).all(|(part, pat)| {
        let pat = pat.as_ref();
        pat == "*" || pat == part
    })
}

/// `tree.Path.Matches`.
fn matches<P: AsRef<str>>(parts: &[String], pattern: &[P]) -> bool {
    parts.len() == pattern.len() && match_parts(pattern, parts)
}

struct Allow<'a> {
    patterns: Vec<&'a [String]>,
}

impl Allow<'_> {
    fn matches(&self, parts: &[String]) -> bool {
        self.patterns.iter().any(|p| matches(parts, p))
    }
    fn may_contain(&self, parts: &[String]) -> bool {
        self.patterns.iter().any(|p| p.len() > parts.len() && match_parts(&p[..parts.len()], parts))
    }
}

/// Allowlist screening: neither declared nor holding declared attributes deeper.
fn screened_out(allow: Option<&Allow<'_>>, parts: &[String]) -> bool {
    allow.is_some_and(|a| !a.matches(parts) && !a.may_contain(parts))
}

struct Finding<'v> {
    parts: Vec<String>,
    value: &'v Value,
}

fn walk<'v>(value: &'v Value, parts: &mut Vec<String>, allow: Option<&Allow<'_>>, out: &mut Vec<Finding<'v>>) {
    // value-conditional patterns: a matched node is never descended
    if matches(parts, PORTS) || matches(parts, VOLUMES) {
        let (key, want) = if parts[2] == "ports" { ("mode", "host") } else { ("type", "cluster") };
        if let Value::Map(m) = value {
            if matches!(m.get(key), Some(Value::Str(s)) if s == want) {
                out.push(Finding { parts: parts.clone(), value });
            }
        }
        return;
    }
    match value {
        Value::Map(m) => {
            for (k, e) in m {
                parts.push(k.clone());
                if k.starts_with("x-") {
                    walk(e, parts, None, out);
                } else if screened_out(allow, parts) {
                    out.push(Finding { parts: parts.clone(), value: e });
                } else {
                    walk(e, parts, allow, out);
                }
                parts.pop();
            }
        }
        Value::Seq(items) => {
            for e in items {
                parts.push(String::from("[]"));
                walk(e, parts, allow, out);
                parts.pop();
            }
        }
        _ => {}
    }
}

/// The warnings docker compose logs for `dict` (already in final order).
pub fn warnings(dict: &Map, attribute_paths: &[Vec<String>]) -> Vec<String> {
    // supportedAttributePaths: the schema inventory minus the Swarm-only paths and their
    // descendants
    let patterns: Vec<&[String]> = attribute_paths
        .iter()
        .filter(|p| !PRESENCE.iter().any(|(pre, _)| p.len() >= pre.len() && matches(&p[..pre.len()], pre)))
        .map(|p| p.as_slice())
        .collect();
    let allow = Allow { patterns };
    let allow = if allow.patterns.is_empty() { None } else { Some(&allow) };
    let mut findings = Vec::new();
    let mut parts = Vec::new();
    for (k, e) in dict {
        parts.push(k.clone());
        if k.starts_with("x-") {
            walk(e, &mut parts, None, &mut findings);
        } else if screened_out(allow, &parts) {
            findings.push(Finding { parts: parts.clone(), value: e });
        } else {
            walk(e, &mut parts, allow, &mut findings);
        }
        parts.pop();
    }
    let mut reported: Vec<(String, String, &str)> = findings
        .iter()
        .map(|f| {
            let (service, path) = if f.parts.len() >= 2 && f.parts[0] == "services" {
                (f.parts[1].clone(), f.parts[2..].join("."))
            } else {
                (String::new(), f.parts.join("."))
            };
            if matches(&f.parts, PORTS) {
                let (target, protocol) = match f.value {
                    Value::Map(m) => (field(m, "target"), field(m, "protocol")),
                    _ => (String::from("<nil>"), String::from("<nil>")),
                };
                return (service, format!("ports[{target}/{protocol}].mode"), PORTS_REASON);
            }
            if matches(&f.parts, VOLUMES) {
                let source = match f.value {
                    Value::Map(m) => field(m, "source"),
                    _ => String::from("<nil>"),
                };
                return (service, format!("volumes[{source}].type"), VOLUMES_REASON);
            }
            let reason = PRESENCE.iter().find(|(p, _)| matches(&f.parts, p)).map_or(GENERIC, |(_, r)| *r);
            (service, path, reason)
        })
        .collect();
    reported.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    reported
        .into_iter()
        .map(|(service, path, reason)| {
            if service.is_empty() {
                format!("{path}: {reason}")
            } else {
                format!("service {}: {path}: {reason}", crate::goyaml::go_quote(&service))
            }
        })
        .collect()
}

/// `fmt.Sprintf("%v", m[key])`: a missing key is a nil interface.
fn field(m: &Map, key: &str) -> String {
    match m.get(key) {
        Some(v) => fmt_verb(v, 'v'),
        None => String::from("<nil>"),
    }
}
