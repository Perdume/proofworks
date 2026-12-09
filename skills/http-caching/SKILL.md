---
name: http-caching
description: Designs and debugs HTTP caching headers by running httpcache, an RFC 9111 engine, on the real response and the request that reuses it, for a shared cache (CDN, proxy) and a private one (browser), instead of guessing what Cache-Control does. Covers no-cache vs no-store, private, s-maxage, heuristic freshness from Last-Modified, the Age a CDN adds, Vary, Authorization and Set-Cookie in shared caches, ETag revalidation, stale-while-revalidate, and where Cloudflare, CloudFront, Fastly, Vercel, Netlify, nginx, Varnish and Chrome depart from the standard. Use when writing or reviewing Cache-Control, Expires, ETag or Vary headers, configuring a CDN or nginx proxy_cache, or debugging "users still get the old JS after a deploy", "the login page got cached", "another user's data showed up", "no-cache still caches", "the browser refetches every time". Also for Korean requests about 캐시 헤더, Cache-Control 설정, 배포 후에도 옛 파일이 나와요, 로그인 페이지가 캐시됐어요, CDN 캐시.
---

# HTTP caching

Cache-Control rarely does what its words suggest. `no-cache` lets every cache store the
response; it means "ask the origin before each reuse", and only `no-store` forbids storing. A
response with no Cache-Control at all is still cached: with a `Last-Modified` a month old,
browsers and CDNs may reuse it for three days without asking. `must-revalidate`, added "to be
safe", lets a shared cache store a response to a request with `Authorization`. `max-age=60`
behind a CDN that answers with `Age: 1200` is stale the moment the browser gets it. And the CDN
has rules of its own on top: CloudFront's default policy caches a `no-store` page for a second
with no cookie in the key, and Fastly ignores `no-store` altogether.

**Never decide what a cache does by reading the header. Run the response, and the request that
will reuse it, through `httpcache` for both kinds of cache (shared: CDN, reverse proxy; private:
the browser), check the rules of the cache actually in front of the site, and report what the
tool printed.**

## Tools, in order of preference

1. **MCP tool `http_cache_check` of the proofkit server** (`proofkit mcp`; the plugin
   registers it), if it is connected: arguments `request` (`method`, `headers`), `response`
   (`status`, `headers`), `cache` (`shared` or `private`) and `response_age_seconds`. It
   returns the same verdicts as the CLI below.
2. **`proofkit httpcache`** (same engine). If `proofkit` is not on `PATH` and `cargo` is,
   install it (one binary, no dependencies):

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   ```

   `proofkit httpcache [options] FILE` reads a response head as `curl -sI` prints it (or
   `-R 'Name: value'` per header, `-s STATUS`). `-H` and `-X` describe the request that
   fetched it; `--after N` asks about a repeat request N seconds later (`-N` for its
   headers); `--cache shared|private` (default both); `--compare` adds where npm
   `http-cache-semantics` 4.3.0 (used by got, cacheable-request and npm's own fetch) decides
   differently; `--expect` and `--json` for tests. Every line names its RFC clause. Its model
   of http-cache-semantics agrees with the library on all 6,036 recorded scenarios, and 59
   cases were replayed in Chromium 158's HTTP cache
   ([README](https://github.com/Perdume/proofworks/blob/main/crates/httpcache/README.md),
   [FINDINGS](https://github.com/Perdume/proofworks/blob/main/crates/httpcache/FINDINGS.md)).
   A standalone `httpcache` binary from an earlier install behaves the same.
3. **What the cache in front does differently**: [reference/cdns.md](reference/cdns.md)
   (Cloudflare, CloudFront, Fastly, Vercel, Netlify, nginx `proxy_cache`, Varnish, Chrome). The
   tool gives the standard's answer; that file says where each of them stores more or less.
4. **Nothing can run**: say plainly that the verdict is unverified, give the install command and
   the traps below that apply, and do not present a computed lifetime as fact.

## Procedure

### 1. Find every place a header is set, and every cache on the path

```console
$ grep -rnE 'Cache-Control|expires|proxy_cache|proxy_ignore_headers' deploy server | sort -t: -k1,1 -k2,2n
deploy/nginx.conf:1:proxy_cache_path /var/cache/nginx/app keys_zone=app:10m max_size=1g;
deploy/nginx.conf:13:        expires 1y;
deploy/nginx.conf:14:        add_header Cache-Control "public, immutable";
deploy/nginx.conf:18:        expires 7d;
deploy/nginx.conf:23:        proxy_cache app;
deploy/nginx.conf:24:        proxy_cache_valid 200 10m;
deploy/nginx.conf:25:        proxy_ignore_headers Set-Cookie Cache-Control;
server/app.js:5:  res.set("Cache-Control", "max-age=60, s-maxage=3600");
server/app.js:10:  res.set("Cache-Control", "no-cache");
server/app.js:15:  res.set("Cache-Control", "private, no-store");
server/app.js:20:  res.set("Cache-Control", "public, max-age=300");
```

Here nginx serves the build and proxies the app: `/assets/` gets `expires 1y` *and* an
`add_header`, `config.js` a week, `index.html` nothing at all, and `/account/` goes through an
nginx cache told to ignore the app's `Set-Cookie` and `Cache-Control`. Also look in
`vercel.json`, `_headers`, `netlify.toml`, `next.config.js` `headers()`, CDN cache rules, S3
object metadata, `.htaccess` (`ExpiresByType`, `Header set`), and framework calls
(`res.set`, `express.static({maxAge})`, `@cache_control`, `expires_in`, `CacheControl.maxAge`).

The caches between the server and the user: the **browser** (private), a **service worker** if
the site has one (it answers before the HTTP cache, whatever the headers say), the **CDN** and any
**reverse-proxy cache** (shared). Name the CDN from the response headers
([reference/cdns.md](reference/cdns.md) lists the tell-tale ones).

### 2. Get the heads the caches actually receive

```sh
curl -sI https://shop.example.com/ > headers/index.html.txt              # through the CDN
curl -sI -H 'Cookie: sid=…' https://shop.example.com/account/            # as a logged-in user
curl -s -D - -o /dev/null https://origin.internal/api/products           # a GET at the origin
```

Fetch through the CDN *and* at the origin: CDNs rewrite headers (Vercel strips `s-maxage`;
Cloudflare's Browser Cache TTL replaces a lower `max-age`), and the browser obeys the edge's copy.
Send the cookies or `Authorization` the real request carries. `curl -I` sends HEAD; a few servers
answer HEAD with other headers, so confirm with the GET form.

### 3. Ask both caches

```console
$ proofkit httpcache headers/index.html.txt; echo "exit=$?"
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
shared cache (CDN, proxy)
  store:     yes, storable because of a heuristically cacheable status [RFC 9111 §3]
  lifetime:  259200 s: no explicit freshness: 10% of Date - Last-Modified = 259200 s [RFC 9111 §4.2.2]
  age:       0 s at +0 s: fresh for 259200 s more
private cache (browser)
  store:     yes, storable because of a heuristically cacheable status [RFC 9111 §3]
  lifetime:  259200 s: no explicit freshness: 10% of Date - Last-Modified = 259200 s [RFC 9111 §4.2.2]
  age:       0 s at +0 s: fresh for 259200 s more
findings
  medium httpcache/heuristic-freshness: no max-age or Expires: caches may reuse this for 259200 s without asking (10% of the time since Last-Modified, RFC 9111 §4.2.2). Set max-age or no-cache explicitly
exit=0
```

`store` says whether the cache may keep the response and why; `lifetime` how long it is fresh and
where that number comes from; `age` how old it already is (an `Age` header from a CDN counts);
`findings` are lints with a severity. Exit status: 0, 1 with a finding at `--fail-on` (default
`high`) or a failed `--expect`, 2 for a usage error.

`index.html` has no `Cache-Control`, so the 10% heuristic applies: three days. Add `--after` to
see what the next visit does:

```console
$ proofkit httpcache headers/index.html.txt --cache private --after 86400
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
private cache (browser)
  store:     yes, storable because of a heuristically cacheable status [RFC 9111 §3]
  lifetime:  259200 s: no explicit freshness: 10% of Date - Last-Modified = 259200 s [RFC 9111 §4.2.2]
  age:       86400 s at +86400 s: fresh for 172800 s more
  repeat:    at +86400 s: served from cache (fresh)
             fresh: age 86400 s < lifetime 259200 s [RFC 9111 §4.2]
findings
  medium httpcache/heuristic-freshness: no max-age or Expires: caches may reuse this for 259200 s without asking (10% of the time since Last-Modified, RFC 9111 §4.2.2). Set max-age or no-cache explicitly
```

A day later the browser still takes the old `index.html` from its cache without asking, and that
page imports the previous build's hashed chunks.

### 4. Change the header, run it again, pin it in a test

```console
$ proofkit httpcache -R 'Cache-Control: no-cache' -R 'ETag: "6930f0a0-2a1"' --cache private --after 86400
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
private cache (browser)
  store:     yes, storable because of a heuristically cacheable status [RFC 9111 §3]
  lifetime:  0 s: no explicit freshness and no usable Last-Modified: lifetime 0 (stale at once) [RFC 9111 §4.2.2]
  age:       86400 s at +86400 s: stale by 86400 s
  repeat:    at +86400 s: revalidated with the origin before use
             the response says no-cache: every reuse needs validation [RFC 9111 §5.2.2.4]
             sends If-None-Match: "6930f0a0-2a1"
findings
  low    httpcache/no-cache-stores: no-cache does not keep the response out of caches: they store it and revalidate on every use (RFC 9111 §5.2.2.4). Use no-store to prevent storing
```

Every reuse is revalidated; with the `ETag`, an unchanged page costs a 304 and no body. The `low`
finding is a reminder, not a fault: for an entry page, storing and revalidating is the point.
`--expect` turns the verdict into a check (`stored`, `not-stored`, `fresh`, `stale`, `hit`,
`miss`, each optionally `shared:` or `private:`) for a test or CI step against the deployed site:

```console
$ proofkit httpcache headers/index.html.txt --cache private --after 60 --expect private:miss >/dev/null; echo "exit=$?"
exit=1
$ proofkit httpcache headers/account.txt --expect not-stored >/dev/null; echo "exit=$?"
exit=0
```

### 5. Check the cache in front

The tool answers for a cache that follows RFC 9111. Read the CDN's or proxy's row in
[reference/cdns.md](reference/cdns.md) before you promise anything about it. The ones that bite
most: CloudFront's minimum TTL beats `no-store`, `no-cache` and `private`; Fastly ignores
`no-store` and `no-cache` and caches responses to requests with `Authorization`; Cloudflare caches
by file extension and replaces a low `max-age` with its Browser Cache TTL; nginx with
`proxy_ignore_headers Set-Cookie` serves one user's session cookie to the next.

### 6. Report

For each response: the caches on the path, what `httpcache` says each may store and for how long
(quote the lines), what the CDN does differently (with the link), the header you propose with its
own verdict, and what a header change cannot undo: a browser keeps what it already stored until it
expires, and purging a CDN does not reach browsers. The way out of an already shipped long
`max-age` on a fixed URL is a new URL.

## Header recipes

| Response | `Cache-Control` | Notes |
|---|---|---|
| Files with a content hash in the name (`index-3f9c2b7e.js`, fonts, images) | `public, max-age=31536000, immutable` | Never put new content at an old URL. Keep the previous build's files online for a while after a deploy: open tabs still import them |
| HTML, `index.html`, `sw.js`, `manifest.json`, any URL whose content changes on deploy | `no-cache` | With an `ETag` or `Last-Modified`, so revalidation is a 304 |
| Public data that may be a little old (catalogue, prices shown to everyone) | `public, max-age=60, stale-while-revalidate=60` | Fresh 1 min, then served stale for up to 1 min while refreshing. For a longer CDN lifetime add `CDN-Cache-Control: max-age=300, stale-while-revalidate=60` (Fastly: `Surrogate-Control`), not `s-maxage` (trap below) |
| Anything per user: account pages, `/api/me`, pages after login | `private, no-store` | `private, no-cache` if a browser copy is fine. Never `public`, `s-maxage` or `must-revalidate` here |
| Responses that set a session cookie (login, logout) | `private, no-store` | Logout may add `Clear-Site-Data: "cache"` |
| A `301` or `308` you might still change | `max-age=3600` | Or use `302`/`307` until sure: Chrome keeps a `301` without freshness forever |

Check each one you propose for both caches, with the request it will meet:

```console
$ proofkit httpcache -R 'Cache-Control: public, max-age=60, stale-while-revalidate=60' --after 90
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
shared cache (CDN, proxy)
  store:     yes, storable because of public [RFC 9111 §3]
  lifetime:  60 s: max-age=60 [RFC 9111 §4.2.1]
  age:       90 s at +90 s: stale by 30 s
  repeat:    at +90 s: served from cache, stale; revalidated in the background
             stale: age 90 s >= lifetime 60 s [RFC 9111 §4.2]
             within stale-while-revalidate=60: served stale, revalidated in the background [RFC 5861 §3]
private cache (browser)
  store:     yes, storable because of public [RFC 9111 §3]
  lifetime:  60 s: max-age=60 [RFC 9111 §4.2.1]
  age:       90 s at +90 s: stale by 30 s
  repeat:    at +90 s: served from cache, stale; revalidated in the background
             stale: age 90 s >= lifetime 60 s [RFC 9111 §4.2]
             within stale-while-revalidate=60: served stale, revalidated in the background [RFC 5861 §3]
$ proofkit httpcache -R 'Cache-Control: private, no-store' -H 'Authorization: Bearer t'
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
shared cache (CDN, proxy)
  store:     no, the response says Cache-Control: no-store [RFC 9111 §5.2.2.5]
             also: Cache-Control: private keeps the response out of shared caches [RFC 9111 §5.2.2.7]
             also: the request has Authorization and the response has none of must-revalidate, public, s-maxage [RFC 9111 §3.5]
private cache (browser)
  store:     no, the response says Cache-Control: no-store [RFC 9111 §5.2.2.5]
```

`httpcache` reads `Cache-Control`, not the CDN-only fields (`CDN-Cache-Control`, RFC 9213;
`Surrogate-Control`; `Cloudflare-CDN-Cache-Control`). To check what such a field does at the edge,
pass its value as `Cache-Control` with `--cache shared`.

## Traps, each shown by running it

### `no-cache` stores; `no-store` does not

```console
$ proofkit httpcache headers/api-me.txt --after 30 --cache private
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
private cache (browser)
  store:     yes, storable because of a heuristically cacheable status [RFC 9111 §3]
  lifetime:  0 s: no explicit freshness and no usable Last-Modified: lifetime 0 (stale at once) [RFC 9111 §4.2.2]
  age:       30 s at +30 s: stale by 30 s
  repeat:    at +30 s: revalidated with the origin before use
             the response says no-cache: every reuse needs validation [RFC 9111 §5.2.2.4]
             sends If-None-Match: W/"9a-Tq2Yb0iF3nqk0dXx"
findings
  low    httpcache/no-cache-stores: no-cache does not keep the response out of caches: they store it and revalidate on every use (RFC 9111 §5.2.2.4). Use no-store to prevent storing
```

`no-cache` is right for an entry page and wrong for personal data that must not sit on disk.
For `/api/me`, also mind the request: with `Authorization`, an RFC shared cache refuses to store
it, but Fastly does not check `Authorization`, and ignores `no-cache` too. `private` is the
directive every shared cache in [reference/cdns.md](reference/cdns.md) obeys:

```console
$ proofkit httpcache headers/api-me.txt -H 'Authorization: Bearer t' --cache shared
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
shared cache (CDN, proxy)
  store:     no, the request has Authorization and the response has none of must-revalidate, public, s-maxage [RFC 9111 §3.5]
findings
  low    httpcache/no-cache-stores: no-cache does not keep the response out of caches: they store it and revalidate on every use (RFC 9111 §5.2.2.4). Use no-store to prevent storing
```

### `must-revalidate` and `public` open shared caches to `Authorization`

```console
$ proofkit httpcache -R 'Cache-Control: max-age=600, must-revalidate' -H 'Authorization: Bearer t' --cache shared; echo "exit=$?"
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
shared cache (CDN, proxy)
  store:     yes, Authorization in the request, but must-revalidate, public or s-maxage allows a shared cache to store it [RFC 9111 §3.5]
  lifetime:  600 s: max-age=600 [RFC 9111 §4.2.1]
  age:       0 s at +0 s: fresh for 600 s more
findings
  medium httpcache/authorized-shared: the request carries Authorization, and must-revalidate/public/s-maxage lets shared caches store the response for other users (RFC 9111 §3.5)
exit=0
```

`must-revalidate` only forbids serving the copy *stale*; with `Authorization` in the request it is
one of the three directives (with `public` and `s-maxage`) that *allow* a shared cache to store the
response at all (RFC 9111 §3.5).

### A response with `Set-Cookie` can be cached and its cookie handed out

```console
$ proofkit httpcache headers/login.txt --cache shared; echo "exit=$?"
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
shared cache (CDN, proxy)
  store:     yes, storable because of public [RFC 9111 §3]
  lifetime:  300 s: max-age=300 [RFC 9111 §4.2.1]
  age:       0 s at +0 s: fresh for 300 s more
findings
  high   httpcache/set-cookie-shared: a shared cache may store this response with its Set-Cookie and hand that cookie to other users (RFC 9111 §7.3); add private or no-store, or drop Set-Cookie
exit=1
```

RFC 9111 does not forbid storing `Set-Cookie`. Cloudflare, Fastly, nginx and Varnish refuse by
default; CloudFront caches the cookie with the object when the behavior forwards cookies, and
`proxy_ignore_headers Set-Cookie` turns nginx's protection off (`deploy/nginx.conf` above). A
login page also carries a CSRF token: `public` hands one token to everybody.

### `s-maxage` switches off `stale-while-revalidate` in shared caches

```console
$ proofkit httpcache -R 'Cache-Control: public, max-age=60, s-maxage=300, stale-while-revalidate=60' --cache shared --after 330
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
shared cache (CDN, proxy)
  store:     yes, storable because of public [RFC 9111 §3]
  lifetime:  300 s: s-maxage=300 (a shared cache uses it over max-age and Expires) [RFC 9111 §4.2.1]
  age:       330 s at +330 s: stale by 30 s
  repeat:    at +330 s: revalidated with the origin before use
             stale: age 330 s >= lifetime 300 s [RFC 9111 §4.2]
             s-maxage forbids serving it stale [RFC 9111 §4.2.4]
             no ETag or Last-Modified: the origin must send the full response
```

`s-maxage` implies `proxy-revalidate` (RFC 9111 §5.2.2.10), and no stale response may be served
against it (§4.2.4), so the shared cache waits for the origin. Cloudflare documents the same
("disables stale-while-revalidate"); Vercel and Netlify serve stale anyway and recommend
`s-maxage=1, stale-while-revalidate=59`. Behind an unknown or several CDNs, give the CDN its
lifetime in `CDN-Cache-Control` and leave `s-maxage` out.

### The `Age` a CDN adds counts against the browser's `max-age`

```console
$ proofkit httpcache headers/api-products.txt --after 30
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
shared cache (CDN, proxy)
  store:     yes, storable because of max-age [RFC 9111 §3]
  lifetime:  3600 s: s-maxage=3600 (a shared cache uses it over max-age and Expires) [RFC 9111 §4.2.1]
  age:       1230 s at +30 s (Age 1200): fresh for 2370 s more
  repeat:    at +30 s: served from cache (fresh)
             fresh: age 1230 s < lifetime 3600 s [RFC 9111 §4.2]
private cache (browser)
  store:     yes, storable because of max-age [RFC 9111 §3]
  lifetime:  60 s: max-age=60 [RFC 9111 §4.2.1]
  age:       1230 s at +30 s (Age 1200): stale by 1170 s
  repeat:    at +30 s: revalidated with the origin before use
             stale: age 1230 s >= lifetime 60 s [RFC 9111 §4.2]
             sends If-None-Match: W/"5c1-4bQ1cW2xM0r9u8yA"
```

The CDN kept the response for `s-maxage=3600` and says `Age: 1200`; the browser's `max-age=60` was
used up long before it arrived, so every request revalidates. Make the browser lifetime independent
of the CDN's (`CDN-Cache-Control` or `Surrogate-Control` for the edge, a short `max-age` for
browsers), or accept it.

### `max-age=0` is not `no-cache`

```console
$ proofkit httpcache -R 'Cache-Control: max-age=0' -R 'ETag: "a"' --cache private --after 5
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
private cache (browser)
  store:     yes, storable because of max-age [RFC 9111 §3]
  lifetime:  0 s: max-age=0 [RFC 9111 §4.2.1]
  age:       5 s at +5 s: stale by 5 s
  repeat:    at +5 s: revalidated with the origin before use
             stale: age 5 s >= lifetime 0 s [RFC 9111 §4.2]
             sends If-None-Match: "a"
findings
  low    httpcache/max-age-zero: max-age=0 alone still lets a disconnected cache serve the response stale (RFC 9111 §4.2.4); use no-cache (or add must-revalidate) to always revalidate
```

Both revalidate on a normal request, but a cache that cannot reach the origin may serve a
`max-age=0` response stale (RFC 9111 §4.2.4). `no-cache`, or `max-age=0, must-revalidate`,
forbids it.

### `private` and `s-maxage` together

```console
$ proofkit httpcache -R 'Cache-Control: private, s-maxage=600'
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
shared cache (CDN, proxy)
  store:     no, Cache-Control: private keeps the response out of shared caches [RFC 9111 §5.2.2.7]
private cache (browser)
  store:     yes, storable because of private (in a private cache) [RFC 9111 §3]
  lifetime:  0 s: no explicit freshness and no usable Last-Modified: lifetime 0 (stale at once) [RFC 9111 §4.2.2]
  age:       0 s at +0 s: stale by 0 s
findings
  low    httpcache/s-maxage-unused: s-maxage has no effect: private keeps the response out of the shared caches s-maxage is for
```

`private` wins for shared caches, so `s-maxage` is dead text; for the browser there is no lifetime
at all (it does not read `s-maxage`). Say which of the two was meant.

### Two `Cache-Control` fields, and `Expires` next to `max-age`

```console
$ proofkit httpcache 'headers/index-3f9c2b7e.js.txt' --cache private
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
private cache (browser)
  store:     yes, storable because of public [RFC 9111 §3]
  lifetime:  31536000 s: max-age=31536000 [RFC 9111 §4.2.1]
  age:       0 s at +0 s: fresh for 31536000 s more
findings
  low    httpcache/expires-ignored: Expires is ignored when max-age (or, in shared caches, s-maxage) is present (RFC 9111 §5.3)
```

nginx's `expires 1y` writes `Expires` and `Cache-Control: max-age=31536000`, and the `add_header`
adds a second `Cache-Control` field; caches read the two fields as one list. `Expires` is ignored
whenever `max-age` is present. This one works; `add_header Cache-Control "public, immutable"` on
its own (without `expires`) would leave `immutable` with no lifetime.

### `Vary: Cookie` makes one copy per user, or none

```console
$ proofkit httpcache -R 'Cache-Control: max-age=600' -R 'Vary: Cookie' -H 'Cookie: sid=a' --after 10 -N 'Cookie: sid=b' --cache shared
response 200 to GET, received Thu, 01 Jan 2026 00:00:00 GMT (no Date: times are relative)
shared cache (CDN, proxy)
  store:     yes, storable because of max-age [RFC 9111 §3]
  lifetime:  600 s: max-age=600 [RFC 9111 §4.2.1]
  age:       10 s at +10 s: fresh for 590 s more
  repeat:    at +10 s: forwarded to the origin (stored response unusable)
             Vary: cookie differs from the stored request [RFC 9111 §4.1]
```

A standard cache keeps a copy per cookie value, so every visitor misses. Cloudflare honours `Vary`
only through a Cache Rule and CloudFront keys on what its cache policy lists, so do not rely on
`Vary: Cookie` to keep users apart: mark per-user responses `private`.

### `Pragma: no-cache` in a response

```console
$ proofkit httpcache -R 'Pragma: no-cache' -R 'Date: Wed, 09 Dec 2026 10:00:00 GMT' -R 'Last-Modified: Mon, 09 Nov 2026 10:00:00 GMT' --cache private --compare --after 60
response 200 to GET, received Wed, 09 Dec 2026 10:00:00 GMT
private cache (browser)
  store:     yes, storable because of a heuristically cacheable status [RFC 9111 §3]
  lifetime:  259200 s: no explicit freshness: 10% of Date - Last-Modified = 259200 s [RFC 9111 §4.2.2]
  age:       60 s at +60 s: fresh for 259140 s more
  repeat:    at +60 s: served from cache (fresh)
             fresh: age 60 s < lifetime 259200 s [RFC 9111 §4.2]
  http-cache-semantics 4.3.0 differs: lifetime 0 s; repeat: validate
             because of no-cache-is-zero-lifetime [RFC 9111 §5.2.2.4]
             because of response-pragma [RFC 9111 §5.4]
findings
  medium httpcache/pragma-response: Pragma: no-cache has no defined meaning in a response (RFC 9111 §5.4); Chromium and http-cache-semantics honor it, RFC caches need Cache-Control: no-cache
  medium httpcache/heuristic-freshness: no max-age or Expires: caches may reuse this for 259200 s without asking (10% of the time since Last-Modified, RFC 9111 §4.2.2). Set max-age or no-cache explicitly
```

RFC 9111 gives `Pragma` no meaning in responses, so a standard cache applies the heuristic; Chrome
and http-cache-semantics treat it as `no-cache`, Chrome even next to `max-age=600`. Send
`Cache-Control: no-cache` and drop `Pragma`.

## Diagnosing the two common reports

**"Users still get the old version after a deploy."** In order: (1) the entry HTML's headers,
through the CDN (no `Cache-Control` means the heuristic, step 3); (2) un-hashed scripts and styles
with a long `max-age` (`config.js` above has a week); (3) the CDN's TTL rules and whether the deploy
purges it (Netlify does, CloudFront and Cloudflare do not unless told); (4) a service worker serving
a precached shell; (5) Cloudflare's Browser Cache TTL raising `max-age`. Fix the headers and purge
the CDN; browsers that already stored a long lifetime keep it.

**"A login or account page was cached" / "another user's data showed up".** (1) `httpcache` on that
response with the request's `Cookie` or `Authorization`, `--cache shared`: a high finding or a
`store: yes` is the bug; (2) the CDN's rules: CloudFront minimum TTL, Fastly ignoring `no-store`,
cookies missing from the cache key; (3) `Set-Cookie` cached with the object; (4) nginx or Varnish
configs that ignore headers or strip cookies. Fix: `private, no-store` on every per-user response,
a CDN behavior that bypasses the cache for those paths, then purge. The back button showing a page
after logout is the back/forward cache, not the HTTP cache: see the browser notes in
[reference/cdns.md](reference/cdns.md#browsers).
