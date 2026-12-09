# Framework CORS middleware: what the measurements show

Every claim below points at rows you can look up in [TABLE.md](TABLE.md)
(browser verdicts) or `results/<framework>.tsv` (raw headers) as
`config / request`. Versions and method: [README.md](README.md). Browser
verdicts follow the Fetch standard and were replayed to Chromium 158; they
agree on all 2,231 browser rows except the one difference in §10.

The allowed origin in every config is `https://app.example`; "another origin"
is `https://evil.example`.

## 1. "Turn CORS on" means six different things

Config `defaults`: the library's own defaults, nothing else set.

| Framework | Code | Origins | Preflight methods | Preflight request headers | Unlisted preflight gets |
|---|---|---|---|---|---|
| Express | `app.use(cors())` | `*` for every origin | `GET,HEAD,PUT,PATCH,POST,DELETE` | whatever was requested (reflected) | n/a (everything passes) |
| Starlette / FastAPI | `CORSMiddleware()` | none | `GET` only | the four safelisted names | 400 `Disallowed CORS …` |
| Flask-CORS | `CORS(app)` | every origin, echoed (not `*`) | all methods | reflected | n/a |
| django-cors-headers | no `CORS_*` settings | none | — | — | 200 without CORS headers |
| rs/cors | `cors.Default()` | `*` | `GET`, `POST`, `HEAD` | `accept`, `content-type`, `x-requested-with` | 204 without CORS headers |
| Spring | `registry.addMapping("/**")` | `*` | `GET`, `HEAD`, `POST` | all | 403 `Invalid CORS request` |
| Spring | `@CrossOrigin` on the controller | `*` | the handler's mapped methods | all | — |

Consequences visible in `defaults`: a `PUT` or `DELETE` preflight fails on
rs/cors and Spring (`defaults / pf-app-put`); an `Authorization` header fails on
rs/cors (`defaults / pf-app-get-auth`); Starlette rejects even a JSON `POST`
preflight because its default methods are `("GET",)` (`any / pf-app-post-ct`:
400 with `Access-Control-Allow-Methods: GET`).

## 2. `*` plus credentials: reflect, refuse, or send both

Configs `any-creds` and `any-all-creds`, request `get-evil-cookie` (another
origin, credentials `include`).

| Behaviour | Frameworks | What the browser does |
|---|---|---|
| Echo the request's origin with `Access-Control-Allow-Credentials: true` | Starlette / FastAPI, Flask-CORS, django-cors-headers (and the nginx `$http_origin` idiom) | **any site can read responses to its visitors' credentialed requests** (`✓ echo` for `get-evil-cookie`) |
| Send `*` together with `Access-Control-Allow-Credentials: true` | Express `cors`, rs/cors | credentialed requests blocked ("must not be the wildcard '*' when the request's credentials mode is 'include'"); uncredentialed ones work |
| Refuse the config | Spring | `allowedOrigins("*")` + `allowCredentials(true)` throws `IllegalArgumentException` on each request, so **every request to the mapping returns 500**, even one without `Origin` (`any-creds / get-none`: 500) |

The reflecting libraries document it in different ways: Flask-CORS echoes the
origin for `origins="*"` unless `send_wildcard=True`; django-cors-headers warns
that `CORS_ALLOW_ALL_ORIGINS` "can be dangerous"; FastAPI's CORS tutorial says
none of `allow_origins`, `allow_methods` and `allow_headers` can be `['*']` when
`allow_credentials=True`, while Starlette's middleware accepts that config and
echoes the origin (its code comment: "If credentials are allowed, then we must
respond with the specific origin instead of '*'").
Starlette's preflight under `any-creds` still fails (default methods), so the
open door is the actual `GET`/simple `POST`; under `any-all-creds` (the shape
copied from many FastAPI examples) every preflight from every origin passes too.

Fix: list the origins (`list-creds`, `list-full`), or in Spring use
`allowedOriginPatterns(...)` instead of `allowedOrigins("*")`.

## 3. `*` in methods and headers is not portable

Configs `any-all` (no credentials) and `list-star-creds` (credentials).

| Framework | `methods: *` | `headers: *` | With credentials |
|---|---|---|---|
| Express | sent literally as `*` | sent literally as `*` | literal `*` no longer counts: `PUT`, `DELETE`, JSON and `Authorization` preflights blocked |
| Starlette / FastAPI | expanded to its method list | requested headers reflected | works |
| Flask-CORS | **not supported**: the preflight gets `Access-Control-Allow-Origin` but no `-Allow-Methods` / `-Allow-Headers`, so `PUT`, `DELETE` and JSON preflights fail (`any-all / pf-app-put`) | reflected (also the default) | methods still fail |
| django-cors-headers | sent literally | sent literally | as Express |
| rs/cors | **not supported, and breaks everything**: `AllowedMethods: ["*"]` matches no method, and rs/cors also checks the method of actual requests, so even a plain `GET` gets no CORS headers (`any-all / get-app`) | supported | as `methods` |
| Spring | expanded (echoes the requested method) | expanded | works |

A literal `*` in `Access-Control-Allow-Headers` never covers `Authorization`
under the Fetch standard; see §10 for Chromium.

## 4. Error responses can lose the CORS headers

Requests `get-app-404` and `get-app-500` from the allowed origin. When the
headers are missing the browser hides the real status and reports a CORS error
("No 'Access-Control-Allow-Origin' header is present"), which sends people
chasing CORS when the server actually crashed.

| Framework | 404 | Unhandled error |
|---|---|---|
| Express, Flask-CORS, django-cors-headers | headers kept | headers kept (500) |
| Starlette / FastAPI | kept | **lost**: the 500 comes from `ServerErrorMiddleware`, which sits outside `CORSMiddleware` |
| rs/cors (Go `net/http`) | kept | a handler panic closes the connection, no response at all (Chromium: plain network error, no CORS message) |
| Spring, global `CorsRegistry` | kept | kept (Boot's error page) |
| Spring, `@CrossOrigin` | **lost** (no handler, no CORS config) | kept |
| nginx, `add_header` without `always` | **lost** | **lost** (`nginx-no-always`) |

## 5. Who answers the preflight, and to what path

- Express `cors` answers every `OPTIONS` itself with 204, preflight or not
  (`opt-app-noacrm`, `pf-none-put`), so an app's own `OPTIONS` routes never run
  unless `preflightContinue: true`. It also never checks the requested method or
  headers: it always sends the configured list and lets the browser decide.
- Flask-CORS adds headers to Flask's automatic `OPTIONS` response, so a
  preflight to an unrouted path is a 404 and fails (`list-full / pf-app-404`),
  where Express, Starlette, Django, rs/cors and Spring (`/**`) answer it.
- Status for a preflight the config does not allow: Starlette 400 (body names
  what failed), Spring 403, rs/cors 204 without CORS headers, Express 204 with
  its fixed lists, Django and Flask 200 without CORS headers. Chromium reports
  the first two as "It does not have HTTP ok status" and the rest as "No
  'Access-Control-Allow-Origin' header" or a method/header message.

## 6. A disallowed origin still runs the handler (except on Spring)

Config `list`, request `get-evil`: Express, Starlette, FastAPI, Flask,
Django and rs/cors run the route (`handler = hit`) and only leave out
`Access-Control-Allow-Origin`. CORS stops the page from *reading* the answer,
not the server from *acting*; a cross-origin form-style `POST` still lands.
Spring is the exception: its `DefaultCorsProcessor` answers 403 without calling
the handler (`list / get-evil`: 403, handler `-`).

## 7. Origin patterns

- **Unanchored regexes match look-alike origins.** Config `regex-unanchored`
  gives each regex option the same string `https://.*\.example\.com`; request
  `get-suffix` comes from `https://a.example.com.evil.net`. Express (`RegExp.test`),
  Flask-CORS (`re.match`, anchored only at the start), django-cors-headers
  (`re.match`) and Go's usual `AllowOriginFunc: re.MatchString` all accept it
  and echo it back; Starlette's `allow_origin_regex` uses `fullmatch` and
  rejects it. rs/cors and Spring have no regex option. Fix: anchor with `^…$`.
- **Wildcards:** rs/cors `https://*.example.com` and Spring
  `allowedOriginPatterns("https://*.example.com")` both match multi-level
  subdomains (`https://a.b.example.com`) and none of the look-alikes, as do
  the anchored regexes (`subdomain-pattern`).
- **`null`:** listing the origin `null` (`null-origin`) is honoured by every
  framework, so any page that can make itself opaque-origin (a sandboxed
  iframe, a `data:` URL) on any site is let in. Chromium sends `Origin: null`
  from a sandboxed iframe, and the replay used exactly that.

## 8. `fetch(url, {method: "patch"})` never passes

`fetch` upper-cases only DELETE, GET, HEAD, OPTIONS, POST and PUT, so `patch`
is sent as `Access-Control-Request-Method: patch`, and the preflight's method
list is matched case-sensitively: `PATCH` does not allow it (Chromium: "Method
patch is not allowed by Access-Control-Allow-Methods"). Flask-CORS upper-cases
the request before checking and answers `PATCH`, which still fails. It passes
only where `*` is sent without credentials (`any-all` on Express and Django).
Even then the request dies next: Node's HTTP parser rejects the lowercase
method with a bare 400. Fix the client: write `"PATCH"`.

## 9. Private Network Access

Config `pna`, request `pf-app-pna`: Starlette/FastAPI
(`allow_private_network`), Flask-CORS (`allow_private_network`),
django-cors-headers (`CORS_ALLOW_PRIVATE_NETWORK`), rs/cors
(`AllowPrivateNetwork`) and Spring (`allowPrivateNetwork(true)`) all answer
`Access-Control-Allow-Private-Network: true`; Express `cors` 2.8.6 has no
option. Without the option, Flask-CORS answers `false` explicitly and the others
leave the header out. Computed only (see README).

## 10. Chromium differs from the Fetch standard on `Authorization` under `*`

The Fetch standard says `Access-Control-Allow-Headers: *` never covers
`Authorization`. Chromium 158 lets it through anyway (`any-all /
pf-app-get-auth` on Express and Django, the only two responses of that shape).
Code that relies on this breaks in browsers that follow the standard; list
`Authorization` explicitly. `make verify` fails if a future Chromium replay
starts blocking it, so this note gets revisited.

## 11. nginx idioms

- `add_header` in a `location` drops every `add_header` inherited from
  `server` (`nginx-inherit`: no CORS headers at all).
- Without `always`, 4xx/5xx responses carry no CORS headers (`nginx-no-always`).
- Without an `if ($request_method = OPTIONS) { return 204; }` short-circuit the
  preflight goes to the app, which here answers 405, and fails
  (`nginx-no-always`, `nginx-proxy-*`).
- When the app also sends `Access-Control-Allow-Origin`, the response carries
  two header lines and Chromium blocks it ("contains multiple values '*, *'",
  `nginx-proxy-dup`); `proxy_hide_header Access-Control-Allow-Origin` fixes it
  (`nginx-proxy-hide`).
- `add_header Access-Control-Allow-Origin $http_origin` with credentials
  (`nginx-reflect-creds`) lets every origin in, including `null`.
- A `map $http_origin` allowlist with `always` (`nginx-map-allowlist`) behaves
  like the listed-origin configs of the frameworks.
- The enable-cors.org shape (`nginx-enable-cors-org`) allows only
  `GET, POST, OPTIONS` and a fixed header list without `Authorization`.

## Working config per framework

`list-full`: one origin, credentials, `GET/POST/PUT/DELETE`, `Content-Type`,
`Authorization` and `X-Custom` request headers, `X-Total-Count` exposed,
max-age 600. Every framework passes every allowed-origin request in this config
(GET, cookie GET, JSON POST, the PUT/POST/GET/DELETE preflights) and exposes
`X-Total-Count`, apart from the caveats above (Flask-CORS 404 preflight,
Starlette 500, Go panic).

```js
// Express 5 + cors 2.8.6
app.use(cors({ origin: ['https://app.example'], credentials: true, methods: ['GET','POST','PUT','DELETE'],
               allowedHeaders: ['Content-Type','Authorization','X-Custom'], exposedHeaders: ['X-Total-Count'], maxAge: 600 }))
```

```python
# Starlette / FastAPI
app.add_middleware(CORSMiddleware, allow_origins=['https://app.example'], allow_credentials=True,
                   allow_methods=['GET', 'POST', 'PUT', 'DELETE'], allow_headers=['Content-Type', 'Authorization', 'X-Custom'],
                   expose_headers=['X-Total-Count'], max_age=600)

# Flask-CORS
CORS(app, origins=['https://app.example'], supports_credentials=True, methods=['GET', 'POST', 'PUT', 'DELETE'],
     allow_headers=['Content-Type', 'Authorization', 'X-Custom'], expose_headers=['X-Total-Count'], max_age=600)

# django-cors-headers (settings.py; CorsMiddleware first in MIDDLEWARE)
CORS_ALLOWED_ORIGINS = ['https://app.example']
CORS_ALLOW_CREDENTIALS = True
CORS_ALLOW_METHODS = ['GET', 'POST', 'PUT', 'DELETE']
CORS_ALLOW_HEADERS = ['Content-Type', 'Authorization', 'X-Custom']
CORS_EXPOSE_HEADERS = ['X-Total-Count']
CORS_PREFLIGHT_MAX_AGE = 600
```

```go
// rs/cors v1.11.1
cors.New(cors.Options{AllowedOrigins: []string{"https://app.example"}, AllowCredentials: true,
    AllowedMethods: []string{"GET", "POST", "PUT", "DELETE"}, AllowedHeaders: []string{"Content-Type", "Authorization", "X-Custom"},
    ExposedHeaders: []string{"X-Total-Count"}, MaxAge: 600}).Handler(mux)
```

```java
// Spring MVC 7.1 (WebMvcConfigurer#addCorsMappings)
registry.addMapping("/**").allowedOrigins("https://app.example").allowCredentials(true)
        .allowedMethods("GET", "POST", "PUT", "DELETE").allowedHeaders("Content-Type", "Authorization", "X-Custom")
        .exposedHeaders("X-Total-Count").maxAge(600);
```

```nginx
# nginx: see nginx/probe.py, idiom nginx-map-allowlist
```

## Chromium's messages, by failing step

From `browser/chromium.tsv` (origin and URL elided). The skill uses these to
go from a console line to the failing step.

| Message (after "has been blocked by CORS policy:") | Step |
|---|---|
| No 'Access-Control-Allow-Origin' header is present on the requested resource. | actual response: header missing |
| Response to preflight request doesn't pass access control check: No 'Access-Control-Allow-Origin' header is present … | preflight: header missing |
| Response to preflight request doesn't pass access control check: It does not have HTTP ok status. | preflight status not 2xx |
| The value of the 'Access-Control-Allow-Origin' header in the response must not be the wildcard '*' when the request's credentials mode is 'include'. | `*` with credentials (actual or, with the preflight prefix, preflight) |
| The value of the 'Access-Control-Allow-Credentials' header in the response is '' which must be 'true' when the request's credentials mode is 'include'. | credentials not allowed |
| The 'Access-Control-Allow-Origin' header has a value '…' that is not equal to the supplied origin. | a different fixed origin |
| The 'Access-Control-Allow-Origin' header contains multiple values '*, *', but only one is allowed. | header sent twice (proxy + app) |
| Method PUT is not allowed by Access-Control-Allow-Methods in preflight response. | method missing (or wrong case) |
| Request header field authorization is not allowed by Access-Control-Allow-Headers in preflight response. | request header missing |
