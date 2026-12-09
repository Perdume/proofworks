//! Test-only validator for the official MCP `schema.json` files
//! (tests/spec/schema-<rev>.json, written by research/mcpserve/fetch_spec.py).
//!
//! It understands every keyword those files use ($ref, type, properties,
//! required, additionalProperties, items, enum, const, anyOf, allOf, minimum,
//! maximum, maxItems; format and $schema are ignored) and panics on any other,
//! so a schema change can never make it pass by accident.
//!
//! **Strict mode** additionally rejects object members a definition does not
//! declare when the definition is silent about `additionalProperties`. The
//! official schemas leave most objects open, so plain validation alone would
//! not notice a server sending, say, `structuredContent` to a 2025-03-26 client
//! (the field did not exist yet). Strict mode is off below members whose
//! content is free-form by design (`_meta`, `inputSchema`, `outputSchema`,
//! `structuredContent`, `data`, `experimental`).

use mcpserve::json::{self, Json};

const OPEN_MEMBERS: &[&str] = &["_meta", "inputSchema", "outputSchema", "structuredContent", "data", "experimental"];

pub struct Spec {
    pub rev: String,
    root: Json,
    defs_key: &'static str,
}

impl Spec {
    pub fn load(rev: &str) -> Spec {
        let path = format!("{}/tests/spec/schema-{rev}.json", env!("CARGO_MANIFEST_DIR"));
        let text = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
        let root = json::parse(&text).unwrap_or_else(|e| panic!("{path}: {e}"));
        let defs_key = if json::get(&root, "$defs").is_some() { "$defs" } else { "definitions" };
        Spec { rev: rev.to_string(), root, defs_key }
    }

    pub fn has(&self, def: &str) -> bool {
        self.def(def).is_some()
    }

    fn def(&self, name: &str) -> Option<&Json> {
        json::get(json::get(&self.root, self.defs_key)?, name)
    }

    /// Validate `value` against definition `def`.
    pub fn check(&self, def: &str, value: &Json, strict: bool) -> Result<(), Vec<String>> {
        let schema = self.def(def).unwrap_or_else(|| panic!("{}: no definition {def}", self.rev));
        let mut errors = Vec::new();
        self.walk(schema, value, &format!("{def}:$"), strict, &[], &mut errors);
        if errors.is_empty() { Ok(()) } else { Err(errors) }
    }

    /// Like [`Spec::check`] but panics with the value and every error.
    pub fn assert(&self, def: &str, value: &Json, strict: bool) {
        if let Err(errors) = self.check(def, value, strict) {
            panic!(
                "{} {def}{}: {}\nvalue: {}",
                self.rev,
                if strict { " (strict)" } else { "" },
                errors.join("\n  "),
                json::to_string(value)
            );
        }
    }

    fn resolve(&self, reference: &str) -> &Json {
        let name = reference
            .strip_prefix(&format!("#/{}/", self.defs_key))
            .unwrap_or_else(|| panic!("{}: unsupported $ref {reference}", self.rev));
        self.def(name).unwrap_or_else(|| panic!("{}: dangling $ref {reference}", self.rev))
    }

    /// Property names a schema declares, following $ref and allOf.
    fn declared(&self, schema: &Json, out: &mut Vec<String>) {
        if let Some(r) = json::get(schema, "$ref").and_then(json::as_str) {
            self.declared(self.resolve(r), out);
        }
        if let Some(props) = json::get(schema, "properties").and_then(json::as_object) {
            out.extend(props.iter().map(|(k, _)| k.clone()));
        }
        for branch in json::get(schema, "allOf").and_then(json::as_array).unwrap_or(&[]) {
            self.declared(branch, out);
        }
    }

    fn walk(&self, schema: &Json, value: &Json, at: &str, strict: bool, also_allowed: &[String], errors: &mut Vec<String>) {
        let Some(members) = json::as_object(schema) else {
            match schema {
                Json::Bool(true) => return,
                Json::Bool(false) => {
                    errors.push(format!("{at}: not allowed"));
                    return;
                }
                _ => panic!("{}: schema is not an object at {at}", self.rev),
            }
        };
        for (key, _) in members {
            assert!(
                matches!(
                    key.as_str(),
                    "$ref" | "type" | "properties" | "required" | "additionalProperties" | "items" | "enum" | "const"
                        | "anyOf" | "allOf" | "minimum" | "maximum" | "maxItems" | "format" | "$schema"
                ),
                "{}: specschema does not implement keyword {key:?} (at {at})",
                self.rev
            );
        }
        let kw = |k: &str| json::get(schema, k);

        if let Some(r) = kw("$ref").and_then(json::as_str) {
            self.walk(self.resolve(r), value, at, strict, also_allowed, errors);
        }
        if let Some(t) = kw("type") {
            let names: Vec<&str> = match t {
                Json::String(s) => vec![s.as_str()],
                Json::Array(a) => a.iter().filter_map(json::as_str).collect(),
                _ => panic!("bad type"),
            };
            let ok = names.iter().any(|n| match (*n, value) {
                ("integer", Json::Number(x)) => x.fract() == 0.0,
                ("number", Json::Number(_)) => true,
                (other, v) => other == json::type_name(v),
            });
            if !ok {
                errors.push(format!("{at}: expected {}, got {}", names.join("|"), json::type_name(value)));
                return;
            }
        }
        if let Some(allowed) = kw("enum").and_then(json::as_array) {
            if !allowed.iter().any(|a| json::equal(a, value)) {
                errors.push(format!("{at}: {} not in enum", json::to_string(value)));
            }
        }
        if let Some(c) = kw("const") {
            if !json::equal(c, value) {
                errors.push(format!("{at}: {} != const {}", json::to_string(value), json::to_string(c)));
            }
        }
        if let (Some(min), Some(x)) = (kw("minimum").and_then(json::as_f64), json::as_f64(value)) {
            if x < min {
                errors.push(format!("{at}: {x} < minimum {min}"));
            }
        }
        if let (Some(max), Some(x)) = (kw("maximum").and_then(json::as_f64), json::as_f64(value)) {
            if x > max {
                errors.push(format!("{at}: {x} > maximum {max}"));
            }
        }
        if let Json::Array(items) = value {
            if let Some(max) = kw("maxItems").and_then(json::as_u64) {
                if items.len() as u64 > max {
                    errors.push(format!("{at}: more than {max} items"));
                }
            }
            if let Some(item_schema) = kw("items") {
                for (i, item) in items.iter().enumerate() {
                    self.walk(item_schema, item, &format!("{at}[{i}]"), strict, &[], errors);
                }
            }
        }
        if let Json::Object(fields) = value {
            let props = kw("properties").and_then(json::as_object).unwrap_or(&[]);
            for name in kw("required").and_then(json::as_array).unwrap_or(&[]).iter().filter_map(json::as_str) {
                if !fields.iter().any(|(k, _)| k == name) {
                    errors.push(format!("{at}: missing required {name}"));
                }
            }
            let mut allowed_here: Vec<String> = also_allowed.to_vec();
            if kw("allOf").is_some() {
                self.declared(schema, &mut allowed_here);
            }
            for (k, v) in fields {
                let child_strict = strict && !OPEN_MEMBERS.contains(&k.as_str());
                match props.iter().find(|(p, _)| p == k) {
                    Some((_, sub)) => self.walk(sub, v, &format!("{at}.{k}"), child_strict, &[], errors),
                    None => match kw("additionalProperties") {
                        Some(Json::Bool(false)) => errors.push(format!("{at}: additional property {k}")),
                        Some(extra @ Json::Object(_)) => self.walk(extra, v, &format!("{at}.{k}"), child_strict, &[], errors),
                        Some(_) => {}
                        // Only a node that lists `properties` itself judges membership;
                        // $ref/allOf-only nodes delegate to the schemas they name.
                        None => {
                            let declared_somewhere = allowed_here.iter().any(|a| a == k);
                            if strict && kw("properties").is_some() && !declared_somewhere {
                                errors.push(format!("{at}: member {k} is not declared by {} (strict)", self.rev));
                            }
                        }
                    },
                }
            }
        }
        if let Some(branches) = kw("allOf").and_then(json::as_array) {
            let mut union = also_allowed.to_vec();
            self.declared(schema, &mut union);
            for branch in branches {
                self.walk(branch, value, at, strict, &union, errors);
            }
        }
        if let Some(branches) = kw("anyOf").and_then(json::as_array) {
            let mut failures = Vec::new();
            let mut matched = false;
            for (i, branch) in branches.iter().enumerate() {
                let mut errs = Vec::new();
                self.walk(branch, value, at, strict, also_allowed, &mut errs);
                if errs.is_empty() {
                    matched = true;
                    break;
                }
                failures.push(format!("#{i}: {}", errs.join(", ")));
            }
            if !matched {
                errors.push(format!("{at}: no anyOf branch matches [{}]", failures.join(" | ")));
            }
        }
    }
}
