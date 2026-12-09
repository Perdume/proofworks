//! A small, strict JSON Schema validator for tool inputs and outputs.
//!
//! It implements this subset of JSON Schema 2020-12:
//!
//! | keyword | meaning |
//! |---|---|
//! | `type` | one name or an array of names: `null`, `boolean`, `object`, `array`, `number`, `integer`, `string` |
//! | `properties`, `required`, `additionalProperties` (`true`/`false` only) | object members |
//! | `items` (one schema), `minItems`, `maxItems` | arrays |
//! | `minLength`, `maxLength` | strings, counted in Unicode code points |
//! | `minimum`, `maximum` | numbers, inclusive |
//! | `enum`, `const` | values, compared as JSON (object member order ignored) |
//! | `anyOf`, `oneOf` | alternatives |
//! | `description`, `title`, `default`, `examples`, `$schema` | annotations, not checked |
//!
//! Any other keyword is an error rather than silently ignored: a schema that
//! says `"pattern": "^a"` must not pass values the author meant to reject.
//! [`check`] reports such schema errors up front; [`validate`] reports them too.
//!
//! Error messages name the failing place with a JSONPath-like locator
//! (`$.paths[3]`) and say what was expected, so a model that sent bad tool
//! arguments can correct them:
//!
//! ```
//! use mcpserve::{json, schema};
//! let s = json::parse(r#"{"type":"object","properties":{"count":{"type":"integer","maximum":50}},
//!                         "required":["count"],"additionalProperties":false}"#).unwrap();
//! assert!(schema::validate(&s, &json::parse(r#"{"count":5}"#).unwrap()).is_ok());
//! let err = schema::validate(&s, &json::parse(r#"{"count":60,"x":1}"#).unwrap()).unwrap_err();
//! assert_eq!(err, r#"$: unknown property "x" (allowed: "count"); $.count: 60 is greater than the maximum 50"#);
//! ```

use crate::json::{self, Json};

/// Keywords the validator checks.
const ASSERTIONS: &[&str] = &[
    "type",
    "properties",
    "required",
    "additionalProperties",
    "items",
    "enum",
    "const",
    "minimum",
    "maximum",
    "minItems",
    "maxItems",
    "minLength",
    "maxLength",
    "anyOf",
    "oneOf",
];

/// Keywords accepted and ignored (annotations).
const ANNOTATIONS: &[&str] = &["description", "title", "default", "examples", "$schema"];

const TYPE_NAMES: &[&str] = &["null", "boolean", "object", "array", "number", "integer", "string"];

/// Most value errors one [`validate`] call reports.
const MAX_ERRORS: usize = 20;

/// Check that `value` conforms to `schema`.
///
/// On failure the error lists every problem found (up to 20), separated by
/// `"; "`. A schema outside the supported subset is reported as
/// `invalid schema: ...` before any value checking.
pub fn validate(schema: &Json, value: &Json) -> Result<(), String> {
    check(schema).map_err(|e| format!("invalid schema: {e}"))?;
    let mut errors = Vec::new();
    let mut path = Vec::new();
    walk(schema, value, &mut path, &mut errors);
    if errors.is_empty() {
        return Ok(());
    }
    let total = errors.len();
    errors.truncate(MAX_ERRORS);
    let mut out = errors.join("; ");
    if total > MAX_ERRORS {
        out.push_str("; ... (more errors not shown)");
    }
    Err(out)
}

/// Check that `schema` itself stays inside the supported subset and that each
/// keyword's value has the right shape. The error names the place with a JSON
/// Pointer, e.g. `#/properties/paths/items: unsupported keyword "pattern"`.
pub fn check(schema: &Json) -> Result<(), String> {
    check_at(schema, &mut String::from("#"))
}

fn check_at(schema: &Json, at: &mut String) -> Result<(), String> {
    let members = match schema {
        Json::Bool(_) => return Ok(()),
        Json::Object(m) => m,
        other => return Err(format!("{at}: a schema must be an object or a boolean, not {}", json::type_name(other))),
    };
    for (key, value) in members {
        let len = at.len();
        at.push('/');
        push_pointer_token(at, key);
        let result = check_keyword(key, value, at);
        at.truncate(len);
        result?;
    }
    Ok(())
}

fn check_keyword(key: &str, value: &Json, at: &mut String) -> Result<(), String> {
    let non_negative_int = |v: &Json| json::as_u64(v).is_some();
    match key {
        "type" => {
            let names: Vec<&Json> = match value {
                Json::String(_) => vec![value],
                Json::Array(items) if !items.is_empty() => items.iter().collect(),
                _ => return Err(format!("{at}: must be a type name or a non-empty array of type names")),
            };
            for (i, name) in names.iter().enumerate() {
                match json::as_str(name) {
                    Some(n) if TYPE_NAMES.contains(&n) => {
                        if names[..i].iter().any(|prev| json::as_str(prev) == Some(n)) {
                            return Err(format!("{at}: type {n:?} is listed twice"));
                        }
                    }
                    _ => {
                        return Err(format!(
                            "{at}: {} is not a type name (one of {})",
                            json::to_string(name),
                            TYPE_NAMES.join(", ")
                        ));
                    }
                }
            }
            Ok(())
        }
        "properties" => {
            let Json::Object(props) = value else {
                return Err(format!("{at}: must be an object mapping property names to schemas"));
            };
            for (name, sub) in props {
                let len = at.len();
                at.push('/');
                push_pointer_token(at, name);
                let r = check_at(sub, at);
                at.truncate(len);
                r?;
            }
            Ok(())
        }
        "required" => match value {
            Json::Array(items) if items.iter().all(|x| matches!(x, Json::String(_))) => Ok(()),
            _ => Err(format!("{at}: must be an array of property names")),
        },
        "additionalProperties" => match value {
            Json::Bool(_) => Ok(()),
            _ => Err(format!("{at}: only true or false is supported (a schema here is outside the mcpserve subset)")),
        },
        "items" => match value {
            Json::Object(_) | Json::Bool(_) => check_at(value, at),
            _ => Err(format!("{at}: must be one schema (tuple-form items is outside the mcpserve subset)")),
        },
        "enum" => match value {
            Json::Array(items) if !items.is_empty() => Ok(()),
            _ => Err(format!("{at}: must be a non-empty array of allowed values")),
        },
        "const" | "default" => Ok(()),
        "examples" => match value {
            Json::Array(_) => Ok(()),
            _ => Err(format!("{at}: must be an array")),
        },
        "minimum" | "maximum" => match value {
            Json::Number(_) => Ok(()),
            _ => Err(format!("{at}: must be a number")),
        },
        "minItems" | "maxItems" | "minLength" | "maxLength" => {
            if non_negative_int(value) {
                Ok(())
            } else {
                Err(format!("{at}: must be a non-negative integer"))
            }
        }
        "anyOf" | "oneOf" => {
            let Json::Array(branches) = value else {
                return Err(format!("{at}: must be a non-empty array of schemas"));
            };
            if branches.is_empty() {
                return Err(format!("{at}: must be a non-empty array of schemas"));
            }
            for (i, sub) in branches.iter().enumerate() {
                let len = at.len();
                at.push('/');
                at.push_str(&i.to_string());
                let r = check_at(sub, at);
                at.truncate(len);
                r?;
            }
            Ok(())
        }
        "description" | "title" | "$schema" => match value {
            Json::String(_) => Ok(()),
            _ => Err(format!("{at}: must be a string")),
        },
        other => {
            debug_assert!(!ASSERTIONS.contains(&other) && !ANNOTATIONS.contains(&other));
            let parent = at.rsplit_once('/').map(|(p, _)| p).unwrap_or("#");
            Err(format!(
                "{parent}: unsupported keyword {other:?}; mcpserve::schema supports {} (annotations: {})",
                ASSERTIONS.join(", "),
                ANNOTATIONS.join(", ")
            ))
        }
    }
}

/// RFC 6901 token escaping (`~` → `~0`, `/` → `~1`).
fn push_pointer_token(out: &mut String, token: &str) {
    for c in token.chars() {
        match c {
            '~' => out.push_str("~0"),
            '/' => out.push_str("~1"),
            c => out.push(c),
        }
    }
}

// ---------------------------------------------------------------------------
// Value validation
// ---------------------------------------------------------------------------

enum Seg<'a> {
    Key(&'a str),
    Index(usize),
}

fn locate(path: &[Seg<'_>]) -> String {
    let mut out = String::from("$");
    for seg in path {
        match seg {
            Seg::Index(i) => {
                out.push('[');
                out.push_str(&i.to_string());
                out.push(']');
            }
            Seg::Key(k) => {
                let plain = k.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                    && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if plain {
                    out.push('.');
                    out.push_str(k);
                } else {
                    out.push('[');
                    json::write_string(k, &mut out);
                    out.push(']');
                }
            }
        }
    }
    out
}

/// Short rendering of a value for an error message.
fn preview(value: &Json) -> String {
    match value {
        Json::Array(items) => format!("array of {} item{}", items.len(), if items.len() == 1 { "" } else { "s" }),
        Json::Object(_) => "object".to_string(),
        Json::Null => "null".to_string(),
        other => {
            let text = json::to_string(other);
            if text.chars().count() > 60 {
                let cut: String = text.chars().take(57).collect();
                format!("{} {cut}...", json::type_name(other))
            } else {
                format!("{} {text}", json::type_name(other))
            }
        }
    }
}

fn list_values(values: &[Json]) -> String {
    let shown: Vec<String> = values.iter().take(20).map(json::to_string).collect();
    let mut out = shown.join(", ");
    if values.len() > 20 {
        out.push_str(&format!(", ... ({} values)", values.len()));
    }
    out
}

fn type_matches(name: &str, value: &Json) -> bool {
    match (name, value) {
        ("null", Json::Null) | ("boolean", Json::Bool(_)) | ("object", Json::Object(_)) => true,
        ("array", Json::Array(_)) | ("string", Json::String(_)) => true,
        ("number", Json::Number(x)) => x.is_finite(),
        ("integer", Json::Number(x)) => x.is_finite() && x.fract() == 0.0,
        _ => false,
    }
}

fn walk<'v>(schema: &Json, value: &'v Json, path: &mut Vec<Seg<'v>>, errors: &mut Vec<String>) {
    let members = match schema {
        Json::Bool(true) => return,
        Json::Bool(false) => {
            errors.push(format!("{}: no value is allowed here", locate(path)));
            return;
        }
        Json::Object(m) => m,
        _ => return, // excluded by check()
    };
    let kw = |k: &str| members.iter().find(|(key, _)| key == k).map(|(_, v)| v);

    if let Some(t) = kw("type") {
        let names: Vec<&str> = match t {
            Json::String(n) => vec![n.as_str()],
            Json::Array(items) => items.iter().filter_map(json::as_str).collect(),
            _ => vec![],
        };
        if !names.iter().any(|n| type_matches(n, value)) {
            errors.push(format!("{}: expected {}, got {}", locate(path), names.join(" or "), preview(value)));
            return; // the remaining keywords would only repeat the mismatch
        }
    }

    if let Some(allowed) = kw("enum").and_then(json::as_array) {
        if !allowed.iter().any(|a| json::equal(a, value)) {
            errors.push(format!("{}: {} is not one of {}", locate(path), json::to_string(value), list_values(allowed)));
        }
    }
    if let Some(c) = kw("const") {
        if !json::equal(c, value) {
            errors.push(format!("{}: must be {}, got {}", locate(path), json::to_string(c), preview(value)));
        }
    }

    match value {
        Json::Number(x) => {
            if let Some(min) = kw("minimum").and_then(json::as_f64) {
                if *x < min {
                    errors.push(format!("{}: {} is less than the minimum {}", locate(path), json::to_string(value), jcs::format_number(min)));
                }
            }
            if let Some(max) = kw("maximum").and_then(json::as_f64) {
                if *x > max {
                    errors.push(format!(
                        "{}: {} is greater than the maximum {}",
                        locate(path),
                        json::to_string(value),
                        jcs::format_number(max)
                    ));
                }
            }
        }
        Json::String(text) => {
            let len = text.chars().count() as u64;
            if let Some(min) = kw("minLength").and_then(json::as_u64) {
                if len < min {
                    errors.push(format!("{}: string has {len} characters, fewer than minLength {min}", locate(path)));
                }
            }
            if let Some(max) = kw("maxLength").and_then(json::as_u64) {
                if len > max {
                    errors.push(format!("{}: string has {len} characters, more than maxLength {max}", locate(path)));
                }
            }
        }
        Json::Array(items) => {
            let len = items.len() as u64;
            if let Some(min) = kw("minItems").and_then(json::as_u64) {
                if len < min {
                    errors.push(format!("{}: array has {len} items, fewer than minItems {min}", locate(path)));
                }
            }
            if let Some(max) = kw("maxItems").and_then(json::as_u64) {
                if len > max {
                    errors.push(format!("{}: array has {len} items, more than maxItems {max}", locate(path)));
                }
            }
            if let Some(item_schema) = kw("items") {
                for (i, item) in items.iter().enumerate() {
                    path.push(Seg::Index(i));
                    walk(item_schema, item, path, errors);
                    path.pop();
                    if errors.len() > MAX_ERRORS {
                        return;
                    }
                }
            }
        }
        Json::Object(fields) => {
            let props = kw("properties").and_then(json::as_object).unwrap_or(&[]);
            if let Some(required) = kw("required").and_then(json::as_array) {
                for name in required.iter().filter_map(json::as_str) {
                    if !fields.iter().any(|(k, _)| k == name) {
                        let mut name_json = String::new();
                        json::write_string(name, &mut name_json);
                        errors.push(format!("{}: missing required property {name_json}", locate(path)));
                    }
                }
            }
            if kw("additionalProperties") == Some(&Json::Bool(false)) {
                for (k, _) in fields {
                    if !props.iter().any(|(p, _)| p == k) {
                        let mut name_json = String::new();
                        json::write_string(k, &mut name_json);
                        let allowed: Vec<Json> = props.iter().map(|(p, _)| Json::String(p.clone())).collect();
                        let hint = if allowed.is_empty() {
                            "no properties are allowed".to_string()
                        } else {
                            format!("allowed: {}", list_values(&allowed))
                        };
                        errors.push(format!("{}: unknown property {name_json} ({hint})", locate(path)));
                    }
                }
            }
            for (k, v) in fields {
                if let Some((_, sub)) = props.iter().find(|(p, _)| p == k) {
                    path.push(Seg::Key(k));
                    walk(sub, v, path, errors);
                    path.pop();
                    if errors.len() > MAX_ERRORS {
                        return;
                    }
                }
            }
        }
        _ => {}
    }

    if let Some(branches) = kw("anyOf").and_then(json::as_array) {
        let outcomes = branch_outcomes(branches, value, path);
        if !outcomes.iter().any(|e| e.is_empty()) {
            errors.push(format!(
                "{}: matches none of the {} anyOf alternatives ({})",
                locate(path),
                branches.len(),
                first_failures(&outcomes)
            ));
        }
    }
    if let Some(branches) = kw("oneOf").and_then(json::as_array) {
        let outcomes = branch_outcomes(branches, value, path);
        let matched: Vec<String> =
            outcomes.iter().enumerate().filter(|(_, e)| e.is_empty()).map(|(i, _)| format!("#{}", i + 1)).collect();
        if matched.is_empty() {
            errors.push(format!(
                "{}: matches none of the {} oneOf alternatives ({})",
                locate(path),
                branches.len(),
                first_failures(&outcomes)
            ));
        } else if matched.len() > 1 {
            errors.push(format!(
                "{}: matches {} oneOf alternatives ({}) but exactly one is allowed",
                locate(path),
                matched.len(),
                matched.join(", ")
            ));
        }
    }
}

fn branch_outcomes<'v>(branches: &[Json], value: &'v Json, path: &mut Vec<Seg<'v>>) -> Vec<Vec<String>> {
    branches
        .iter()
        .map(|branch| {
            let mut errs = Vec::new();
            walk(branch, value, path, &mut errs);
            errs
        })
        .collect()
}

fn first_failures(outcomes: &[Vec<String>]) -> String {
    outcomes
        .iter()
        .enumerate()
        .map(|(i, errs)| format!("#{}: {}", i + 1, errs.first().map(String::as_str).unwrap_or("")))
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn j(text: &str) -> Json {
        json::parse(text).unwrap_or_else(|e| panic!("{e}: {text}"))
    }

    /// (schema, value, expected error or "" for valid)
    const CASES: &[(&str, &str, &str)] = &[
        // type
        (r#"{"type":"string"}"#, r#""a""#, ""),
        (r#"{"type":"string"}"#, "5", "$: expected string, got number 5"),
        (r#"{"type":["string","null"]}"#, "null", ""),
        (r#"{"type":["string","null"]}"#, "[1]", "$: expected string or null, got array of 1 item"),
        (r#"{"type":"integer"}"#, "3", ""),
        (r#"{"type":"integer"}"#, "3.0", ""),
        (r#"{"type":"integer"}"#, "3.5", "$: expected integer, got number 3.5"),
        (r#"{"type":"number"}"#, "3.5", ""),
        (r#"{"type":"boolean"}"#, "\"true\"", r#"$: expected boolean, got string "true""#),
        (r#"{"type":"object"}"#, "[]", "$: expected object, got array of 0 items"),
        (r#"{"type":"array"}"#, "{}", "$: expected array, got object"),
        (r#"{"type":"null"}"#, "false", "$: expected null, got boolean false"),
        (r#"{"type":"string"}"#, "null", "$: expected string, got null"),
        // properties / required / additionalProperties
        (
            r#"{"type":"object","properties":{"a":{"type":"string"}},"required":["a"]}"#,
            "{}",
            r#"$: missing required property "a""#,
        ),
        (
            r#"{"type":"object","properties":{"a":{"type":"string"}},"additionalProperties":false}"#,
            r#"{"a":"x","b":1,"c d":2}"#,
            r#"$: unknown property "b" (allowed: "a"); $: unknown property "c d" (allowed: "a")"#,
        ),
        (r#"{"type":"object","additionalProperties":false}"#, r#"{"x":1}"#, r#"$: unknown property "x" (no properties are allowed)"#),
        (r#"{"type":"object","properties":{"a":{"type":"string"}},"additionalProperties":true}"#, r#"{"b":1}"#, ""),
        (
            r#"{"properties":{"o":{"properties":{"deep key":{"type":"integer"}}}}}"#,
            r#"{"o":{"deep key":"x"}}"#,
            r#"$.o["deep key"]: expected integer, got string "x""#,
        ),
        // items / minItems / maxItems
        (r#"{"type":"array","items":{"type":"string"}}"#, r#"["a",1,"b",2]"#, "$[1]: expected string, got number 1; $[3]: expected string, got number 2"),
        (r#"{"type":"array","minItems":1}"#, "[]", "$: array has 0 items, fewer than minItems 1"),
        (r#"{"type":"array","maxItems":2}"#, "[1,2,3]", "$: array has 3 items, more than maxItems 2"),
        (r#"{"items":false}"#, "[1]", "$[0]: no value is allowed here"),
        (r#"{"items":true}"#, "[1]", ""),
        // strings (code points, not bytes)
        (r#"{"minLength":2}"#, r#""한""#, "$: string has 1 characters, fewer than minLength 2"),
        (r#"{"maxLength":2}"#, r#""한국""#, ""),
        (r#"{"maxLength":1}"#, r#""ab""#, "$: string has 2 characters, more than maxLength 1"),
        (r#"{"minLength":5}"#, "5", ""), // applies to strings only
        // numbers
        (r#"{"minimum":1,"maximum":50}"#, "1", ""),
        (r#"{"minimum":1,"maximum":50}"#, "50", ""),
        (r#"{"minimum":1,"maximum":50}"#, "0", "$: 0 is less than the minimum 1"),
        (r#"{"minimum":1,"maximum":50}"#, "50.5", "$: 50.5 is greater than the maximum 50"),
        // enum / const (JSON equality)
        (r#"{"enum":["next","prev"]}"#, r#""next""#, ""),
        (r#"{"enum":["next","prev"]}"#, r#""Next""#, r#"$: "Next" is not one of "next", "prev""#),
        (r#"{"enum":[{"a":1,"b":2}]}"#, r#"{"b":2,"a":1}"#, ""),
        (r#"{"enum":[1]}"#, "1.0", ""),
        (r#"{"const":"x"}"#, r#""y""#, r#"$: must be "x", got string "y""#),
        // anyOf / oneOf
        (
            r#"{"type":"object","anyOf":[{"required":["model"]},{"required":["parameters"]}]}"#,
            r#"{"model":"a"}"#,
            "",
        ),
        (
            r#"{"type":"object","anyOf":[{"required":["model"]},{"required":["parameters"]}]}"#,
            "{}",
            r#"$: matches none of the 2 anyOf alternatives (#1: $: missing required property "model"; #2: $: missing required property "parameters")"#,
        ),
        (r#"{"oneOf":[{"type":"integer"},{"type":"number"}]}"#, "1.5", ""),
        (r#"{"oneOf":[{"type":"integer"},{"type":"number"}]}"#, "1", "$: matches 2 oneOf alternatives (#1, #2) but exactly one is allowed"),
        (
            r#"{"oneOf":[{"type":"integer"},{"type":"string"}]}"#,
            "null",
            "$: matches none of the 2 oneOf alternatives (#1: $: expected integer, got null; #2: $: expected string, got null)",
        ),
        // annotations are not checked
        (r#"{"type":"string","description":"d","title":"t","default":"x","examples":["a"],"$schema":"https://json-schema.org/draft/2020-12/schema"}"#, r#""a""#, ""),
        // boolean schemas
        ("true", "{}", ""),
        ("false", "{}", "$: no value is allowed here"),
    ];

    #[test]
    fn subset_table() {
        for (schema, value, want) in CASES {
            let got = validate(&j(schema), &j(value));
            match (want.is_empty(), &got) {
                (true, Ok(())) => {}
                (false, Err(e)) if e == want => {}
                _ => panic!("schema {schema}\nvalue  {value}\nwant   {want:?}\ngot    {got:?}"),
            }
        }
        println!("documented: schema subset table {} cases", CASES.len());
    }

    #[test]
    fn unsupported_keywords_are_errors_not_ignored() {
        for (schema, want) in [
            (r#"{"type":"string","pattern":"^a"}"#, "#: unsupported keyword \"pattern\""),
            (r#"{"properties":{"x":{"format":"uri"}}}"#, "#/properties/x: unsupported keyword \"format\""),
            (r##"{"items":{"items":{"$ref":"#/x"}}}"##, "#/items/items: unsupported keyword \"$ref\""),
            (r#"{"anyOf":[{"not":{}}]}"#, "#/anyOf/0: unsupported keyword \"not\""),
            (r#"{"additionalProperties":{"type":"string"}}"#, "#/additionalProperties: only true or false is supported"),
            (r#"{"items":[{"type":"string"}]}"#, "#/items: must be one schema"),
            (r#"{"type":"text"}"#, "#/type: \"text\" is not a type name"),
            (r#"{"type":["string","string"]}"#, "#/type: type \"string\" is listed twice"),
            (r#"{"type":[]}"#, "#/type: must be a type name"),
            (r#"{"required":"a"}"#, "#/required: must be an array of property names"),
            (r#"{"enum":[]}"#, "#/enum: must be a non-empty array"),
            (r#"{"minItems":-1}"#, "#/minItems: must be a non-negative integer"),
            (r#"{"maxLength":1.5}"#, "#/maxLength: must be a non-negative integer"),
            (r#"{"minimum":"1"}"#, "#/minimum: must be a number"),
            (r#"{"oneOf":[]}"#, "#/oneOf: must be a non-empty array of schemas"),
            (r#"{"properties":{"a/b~c":{"if":{}}}}"#, "#/properties/a~1b~0c: unsupported keyword \"if\""),
            ("5", "#: a schema must be an object or a boolean, not number"),
        ] {
            let err = check(&j(schema)).expect_err(schema);
            assert!(err.starts_with(want), "schema {schema}\nwant prefix {want}\ngot {err}");
            let via_validate = validate(&j(schema), &j("\"a\"")).expect_err(schema);
            assert_eq!(via_validate, format!("invalid schema: {err}"));
        }
    }

    #[test]
    fn error_list_is_capped() {
        let schema = j(r#"{"type":"array","items":{"type":"string"}}"#);
        let value = Json::Array((0..100).map(json::n).collect());
        let err = validate(&schema, &value).unwrap_err();
        assert_eq!(err.matches("expected string").count(), MAX_ERRORS);
        assert!(err.ends_with("; ... (more errors not shown)"), "{err}");
    }

    #[test]
    fn long_values_are_shortened_in_messages() {
        let long = "x".repeat(200);
        let err = validate(&j(r#"{"type":"integer"}"#), &json::s(long)).unwrap_err();
        assert!(err.len() < 120, "{err}");
        assert!(err.ends_with("...") , "{err}");
    }
}
