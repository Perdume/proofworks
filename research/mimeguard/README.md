# mimeguard research harness

Scripts behind `crates/mimeguard` (candidates/CANDIDATES-7.md ①). The round-7 probe
that selected the candidate is in `research/round7/mime/`; this folder holds
the oracles the implementation is measured against. Raw outputs: `LOG.txt`.

| file | what it does |
|---|---|
| `oracles.sh` | builds the corpus (`cargo run --example corpus`), runs it through the three runtimes below, writes `crates/mimeguard/tests/data/oracle-record.tsv` |
| `oracle_go/main.go` | Go `mime.ParseMediaType` on each value (raw bytes in a Go string, as `net/http` holds them) |
| `oracle_py.py` | CPython `email.message.Message` `get_content_type()` / `get_content_charset()` on each value decoded as ISO-8859-1 (as `http.client` and `http.server` hold them) |
| `oracle_node.js` | Node `util.MIMEType` on each value decoded as ISO-8859-1 (as a browser decodes header bytes) |
| `gen_encoding_table.py` | `src/encoding_table.rs` from the Encoding Standard's `encodings.json` |
| `gen_python_codecs.py` | `src/python_codecs.rs`: the 32 of 118 CPython codecs where ASCII does not decode to itself (or non-ASCII can decode to ASCII), found by decoding all 1- and 2-byte strings and 120,000 samples per codec |

Reproduce (Go 1.24.7, CPython 3.13.18, Node 22.23.5 made the committed record):

```sh
research/mimeguard/oracles.sh /tmp/record.tsv
cmp <(tail -n +3 /tmp/record.tsv) <(tail -n +3 crates/mimeguard/tests/data/oracle-record.tsv)
make -C crates/mimeguard verify-full
```

Record format: one value per line, tab-separated: the value (`\xHH` for bytes
outside printable ASCII and for `\`), then `ok <mediatype>[ <k>=<v>]*` or
`err:<code>[ <mediatype>]` for Go, `<content type> cs:<charset>`,
`<content type> nocs` or `<content type> exc:ValueError` for Python, and
`ok <serialization>` or `fail` for Node.

## Finding 1: Node.js 22 `util.MIMEType` reads text after a quoted value as parameters

WHATWG "parse a MIME type" step 11.8.2: after a quoted parameter value,
"collect a sequence of code points that are not U+003B (;)" and discard it.
Node 22's `lib/internal/mime.js` instead does `position++` (one code point)
and starts the next parameter name there:

```text
$ node -e "const {MIMEType}=require('util'); console.log(String(new MIMEType('text/html;x=\"a\"zcharset=utf-7')))"
text/html;x=a;charset=utf-7          # Node 22.23.5
text/html;x=a                        # WHATWG, browsers, mimeguard
```

- `tests/common/reference.rs` has a step-by-step WHATWG parser and a
  `Quirk::Node22` switch that changes only that step. Node's output on all
  10,309 recorded values equals the reference with the quirk
  (`tests/models.rs`); without it they differ on 95.
- Effect: a charset (or `boundary`, or any parameter) that browsers never
  see is visible to Node code, e.g. a Node proxy or sanitizer that checks
  `mime.params.get('charset')`.
- WPT `mime-types.json` + `generated-mime-types.json` have no value with `=`
  in the text after a quoted value (0 of 958), so Node 22 passes 958/958.
- Upstream (branch heads fetched 2026-12-09): `v20.x`, `v22.x`, `v23.x`,
  `v25.x` have the old parser; `main`, `v24.x`, `v26.x` have a rewritten
  `parseParameters` that "skip[s] anything else up to the next ';'".
  A WPT case such as `text/html;x="a"zcharset=gbk` -> `text/html;x=a` would
  cover it.

## Finding 2: CPython `get_content_charset()` raises `ValueError` on an ASCII header

`Message.get_content_charset()` decodes an RFC 2231 charset with
`str(raw, charset_name)` and catches only `LookupError` and `UnicodeError`.
A charset name containing NUL makes `str()` raise `ValueError: embedded null
character`, and the RFC 2231 value is percent-decoded before it is split, so
`%00` is enough:

```python
import io, http.client
class Sock:
    def __init__(s, b): s.f = io.BytesIO(b)
    def makefile(s, *a, **k): return s.f
raw = b"HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset*=a%00b''x\r\nContent-Length: 0\r\n\r\n"
r = http.client.HTTPResponse(Sock(raw)); r.begin()
r.headers.get_content_charset()   # ValueError: embedded null character
```

- 43 recorded values raise (raw NUL or `%00` in the charset name); the
  Python model reports them as `RaisesValueError` and the guard as
  `python:raises`.
- `Lib/email/message.py` on the 3.13, 3.14 and main branches (fetched
  2026-12-09) has the same `except (LookupError, UnicodeError)` clause.
- Effect: any server whose response a Python client decodes with
  `get_content_charset()` (a common `urllib`/`http.client` idiom) can make
  that call raise; likewise for `http.server` handlers on request headers.

## Finding 3: RFC 2231 charsets read differently by each backend

Browsers ignore `charset*`. Go decodes `charset*=utf-8''x` (and `us-ascii`)
and continuations, and the decoded value replaces a plain `charset`
(`text/html;charset=utf-8;charset*=utf-8''utf-7`: Go utf-7, browser UTF-8).
Python decodes with whatever codec the value names, so
`charset*=utf-7''+AGc-bk` and `charset*=cp037''%87%82%92` both come back as
`gbk`, a charset a filter scanning the header text does not see. Python
prefers a plain `charset` when both are present; Go prefers `charset*`.
