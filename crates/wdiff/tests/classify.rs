//! Classification fixtures (tests/data/classify.tsv): one change per pair, with the class a
//! reader of a contract expects. Also the class of every hunk in the p10 probe.
use wdiff::{Class, Options, diff};

fn class_of(name: &str) -> Class {
    *Class::ALL.iter().find(|c| c.name() == name).unwrap_or_else(|| panic!("unknown class {name}"))
}

#[test]
fn fixtures() {
    let data = include_str!("data/classify.tsv");
    let opts = Options { ignore_space: false, ..Options::default() };
    let mut per = [0usize; 9];
    let mut n = 0;
    for (ln, line) in data.lines().enumerate() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 3, "line {}: {line:?}", ln + 1);
        let (a, b) = (f[1].replace("\\n", "\n").replace("\\t", "\t"), f[2].replace("\\n", "\n").replace("\\t", "\t"));
        let (want, a, b) = (class_of(f[0]), a.as_str(), b.as_str());
        let d = diff(a, b, &opts);
        let got: Vec<(Class, &str, &str)> =
            d.hunks.iter().map(|h| (h.class, &a[h.a_range.clone()], &b[h.b_range.clone()])).collect();
        assert!(!got.is_empty() && got.iter().all(|g| g.0 == want), "line {}: {a:?} -> {b:?}: {got:?}", ln + 1);
        per[want as usize] += 1;
        n += 1;
    }
    let by: Vec<String> = Class::ALL.iter().map(|c| format!("{} {}", c.label_ko(), per[*c as usize])).collect();
    println!("classify: {n} fixtures right ({})", by.join(", "));
}
