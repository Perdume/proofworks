// diffy oracle: diffy-oracle BASE PATCH OUT -> exit 0 and OUT written, or exit 1 (rejected)
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let base = std::fs::read_to_string(&a[1]).unwrap();
    let patch = std::fs::read_to_string(&a[2]).unwrap();
    match diffy::Patch::from_str(&patch).ok().and_then(|p| diffy::apply(&base, &p).ok()) {
        Some(s) => { std::fs::write(&a[3], s).unwrap(); }
        None => std::process::exit(1),
    }
}
