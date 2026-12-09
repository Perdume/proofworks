//! Shared by the oracle tests: the corpus and Chromium record, read into
//! corsguard scenarios with the placeholders `{A}`..`{E}` (origins) and
//! `{pA}`..`{pE}` (ports) replaced by the oracle's fixed local servers.
#![allow(dead_code)]

use corsguard::json::{self, Json};
use corsguard::{AddressSpace, Body, Credentials, Exchange, Hop, Permission, Scenario};

/// The oracle's servers: E is 127.0.0.1 under the name public.test
/// (`--host-resolver-rules`), so its page is not a secure context.
pub const SERVERS: [(&str, &str, u16); 5] =
    [("A", "127.0.0.1", 47801), ("B", "127.0.0.1", 47802), ("C", "127.0.0.1", 47803), ("D", "127.0.0.1", 47804), ("E", "public.test", 47805)];

pub fn subst(s: &str) -> String {
    let mut s = s.to_string();
    for (k, h, p) in SERVERS {
        s = s.replace(&format!("{{{k}}}"), &format!("http://{h}:{p}"));
        s = s.replace(&format!("{{p{k}}}"), &p.to_string());
    }
    s
}

pub struct Case {
    pub id: String,
    pub json: Json,
    pub record: Json,
    pub headers: Vec<(String, String)>,
}

fn data(var: &str, name: &str) -> String {
    let path = std::env::var(var).unwrap_or_else(|_| format!("{}/tests/data/{name}", env!("CARGO_MANIFEST_DIR")));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// (Chromium version, cases with their record). `CORSGUARD_CORPUS` and
/// `CORSGUARD_RECORD` point at another pair (verify-full's fresh cases).
pub fn load() -> (String, Vec<Case>) {
    let corpus = data("CORSGUARD_CORPUS", "corpus.jsonl");
    let record = data("CORSGUARD_RECORD", "chromium.jsonl");
    let mut rec = record.lines();
    let head = json::parse(rec.next().unwrap()).unwrap();
    let version = head.get("chromium").unwrap().as_str().unwrap().to_string();
    let mut cases = Vec::new();
    for (line, r) in corpus.lines().zip(rec) {
        let j = json::parse(line).unwrap();
        let r = json::parse(r).unwrap();
        let id = j.get("id").unwrap().as_str().unwrap().to_string();
        assert_eq!(r.get("id").unwrap().as_str(), Some(id.as_str()), "record out of step with corpus");
        let headers = pairs(j.get("headers"));
        cases.push(Case { id, json: j, record: r, headers });
    }
    assert_eq!(corpus.lines().count() + 1, record.lines().count(), "record and corpus differ in length");
    (version, cases)
}

fn pairs(v: Option<&Json>) -> Vec<(String, String)> {
    v.and_then(Json::as_arr)
        .unwrap_or(&[])
        .iter()
        .map(|p| {
            let a = p.as_arr().unwrap();
            (a[0].as_str().unwrap().to_string(), a[1].as_str().unwrap().to_string())
        })
        .collect()
}

fn exchange(v: Option<&Json>) -> Option<Exchange> {
    let v = v?;
    if v.is_null() {
        return None;
    }
    Some(Exchange {
        status: v.get("status").unwrap().as_f64().unwrap() as u16,
        headers: pairs(v.get("headers")).into_iter().map(|(n, x)| (n, subst(&x))).collect(),
    })
}

fn request_part(sc: &mut Scenario, j: &Json) {
    sc.method = j.get("method").unwrap().as_str().unwrap().to_string();
    sc.headers = pairs(j.get("headers")).into_iter().map(|(n, x)| (n, subst(&x))).collect();
    sc.credentials = Credentials::parse(j.get("credentials").unwrap().as_str().unwrap()).unwrap();
    sc.body = match j.get("body") {
        Some(Json::Str(b)) => Body::parse(b).unwrap(),
        _ => Body::None,
    };
}

/// The case as a corsguard scenario, plus the follow-up fetch of a "repeat" case.
pub fn case_scenario(c: &Case) -> (Scenario, Option<Scenario>) {
    let j = &c.json;
    let page = j.get("page").unwrap().as_str().unwrap();
    let origin = match page {
        "A" => subst("{A}"),
        "null" => "null".to_string(),
        "E" => subst("{E}"),
        _ => subst("{D}"),
    };
    let mut sc = Scenario::new(&origin, &subst(j.get("url").unwrap().as_str().unwrap()));
    request_part(&mut sc, j);
    for h in j.get("hops").unwrap().as_arr().unwrap() {
        sc.hops.push(Hop { preflight: exchange(h.get("preflight")), response: exchange(h.get("response")) });
    }
    // The oracle runs Chromium with --ip-address-space-overrides for {pD}, {pE}.
    sc.spaces.push((subst("{D}"), AddressSpace::Public));
    sc.spaces.push((subst("{E}"), AddressSpace::Public));
    if page == "null" {
        sc.page_space = Some(AddressSpace::Loopback); // the sandboxed page is served by {A}
    }
    if page.starts_with('D') || page == "E" {
        sc.page_space = Some(AddressSpace::Public);
        sc.local_network = if page == "D+" { Permission::Granted } else { Permission::Denied };
    }
    let second = j.get("second").map(|s2| {
        let mut t = sc.clone();
        request_part(&mut t, s2);
        t
    });
    (sc, second)
}

/// Puts the placeholders back (the inverse of [`subst`]).
pub fn unsubst(s: &str) -> String {
    let mut s = s.to_string();
    for (k, h, p) in SERVERS {
        s = s.replace(&format!("http://{h}:{p}"), &format!("{{{k}}}"));
    }
    for (k, h, p) in SERVERS {
        s = s.replace(&format!("{h}:{p}"), &format!("{h}:{{p{k}}}"));
    }
    s
}

/// The case `c` as a corpus line again, with the server answers of `sc`
/// (after fixes) and the page's Local Network Access permission; the repeat
/// request, if any, is left out.
pub fn case_with(c: &Case, sc: &Scenario) -> Json {
    let ex = |e: &Option<Exchange>| match e {
        None => Json::Null,
        Some(e) => json::obj(vec![
            ("status", Json::Num(e.status as f64)),
            ("headers", Json::Arr(e.headers.iter().map(|(n, v)| Json::Arr(vec![json::s(n.clone()), json::s(unsubst(v))])).collect())),
        ]),
    };
    let hops = Json::Arr(sc.hops.iter().map(|h| json::obj(vec![("preflight", ex(&h.preflight)), ("response", ex(&h.response))])).collect());
    let Json::Obj(pairs) = &c.json else { panic!("case is not an object") };
    let mut out = Vec::new();
    for (k, v) in pairs {
        match k.as_str() {
            "second" => {}
            "hops" => out.push((k.clone(), hops.clone())),
            "page" if v.as_str() == Some("D") && sc.local_network == Permission::Granted => out.push((k.clone(), json::s("D+"))),
            _ => out.push((k.clone(), v.clone())),
        }
    }
    Json::Obj(out)
}
