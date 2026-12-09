//! Randomised checks: matrix expansion against an independent reference
//! implementation written straight from the documented rules, and the YAML
//! and JSON readers against generated documents and byte mutations.

use ghaflow::value::eq_ignore_case;
use ghaflow::{expand, parse_json, MatrixError, Value};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[self.below(xs.len() as u64) as usize]
    }
}

fn scalar(r: &mut Rng) -> Value {
    match r.below(9) {
        0 => Value::String("a".into()),
        1 => Value::String("A".into()),
        2 => Value::String("b".into()),
        3 => Value::Number(1.0),
        4 => Value::Number(2.0),
        5 => Value::String("1".into()),
        6 => Value::Bool(true),
        7 => Value::Null,
        _ => Value::Object(vec![("v".into(), Value::Number(r.below(2) as f64))]),
    }
}

const VEC_KEYS: [&str; 3] = ["os", "node", "py"];
const NEW_KEYS: [&str; 3] = ["extra", "color", "npm"];

fn random_matrix(r: &mut Rng) -> Value {
    let mut m = Vec::new();
    let nvec = r.below(4) as usize;
    for k in VEC_KEYS.iter().take(nvec) {
        let n = 1 + r.below(4) as usize;
        m.push((k.to_string(), Value::Array((0..n).map(|_| scalar(r)).collect())));
    }
    if r.below(2) == 0 {
        let n = r.below(4) as usize;
        let mut inc = Vec::new();
        for _ in 0..n {
            let mut e = Vec::new();
            for _ in 0..r.below(3) {
                let k = if r.below(2) == 0 && nvec > 0 { VEC_KEYS[r.below(nvec as u64) as usize].to_string() } else { r.pick(&NEW_KEYS).to_string() };
                let k = if r.below(6) == 0 { k.to_uppercase() } else { k };
                if !e.iter().any(|(x, _): &(String, Value)| eq_ignore_case(x, &k)) {
                    e.push((k, scalar(r)));
                }
            }
            inc.push(Value::Object(e));
        }
        m.push(("include".into(), Value::Array(inc)));
    }
    if r.below(2) == 0 && nvec > 0 {
        let n = r.below(3) as usize;
        let mut exc = Vec::new();
        for _ in 0..n {
            let mut e = Vec::new();
            for _ in 0..1 + r.below(2) {
                let k = if r.below(12) == 0 { "nope".to_string() } else { VEC_KEYS[r.below(nvec as u64) as usize].to_string() };
                if !e.iter().any(|(x, _): &(String, Value)| eq_ignore_case(x, &k)) {
                    e.push((k, scalar(r)));
                }
            }
            exc.push(Value::Object(e));
        }
        m.push(("exclude".into(), Value::Array(exc)));
    }
    Value::Object(m)
}

/// The documented rules, written plainly with full materialisation.
fn reference(m: &Value) -> Result<Vec<Vec<(String, Value)>>, &'static str> {
    let Value::Object(entries) = m else { return Err("not a mapping") };
    let mut vectors: Vec<(String, Vec<Value>)> = Vec::new();
    let mut include = Vec::new();
    let mut exclude = Vec::new();
    for (k, v) in entries {
        match (k.to_ascii_lowercase().as_str(), v) {
            ("include", Value::Array(a)) => include = a.clone(),
            ("exclude", Value::Array(a)) => exclude = a.clone(),
            (_, Value::Array(a)) if !a.is_empty() => vectors.push((k.clone(), a.clone())),
            _ => return Err("bad vector"),
        }
    }
    for e in &exclude {
        let Value::Object(em) = e else { return Err("bad exclude") };
        if em.iter().any(|(k, _)| !vectors.iter().any(|(vk, _)| eq_ignore_case(vk, k))) {
            return Err("exclude key");
        }
    }
    let mut combos: Vec<Vec<(String, Value)>> = if vectors.is_empty() { vec![] } else { vec![vec![]] };
    for (k, vals) in &vectors {
        let mut next = Vec::new();
        for c in &combos {
            for v in vals {
                let mut c2 = c.clone();
                c2.push((k.clone(), v.clone()));
                next.push(c2);
            }
        }
        combos = next;
    }
    let get = |c: &[(String, Value)], k: &str| c.iter().find(|(x, _)| eq_ignore_case(x, k)).map(|(_, v)| v.clone());
    combos.retain(|c| {
        !exclude.iter().any(|e| match e {
            Value::Object(em) => em.iter().all(|(k, v)| get(c, k).is_some_and(|cv| ghaflow::matrix::values_match(&cv, v))),
            _ => false,
        })
    });
    let n_orig = combos.len();
    let mut extra = Vec::new();
    for e in &include {
        let Value::Object(em) = e else { return Err("bad include") };
        let mut hit = false;
        for c in combos.iter_mut().take(n_orig) {
            let ok = em.iter().all(|(k, v)| {
                !vectors.iter().any(|(vk, _)| eq_ignore_case(vk, k)) || get(c, k).is_some_and(|cv| ghaflow::matrix::values_match(&cv, v))
            });
            if ok {
                hit = true;
                for (k, v) in em {
                    if vectors.iter().any(|(vk, _)| eq_ignore_case(vk, k)) {
                        continue;
                    }
                    match c.iter_mut().find(|(x, _)| eq_ignore_case(x, k)) {
                        Some(slot) => slot.1 = v.clone(),
                        None => c.push((k.clone(), v.clone())),
                    }
                }
            }
        }
        if !hit {
            extra.push(em.clone());
        }
    }
    combos.extend(extra);
    if combos.is_empty() {
        return Err("no jobs");
    }
    if combos.len() > 256 {
        return Err("too many");
    }
    Ok(combos)
}

#[test]
fn expansion_matches_reference() {
    let mut r = Rng(0x9e3779b97f4a7c15);
    let (mut ok, mut err) = (0, 0);
    for _ in 0..20_000 {
        let m = random_matrix(&mut r);
        let got = expand(&m);
        let want = reference(&m);
        match (&got, &want) {
            (Ok(x), Ok(w)) => {
                let g: Vec<_> = x.jobs.iter().map(|j| j.values.clone()).collect();
                assert_eq!(&g, w, "matrix {}", m.to_json());
                ok += 1;
            }
            (Err(e), Err(w)) => {
                let same = matches!(
                    (e, *w),
                    (MatrixError::ExcludeUnknownKey { .. }, "exclude key") | (MatrixError::NoJobs, "no jobs") | (MatrixError::TooManyJobs { .. }, "too many")
                );
                assert!(same, "matrix {}: {:?} vs {}", m.to_json(), e, w);
                err += 1;
            }
            _ => panic!("matrix {}: {:?} vs {:?}", m.to_json(), got, want),
        }
        // determinism
        assert_eq!(expand(&m), got);
    }
    println!("robustness: 20000 random matrices equal to the reference rules ({} expanded, {} rejected)", ok, err);
}

// ---- YAML reader -----------------------------------------------------------

fn random_value(r: &mut Rng, depth: u32) -> Value {
    match if depth > 3 { r.below(4) } else { r.below(6) } {
        0 => Value::Null,
        1 => Value::Bool(r.below(2) == 0),
        2 => Value::Number([0.0, 1.0, -3.0, 2.5, 1e3, 0.1, 123456.0][r.below(7) as usize]),
        3 => Value::String(r.pick(&["", "a b", "x: y", "#c", "- d", "'q'", "\"dq\"", "true", "10", "3.10", "ünï", "a\\b", "${{ matrix.os }}", "line\nbreak"]).to_string()),
        4 => Value::Array((0..r.below(4)).map(|_| random_value(r, depth + 1)).collect()),
        _ => {
            let mut m: Vec<(String, Value)> = Vec::new();
            for _ in 0..r.below(4) {
                let k = r.pick(&["k", "key two", "os", "x-y", "under_score", "10"]).to_string();
                if !m.iter().any(|(x, _)| *x == k) {
                    m.push((k, random_value(r, depth + 1)));
                }
            }
            Value::Object(m)
        }
    }
}

fn dq(s: &str) -> String {
    let mut out = String::new();
    ghaflow::value::write_json_string(s, &mut out);
    out
}

fn scalar_yaml(v: &Value) -> String {
    match v {
        Value::Null => "null".into(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => ghaflow::format_json_number(*n),
        Value::String(s) => dq(s),
        _ => unreachable!(),
    }
}

fn flow_yaml(v: &Value) -> String {
    match v {
        Value::Array(a) => format!("[{}]", a.iter().map(flow_yaml).collect::<Vec<_>>().join(", ")),
        Value::Object(m) => format!("{{{}}}", m.iter().map(|(k, x)| format!("{}: {}", dq(k), flow_yaml(x))).collect::<Vec<_>>().join(", ")),
        s => scalar_yaml(s),
    }
}

fn block_yaml(v: &Value, indent: usize, out: &mut String) {
    let pad = " ".repeat(indent);
    match v {
        Value::Array(a) if !a.is_empty() => {
            for x in a {
                match x {
                    Value::Object(m) if !m.is_empty() => {
                        out.push_str(&format!("{}-\n", pad));
                        block_yaml(x, indent + 2, out);
                    }
                    Value::Array(inner) if !inner.is_empty() => {
                        out.push_str(&format!("{}-\n", pad));
                        block_yaml(x, indent + 2, out);
                    }
                    _ => out.push_str(&format!("{}- {}\n", pad, flow_yaml(x))),
                }
            }
        }
        Value::Object(m) if !m.is_empty() => {
            for (k, x) in m {
                match x {
                    Value::Object(mm) if !mm.is_empty() => {
                        out.push_str(&format!("{}{}:\n", pad, dq(k)));
                        block_yaml(x, indent + 2, out);
                    }
                    Value::Array(aa) if !aa.is_empty() => {
                        out.push_str(&format!("{}{}:\n", pad, dq(k)));
                        block_yaml(x, indent + 2, out);
                    }
                    _ => out.push_str(&format!("{}{}: {}\n", pad, dq(k), flow_yaml(x))),
                }
            }
        }
        _ => out.push_str(&format!("{}{}\n", pad, flow_yaml(v))),
    }
}

#[test]
fn yaml_reads_generated_documents() {
    let mut r = Rng(42);
    for i in 0..20_000 {
        let v = random_value(&mut r, 0);
        let flow = flow_yaml(&v);
        let got = ghaflow::yaml::parse(&flow).unwrap_or_else(|e| panic!("flow #{} {:?}: {}", i, flow, e)).to_value();
        assert_eq!(got, v, "flow {:?}", flow);
        let mut block = String::new();
        block_yaml(&v, 0, &mut block);
        let got = ghaflow::yaml::parse(&block).unwrap_or_else(|e| panic!("block #{} {:?}: {}", i, block, e)).to_value();
        assert_eq!(got, v, "block {:?}", block);
    }
    println!("robustness: 20000 generated values read back from flow and block YAML");
}

const SEED_DOC: &str = r#"name: ci
on:
  push:
    branches: [main]
jobs:
  test:
    name: Test ${{ matrix.os }}
    runs-on: ${{ matrix.os }}
    strategy:
      fail-fast: false
      matrix:
        os: [ubuntu-latest, 'windows-latest', "macos-latest"]
        node: &n
          - 18
          - version: 20
            env: "A=1 # not a comment"
        include:
          - os: ubuntu-latest
            node: 22
            experimental: true # comment
        exclude:
          - os: macos-latest
            node: 18
    steps:
      - run: |
          echo "${{ matrix.os }}"
          echo done
      - run: >-
          folded
          text
"#;

#[test]
fn yaml_and_json_survive_mutation() {
    let base = ghaflow::yaml::parse(SEED_DOC).unwrap();
    assert!(base.get("jobs").is_some());
    let mut r = Rng(7);
    let bytes = SEED_DOC.as_bytes();
    let alphabet = b" \t\n-:#[]{},'\"|>&*!%@`?\\0aZ9.";
    let mut parsed = 0;
    for _ in 0..60_000 {
        let mut b = bytes.to_vec();
        for _ in 0..1 + r.below(4) {
            let at = r.below(b.len() as u64) as usize;
            match r.below(3) {
                0 => b[at] = *r.pick(alphabet),
                1 => {
                    b.remove(at);
                }
                _ => b.insert(at, *r.pick(alphabet)),
            }
        }
        if let Ok(s) = std::str::from_utf8(&b) {
            if ghaflow::yaml::parse(s).is_ok() {
                parsed += 1;
            }
            let _ = ghaflow::analyze(s, &ghaflow::Inputs::default());
            let _ = parse_json(s);
        }
    }
    let json = r#"{"os":["a","b"],"include":[{"x":1.5e3,"y":"é"}],"exclude":[{"os":"a"}]}"#;
    for _ in 0..60_000 {
        let mut b = json.as_bytes().to_vec();
        let at = r.below(b.len() as u64) as usize;
        b[at] = *r.pick(alphabet);
        if let Ok(s) = std::str::from_utf8(&b) {
            if let Ok(v) = parse_json(s) {
                let _ = expand(&v);
                assert_eq!(parse_json(&v.to_json()).unwrap(), v);
            }
        }
    }
    println!("robustness: 120000 mutated YAML/JSON inputs without a panic ({} YAML mutants still parse)", parsed);
}

#[test]
fn alias_bomb_is_refused() {
    let mut doc = String::from("a: &a [x, x, x, x, x, x, x, x, x, x]\n");
    let mut prev = "a".to_string();
    for i in 0..9 {
        let name = format!("l{}", i);
        doc.push_str(&format!("{}: &{} [*{p}, *{p}, *{p}, *{p}, *{p}, *{p}, *{p}, *{p}, *{p}, *{p}]\n", name, name, p = prev));
        prev = name;
    }
    assert!(ghaflow::yaml::parse(&doc).is_err());
}
