//! `request::audit` inverts what browsers send, and the prefix guarantee.
//!
//! Random sequences of `Set-Cookie` lines from several origins go through the
//! RFC 6265bis jar (§5.6 and §5.7); every cookie-string the jar then produces
//! for several request URLs (§5.8.3) is read back with `request::audit`:
//!
//! - the header is one a browser can send (`from_browser()`, no structural
//!   finding);
//! - piece i is cookie i: same name and value for named cookies, the value as
//!   the whole piece for nameless ones, with an origin that allows it;
//! - prefix guarantee: every stored cookie whose name starts with `__Secure-`
//!   or `__Host-` (any case) has the flags the prefix promises, and every
//!   value `get_prefixed` returns comes from such a cookie.
#[path = "common/corpus.rs"]
mod corpus;

use cookieguard::jar::{GetContext, Jar, Origin, SetContext};
use cookieguard::prefix::Prefix;
use cookieguard::request::{Origin as PieceOrigin, audit};

const NAMES: &[&[u8]] = &[
    b"sid",
    b"__Host-sid",
    b"__Secure-sid",
    b"__host-sid",
    b"__SECURE-sid",
    b"",
    b"a b",
    b"x",
    b"$Version",
    b"__Host-",
];
const VALUES: &[&[u8]] = &[
    b"1",
    b"a=b",
    b"__Host-sid=evil",
    b"__Secure-x",
    b"__host-sid",
    b"",
    b"v v",
    b"\"q\"",
    b"x;y",
    b"\xe2\x80\x80__Host-sid=evil",
];
const ATTRIBUTES: &[&[u8]] = &[
    b"; Secure",
    b"; Path=/",
    b"; Path=/app",
    b"; Domain=example.com",
    b"; Domain=.example.com",
    b"; HttpOnly",
    b"; Max-Age=0",
    b"; SameSite=None",
    b"; Path=/app/x",
    b"; secure",
];
/// (host, path, secure)
const ORIGINS: &[(&[u8], &[u8], bool)] = &[
    (b"example.com", b"/app/x", true),
    (b"example.com", b"/", false),
    (b"sub.example.com", b"/app/x/y", true),
    (b"evil.example.com", b"/", true),
    (b"example.com", b"/app", true),
];

fn line(rng: &mut corpus::Rng) -> Vec<u8> {
    let mut l = Vec::new();
    let name = NAMES[rng.below(NAMES.len())];
    let value = VALUES[rng.below(VALUES.len())];
    match rng.below(4) {
        // Nameless: just the value (no '=' in the name-value-pair).
        0 => l.extend_from_slice(value),
        // "=value".
        1 => {
            l.push(b'=');
            l.extend_from_slice(value);
        }
        _ => {
            l.extend_from_slice(name);
            l.push(b'=');
            l.extend_from_slice(value);
        }
    }
    for _ in 0..rng.below(4) {
        l.extend_from_slice(ATTRIBUTES[rng.below(ATTRIBUTES.len())]);
    }
    l
}

#[test]
fn audit_inverts_the_cookie_string_and_prefixes_hold() {
    let mut rng = corpus::Rng::new(0x1a5e);
    let (mut headers, mut pieces, mut prefixed, mut nameless) = (0usize, 0usize, 0usize, 0usize);
    for round in 0..200_000 {
        let mut jar = Jar::new();
        let now = 1_700_000_000 + round as i64;
        for _ in 0..1 + rng.below(6) {
            let (host, path, secure) = ORIGINS[rng.below(ORIGINS.len())];
            let l = line(&mut rng);
            let ctx = if rng.below(4) == 0 { SetContext::SCRIPT } else { SetContext::HTTP };
            let _ = jar.set(&l, &Origin { host, path, secure }, &ctx, now);
        }
        // The prefix guarantee holds for everything stored.
        for c in jar.cookies() {
            match Prefix::of_ci(&c.name) {
                Some(Prefix::Secure) => assert!(c.secure_only, "{c:?}"),
                Some(Prefix::Host) => assert!(c.secure_only && c.host_only && c.path == b"/", "{c:?}"),
                None => {}
            }
            if c.name.is_empty() {
                assert!(Prefix::of_ci(&c.value).is_none(), "nameless cookie with a prefixed value: {c:?}");
            }
        }
        for &(host, path, secure) in ORIGINS {
            let origin = Origin { host, path, secure };
            #[allow(clippy::type_complexity)]
            let sent: Vec<(Vec<u8>, Vec<u8>, bool, bool, Vec<u8>)> = jar
                .retrieve(&origin, &GetContext::HTTP, now)
                .into_iter()
                .map(|c| (c.name.clone(), c.value.clone(), c.secure_only, c.host_only, c.path.clone()))
                .collect();
            let header = jar.cookie_string(&origin, &GetContext::HTTP, now);
            if sent.is_empty() {
                assert!(header.is_empty());
                continue;
            }
            headers += 1;
            let a = audit(&header);
            assert!(a.from_browser(), "{:?}: {:?}", String::from_utf8_lossy(&header), a.findings);
            assert_eq!(a.pieces.len(), sent.len(), "{:?}", String::from_utf8_lossy(&header));
            for (p, (name, value, ..)) in a.pieces.iter().zip(&sent) {
                pieces += 1;
                if name.is_empty() {
                    nameless += 1;
                    assert!(p.maybe_nameless(), "{p:?}");
                    assert_eq!(p.raw, &value[..]);
                } else {
                    assert!(matches!(p.origin, PieceOrigin::Named | PieceOrigin::Either), "{p:?}");
                    assert_eq!((p.name, p.value), (&name[..], &value[..]));
                }
            }
            for p in &a.pieces {
                if let Some(v) = a.get_prefixed(p.name) {
                    prefixed += 1;
                    let c = sent.iter().find(|c| c.0 == p.name && c.1 == v).expect("from a stored cookie");
                    assert!(c.2, "secure-only");
                    if Prefix::of_exact(p.name) == Some(Prefix::Host) {
                        assert!(c.3 && c.4 == b"/", "host-only, path /");
                    }
                }
            }
        }
    }
    println!(
        "inverse: {headers} cookie-strings from 200000 random jars read back exactly ({pieces} cookies, {nameless} \
         nameless); {prefixed} prefixed lookups all from cookies that meet the prefix rules"
    );
}
