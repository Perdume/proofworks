//! compose-go `paths.ResolveRelativePaths`: relative paths of the model made absolute
//! against the project (or extended file's) directory.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::gostd;
use crate::path::Path;
use crate::value::{Map, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum R {
    Context,
    AdditionalContext,
    Ssh,
    Abs,
    Extends,
    SymbolicLink,
    VolumeMount,
    MaybeUnix,
    VolumeDriverOpts,
}

fn resolver(p: &Path) -> Option<R> {
    let parts = p.parts();
    let n = parts.len();
    if n >= 3 && (parts[0] == "services" || parts[0] == "jobs") {
        let svc = parts[0] == "services";
        let r = match &parts[2..] {
            ["build", "context"] => Some(R::Context),
            ["build", "additional_contexts", _] => Some(R::AdditionalContext),
            ["build", "ssh", _] => Some(R::Ssh),
            ["env_file", _, "path"] => Some(R::Abs),
            ["label_file", _] => Some(R::Abs),
            ["extends", "file"] => Some(R::Extends),
            ["develop", "watch", _, "path"] if svc => Some(R::SymbolicLink),
            ["volumes", _] => Some(R::VolumeMount),
            ["pre_start", _, "env_file", _, "path"] if svc => Some(R::Abs),
            ["pre_start", _, "label_file", _] if svc => Some(R::Abs),
            ["pre_start", _, "volumes", _] if svc => Some(R::VolumeMount),
            _ => None,
        };
        if r.is_some() {
            return r;
        }
    }
    if p.matches("configs.*.file") || p.matches("secrets.*.file") {
        return Some(R::MaybeUnix);
    }
    if p.matches("include.path") || p.matches("include.project_directory") || p.matches("include.env_file") {
        return Some(R::Abs);
    }
    if p.matches("volumes.*") {
        return Some(R::VolumeDriverOpts);
    }
    None
}

/// The resolver's environment: the working directory, and `HOME` for `~`.
pub struct Resolver<'a> {
    pub working_dir: &'a str,
    pub home: Option<&'a str>,
    pub warnings: &'a mut Vec<String>,
}

impl Resolver<'_> {
    /// `paths.ResolveRelativePaths(project, base, remotes)` (no remote loaders).
    pub fn resolve(&mut self, m: &mut Map) -> Result<(), String> {
        let keys: Vec<String> = m.keys().cloned().collect();
        for k in keys {
            let p = Path::new(&[&k]);
            let v = m.remove(&k).unwrap_or(Value::Null);
            let r = self.walk(v, &p)?;
            m.insert(k, r);
        }
        Ok(())
    }

    fn walk(&mut self, v: Value, p: &Path) -> Result<Value, String> {
        if let Some(r) = resolver(p) {
            return self.apply(r, v).map_err(|e| format!("{}: {e}", p.display()));
        }
        match v {
            Value::Map(m) => {
                let mut out = Map::new();
                for (k, e) in m {
                    let np = p.next(&k);
                    out.insert(k, self.walk(e, &np)?);
                }
                Ok(Value::Map(out))
            }
            Value::Seq(s) => {
                let np = p.next("[]");
                Ok(Value::Seq(s.into_iter().map(|e| self.walk(e, &np)).collect::<Result<_, _>>()?))
            }
            o => Ok(o),
        }
    }

    /// `paths.ExpandUser`.
    pub fn expand_user(&mut self, p: &str) -> String {
        let home_path = p.starts_with('~') && (p.len() == 1 || p.as_bytes()[1] == b'/');
        if !home_path {
            return String::from(p);
        }
        match self.home {
            Some(h) if !h.is_empty() => gostd::join(&[h, &p[1..]]),
            _ => {
                self.warnings.push(String::from("cannot expand '~', because the environment lacks HOME"));
                String::from(p)
            }
        }
    }

    fn abs_path(&mut self, v: Value) -> Result<Value, String> {
        match v {
            Value::Seq(items) => Ok(Value::Seq(items.into_iter().map(|e| self.abs_path(e)).collect::<Result<_, _>>()?)),
            Value::Str(s) => {
                let s = self.expand_user(&s);
                if gostd::is_abs(&s) || s.is_empty() {
                    return Ok(Value::Str(s));
                }
                Ok(Value::Str(gostd::join(&[self.working_dir, &s])))
            }
            o => Err(format!("unexpected type {}", o.go_type())),
        }
    }

    fn maybe_unix_path(&mut self, v: Value) -> Value {
        let Value::Str(p) = v else { return v };
        if p.is_empty() {
            return Value::Str(p);
        }
        let p = self.expand_user(&p);
        if !p.starts_with('/') && !gostd::is_windows_abs(&p) {
            return Value::Str(gostd::join(&[self.working_dir, &p]));
        }
        Value::Str(p)
    }

    fn context_path(&mut self, v: Value) -> Result<Value, String> {
        let Value::Str(s) = v else { return Err(format!("unexpected type {}", v.go_type())) };
        if s.contains("://") || s.starts_with("service:") {
            return Ok(Value::Str(s));
        }
        if ["https://", "http://", "git://", "ssh://", "github.com/", "git@"].iter().any(|pre| s.starts_with(pre)) {
            return Ok(Value::Str(s));
        }
        self.abs_path(Value::Str(s))
    }

    fn apply(&mut self, r: R, v: Value) -> Result<Value, String> {
        match r {
            R::Context => self.context_path(v),
            R::AdditionalContext => match v {
                Value::Null => Ok(Value::Null),
                v @ (Value::Int(_) | Value::Int64(_) | Value::Uint(_) | Value::Float(_) | Value::Bool(_)) => {
                    self.context_path(Value::Str(v.go_sprint()))
                }
                v => self.context_path(v),
            },
            R::Ssh => {
                let v = match v {
                    Value::Null | Value::Str(_) => v,
                    o => Value::Str(o.go_sprint()),
                };
                Ok(self.maybe_unix_path(v))
            }
            R::Abs => self.abs_path(v),
            R::Extends => self.abs_extends(v),
            R::SymbolicLink => {
                // symbolic links are not followed: the file system seen here has none
                self.abs_path(v)
            }
            R::VolumeMount => match v {
                Value::Map(mut vol) => {
                    if vol.get("type") != Some(&Value::str("bind")) {
                        return Ok(Value::Map(vol));
                    }
                    let src = vol.get("source").cloned();
                    match src {
                        None => Err(String::from("invalid mount config for type \"bind\": field Source must not be empty")),
                        Some(Value::Str(s)) if s.is_empty() => {
                            Err(String::from("invalid mount config for type \"bind\": field Source must not be empty"))
                        }
                        Some(s) => {
                            let a = self.maybe_unix_path(s);
                            vol.insert(String::from("source"), a);
                            Ok(Value::Map(vol))
                        }
                    }
                }
                o => Ok(o),
            },
            R::MaybeUnix => Ok(self.maybe_unix_path(v)),
            R::VolumeDriverOpts => match v {
                Value::Null => Ok(Value::Null),
                Value::Map(mut vol) => {
                    if vol.get("driver") != Some(&Value::str("local")) {
                        return Ok(Value::Map(vol));
                    }
                    if let Some(Value::Map(opts)) = vol.get_mut("driver_opts") {
                        if opts.get("o") == Some(&Value::str("bind")) {
                            if let Some(dev) = opts.get("device").cloned() {
                                let a = self.maybe_unix_path(dev);
                                opts.insert(String::from("device"), a);
                            }
                        }
                    }
                    Ok(Value::Map(vol))
                }
                o => Ok(o),
            },
        }
    }

    fn abs_extends(&mut self, v: Value) -> Result<Value, String> {
        match v {
            Value::Str(_) => self.abs_path(v),
            o => Err(format!("unexpected type {}", o.go_type())),
        }
    }
}
