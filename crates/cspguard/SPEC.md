# What cspguard implements

The model is Chromium 158 (`services/network/public/cpp/content_security_policy/`
for parsing and the browser-side matcher, `third_party/blink/renderer/core/frame/csp/`
for the renderer checks), checked case by case against the running browser
(README, "Checked against Chromium"). Where Chromium departs from the CSP Level 3
text (W3C Working Draft, `https://w3c.github.io/webappsec-csp/`), this file says
so; the engine follows Chromium.

## Parsing (`policy`, `source`)

1. A header value is split on commas into policies; empty pieces are skipped.
   **Chromium also splits `<meta>` content on commas** (CSP3 parses it as one
   policy), so `<meta content="img-src 'none', script-src 'none'">` makes two.
2. A policy is split on `;`. The directive name runs to the first CSP whitespace
   (tab, LF, FF, CR, space) and is matched ASCII case-insensitively. A name with
   characters other than `A-Z a-z 0-9 -` is dropped, an unknown one is dropped,
   a repeated one is dropped (the first wins). A value with characters outside
   printable ASCII (other than CSP whitespace), or with `,` or `;`, drops the
   directive (Chromium-specific; CSP3 has no such check).
3. Report-only policies ignore `sandbox` and `upgrade-insecure-requests`;
   `<meta>` ignores `frame-ancestors`, `report-uri` and `sandbox`.
4. Source lists: a value that is exactly `'none'` is empty; `'none'` next to
   other expressions is ignored. Keywords are case-insensitive. `x:` alone is a
   scheme-source even when `x` looks like a host (`a.test:`). A host is `*`,
   `*.` + labels, or labels of `A-Z a-z 0-9 -` (a trailing dot is kept and then
   matches nothing). A port is `*` or decimal digits up to 2^31-1, leading zeros
   allowed; a port above 65535 parses but matches no URL. A path must start
   with `/`; `?` or `#` and what follows are cut, with a warning. Paths are
   percent-decoded (UTF-8, else byte by byte) before comparison.
5. Nonces: `'nonce-` + 1 or more of `A-Z a-z 0-9 + / - _` + up to two `=`.
   Hashes: `'sha256-`, `'sha384-`, `'sha512-` (and `'sha-256-` etc.); the value
   may be base64 or base64url, padding optional; hashes compare by the decoded
   bytes, so `'sha256-...='` and its base64url form without padding are the
   same hash. `'url-sha256-...'` and `'eval-sha256-...'` parse but do nothing
   (behind an experimental flag). `'inline-speculation-rules'` only counts in
   `script-src` and `script-src-elem`; `frame-ancestors` takes no keywords but
   `'self'` and `'none'`.

## Which directive decides

| effective directive | fallback |
|---|---|
| `script-src-elem`, `script-src-attr` | `script-src`, `default-src` |
| `style-src-elem`, `style-src-attr` | `style-src`, `default-src` |
| `worker-src` | `child-src`, `script-src`, `default-src` |
| `frame-src` | `child-src`, `default-src` |
| `fenced-frame-src` | `frame-src`, `child-src`, `default-src` |
| `connect-src`, `font-src`, `img-src`, `manifest-src`, `media-src`, `object-src` | `default-src` |
| `base-uri`, `form-action`, `frame-ancestors` | none |

The effective directive (what `securitypolicyviolation`'s `effectiveDirective`
says) is the first column; the operative directive is the first one of the row
that the policy has. Each policy decides on its own; a load goes ahead when no
enforced policy blocks it, and every policy that does not allow it reports.

## Matching (`matching`)

Chromium has two matchers. The renderer (Blink) checks subresources, workers,
`base-uri` and `form-action`; the network service checks frame navigations and
`frame-ancestors`. Both:

- `*` matches URLs whose scheme is http, https, ws or wss, or the page's own
  scheme. (Not `data:`, `blob:`, `filesystem:`.)
- A scheme-less expression takes the page's scheme. `http:` also matches
  https URLs and `ws:` wss URLs (upgrades); `http://host` matches
  `https://host`.
- `*.example.com` matches subdomains only. IP literals match themselves
  (CSP3 says IP host-sources should not match; Chromium does).
- No port means the scheme's default port. An http source on port 80 (or no
  port) also matches https on 443.
- After a redirect, paths are not compared.

Where they differ: the renderer lets `http://host:443` match
`https://host/` and lets `'self'` on `http://host:8000` match
`https://host:8000`; the network service does neither. `'self'` never
matches `blob:`, `data:` or `filesystem:` URLs.

## Requests (`Page::check_request`, `check_fetch`, `check_object_document`)

- `upgrade-insecure-requests` (enforced only) turns http into https and ws
  into wss, except for `localhost`, `*.localhost`, `127.*`, `[::1]`, and not
  for `<base>` or form targets.
- **Which URL a policy sees depends on the load** (the CSP3 text checks the
  request once, after the upgrade):
  - subresources (scripts, styles, images, fonts, workers,
    `XMLHttpRequest`, `EventSource`, `<object>` images): report-only policies
    see the URL as written, enforced policies the upgraded URL (Blink checks
    report-only policies in `ResourceFetcher::PrepareRequest`, before the
    upgrade, and enforced ones in `CanRequest`, after it);
  - WebSocket handshakes: every policy sees the upgraded URL;
  - `fetch()` and `sendBeacon()` (`check_fetch`): every policy sees the URL as
    written first (FetchManager), which can block outright, so `connect-src
    https://api.example` blocks `fetch("http://api.example/")` even with
    `upgrade-insecure-requests`; then the enforced policies see the upgraded
    URL. `<audio>`/`<video>` are checked the same way (`check_request` does
    it for media);
  - frame navigations: report-only policies see the URL as written,
    enforced policies the upgraded URL, and when the navigation goes ahead
    report-only policies see the upgraded URL as well.
- An `<object>` or `<embed>` that shows a document (HTML, SVG, plain text;
  `check_object_document`) is checked twice: `object-src` against the URL as
  written (every policy, no upgrade), then, as a nested frame, `frame-src`
  (falling back to `child-src`, `default-src`) like an `<iframe>`, after the
  upgrade and again after a redirect; `object-src` is not checked again after
  a redirect. An `<object>` image is a subresource.
- `<object>`/`<embed>` with an `about:` URL, and frames with an `about:` URL,
  are not checked (`about:blank` commits without a request).
- `worker-src` (after fallback) with `'strict-dynamic'` allows every worker.
- Scripts and stylesheets with a matching nonce are allowed. A script inserted
  by another script is allowed by `'strict-dynamic'`. A script whose
  `integrity` lists only hashes that are all in the source list is allowed.
- With `'strict-dynamic'`, host-sources, `'self'` and `*` no longer allow
  scripts (`script-src-elem`) or workers.

## Inline code (`Page::check_inline`)

In this order: a hash of the content (for event handlers, style attributes and
`javascript:` URLs only with `'unsafe-hashes'`; for `javascript:` URLs the whole
URL is hashed); the nonce of `<script>`/`<style>`; `'strict-dynamic'` for a
`<script>` inserted by script; then `'unsafe-inline'`, which is ignored when the
list has a nonce or a hash, and, in a script directive, when it has
`'strict-dynamic'`. **Chromium counts `default-src` as a script directive here**,
so `default-src 'unsafe-inline' 'strict-dynamic'` also blocks inline styles
(CSP3 would allow them). A nonce counts only on an element without `<script`,
`<style` or `<link` in an attribute name or value and without duplicate
attributes (Chromium's dangling-markup guard).

## Eval and WebAssembly (`Page::check_eval`)

For `eval()` of a plain string, Trusted Types come first: every policy with
`require-trusted-types-for 'script'` reports a violation of that directive, and
if one is enforced the string is rejected before `script-src` is consulted.
Then `script-src` (after fallback to `default-src`) needs `'unsafe-eval'`; with
Trusted Types enforced, `'trusted-types-eval'` also allows a string that passed
the Trusted Types check (`EvalKind::TrustedScript`). WebAssembly needs
`'unsafe-eval'` or `'wasm-unsafe-eval'` (`'wasm-eval'` is for extensions).

## Reporting details the oracle relies on

These are about events, not decisions, and are handled in `tests/oracle.rs`:

- When a `fetch()` or a frame navigation goes ahead, Chromium checks it twice
  on the way, so each report-only violation is dispatched twice.
- A blocked `eval()` logs no console message (the `EvalError` carries it).
- A framed document that `frame-ancestors` blocks never commits, so nothing
  logs its parse warnings, and no `securitypolicyviolation` event reaches a
  page; only the console message names the directive.

## Not modelled

Sandbox flags, Trusted Types policies (only whether they are required),
`report-to` delivery, `navigate-to` (removed from Chromium), mixed content,
CORS and SRI checks of the response, fenced frames' extra rules, and
extension pages' `'wasm-eval'`.
