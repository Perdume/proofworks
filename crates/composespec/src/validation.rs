//! compose-go `validation.Validate`: the checks the JSON schema cannot express.

use alloc::format;
use alloc::string::String;

use crate::gostd;
use crate::path::Path;
use crate::value::{Map, Value};

#[derive(Clone, Copy)]
enum Check {
    Volume,
    FileObject(&'static [&'static str]),
    IpAddress,
    MemSwappiness,
    NotNegative,
    Path,
    DeviceRequest,
}

fn check_for(p: &Path) -> Option<Check> {
    use Check::*;
    let m = |pat: &str| p.matches(pat);
    if m("volumes.*") {
        return Some(Volume);
    }
    if m("configs.*") {
        return Some(FileObject(&["file", "environment", "content"]));
    }
    if m("secrets.*") {
        return Some(FileObject(&["file", "environment"]));
    }
    if m("services.*.ports.*") {
        return Some(IpAddress);
    }
    if m("services.*.mem_swappiness") || m("services.*.pre_start.*.mem_swappiness") || m("jobs.*.mem_swappiness") {
        return Some(MemSwappiness);
    }
    for pat in [
        "services.*.mem_limit",
        "jobs.*.mem_limit",
        "services.*.mem_reservation",
        "jobs.*.mem_reservation",
        "services.*.shm_size",
        "jobs.*.shm_size",
        "services.*.build.shm_size",
        "jobs.*.build.shm_size",
        "services.*.pre_start.*.mem_limit",
        "services.*.pre_start.*.mem_reservation",
        "services.*.pre_start.*.shm_size",
        "services.*.deploy.resources.limits.memory",
        "services.*.deploy.resources.reservations.memory",
    ] {
        if m(pat) {
            return Some(NotNegative);
        }
    }
    if m("services.*.develop.watch.*.path") {
        return Some(Path);
    }
    if m("services.*.deploy.resources.reservations.devices.*") || m("services.*.gpus.*") {
        return Some(DeviceRequest);
    }
    None
}

/// `validation.Validate(dict)`. Go walks maps in random order and stops at the first
/// failure; this walks in key order.
pub fn validate(dict: &Map) -> Result<(), String> {
    for (k, v) in dict {
        check(v, &Path::new(&[k]))?;
    }
    Ok(())
}

fn check(v: &Value, p: &Path) -> Result<(), String> {
    if let Some(c) = check_for(p) {
        return run(c, v, p);
    }
    match v {
        Value::Map(m) => {
            for (k, e) in m {
                check(e, &p.next(k))?;
            }
        }
        Value::Seq(s) => {
            let np = p.next("[]");
            for e in s {
                check(e, &np)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn run(c: Check, v: &Value, p: &Path) -> Result<(), String> {
    let pd = p.display();
    match c {
        Check::Volume => match v {
            Value::Null => Ok(()),
            Value::Map(m) => check_external(m, p),
            other => Err(format!("expected volume, got {}", gostd::fmt_verb(other, 's'))),
        },
        Check::FileObject(keys) => {
            // a non-mapping makes Go panic on its type assertion
            let Value::Map(m) = v else {
                return Err(format!("panic: interface conversion: interface {{}} is {}, not map[string]interface {{}}", v.go_type()));
            };
            let count = keys.iter().filter(|k| m.contains_key(**k)).count();
            if count > 1 {
                return Err(format!("{pd}: {} attributes are mutually exclusive", keys.join("|")));
            }
            if count == 0 && !m.contains_key("driver") && !m.contains_key("external") {
                return Err(format!("{pd}: one of {} must be set", keys.join("|")));
            }
            Ok(())
        }
        Check::IpAddress => {
            if let Value::Map(m) = v {
                if let Some(ip) = m.get("host_ip") {
                    let Value::Str(s) = ip else {
                        return Err(format!("panic: interface conversion: interface {{}} is {}, not string", ip.go_type()));
                    };
                    if !gostd::is_ip(s) {
                        return Err(format!("{pd}: invalid ip address: {s}"));
                    }
                }
            }
            Ok(())
        }
        Check::MemSwappiness => {
            let bad = || Err(format!("{pd}: invalid value {}: mem_swappiness must be a percentage, an integer between 0 and 100", v.go_sprint()));
            let n: i64 = match v {
                Value::Null => return Ok(()),
                Value::Int(i) | Value::Int64(i) => *i,
                Value::Uint(u) => {
                    if *u > i64::MAX as u64 {
                        return bad();
                    }
                    *u as i64
                }
                Value::U32(u) => *u as i64,
                Value::Float(_) | Value::Float32(_) => {
                    let f = match v {
                        Value::Float(f) => *f,
                        Value::Float32(f) => *f as f64,
                        _ => 0.0,
                    };
                    if f != trunc(f) || f < -1.0 || f > 100.0 {
                        return bad();
                    }
                    f as i64
                }
                Value::Str(s) => match gostd::parse_int(s, 10, 64) {
                    Ok(n) => n,
                    Err(_) => return bad(),
                },
                _ => return bad(),
            };
            if !(-1..=100).contains(&n) {
                return bad();
            }
            Ok(())
        }
        Check::NotNegative => {
            let negative = match v {
                Value::Int(i) | Value::Int64(i) => *i < 0,
                Value::Float(f) => *f < 0.0,
                Value::Float32(f) => *f < 0.0,
                Value::Str(s) => gostd::parse_int(s, 10, 64).is_ok_and(|n| n < 0),
                _ => false,
            };
            if negative {
                return Err(format!("{pd}: invalid value {}: must not be negative", v.go_sprint()));
            }
            Ok(())
        }
        Check::Path => {
            let Value::Str(s) = v else {
                return Err(format!("panic: interface conversion: interface {{}} is {}, not string", v.go_type()));
            };
            if s.is_empty() {
                return Err(format!("{pd}: value can't be blank"));
            }
            Ok(())
        }
        Check::DeviceRequest => {
            let Value::Map(m) = v else {
                return Err(format!("panic: interface conversion: interface {{}} is {}, not map[string]interface {{}}", v.go_type()));
            };
            if m.contains_key("count") && m.contains_key("device_ids") {
                return Err(format!("{pd}: \"count\" and \"device_ids\" attributes are exclusive"));
            }
            Ok(())
        }
    }
}

fn trunc(f: f64) -> f64 {
    if f.is_nan() || f.is_infinite() || f.abs() >= 4503599627370496.0 {
        return f;
    }
    (f as i64) as f64
}

fn check_external(v: &Map, p: &Path) -> Result<(), String> {
    let Some(b) = v.get("external") else { return Ok(()) };
    let t = match b {
        Value::Bool(b) => *b,
        Value::Str(s) => matches!(s.to_lowercase().as_str(), "true" | "y" | "yes" | "on"),
        _ => false,
    };
    if !t {
        return Ok(());
    }
    for k in v.keys() {
        if k == "name" || k == "external" || k == "#extensions" || k.starts_with("x-") {
            continue;
        }
        return Err(format!("{}: conflicting parameters \"external\" and {} specified", p.display(), gostd::go_quote(k)));
    }
    Ok(())
}

#[allow(dead_code)]
fn unused(_: String) {}
