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

/// `resolve_traced` gives the same properties as `resolve` on every corpus
/// case, and every origin points at a file it read and a section that file has.
#[test]
fn traced_agrees_with_resolve_on_corpus() {
    use ecfg::{resolve_traced, Origin};
    let mut checked = 0;
    for case in CORPUS {
        let files: Vec<EcFile> = case
            .configs
            .iter()
            .map(|(p, t)| EcFile { path: p.to_string(), text: t.to_string() })
            .collect();
        let r = resolve_traced(case.target, &files);
        assert_eq!(r.properties, resolve(case.target, &files), "{}", case.label);
        assert_eq!(r.origins.len(), r.properties.len(), "{}", case.label);
        if let Some(root) = r.root {
            assert_eq!(r.used.last(), Some(&root), "{}", case.label);
        }
        for o in &r.origins {
            if let Origin::Section { file, section } = o {
                assert!(r.used.contains(file), "{}: origin outside the files read", case.label);
                assert!(
                    files[*file].text.contains(&format!("[{section}]")),
                    "{}: section [{section}] not in {}",
                    case.label,
                    files[*file].path
                );
            }
        }
        checked += 1;
    }
    println!("oracle: resolve_traced == resolve, origins consistent on {checked} corpus cases");
}

#[test]
fn traced_names_the_nearest_writer() {
    use ecfg::{resolve_traced, Origin};
    let files = [
        EcFile { path: "/p/.editorconfig".into(), text: "root = true\n[*]\nindent_style = space\nindent_size = 2\n[*.py]\nindent_size = 4\n".into() },
        EcFile { path: "/p/sub/.editorconfig".into(), text: "[*.py]\nindent_style = TAB\n".into() },
        EcFile { path: "/other/.editorconfig".into(), text: "[*]\ncharset = latin1\n".into() },
    ];
    let r = resolve_traced("/p/sub/x.py", &files);
    let got: Vec<(&str, &str, Origin)> = r
        .properties
        .iter()
        .zip(&r.origins)
        .map(|((k, v), o)| (k.as_str(), v.as_str(), o.clone()))
        .collect();
    assert_eq!(
        got,
        [
            ("indent_style", "tab", Origin::Section { file: 1, section: "*.py".into() }),
            ("indent_size", "4", Origin::Section { file: 0, section: "*.py".into() }),
            ("tab_width", "4", Origin::Derived),
        ]
    );
    assert_eq!(r.used, [1, 0]);
    assert_eq!(r.root, Some(0));
}
