fn main() {
    let schema = concat!(env!("CARGO_MANIFEST_DIR"), "/../../schema");
    let mut cfg = prost_build::Config::new();
    cfg.btree_map(["."]);
    // prost has no editions support: only the proto2 and proto3 files.
    cfg.compile_protos(&[format!("{schema}/pc3.proto"), format!("{schema}/pc2.proto")], &[schema.to_string()])
        .expect("prost-build");
}
