// hcl-rs 0.20 evaluator over the same docs as the Go oracle.
use std::collections::BTreeMap;

fn main() {
    let docs: Vec<String> =
        serde_json::from_str(&std::fs::read_to_string("/tmp/probe_r4/hcl/docs.json").unwrap()).unwrap();
    let mut out = Vec::new();
    for d in &docs {
        let r = std::panic::catch_unwind(|| -> Result<serde_json::Value, String> {
            let body: hcl::Body = hcl::parse(d).map_err(|e| e.to_string())?;
            let ctx = hcl::eval::Context::new();
            let mut m = BTreeMap::new();
            for a in body.attributes() {
                if m.contains_key(a.key()) {
                    return Err("dup".into());
                }
                let v: hcl::Value = hcl::eval::Evaluate::evaluate(a.expr(), &ctx).map_err(|e| e.to_string())?;
                let j = serde_json::to_value(&v).map_err(|e| e.to_string())?;
                m.insert(a.key().to_string(), j);
            }
            Ok(serde_json::to_value(m).unwrap())
        });
        out.push(match r {
            Ok(Ok(v)) => v,
            _ => serde_json::Value::String("ERR".into()),
        });
    }
    let mut top = serde_json::Map::new();
    top.insert("hcl-rs 0.20.2".into(), serde_json::Value::Array(out));
    std::fs::write("/tmp/probe_r4/hcl/o_rs.json", serde_json::to_string(&top).unwrap()).unwrap();
}
