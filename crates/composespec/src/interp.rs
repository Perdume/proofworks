//! compose-go `interpolation.Interpolate` with the loader's type casts
//! (`loader/interpolate.go`): every string of the model goes through
//! `template.Substitute`, then through the cast registered for its path, if any.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;

use dotenv_canon::interpolation::{Detail, Interpolator};

use crate::gostd;
use crate::path::Path;
use crate::value::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cast {
    Bool,
    Int,
    Int64,
    Float,
    Float32,
    Umask,
}

/// `buildInterpolateTypeCastMapping`.
pub fn casts() -> Vec<(Path, Cast)> {
    let mut v: Vec<(Path, Cast)> = Vec::new();
    for k in ["networks", "volumes", "secrets", "configs"] {
        v.push((Path::new(&[k, "*", "external"]), Cast::Bool));
    }
    for k in ["internal", "attachable", "enable_ipv4", "enable_ipv6"] {
        v.push((Path::new(&["networks", "*", k]), Cast::Bool));
    }
    let container: [&[&str]; 3] = [&["services", "*"], &["jobs", "*"], &["services", "*", "pre_start", "*"]];
    let workload: [&[&str]; 2] = [&["services", "*"], &["jobs", "*"]];
    let service: [&[&str]; 1] = [&["services", "*"]];
    let mut add = |prefixes: &[&[&str]], cast: Cast, parts: &[&str]| {
        for p in prefixes {
            let mut path = Path::new(p);
            for part in parts {
                path = path.next(part);
            }
            v.push((path, cast));
        }
    };
    use Cast::*;
    add(&container, Int64, &["cpu_count"]);
    add(&container, Float, &["cpu_percent"]);
    add(&container, Int64, &["cpu_period"]);
    add(&container, Int64, &["cpu_quota"]);
    add(&container, Int64, &["cpu_rt_period"]);
    add(&container, Int64, &["cpu_rt_runtime"]);
    add(&container, Float32, &["cpus"]);
    add(&container, Int64, &["cpu_shares"]);
    add(&container, Bool, &["init"]);
    add(&container, Bool, &["networks", "*", "use_service_name_alias"]);
    add(&container, Bool, &["oom_kill_disable"]);
    add(&container, Int64, &["oom_score_adj"]);
    add(&container, Int64, &["pids_limit"]);
    add(&container, Bool, &["privileged"]);
    add(&container, Bool, &["read_only"]);
    add(&container, Umask, &["umask"]);
    add(&container, Int, &["ulimits", "*"]);
    add(&container, Int, &["ulimits", "*", "hard"]);
    add(&container, Int, &["ulimits", "*", "soft"]);
    add(&container, Bool, &["volumes", "[]", "read_only"]);
    add(&container, Bool, &["volumes", "[]", "volume", "nocopy"]);
    add(&workload, Bool, &["depends_on", "*", "required"]);
    add(&workload, Bool, &["depends_on", "*", "restart"]);
    add(&workload, Int, &["healthcheck", "retries"]);
    add(&workload, Bool, &["healthcheck", "disable"]);
    add(&workload, Int, &["ports", "[]", "target"]);
    add(&workload, Bool, &["stdin_open"]);
    add(&workload, Bool, &["tty"]);
    add(&service, Int, &["deploy", "replicas"]);
    add(&service, Int, &["deploy", "update_config", "parallelism"]);
    add(&service, Float, &["deploy", "update_config", "max_failure_ratio"]);
    add(&service, Int, &["deploy", "rollback_config", "parallelism"]);
    add(&service, Float, &["deploy", "rollback_config", "max_failure_ratio"]);
    add(&service, Int, &["deploy", "restart_policy", "max_attempts"]);
    add(&service, Int, &["deploy", "placement", "max_replicas_per_node"]);
    add(&service, Int, &["scale"]);
    v
}

/// A variable the model referenced, and what interpolation found for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lookup {
    pub name: String,
    pub value: Option<String>,
    /// Where in the model (`services.web.image`).
    pub path: String,
}

/// Interpolation context: the variables, the casts, and what was seen on the way.
pub struct Interp<'a> {
    pub it: &'a mut Interpolator,
    pub env: &'a dyn Fn(&str) -> Option<String>,
    pub casts: &'a [(Path, Cast)],
    /// Warnings, in the order compose-go would log them for a sorted walk.
    pub warnings: &'a mut Vec<String>,
    /// Every variable lookup.
    pub lookups: &'a mut Vec<Lookup>,
}

struct PathError {
    parts: Vec<String>,
    msg: String,
}

impl Interp<'_> {
    /// `template.Substitute` on one string, recording lookups and unset warnings.
    pub fn substitute(&mut self, s: &str, path: &Path) -> Result<String, Detail> {
        if !s.contains('$') {
            return Ok(String::from(s));
        }
        let seen: RefCell<Vec<(String, Option<String>)>> = RefCell::new(Vec::new());
        let env = self.env;
        let lookup = |k: &str| {
            let v = env(k);
            seen.borrow_mut().push((String::from(k), v.clone()));
            v
        };
        let (r, unset) = self.it.substitute(s, &lookup);
        for (name, value) in seen.into_inner() {
            self.lookups.push(Lookup { name, value, path: path.display() });
        }
        for u in unset {
            self.warnings.push(format!("The {} variable is not set. Defaulting to a blank string.", gostd::go_quote(&u)));
        }
        r
    }

    /// `interpolation.Interpolate(config, opts)`.
    pub fn interpolate(&mut self, config: Map) -> Result<Map, String> {
        let mut errs: Vec<PathError> = Vec::new();
        let mut out = Map::new();
        for (k, v) in config {
            let p = Path::new(&[&k]);
            match self.rec(v, &p, &mut errs) {
                Some(v) => {
                    out.insert(k, v);
                }
                None => {}
            }
        }
        if errs.is_empty() {
            return Ok(out);
        }
        // joinErrors: stable sort by path parts (map order is Go's random order; ours is
        // sorted, so equal paths only come from one list, in item order)
        errs.sort_by(|a, b| a.parts.cmp(&b.parts));
        Err(errs.into_iter().map(|e| e.msg).collect::<Vec<_>>().join("\n"))
    }

    fn rec(&mut self, v: Value, p: &Path, errs: &mut Vec<PathError>) -> Option<Value> {
        match v {
            // past a limit of the model the walk has nothing to add: the load is reported
            // as unsupported, and a failure for every later string would only be more text
            Value::Str(_) if self.it.beyond_model().is_some() => None,
            Value::Str(s) => match self.substitute(&s, p) {
                Err(d) => {
                    errs.push(PathError { parts: parts(p), msg: detail_message(&d, p) });
                    None
                }
                Ok(new) => {
                    let Some(cast) = self.cast_for(p) else { return Some(Value::Str(new)) };
                    match self.cast(cast, &new) {
                        Ok(v) => Some(v),
                        Err(e) => {
                            errs.push(PathError {
                                parts: parts(p),
                                msg: format!("error while interpolating {}: failed to cast to expected type: {e}", p.display()),
                            });
                            None
                        }
                    }
                }
            },
            Value::Map(m) => {
                let mut out = Map::new();
                let before = errs.len();
                for (k, e) in m {
                    let np = p.next(&k);
                    if let Some(v) = self.rec(e, &np, errs) {
                        out.insert(k, v);
                    }
                }
                if errs.len() > before { None } else { Some(Value::Map(out)) }
            }
            Value::Seq(items) => {
                let np = p.next("[]");
                let before = errs.len();
                let mut out = Vec::with_capacity(items.len());
                for e in items {
                    match self.rec(e, &np, errs) {
                        Some(v) => out.push(v),
                        None => out.push(Value::Null),
                    }
                }
                if errs.len() > before { None } else { Some(Value::Seq(out)) }
            }
            other => Some(other),
        }
    }

    fn cast_for(&self, p: &Path) -> Option<Cast> {
        self.casts.iter().find(|(pat, _)| p.matches(pat.as_str())).map(|(_, c)| *c)
    }

    fn cast(&mut self, c: Cast, s: &str) -> Result<Value, String> {
        match c {
            Cast::Int => gostd::atoi(s).map(Value::Int).map_err(|e| e.to_string()),
            Cast::Int64 => gostd::parse_int(s, 10, 64).map(Value::Int64).map_err(|e| e.to_string()),
            Cast::Umask => gostd::parse_uint(s, 0, 32).map(Value::Uint).map_err(|e| e.to_string()),
            Cast::Float => gostd::parse_float(s, 64).map(Value::Float).map_err(|e| e.to_string()),
            Cast::Float32 => gostd::parse_float(s, 32).map(|f| Value::Float32(f as f32)).map_err(|e| e.to_string()),
            Cast::Bool => to_boolean(s, self.warnings).map(Value::Bool),
        }
    }
}

fn parts(p: &Path) -> Vec<String> {
    p.parts().into_iter().map(String::from).collect()
}

/// `toBoolean`: YAML 1.1 spellings are accepted with a warning.
pub fn to_boolean(s: &str, warnings: &mut Vec<String>) -> Result<bool, String> {
    match s.to_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        "y" | "yes" | "on" => {
            warnings.push(format!("{} for boolean is not supported by YAML 1.2, please use `true`", gostd::go_quote(s)));
            Ok(true)
        }
        "n" | "no" | "off" => {
            warnings.push(format!("{} for boolean is not supported by YAML 1.2, please use `false`", gostd::go_quote(s)));
            Ok(false)
        }
        _ => Err(format!("invalid boolean: {s}")),
    }
}

/// The message of a `pathError` for a template failure.
pub fn detail_message(d: &Detail, p: &Path) -> String {
    match d {
        Detail::Invalid { template } => format!(
            "invalid interpolation format for {}.\nYou may need to escape any $ with another $.\n{}",
            p.display(),
            template
        ),
        other => format!("error while interpolating {}: {}", p.display(), detail_text(other)),
    }
}

/// `err.Error()` of a template error.
pub fn detail_text(d: &Detail) -> String {
    match d {
        Detail::Invalid { template } => format!("Invalid template: {}", gostd::go_quote(template)),
        Detail::MissingRequired { variable, reason } => {
            if reason.is_empty() {
                format!("required variable {variable} is missing a value")
            } else {
                format!("required variable {variable} is missing a value: {reason}")
            }
        }
        Detail::TooDeep | Detail::TooLarge => format!("unsupported: {}", limit_text(d)),
    }
}

/// What the interpolation model did not follow, for a limit of the model
/// ([`Detail::TooDeep`], [`Detail::TooLarge`]). docker compose has neither limit.
pub fn limit_text(d: &Detail) -> &'static str {
    match d {
        Detail::TooDeep => {
            "${NAME:-...}-style references nested or chained beyond what is followed: 256 in one value, \
             or more text inside them than the project's 16 MiB (docker compose has no such limit)"
        }
        _ => "variable references that fetch more than 16 MiB of values in all (docker compose has no such limit)",
    }
}
