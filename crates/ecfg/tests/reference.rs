//! Oracle test: ecfg::resolve reproduces the official EditorConfig Python core
//! v0.17.1 on every corpus case (research/round24/ec/gen.py).
mod corpus;
use corpus::CORPUS;
use ecfg::{resolve, EcFile};

fn sorted(mut v: Vec<(String, String)>) -> Vec<(String, String)> {
    v.sort();
    v
}

#[test]
fn matches_python_core_on_corpus() {
    let mut pass = 0;
    let mut fails: Vec<String> = Vec::new();
    for case in CORPUS {
        let files: Vec<EcFile> = case
            .configs
            .iter()
            .map(|(p, t)| EcFile { path: p.to_string(), text: t.to_string() })
            .collect();
        let got = sorted(resolve(case.target, &files));
        let want = sorted(
            case.expected
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        );
        if got == want {
            pass += 1;
        } else {
            fails.push(format!("{}: got {:?} want {:?}", case.label, got, want));
        }
    }
    if !fails.is_empty() {
        panic!("{} / {} failed:\n{}", fails.len(), CORPUS.len(), fails.join("\n"));
    }
    println!("oracle: ecfg::resolve == EditorConfig Python core on {pass} corpus cases");
}
