# CDNs, reverse proxies and browsers: where they depart from RFC 9111

`httpcache` answers for an RFC 9111 cache. Real caches add their own rules on top, and several
of them store responses the standard says a shared cache must not, or ignore directives the
origin relies on. Find the cache in front of the site first (`curl -sI` shows it: `cf-cache-status`,
`x-cache: Hit from cloudfront`, `x-served-by: cache-…` (Fastly), `x-vercel-cache`,
`cache-status: "Netlify Edge"`, `x-cache-status` from an nginx config, `x-varnish`), then read
its row. Every statement here is from the vendor's documentation, linked, as of December 2026;
settings in the account (cache rules, TTL overrides) beat all of it, so ask for them.

## The same question, six caches

| | RFC 9111 | Cloudflare | CloudFront | Fastly | nginx `proxy_cache` | Varnish built-in VCL |
|---|---|---|---|---|---|---|
| `no-store` | not stored | not stored | **stored for the minimum TTL when it is above 0** (managed CachingOptimized: 1 s) | **ignored** | not stored | not stored |
| `no-cache` | stored, revalidated before every use | stored, always revalidated | stored for the minimum TTL when it is above 0 | **ignored** | not stored | not stored |
| `private` | not stored by a shared cache | not stored | stored for the minimum TTL when it is above 0 | not stored (pass) | not stored | not stored |
| `Set-Cookie` in the response | may be stored (RFC 9111 does not forbid it) | not cached | **cached with the object and replayed on every hit** when the behavior forwards cookies; stripped when it does not | not cached (pass) | not cached | not cached |
| request with `Authorization` | stored only with `public`, `s-maxage` or `must-revalidate` | same as RFC | stripped from GET and HEAD unless the cache policy puts it in the key | **does not prevent caching** | not in the default key | not served from cache |
| request with `Cookie` | no effect | no effect | not in the key unless the policy says so | no effect | not in the default key | not served from cache |
| no freshness headers | heuristic (step 3 of SKILL.md) | cached by file extension only; HTML and JSON not cached | default TTL (CachingOptimized: 24 h) | service fallback TTL | `proxy_cache_valid`, else not cached | `default_ttl` |
| `s-maxage` | beats `max-age` | beats `max-age`; an Edge TTL cache rule beats both | beats `max-age`; clamped to min and max TTL | `Surrogate-Control` beats it | honoured | honoured |
| `Vary` | part of the key | **opt-in per Cache Rule** (since September 2026); `Vary: *` bypasses | not the key: the cache policy lists the headers | honoured | honoured (1.7.7+), `Vary: *` not cached | honoured, `Vary: *` not cached |

## Cloudflare

- **What is cached at all**: by file extension, not by content type. "The Cloudflare CDN does not
  cache HTML or JSON by default"; a Cache Rule ("eligible for cache") changes that.
  [Default cache behavior](https://developers.cloudflare.com/cache/concepts/default-cache-behavior)
- **Never answered from the edge without the origin**: `private` and `no-store` are not stored,
  `no-cache` and `max-age=0` are revalidated on every request, and a response with `Set-Cookie`
  is not cached. Requests with `Authorization` are cached only with `public`, `s-maxage` or
  `must-revalidate`, as in RFC 9111.
  [Origin Cache Control](https://developers.cloudflare.com/cache/concepts/cache-control/)
- **`s-maxage`** overrides `max-age` at the edge, and an *Edge Cache TTL* cache rule overrides
  `s-maxage`. `immutable` is passed to browsers and ignored by the edge.
- **Browser Cache TTL** (zone setting or cache rule) *replaces* the `max-age` the browser sees
  when the origin's value is lower or missing, unless it is set to "Respect Existing Headers".
  A site that sends `max-age=0` for HTML can still be cached in browsers for hours this way.
  Purging Cloudflare "does not affect assets cached in a visitor's browser."
  [Browser Cache TTL](https://developers.cloudflare.com/cache/how-to/edge-browser-cache-ttl/set-browser-ttl/)
- **Targeted fields**: `CDN-Cache-Control` and `Cloudflare-CDN-Cache-Control` (RFC 9213) apply
  to the edge only. [CDN-Cache-Control](https://developers.cloudflare.com/cache/concepts/cdn-cache-control/)
- **`Vary`**: honoured only through a Cache Rule's Vary setting (opt-in, all plans, announced
  22 September 2026); `Vary: *` always bypasses. Without the rule, do not rely on `Vary: Cookie`
  to separate users. [Vary](https://developers.cloudflare.com/cache/concepts/vary/),
  [announcement](https://blog.cloudflare.com/vary-support/)

## Amazon CloudFront

- **Minimum TTL above 0 overrides the origin**: "CloudFront will cache content for at least the
  duration specified in the cache policy's minimum TTL, even if the `Cache-Control: no-cache`,
  `no-store`, or `private` directives are present in the origin headers." The managed
  **CachingOptimized** policy has minimum 1 s, default 86,400 s, maximum 31,536,000 s and keeps no
  cookies, headers or query strings in the key, so a per-user `no-store` page behind it is shared
  between users for a second at a time. Use **CachingDisabled** or
  **UseOriginCacheControlHeaders** (minimum 0) for dynamic paths.
  [Cache policies](https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/cache-key-understand-cache-policy.html),
  [managed policies](https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/using-managed-cache-policies.html)
- **Default TTL** applies only when the origin sends neither `Cache-Control` nor `Expires`;
  **maximum TTL** caps what the origin asks for.
- **`Set-Cookie`**: when the behavior forwards cookies (all or a list; UseOriginCacheControlHeaders
  forwards all), CloudFront "caches the `Set-Cookie` headers with the object returned from the
  origin, and sends those `Set-Cookie` headers to viewers on all cache hits". The first visitor
  without cookies gets a session cookie, and so does every other visitor without cookies, the same
  one. AWS's fix is `Cache-Control: no-cache="Set-Cookie"` on such responses; better, do not cache
  a response that sets a session. When cookies are not forwarded, CloudFront strips `Set-Cookie`.
  [Cookies](https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/Cookies.html)

## Fastly

- **Order**: `Surrogate-Control: max-age`, then `Cache-Control: s-maxage`, then `max-age`, then
  `Expires`; without any, the service's fallback TTL.
  [Cache freshness](https://www.fastly.com/documentation/guides/concepts/cache/cache-freshness/)
- **Ignored**: "Directives ignored by Fastly include, but are not limited to,
  `Cache-Control: no-cache`, `Cache-Control: no-store`." Only `private` (and `Set-Cookie`) make
  Fastly pass. Send `private, no-store` for content that must not be cached anywhere.
  [Cache control headers](https://www.fastly.com/documentation/guides/full-site-delivery/caching/about-cache-control-headers/)
- **`Authorization`**: "The existence of the `Authorization` header in the request does not
  prevent a response from being cached." Pass such requests in VCL (`return(pass)` in
  `vcl_recv`) or mark the responses `private`.

## Vercel

- **Default** `Cache-Control: public, max-age=0, must-revalidate`. `private` keeps a response out
  of Vercel's CDN.
- **Stripped**: when `Cache-Control` is the only cache header, Vercel consumes `s-maxage`,
  `stale-while-revalidate` and `stale-if-error` and the browser receives
  `public, max-age=0, must-revalidate`. So `curl` against Vercel does not show the header the
  function sent; read the code or `x-vercel-cache` (`MISS`, `HIT`, `STALE`).
- **Priority**: `Vercel-CDN-Cache-Control` > `CDN-Cache-Control` > `Cache-Control`; a function's
  header beats `vercel.json` and `next.config.js`. `proxy-revalidate` is not supported, a request
  `Pragma: no-cache` changes nothing, and a `Vary` on `Cookie` is not cacheable.
  [Cache-Control headers](https://vercel.com/docs/caching/cache-control-headers)

## Netlify

- **Static files** are cached at the edge and invalidated by every deploy; browsers get
  `Cache-Control: public, max-age=0, must-revalidate`, and Netlify ignores a shorter `max-age`
  for static files. Functions, edge functions and proxies are not cached unless they send headers.
- **Priority**: `Netlify-CDN-Cache-Control` > `CDN-Cache-Control` > `Cache-Control`; the last two
  are passed downstream. `Vary` is honoured; `Netlify-Vary` adds query, cookie, country and
  language keys. Basic auth on any page disables caching for the whole site.
- **Debug** with `Cache-Status` (RFC 9211): `"Netlify Edge"; hit`, `fwd=miss`, `fwd=stale`.
  [Caching overview](https://docs.netlify.com/build/caching/caching-overview/)

## nginx `proxy_cache`

- **Priority**: `X-Accel-Expires`, then `Expires` or `Cache-Control`, then `proxy_cache_valid`.
  A response with `Set-Cookie` or `Vary: *` is not cached; another `Vary` adds the named request
  headers to the key (1.7.7+). A `Cache-Control` value *containing* `no-cache`, `no-store` or
  `private` anywhere is not cached; otherwise `s-maxage`, then `max-age`, then
  `stale-while-revalidate` and `stale-if-error` are read
  ([source](https://github.com/nginx/nginx/blob/master/src/http/ngx_http_upstream.c), function
  `ngx_http_upstream_process_cache_control`).
- **`proxy_ignore_headers Set-Cookie Cache-Control`** turns all of that off; with it, a login
  response and its session cookie are served to the next visitor. The default key
  `$scheme$proxy_host$request_uri` has no cookie and no `Authorization` in it.
  [ngx_http_proxy_module](https://nginx.org/en/docs/http/ngx_http_proxy_module.html#proxy_cache_valid)
- `expires 1y;` writes both `Expires` and `Cache-Control: max-age=31536000`; an extra
  `add_header Cache-Control ...` adds a *second* `Cache-Control` field, and caches combine the two.

## Varnish (built-in VCL)

Requests with `Cookie` or `Authorization`, and methods other than GET and HEAD, are passed.
Responses with `Set-Cookie`, `Surrogate-Control: no-store`, `Cache-Control` containing
`no-cache`, `no-store` or `private`, `Vary: *`, or a TTL of zero or less become hit-for-miss.
Most sites override `vcl_recv` to strip cookies, which removes the first protection.
[Built-in VCL behavior](https://docs.varnish-software.com/book/http/varnish-built-in-vcl-behavior/)

## Browsers

- **Chrome's HTTP cache** follows RFC 9111 apart from these
  ([`GetFreshnessLifetimes`](https://source.chromium.org/chromium/chromium/src/+/main:net/http/http_response_headers.cc);
  replayed in Chromium 158 in httpcache's
  [FINDINGS](https://github.com/Perdume/proofworks/blob/main/crates/httpcache/FINDINGS.md#chromium-158)):
  `Pragma: no-cache` in a *response* counts as `no-cache`, even next to `max-age=600` (RFC 9111
  gives it no meaning); the 10% heuristic applies only to 200, 203 and 206 without
  `must-revalidate` (RFC 9111 allows it for 404 and others too); a 300, 301, 308 or 410 without
  explicit freshness is fresh *forever*, so a wrong permanent redirect stays in visitors'
  browsers until they clear the cache; an `Expires` with `+0000` or in ISO 8601 is read as a
  date (RFC 9111: an invalid date means already expired); `max-age="600"` in quotes is not read.
  `proofkit httpcache --compare` shows the `Pragma` difference for http-cache-semantics, which shares it.
- **Purging a CDN does not reach browsers.** What a browser stored with `max-age=N` stays until it
  expires or the user clears it; the only fix for an already shipped long `max-age` on a fixed URL
  is a new URL (a content hash in the file name).
- **Back/forward cache**: Chrome restores pages sent with `Cache-Control: no-store` from the
  back/forward cache since its rollout to all users in March and April 2025, for up to 3 minutes,
  unless cookies changed (logging out changes them) or the page used WebSocket, WebTransport or
  WebRTC. [bfcache for no-store](https://developer.chrome.com/docs/web-platform/bfcache-ccns)
- **Logging out**: `Clear-Site-Data: "cache"` on the logout response tells the browser to drop
  the site's HTTP cache.
  [MDN](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Clear-Site-Data)
- **Service workers** answer before the HTTP cache. A precached `index.html` stays until the new
  worker activates, whatever the headers say; check DevTools > Application > Service workers.
