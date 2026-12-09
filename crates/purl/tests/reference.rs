//! Oracle conformance: for every purl in the generated corpus, this crate must
//! agree with packageurl-go v0.1.7 on validity, on the canonical string, and on
//! every decoded component.

mod corpus;

use corpus::CASES;
use purl::PackageUrl;

#[test]
fn matches_packageurl_go() {
    let mut n = 0usize;
    let mut valid = 0usize;
    let mut fails = 0usize;
    let mut first = String::new();

    for c in CASES {
        n += 1;
        match PackageUrl::parse(c.input) {
            Ok(p) => {
                valid += 1;
                let got = (
                    p.ty.as_str(),
                    p.namespace.as_str(),
                    p.name.as_str(),
                    p.version.as_str(),
                    p.qualifiers_string(),
                    p.subpath.as_str(),
                    p.canonical(),
                );
                let want = (
                    c.ptype,
                    c.namespace,
                    c.name,
                    c.version,
                    c.qualifiers.to_string(),
                    c.subpath,
                    c.canonical.to_string(),
                );
                if !c.valid {
                    fails += 1;
                    if first.is_empty() {
                        first = format!("VALIDITY input={:?} got=valid want=invalid", c.input);
                    }
                } else if got != want {
                    fails += 1;
                    if first.is_empty() {
                        first = format!(
                            "COMPONENT input={:?}\n  got ={:?}\n  want={:?}",
                            c.input, got, want
                        );
                    }
                }
            }
            Err(e) => {
                if c.valid {
                    fails += 1;
                    if first.is_empty() {
                        first = format!(
                            "VALIDITY input={:?} got=invalid({}) want=valid (canonical {:?})",
                            c.input, e, c.canonical
                        );
                    }
                }
            }
        }
    }

    if fails != 0 {
        panic!(
            "packageurl-go mismatch: {} of {} cases\nfirst: {}",
            fails, n, first
        );
    }
    println!(
        "oracle: {} purls ({} valid) match packageurl-go v0.1.7 exactly (0 mismatch)",
        n, valid
    );
}

#[test]
fn documented_examples_hold() {
    // Interop hazards that motivate a shared, exact parser.
    let p = PackageUrl::parse("pkg:npm/@angular/core@12.3.1").unwrap();
    assert_eq!(p.namespace, "@angular");
    assert_eq!(p.name, "core");
    // The '@' in a scope re-encodes to %40 — not every tool does this.
    assert_eq!(p.canonical(), "pkg:npm/%40angular/core@12.3.1");

    // Qualifiers sort and empty values drop.
    let p = PackageUrl::parse("pkg:deb/debian/curl@7.50.3-1?distro=jessie&arch=i386&foo=").unwrap();
    assert_eq!(p.canonical(), "pkg:deb/debian/curl@7.50.3-1?arch=i386&distro=jessie");

    // pypi lowercases and maps '_' to '-'; type is case-folded.
    assert_eq!(
        PackageUrl::parse("pkg:PyPI/Django_Test@1.11.1").unwrap().canonical(),
        "pkg:pypi/django-test@1.11.1"
    );

    // Encoded multibyte round-trips with uppercase hex.
    assert_eq!(
        PackageUrl::parse("pkg:generic/caf%c3%a9@1").unwrap().canonical(),
        "pkg:generic/caf%C3%A9@1"
    );

    // Custom rules.
    assert!(PackageUrl::parse("pkg:cpan/drolsky/DateTime").is_err()); // namespace not uppercase
    assert!(PackageUrl::parse("pkg:julia/pkg@1").is_err()); // missing uuid
    assert!(PackageUrl::parse("pkg:chrome-extension/short@1").is_err()); // name not 32 letters

    println!("documented: motivating purl interop cases hold");
}
