//! Every matrix example in GitHub's documentation, with the jobs the
//! documentation says it produces ("Running variations of jobs in a
//! workflow" and "Workflow syntax", jobs.<job_id>.strategy.matrix).

use ghaflow::{analyze, expand, Inputs, Outcome, Value};

fn matrix_of(yaml_matrix: &str) -> Value {
    let wf = format!("jobs:\n  t:\n    strategy:\n      matrix:\n{}\n", yaml_matrix);
    let root = ghaflow::yaml::parse(&wf).unwrap();
    root.get("jobs").unwrap().get("t").unwrap().get("strategy").unwrap().get("matrix").unwrap().to_value()
}

fn jobs(yaml_matrix: &str) -> Vec<String> {
    let x = expand(&matrix_of(yaml_matrix)).unwrap();
    x.jobs.iter().map(|j| j.to_value().to_json()).collect()
}

#[test]
fn single_and_multi_dimension_order() {
    assert_eq!(
        jobs("        version: [10, 12, 14]\n        os: [ubuntu-latest, windows-latest]"),
        [
            r#"{"version":10,"os":"ubuntu-latest"}"#,
            r#"{"version":10,"os":"windows-latest"}"#,
            r#"{"version":12,"os":"ubuntu-latest"}"#,
            r#"{"version":12,"os":"windows-latest"}"#,
            r#"{"version":14,"os":"ubuntu-latest"}"#,
            r#"{"version":14,"os":"windows-latest"}"#,
        ]
    );
}

#[test]
fn include_expand_and_add_fruit_example() {
    let got = jobs(
        "        fruit: [apple, pear]
        animal: [cat, dog]
        include:
          - color: green
          - color: pink
            animal: cat
          - fruit: apple
            shape: circle
          - fruit: banana
          - fruit: banana
            animal: cat",
    );
    assert_eq!(
        got,
        [
            r#"{"fruit":"apple","animal":"cat","color":"pink","shape":"circle"}"#,
            r#"{"fruit":"apple","animal":"dog","color":"green","shape":"circle"}"#,
            r#"{"fruit":"pear","animal":"cat","color":"pink"}"#,
            r#"{"fruit":"pear","animal":"dog","color":"green"}"#,
            r#"{"fruit":"banana"}"#,
            r#"{"fruit":"banana","animal":"cat"}"#,
        ]
    );
}

#[test]
fn exclude_partial_match_nine_jobs() {
    let got = jobs(
        "        os: [macos-latest, windows-latest]
        version: [12, 14, 16]
        environment: [staging, production]
        exclude:
          - os: macos-latest
            version: 12
            environment: production
          - os: windows-latest
            version: 16",
    );
    assert_eq!(got.len(), 9);
    assert!(!got.contains(&r#"{"os":"macos-latest","version":12,"environment":"production"}"#.to_string()));
    assert!(!got.iter().any(|j| j.contains(r#""os":"windows-latest","version":16"#)));
}

#[test]
fn include_expands_one_combination() {
    let got = jobs(
        "        os: [windows-latest, ubuntu-latest]
        node: [14, 16]
        include:
          - os: windows-latest
            node: 16
            npm: 6",
    );
    assert_eq!(
        got,
        [
            r#"{"os":"windows-latest","node":14}"#,
            r#"{"os":"windows-latest","node":16,"npm":6}"#,
            r#"{"os":"ubuntu-latest","node":14}"#,
            r#"{"os":"ubuntu-latest","node":16}"#,
        ]
    );
}

#[test]
fn include_adds_a_configuration_ten_jobs() {
    let got = jobs(
        "        os: [macos-latest, windows-latest, ubuntu-latest]
        version: [12, 14, 16]
        include:
          - os: windows-latest
            version: 17",
    );
    assert_eq!(got.len(), 10);
    assert_eq!(got[9], r#"{"os":"windows-latest","version":17}"#);
}

#[test]
fn include_only() {
    assert_eq!(
        jobs("        include:\n          - site: \"production\"\n            datacenter: \"site-a\"\n          - site: \"staging\"\n            datacenter: \"site-b\""),
        [r#"{"site":"production","datacenter":"site-a"}"#, r#"{"site":"staging","datacenter":"site-b"}"#]
    );
}

#[test]
fn array_of_objects() {
    let got = jobs(
        "        os:
          - ubuntu-latest
          - macos-latest
        node:
          - version: 14
          - version: 20
            env: NODE_OPTIONS=--openssl-legacy-provider",
    );
    assert_eq!(
        got,
        [
            r#"{"os":"ubuntu-latest","node":{"version":14}}"#,
            r#"{"os":"ubuntu-latest","node":{"version":20,"env":"NODE_OPTIONS=--openssl-legacy-provider"}}"#,
            r#"{"os":"macos-latest","node":{"version":14}}"#,
            r#"{"os":"macos-latest","node":{"version":20,"env":"NODE_OPTIONS=--openssl-legacy-provider"}}"#,
        ]
    );
}

#[test]
fn fail_fast_example_four_jobs() {
    let got = jobs("        version: [6, 7, 8]\n        experimental: [false]\n        include:\n          - version: 9\n            experimental: true");
    assert_eq!(
        got,
        [
            r#"{"version":6,"experimental":false}"#,
            r#"{"version":7,"experimental":false}"#,
            r#"{"version":8,"experimental":false}"#,
            r#"{"version":9,"experimental":true}"#,
        ]
    );
}

#[test]
fn dynamic_matrix_from_json_needs_input() {
    let wf = "jobs:\n  produce:\n    strategy:\n      matrix:\n        color: ${{ fromJSON(needs.define-matrix.outputs.colors) }}\n";
    let r = analyze(wf, &Inputs::default()).unwrap();
    assert!(matches!(&r[0].outcome, Outcome::NeedsInput(n) if n[0].0.as_deref() == Some("color")));
    let mut inputs = Inputs::default();
    inputs.values.push((None, Some("color".into()), ghaflow::parse_json(r#"["red","green","blue"]"#).unwrap()));
    let r = analyze(wf, &inputs).unwrap();
    match &r[0].outcome {
        Outcome::Expanded { names, .. } => assert_eq!(names, &["produce (red)", "produce (green)", "produce (blue)"]),
        o => panic!("{:?}", o),
    }
}

#[test]
fn limit_is_256() {
    let ok = ghaflow::parse_json(&format!(r#"{{"a":{:?},"b":{:?}}}"#, (0..16).collect::<Vec<_>>(), (0..16).collect::<Vec<_>>())).unwrap();
    assert_eq!(expand(&ok).unwrap().jobs.len(), 256);
    let over = ghaflow::parse_json(&format!(r#"{{"a":{:?}}}"#, (0..257).collect::<Vec<_>>())).unwrap();
    assert!(matches!(expand(&over), Err(ghaflow::MatrixError::TooManyJobs { count: 257 })));
    println!("docs: every matrix example in GitHub's documentation gives the documented jobs, 256-job limit");
}
