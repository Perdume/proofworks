# Framework CORS middleware, measured

What the common CORS middlewares actually send for a fixed set of configs and
requests, recorded from the real libraries at pinned versions, plus the browser
verdict for every recorded response (Fetch standard, replayed to Chromium).

This is the evidence base for the `cors-debugging` skill (per-framework fixes)
and a corpus for the `corsguard` engine (crates/corsguard, when it lands): each
row is a real request/response pair whose browser outcome is known.

- [FINDINGS.md](FINDINGS.md): what the measurements show, framework by framework, with the working config for each.
- [TABLE.md](TABLE.md): every config × request × framework as a browser verdict (generated).
- `results/<framework>.tsv`: the raw recorded headers.
- `browser/chromium.tsv`: Chromium's result and console message for each distinct response.

## What was run

| Framework | Pinned | Driven by |
|---|---|---|
| Express + `cors` | express 5.3.0, cors 2.8.6 (`node/package-lock.json`) | real HTTP on a loopback port (`node:http`, raw header lines) |
| Starlette | starlette 1.10.0 (`python/requirements.txt`, full `pip freeze`) | raw ASGI call: the exact header list the app sends |
| FastAPI | fastapi 0.166.0 on starlette 1.10.0 | raw ASGI call |
| Flask + Flask-CORS | flask 3.1.3, flask-cors 6.0.5, werkzeug 3.1.9 | Flask test client (WSGI) |
| Django + django-cors-headers | django 6.1.4, django-cors-headers 4.9.0 | Django test client, `CorsMiddleware` first, `DEBUG=False` |
| Go `rs/cors` | github.com/rs/cors v1.11.1 (`go/go.sum`), Go 1.24 `net/http` | real HTTP (`httptest.NewServer`) |
| Spring | Spring Boot 4.2.0 / Spring MVC 7.1.0 / Tomcat 11.0.27 (`spring/pom.xml`) | a fresh Boot app per config on a loopback port, raw socket client |
| nginx | nginx 1.24.0 (Ubuntu 24.04 package) | nginx in the foreground in front of a stdlib backend, real HTTP |

Every app has the same routes (`cases.json` → `routes`): `/r` answers GET,
POST, PUT, DELETE and PATCH with 200, `X-Handler: hit` and `X-Total-Count: 5`
and does not route OPTIONS; `/boom` fails through the framework's unhandled-error
path (exception, Go panic, upstream 500); `/missing` is a 404.

**Configs** (`cases.json` → `configs`, 13): CORS on with no options; `*` with and
without credentials; `*` for origins, methods and headers with and without
credentials; one listed origin with and without credentials; a fully explicit
config (`list-full`); a listed origin with `*` methods, headers and expose plus
credentials; the literal origin `null`; any https subdomain of example.com in
the framework's own wildcard (rs/cors, Spring) or an anchored regex; the same
unanchored regex string handed to each regex option; Private Network Access on.
Each framework maps them to its own API (the code used is the `# config` line
of its TSV and is shown in TABLE.md); `n/a` where the API cannot say it.
Framework-specific extras: Spring `@CrossOrigin` with no attributes, and seven
nginx `add_header` idioms (`cases.json` → `extra_configs`).

**Requests** (27): GET without `Origin`; GET from the allowed origin, another
origin, `null`, with and without a cookie; GET from subdomains and from
look-alike origins (`https://a.example.com.evil.net`, `https://evilexample.com`,
`http://a.example.com`); a JSON POST; GET of a 404 and of the failing route;
preflights for PUT, POST + `content-type`, GET + `authorization`, DELETE +
`content-type,x-custom`, lowercase `patch`, from each origin kind, with
`Access-Control-Request-Private-Network`, to the 404 path; and two OPTIONS
requests no browser sends as a preflight (no `Access-Control-Request-Method`,
no `Origin`).

## Result files

`results/<framework>.tsv`:

```
# framework	express
# versions	express 5.3.0, cors 2.8.6
# config	<config id>	<JSON string: the framework code this config became>
# n/a	<config id>	<why the framework cannot express it>
config	request	status	handler	acao	acac	acam	acah	aceh	acma	acapn	vary
```

`status` is the HTTP status, or `error: EOF` when the server closed the
connection without a response. `handler` is `hit` when the route ran (the
response carries `X-Handler`). The header columns are
`Access-Control-Allow-Origin`, `-Allow-Credentials`, `-Allow-Methods`,
`-Allow-Headers`, `-Expose-Headers`, `-Max-Age`, `-Allow-Private-Network` and
`Vary`, each exactly as sent: `-` when absent, `""` when empty, ` | ` between
repeated header lines. Rows are one per config × request in `cases.json` order.
Re-running a probe gives byte-identical files (no dates, no ports).

## Browser verdict

`table.py` computes, for every row with an `Origin`, what a browser does with
that response: the Fetch standard's
[CORS check](https://fetch.spec.whatwg.org/#cors-check) for actual requests,
and the [CORS-preflight fetch](https://fetch.spec.whatwg.org/#cors-preflight-fetch)
steps for preflights (ok status, origin and credentials, methods with
case-sensitive matching and `*`, headers with `*` and the `Authorization`
exception, plus Chrome's Private Network Access header for the one PNA
request). The credentials mode is `include` for requests that carry a cookie
and for preflights under a config that turns credentials on, `omit` otherwise.

`browser/replay.py` then replays every distinct recorded response (616) to
Playwright Chromium 158: every host resolves to 127.0.0.1, the page is served
at the request's origin (a sandboxed iframe for `null`), and the API returns
the recorded status and CORS headers. For a preflight row the recorded
response answers the OPTIONS and the actual request is answered permissively,
so the fetch succeeds exactly when the preflight passed; for an actual-request
row it is the other way round. `browser/chromium.tsv` keeps Chromium's result,
whether `X-Total-Count` was readable, and its console message (URL replaced by
`<api>`). `make verify` requires Chromium and the computed verdict to agree on
every browser row (2,231). The one difference is documented in FINDINGS.md §10
and is checked to still hold. PNA requests are not replayed, because a loopback
replay cannot put the page and the API in different address spaces.

## Reproduce

```
make -C research/corsguard/frameworks verify         # offline, < 1 s
make -C research/corsguard/frameworks oracle-drift   # reinstall pins, re-run all, diff (about 20 s warm)
make -C research/corsguard/frameworks regen          # same, but rewrite the committed files
```

`build.sh` installs the pins into `/tmp/corsguard-frameworks` (`OUT=` to move
it). `regen` and `oracle-drift` need network once (PyPI, npm, Go module proxy,
Maven Central), python3, node + npm, go, java + javac + mvn, nginx
(`apt-get install nginx-core`), Playwright with its Chromium on `NODE_PATH`,
and permission to bind 127.0.0.1:80 and :443.

## Not covered

Fastify, Koa, Hono, ASP.NET Core, Rails `rack-cors`, Laravel, Spring WebFlux
(`CorsWebFilter`), Spring Security's `CorsFilter` ordering, API gateways and
CDNs. Only HTTP/1.1. FastAPI is recorded separately to show it is Starlette's
middleware byte for byte (its TSV differs from Starlette's only in the
framework and versions lines). PNA verdicts are computed, not observed.
