//! Conformance against the official uritemplate-test suite: every positive case
//! must expand to the published result (or one of the acceptable answers), and
//! every negative case must be rejected.

mod corpus;

use corpus::{Exp, GROUPS, V};
use uritemplate::{expand, Value};

fn build_vars(vars: &'static [(&'static str, V)]) -> Vec<(&'static str, Value)> {
    vars.iter()
        .map(|(name, v)| {
            let value = match v {
                V::S(s) => Value::String(s.to_string()),
                V::L(items) => Value::List(items.iter().map(|s| s.to_string()).collect()),
                V::M(pairs) => {
                    Value::Assoc(pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect())
                }
            };
            (*name, value)
        })
        .collect()
}

#[test]
fn matches_official_suite() {
    let mut n = 0usize;
    let mut pos = 0usize;
    let mut neg = 0usize;
    let mut fails = 0usize;
    let mut first = String::new();

    for g in GROUPS {
        let vars = build_vars(g.vars);
        for (template, exp) in g.cases {
            n += 1;
            let got = expand(template, &vars);
            match exp {
                Exp::Invalid => {
                    neg += 1;
                    if got.is_ok() {
                        fails += 1;
                        if first.is_empty() {
                            first = format!(
                                "NEGATIVE template={:?} expanded to {:?} (want reject)",
                                template,
                                got.unwrap()
                            );
                        }
                    }
                }
                Exp::One(want) => {
                    pos += 1;
                    match got {
                        Ok(s) if s == *want => {}
                        other => {
                            fails += 1;
                            if first.is_empty() {
                                first = format!(
                                    "EXPAND template={:?}\n  got ={:?}\n  want={:?}",
                                    template, other, want
                                );
                            }
                        }
                    }
                }
                Exp::Any(accept) => {
                    pos += 1;
                    match got {
                        Ok(ref s) if accept.contains(&s.as_str()) => {}
                        other => {
                            fails += 1;
                            if first.is_empty() {
                                first = format!(
                                    "EXPAND template={:?}\n  got ={:?}\n  want one of={:?}",
                                    template, other, accept
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    if fails != 0 {
        panic!("uritemplate-test mismatch: {} of {} cases\nfirst: {}", fails, n, first);
    }
    println!(
        "oracle: {} cases ({} positive, {} negative) pass the official uritemplate-test suite (0 mismatch)",
        n, pos, neg
    );
}

#[test]
fn documented_examples_hold() {
    let vars = [
        ("var", Value::string("value")),
        ("hello", Value::string("Hello World!")),
        ("path", Value::string("/foo/bar")),
        ("list", Value::List(vec!["red".into(), "green".into(), "blue".into()])),
        ("keys", Value::Assoc(vec![("semi".into(), ";".into()), ("dot".into(), ".".into())])),
    ];
    assert_eq!(expand("{var}", &vars).unwrap(), "value");
    assert_eq!(expand("{hello}", &vars).unwrap(), "Hello%20World%21");
    assert_eq!(expand("{+hello}", &vars).unwrap(), "Hello%20World!");
    assert_eq!(expand("{#path}", &vars).unwrap(), "#/foo/bar");
    assert_eq!(expand("{var:3}", &vars).unwrap(), "val");
    assert_eq!(expand("{/list*}", &vars).unwrap(), "/red/green/blue");
    assert_eq!(expand("{?list}", &vars).unwrap(), "?list=red,green,blue");
    assert_eq!(expand("{;keys*}", &vars).unwrap(), ";semi=%3B;dot=.");
    // invalid templates
    assert!(expand("{var:prefix}", &vars).is_err());
    assert!(expand("{keys:1}", &vars).is_err()); // prefix on composite
    assert!(expand("{/id*", &vars).is_err()); // unterminated
    println!("documented: RFC 6570 examples hold");
}
