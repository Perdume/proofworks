---
name: parser-mismatch-review
description: Reviews code where one component checks untrusted input and another component parses the same input again, and proves each mismatch by running proofkit (plus multiguard for multipart uploads and tarsync for tar archives) on the real value and on hostile variants instead of reasoning about how parsers behave. Covers SSRF filters and URL allow-lists, redirect targets, IP deny-lists, IDNA domains, query strings and duplicate parameters, cookies, Content-Type charsets, JSON signatures, big numbers and duplicate keys, base64 and hex tokens, numeric limits, upload filenames, and tar extraction. Use for a security review or PR review of such code, or when the user asks "can this allow-list be bypassed", "is this SSRF check safe", "open redirect", "parser differential", "HTTP parameter pollution", "cookie tossing", "path traversal in upload filename", "tar slip". Also for Korean requests about 파서 불일치, SSRF 우회, 허용목록 우회, 오픈 리다이렉트, 업로드 파일명 검증, 압축 해제 검증.
---

# Parser mismatch review

A check is only as good as its agreement with the code that acts afterwards. When a filter
reads a value with one parser and the request, the file write or the business logic reads it
with another, an attacker looks for the input the two read differently:

- `http://127.0.0.1:80\@example.com/` is `example.com` to Python's `urllib.parse` and
  `127.0.0.1` to `requests` and to every browser;
- `0177.0.0.1` is "not an IP address" to Python's `ipaddress` and `127.0.0.1` to
  `getaddrinfo`, so to `connect()`, curl and `requests`;
- `session=abc; session=evil` is `abc` to Go, Express and PHP and `evil` to Django;
- `aGk=aGk=` is `hi` to Node, other bytes to PHP, and an error to Python.

**Never decide from memory how a parser reads a hostile value, and never call a check safe
because it looks strict.** Run the value through the readers, then report what they printed.

## Tools, in order of preference

1. **The proofkit MCP server**, if it is connected (Claude Code:
   `claude mcp add proofkit -- proofkit mcp`). `check_value` takes `{"kind", "value"}`, one
   value per call, and returns the same verdict, `findings`, `readings` (`reader`,
   `result`) and `canonical` as `proofkit check --json`; `canonical_form` and
   `explain_rule` mirror `canon` and `explain`. The value travels in JSON, so a backslash
   is written `\\`. `proofkit mcp call` prints what the tool returns:

   ```console
   $ proofkit mcp call check_value '{"kind":"url","value":"http://127.0.0.1:80\\@example.com/"}' | grep -A1 -E '"reader": "Python (urllib\.parse|requests)'
         "reader": "Python urllib.parse",
         "result": "example.com port 80 (userinfo)"
   --
         "reader": "Python requests connects to",
         "result": "127.0.0.1 port 80"
   ```

   The devfacts MCP server does not carry these checks, and there is no MCP tool for
   multipart bodies or tar archives yet.
2. **The `proofkit` CLI**, and for request bodies and archives `multiguard` and `tarsync`.
   Each is one binary without dependencies. If one is missing and `cargo` is available:

   ```sh
   cargo install --git https://github.com/Perdume/proofworks proofkit
   cargo install --git https://github.com/Perdume/proofworks multiguard
   cargo install --git https://github.com/Perdume/proofworks tarsync
   ```

   `proofkit check <kind> [--json] [--lines] VALUE...` shows who reads what;
   `proofkit explain <rule>` explains a finding; `proofkit canon <form> TEXT` gives the
   spelling every reader agrees on; `proofkit list` lists kinds, forms and rules.
   `multiguard verify -b BOUNDARY FILE` and `tarsync verify FILE` accept a body or an
   archive only if every parser they model reads it the same way. When the input is a
   file that two programs read (a `.env` read by python-dotenv and by Node, a Dockerfile
   read by `docker build` and by a scanner, Terraform read by Terraform and by Checkov),
   `proofkit scan FILE` (MCP: `scan_files`, `scan_text`) makes the same comparison with
   file and line.
3. **None is available**: say plainly that the readings are unverified, give the install
   lines, name the trap below that applies, and offer the hostile inputs as test cases for
   the user to run against their real stack. Do not present a guess as a finding.

## Procedure

### 1. Find the pairs: where is the input read twice?

List the places where untrusted input is checked and the places where it is used. A pair
is one **check** (allow-list, deny-list, signature, size limit, "is it safe") and one **use**
(the HTTP client, the browser following a redirect, the file write, the business logic) that
parse the same text separately.

```console
$ grep -rnE 'urlsplit\(|urlparse\(|new URL\(|url\.Parse\(|ip_address\(|ParseIP\(|requests\.(get|post)\(|urlopen\(|fetch\(|http\.Get\(|Location|\.filename|tarfile\.open\(|extractall\(|"tar"|json\.loads\(|JSON\.parse\(|b64decode\(|[Cc]ookie' app | sort -t: -k1,1 -k2,2n
app/login.py:6:    parts = urlsplit(target)
app/login.py:9:    return target  # becomes the Location header of a 302
app/plugins.py:7:    with tarfile.open(bundle) as tar:
app/plugins.py:11:    subprocess.run(["tar", "-xzf", bundle, "-C", dest], check=True)
app/preview.py:10:    host = urlsplit(url).hostname
app/preview.py:13:    return requests.get(url, timeout=5).content
app/uploads.py:12:    path = os.path.join(UPLOAD_DIR, file.filename)
app/webhooks.py:10:        return not ipaddress.ip_address(host).is_global
app/webhooks.py:16:    if is_internal(urlsplit(url).hostname or ""):
app/webhooks.py:18:    requests.post(url, json=event, timeout=5)
```

Here: `preview.py` checks with `urlsplit` and fetches with `requests`; `webhooks.py` checks
with `ipaddress` and connects with `requests` (which resolves with `getaddrinfo`);
`login.py` checks with `urlsplit` and lets the browser parse the `Location`; `uploads.py`
trusts the filename the multipart parser hands over; `plugins.py` checks names with
`tarfile` and extracts with `tar`. The two readers may also sit in different services: a
proxy or WAF and the application, a signer and a consumer, a gateway in Go and a backend in
Python. Follow the value across the boundary.

Which kind each call belongs to, which `proofkit` reader row stands for it, and the hostile
variants to try are in [reference/kinds.md](reference/kinds.md). Multipart bodies and tar
archives are in [reference/uploads-and-archives.md](reference/uploads-and-archives.md).

### 2. Run the real value and its variants, keep your two rows

Start with the value from the bug report, test or log if there is one, then add the hostile
variants for that kind, with the allowed host and the internal target of *this* code in
them. `proofkit check` takes several values; keep the verdict line and the rows of your two
readers:

```console
$ proofkit check url \
    'http://127.0.0.1:80\@example.com/' \
    'http://127.0.0.1#@example.com/' \
    'http://example.com@127.0.0.1/' \
    | grep -E '^(OK|DIVERGENT|REJECTED) |^    Python (urllib\.parse|requests) '
DIVERGENT  url  http://127.0.0.1:80\@example.com/
    Python urllib.parse              example.com port 80 (userinfo)
    Python requests connects to      127.0.0.1 port 80
OK  url  http://127.0.0.1#@example.com/
    Python urllib.parse              127.0.0.1 port 80
    Python requests connects to      127.0.0.1 port 80
OK  url  http://example.com@127.0.0.1/
    Python urllib.parse              127.0.0.1 port 80 (userinfo)
    Python requests connects to      127.0.0.1 port 80 (userinfo)
```

The first value passes `preview.py`'s allow-list (`urlsplit` says `example.com`) and
`requests` connects to `127.0.0.1`: that is the finding. The other two are classic payloads
that do **not** split these readers, so they are not findings here. Use `--lines` to read
values from a file, one per line, and `--json` for one object per value (keys: `input`,
`ok`, `verdict`, `summary`, `findings[].rule`, `readings[].reader`, `readings[].result`,
`canonical`). Exit status: 0 all agree, 1 a divergence or a rejection, 2 usage error.

### 3. Decide whether the split is between *your* two readers

A `DIVERGENT` verdict is a finding for this code only when the check and the use fall on
different sides of the split, in the direction that matters: for an allow-list, the check
sees an allowed value and the use acts on another one; for a deny-list, the check sees
nothing bad and the use reaches the denied target; for a signature, the verifier and the
consumer read different data. A split between two readers the code does not use is not a
finding; mention it only if the code is a library that others will pair with anything.

Treat a parse **error** in the check as part of the split: code that skips a value it cannot
parse ("not a URL, nothing to check", `except ValueError: return False`) fails open.

### 4. Know what an `OK` does not prove

- `OK` means the **listed** readers agree. If your check or your use is a parser proofkit
  does not list (a regular expression, `startswith`, `httpx`, Java's `URI`, a hand-written
  splitter), its reading is not covered: say so, and test that code directly with the same
  variants.
- proofkit compares parsers. It cannot see logic errors: `https://example.com.evil.com/` is
  `OK` because everyone agrees the host is `example.com.evil.com`; a check written as
  `host.endswith("example.com")` still lets it through.
- It does not resolve DNS. A host name that every parser reads the same way can still
  resolve to an internal address, or to a different one at connect time than at check time.
  For SSRF, resolve once, check the address, and connect to that address.

### 5. Report

One entry per finding:

- **Where**: the check (`file:line`) and the use (`file:line`), and the readers behind them.
- **Input**: the exact value, quoted so it can be pasted, and the command that shows it
  (`proofkit check url 'http://127.0.0.1:80\@example.com/'`).
- **What each side reads**: the two rows from step 2, verbatim.
- **Impact** in one sentence (the request reaches `127.0.0.1`; the field the WAF never saw
  becomes `role=admin`), and the rule id with its `proofkit explain` text when it helps.

Lead with the findings, then the variants that were tried and did **not** split the two
readers, so the reader can see what was covered.

### 6. Fix, then run the same values again

In order of preference:

1. **Parse once, decide on the parsed result, and hand that result to the use.** Check the
   host the HTTP client will connect to, not the host of a second parse; pass the parsed
   object, not the original string. For SSRF: resolve, check the address, connect to it.
2. **Use the same parser on both sides** when they are separate services: the same library
   and version, or a shared normalizer in front of both.
3. **Reject what the readers do not agree on, and pass on the canonical spelling.**
   `proofkit canon` gives the form every listed reader reads the same way:

   ```console
   $ proofkit canon url 'http://127.0.0.1:80\@example.com/'
   http://127.0.0.1/@example.com/
   $ proofkit check url 'http://127.0.0.1/@example.com/' | head -1
   OK  url  http://127.0.0.1/@example.com/
   ```

   The canonical form makes the real target visible (`127.0.0.1`), so the allow-list then
   refuses it.

Re-run the step 2 values against the fixed code, and add every value that split the readers
as a regression test of the check.

## Traps, each shown by running it

### An IP deny-list that treats "not an IP address" as a host name

`webhooks.py` asks `ipaddress` whether the host is internal and lets `ValueError` mean "a
name, fine". The C library reads several spellings as addresses that `ipaddress` refuses:

```console
$ proofkit check ip 0177.0.0.1 2130706433 127.1 0x7f.1 '①②⑦.0.0.1' 127.0.0.1. | grep -E '^(OK|DIVERGENT|REJECTED) |^    (Python ipaddress|glibc getaddrinfo)'
DIVERGENT  ip  0177.0.0.1
    Python ipaddress, Go netip (strict)   not an IP address
    glibc getaddrinfo (connect, curl)     dials 127.0.0.1
DIVERGENT  ip  2130706433
    Python ipaddress, Go netip (strict)   not an IP address
    glibc getaddrinfo (connect, curl)     dials 127.0.0.1
DIVERGENT  ip  127.1
    Python ipaddress, Go netip (strict)   not an IP address
    glibc getaddrinfo (connect, curl)     dials 127.0.0.1
DIVERGENT  ip  0x7f.1
    Python ipaddress, Go netip (strict)   not an IP address
    glibc getaddrinfo (connect, curl)     dials 127.0.0.1
DIVERGENT  ip  ①②⑦.0.0.1
    Python ipaddress, Go netip (strict)   not an IP address
    glibc getaddrinfo (connect, curl)     asks DNS for the name
DIVERGENT  ip  127.0.0.1.
    Python ipaddress, Go netip (strict)   not an IP address
    glibc getaddrinfo (connect, curl)     asks DNS for the name
```

`requests` hands the host string to `getaddrinfo` unchanged, so the first four reach
`127.0.0.1` through `requests.post`. The last two reach it only where a WHATWG URL parser (a
browser, Node) reads the host; for this Python code `requests` refuses `①②⑦.0.0.1` and
`getaddrinfo` looks `127.0.0.1.` up in DNS. That is why the rows matter more than the verdict,
and why a URL that flows into a client gets both checks: `check url` for the host the client
extracts, `check ip` for the address that host string dials.

### A redirect check that only looks at the host

`login.py` accepts any target without a host. Browsers read more targets as "has a host"
than `urlsplit` does:

```console
$ proofkit check url 'https:/\evil.example/' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (WHATWG|Python urllib\.parse) '
DIVERGENT  url  https:/\evil.example/
    WHATWG (browsers, fetch, Node)   evil.example port 443
    Python urllib.parse              (no host) port 443
```

`urlsplit` finds no host, so `safe_next` returns the target, and the browser follows the
`Location` to `evil.example`. `proofkit check url` takes absolute URLs only; it does not
resolve a relative target such as `/\evil.example` against a base. For relative targets,
resolve them with a WHATWG parser against the page URL and check the origin of the result,
or accept only a single `/` followed by a path character other than `/` and `\`. Some
frameworks percent-encode the `Location` value; read what the framework actually sends.

### The same cookie name twice

A gateway that reads the first `session` and a backend that reads the last one check one
session and serve another:

```console
$ proofkit check cookie 'session=abc; session=evil'
DIVERGENT  cookie  session=abc; session=evil
Server stacks do not hand the same cookies to the application.

  who reads what
    session=abc  (7 of 10)
        go, werkzeug, node-cookie-0.7, node-cookie-2, rack, tomcat, php
    session=evil  (3 of 10)
        python, django, rust-cookie

  findings
    high    cookie/resolution
            session: application picks another cookie of the same name (python, django,
            rust-cookie)

  what it means  (cookie/resolution)
    When a name occurs more than once, Go, Flask, Express, Rack, Tomcat and PHP return
    the first one and Python's SimpleCookie, Django and the Rust cookie crate return the
    last. Browsers send the most specific cookie first, so an attacker who can set a
    cookie for a parent domain or path decides which value the last-wins stacks use
    (cookie tossing).
```

### JSON that two services read as different values

A signature over the raw body covers the bytes, not what each consumer reads from them:

```console
$ proofkit check json '{"amount": 9007199254740993}' '{"note": "\ud800"}' '{"amount": 1, "amount": 100}' | grep -E '^(OK|DIVERGENT|REJECTED) |^    (high|medium|low) '
DIVERGENT  json  {"amount": 9007199254740993}
    high    json/unsafe-integer
DIVERGENT  json  {"note": "\ud800"}
    high    json/lone-surrogate
OK  json  {"amount": 1, "amount": 100}
```

The duplicate key is `OK` because Go, Python and JavaScript, the readers `check json`
models, all keep the last value. A reader outside that set (a streaming or path-query
library, a schema validator, a signing library that re-serializes) may keep the first or
refuse; test that library directly, or reject duplicate keys where the document enters.

### Upload filenames and tar members

Multipart parsers disagree on what a filename is, and tar extractors on what lands on disk;
`multiguard` and `tarsync` hold those cases. A path in a filename is handed to the
application unchanged by some form parsers and cut to its last component by others:

```console
$ multiguard filename '../../etc/cron.d/x' 'a\b.txt' 'avatar.png'
"../../etc/cron.d/x": unsafe (path separator); safe form "x"
"a\\b.txt": unsafe (path separator); safe form "b.txt"
"avatar.png": safe
```

The whole-body and archive checks, with the parsers behind each rule, are in
[reference/uploads-and-archives.md](reference/uploads-and-archives.md).

## Where the readers come from

Every reader row is a model of a real parser at a pinned version, checked against that
parser's recorded output (proofkit's
[README](https://github.com/Perdume/proofworks/blob/main/crates/proofkit/README.md#why-trust-it)
lists the versions and corpora). A newer release of a runtime can change behaviour; when a
finding hinges on one reader, say which version the row describes.
