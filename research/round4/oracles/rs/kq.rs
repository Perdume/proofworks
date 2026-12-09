fn main() {
    let qs: Vec<String> = serde_json::from_str(&std::fs::read_to_string("/tmp/probe_r4/quantity/qs.json").unwrap()).unwrap();
    let b: Vec<String> = qs.iter().map(|s| match std::panic::catch_unwind(|| kube_quantity::ParsedQuantity::try_from(s.as_str())) { Ok(Ok(q)) => q.to_string(), Ok(Err(_)) => "ERR".into(), Err(_) => "PANIC".into() }).collect();
    std::fs::write("/tmp/probe_r4/quantity/o_rs.json", serde_json::json!({"rust kube_quantity 0.9 (Display)": b}).to_string()).unwrap();
}
