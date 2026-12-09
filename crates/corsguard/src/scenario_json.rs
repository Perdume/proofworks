//! Scenarios from JSON and verdicts to JSON (the CLI's `--scenario` input and
//! `--json` output; also what an MCP tool would pass around).

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec;
use alloc::vec::Vec;

use crate::headers::MaxAgeSource;
use crate::json::{Json, obj, s};
use crate::{AddressSpace, Body, Credentials, Exchange, Fix, Hop, Outcome, Permission, PreflightReason, Scenario, Verdict};

fn header_pairs(v: Option<&Json>, what: &str) -> Result<Vec<(String, String)>, String> {
    match v {
        None | Some(Json::Null) => Ok(Vec::new()),
        Some(Json::Arr(a)) => a
            .iter()
            .map(|p| match p.as_arr() {
                Some([Json::Str(n), Json::Str(v)]) => Ok((n.clone(), v.clone())),
                _ => Err(format!("{what}: each header is a [name, value] pair of strings")),
            })
            .collect(),
        Some(Json::Obj(o)) => o
            .iter()
            .map(|(k, v)| v.as_str().map(|v| (k.clone(), v.to_string())).ok_or_else(|| format!("{what}: header values are strings")))
            .collect(),
        _ => Err(format!("{what}: expected [[name, value], ...] or {{name: value}}")),
    }
}

fn exchange(v: Option<&Json>, what: &str) -> Result<Option<Exchange>, String> {
    match v {
        None | Some(Json::Null) => Ok(None),
        Some(e @ Json::Obj(_)) => {
            let status = match e.get("status") {
                None => 200,
                Some(n) => n.as_f64().filter(|n| *n >= 100.0 && *n <= 999.0 && *n == (*n as i64) as f64).ok_or_else(|| format!("{what}.status: 100..999"))?
                    as u16,
            };
            Ok(Some(Exchange { status, headers: header_pairs(e.get("headers"), what)? }))
        }
        _ => Err(format!("{what}: expected {{\"status\": N, \"headers\": ...}}")),
    }
}

fn space(v: Option<&Json>, what: &str) -> Result<Option<AddressSpace>, String> {
    match v {
        None | Some(Json::Null) => Ok(None),
        Some(Json::Str(x)) => AddressSpace::parse(x).map(Some).ok_or_else(|| format!("{what}: public, local or loopback")),
        _ => Err(format!("{what}: public, local or loopback")),
    }
}

const KEYS: [&str; 15] = [
    "origin",
    "url",
    "method",
    "headers",
    "credentials",
    "body",
    "hops",
    "preflight",
    "response",
    "page_space",
    "spaces",
    "local_network",
    "read",
    "id",
    "page",
];

impl Scenario {
    /// Reads a scenario object. `preflight` / `response` at the top level are
    /// shorthand for the first hop.
    pub fn from_json(v: &Json) -> Result<Scenario, String> {
        let Json::Obj(o) = v else { return Err("a scenario is a JSON object".into()) };
        for (k, _) in o {
            if !KEYS.contains(&k.as_str()) && k != "second" {
                return Err(format!("unknown key '{k}'"));
            }
        }
        let str_of = |k: &str| -> Result<Option<String>, String> {
            match v.get(k) {
                None | Some(Json::Null) => Ok(None),
                Some(Json::Str(x)) => Ok(Some(x.clone())),
                _ => Err(format!("{k}: expected a string")),
            }
        };
        let mut sc = Scenario::new(
            &str_of("origin")?.ok_or("missing 'origin' (the page's origin, or \"null\")")?,
            &str_of("url")?.ok_or("missing 'url' (the request URL)")?,
        );
        if let Some(m) = str_of("method")? {
            sc.method = m;
        }
        sc.headers = header_pairs(v.get("headers"), "headers")?;
        if let Some(c) = str_of("credentials")? {
            sc.credentials = Credentials::parse(&c).ok_or("credentials: omit, same-origin or include")?;
        }
        if let Some(b) = str_of("body")? {
            sc.body = Body::parse(&b).ok_or("body: none, text, urlencoded, formdata, arraybuffer or blob:<type>")?;
        }
        match v.get("hops") {
            None | Some(Json::Null) => {}
            Some(Json::Arr(a)) => {
                for (i, h) in a.iter().enumerate() {
                    sc.hops.push(Hop {
                        preflight: exchange(h.get("preflight"), &format!("hops[{i}].preflight"))?,
                        response: exchange(h.get("response"), &format!("hops[{i}].response"))?,
                    });
                }
            }
            _ => return Err("hops: expected an array".into()),
        }
        let (p, r) = (exchange(v.get("preflight"), "preflight")?, exchange(v.get("response"), "response")?);
        if p.is_some() || r.is_some() {
            if sc.hops.is_empty() {
                sc.hops.push(Hop::default());
            }
            if p.is_some() {
                sc.hops[0].preflight = p;
            }
            if r.is_some() {
                sc.hops[0].response = r;
            }
        }
        sc.page_space = space(v.get("page_space"), "page_space")?;
        match v.get("spaces") {
            None | Some(Json::Null) => {}
            Some(Json::Obj(o)) => {
                for (k, x) in o {
                    sc.spaces.push((k.clone(), space(Some(x), "spaces")?.ok_or("spaces: public, local or loopback")?));
                }
            }
            _ => return Err("spaces: expected {\"origin\": \"public|local|loopback\"}".into()),
        }
        if let Some(p) = str_of("local_network")? {
            sc.local_network = match p.as_str() {
                "prompt" => Permission::Prompt,
                "granted" | "allow" => Permission::Granted,
                "denied" | "deny" => Permission::Denied,
                _ => return Err("local_network: prompt, granted or denied".into()),
            };
        }
        if let Some(a) = v.get("read").and_then(Json::as_arr) {
            sc.read = a.iter().map(|x| x.as_str().map(String::from).ok_or_else(|| String::from("read: header names"))).collect::<Result<_, _>>()?;
        }
        Ok(sc)
    }
}

fn opt(v: &Option<String>) -> Json {
    v.as_ref().map_or(Json::Null, |x| s(x.clone()))
}

fn fixes_json(f: &[Fix]) -> Json {
    Json::Arr(
        f.iter()
            .map(|f| {
                obj(vec![
                    ("on", s(f.on)),
                    ("hop", Json::Num(f.hop as f64)),
                    ("header", s(f.header.clone())),
                    ("value", s(f.value.clone())),
                    ("why", s(f.why.clone())),
                ])
            })
            .collect(),
    )
}

fn strs(v: &[String]) -> Json {
    Json::Arr(v.iter().map(|x| s(x.clone())).collect())
}

impl Verdict {
    /// One-word result: `readable`, `blocked`, `invalid`, `network-error`, `incomplete`.
    pub fn kind(&self) -> &'static str {
        match self.outcome {
            Outcome::Readable { .. } => "readable",
            Outcome::Blocked(_) => "blocked",
            Outcome::InvalidRequest(_) => "invalid",
            Outcome::NetworkError(_) => "network-error",
            Outcome::Incomplete { .. } => "incomplete",
        }
    }

    pub fn to_json(&self) -> Json {
        let mut o: Vec<(&str, Json)> = vec![
            ("verdict", s(self.kind())),
            ("origin", s(self.origin.clone())),
            ("method", s(self.request.method.clone())),
            ("cross_origin", Json::Bool(self.cross_origin)),
            ("headers", Json::Arr(self.request.headers.iter().map(|(n, v)| Json::Arr(vec![s(n.clone()), s(v.clone())])).collect())),
            ("dropped_headers", Json::Arr(self.request.dropped.iter().map(|(n, w)| Json::Arr(vec![s(n.clone()), s(*w)])).collect())),
            (
                "preflight_reasons",
                Json::Arr(
                    self.preflight_reasons
                        .iter()
                        .map(|r| match r {
                            PreflightReason::Method(m) => obj(vec![("method", s(m.clone())), ("why", s("not GET, HEAD or POST"))]),
                            PreflightReason::Header(h) => obj(vec![("header", s(h.name.clone())), ("why", s(h.reason.describe()))]),
                        })
                        .collect(),
                ),
            ),
            (
                "network",
                Json::Arr(
                    self.network
                        .iter()
                        .map(|n| {
                            let mut f = vec![
                                ("hop", Json::Num(n.hop as f64)),
                                ("method", s(n.method.clone())),
                                ("url", s(n.url.clone())),
                                ("origin", opt(&n.origin)),
                            ];
                            if n.preflight {
                                f.push(("access-control-request-method", opt(&n.request_method)));
                                f.push(("access-control-request-headers", opt(&n.request_headers)));
                            }
                            obj(f)
                        })
                        .collect(),
                ),
            ),
            (
                "steps",
                Json::Arr(
                    self.steps
                        .iter()
                        .map(|st| obj(vec![("hop", Json::Num(st.hop as f64)), ("step", s(st.name)), ("ok", Json::Bool(st.passed)), ("detail", s(st.detail.clone()))]))
                        .collect(),
                ),
            ),
        ];
        match &self.outcome {
            Outcome::InvalidRequest(e) => o.push(("error", s(e.clone()))),
            Outcome::NetworkError(e) => o.push(("error", s(e.clone()))),
            Outcome::Incomplete { hop, needs } => {
                o.push(("needs", obj(vec![("hop", Json::Num(*hop as f64)), ("response", s(*needs))])));
            }
            Outcome::Blocked(b) => {
                o.push((
                    "blocked",
                    obj(vec![
                        ("hop", Json::Num(b.hop as f64)),
                        ("stage", s(b.stage)),
                        ("error", s(b.error.name())),
                        ("hint", s(b.hint.clone())),
                        ("message", s(b.message.clone())),
                        ("disallowed_headers", strs(&b.disallowed_headers)),
                    ]),
                ));
                o.push(("fixes", fixes_json(&b.fixes)));
            }
            Outcome::Readable { hop, status, url, cors, exposed, hidden, unreadable, fixes } => {
                o.push((
                    "readable",
                    obj(vec![
                        ("hop", Json::Num(*hop as f64)),
                        ("status", Json::Num(*status as f64)),
                        ("url", s(url.clone())),
                        ("cors", Json::Bool(*cors)),
                        ("exposed", strs(exposed)),
                        ("hidden", strs(hidden)),
                        ("unreadable", strs(unreadable)),
                    ]),
                ));
                o.push(("fixes", fixes_json(fixes)));
            }
        }
        o.push((
            "preflight_cache",
            Json::Arr(
                self.cache
                    .iter()
                    .map(|c| {
                        let src = match c.max_age.source {
                            MaxAgeSource::Default => "no Access-Control-Max-Age: Chromium's default",
                            MaxAgeSource::Unparsable => "not an integer: Chromium's default",
                            MaxAgeSource::Negative => "negative: not cached",
                            MaxAgeSource::Capped => "capped at Chromium's 2-hour maximum",
                            MaxAgeSource::Given => "as given",
                        };
                        obj(vec![("hop", Json::Num(c.hop as f64)), ("seconds", Json::Num(c.max_age.seconds as f64)), ("why", s(src))])
                    })
                    .collect(),
            ),
        ));
        o.push(("notes", Json::Arr(self.notes.iter().map(|n| s(n.text.clone())).collect())));
        obj(o)
    }
}
