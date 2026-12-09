fn main() {
    let docs: Vec<String> = serde_json::from_str(&std::fs::read_to_string("/tmp/probe_r3/jcs/docs.json").unwrap()).unwrap();
    let out: Vec<String> = docs.iter().map(|d| { let v: serde_json::Value = serde_json::from_str(d).unwrap(); serde_jcs::to_string(&v).unwrap_or("ERR".into()) }).collect();
    let m = serde_json::json!({"rust serde_jcs 0.4 (serde_json parse)": out});
    std::fs::write("/tmp/probe_r3/jcs/o_rs.json", m.to_string()).unwrap();
}
