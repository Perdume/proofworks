# multiguard findings

Splits between eleven form parsers on the current releases, each with a
minimal reproducer in [corpus/findings/INDEX.tsv](corpus/findings/INDEX.tsv)
and the rule that makes multiguard reject it. Parsers and versions are those
of the [README](README.md#what-is-guaranteed) (Go 1.24.7, Starlette 1.10.0 with
python-multipart 0.0.34, Werkzeug 3.1.9, Django 6.1.4, busboy 1.6.0,
formidable 3.5.4, Node 22.23.5 with undici 6.29.1, multer 3.1.0, Rack 3.2.9,
PHP 8.3.6), all the newest on 2026-12-09.

```
research/multiguard/findings/findings.py          # every reproducer through all eleven parsers
research/multiguard/findings/findings.py --live   # plus MG-17 against the real formidable
```

`make verify-full.multiguard` runs both and fails if a split changes, so a
fixed upstream bug shows up as a gate failure here.

**Disclosure status.** None of these has been reported upstream. This
repository is public. One further finding, an availability issue in a Node
form parser, is **withheld (MG-03)** until its maintainers have been told; its
reproducer is not in this repository, and multiguard already rejects it. Most
of the others are parser differentials: each parser's behavior is defensible on
its own, and the problem appears when two of them see the same request. The
searches we ran (the parsers' issue trackers, and the WAFFLED study of
multipart parsing discrepancies, arXiv 2503.10846) did not turn up earlier
reports of MG-01, MG-02, MG-17, MG-18 or MG-19; that is not proof that nobody
has reported them.

In the tables, "refuses" means the parser raises or returns an error, so the
application gets no form.

## Summary

| ID | Parsers | What happens | Rule |
|---|---|---|---|
| MG-01 | Django | ends a part at `--X` with no CRLF before it: a field only Django sees | B04 |
| MG-02 | Django, PHP | keep parsing after the close delimiter: a field only they see | B06 |
| MG-03 | (withheld) | availability issue, details after the maintainers are told | (rejected) |
| MG-04 | Django, undici, formidable | `Content-Transfer-Encoding: base64` on a field: three readings | H04 |
| MG-05 | undici | refuses any body whose content contains the bare boundary string | B08 |
| MG-06 | undici | strips a leading UTF-8 BOM from field values | V02 |
| MG-07 | Rack, Werkzeug, busboy, formidable, ... | a part without `name`: Rack raises, four other readings | D08 |
| MG-08 | Rack | raises NoMethodError on an empty part `Content-Type:` | F09 |
| MG-09 | Rack, busboy | a field in `charset=utf-16`: Rack raises, busboy hands over `undefined` | F09 |
| MG-10 | PHP | truncates a field name at NUL | H05 |
| MG-11 | all | `filename*=`: a file to six parsers, a field to four, refused by undici | D05 |
| MG-12 | all | a bare quote in a filename (form-data <= 4.0.5 sent one): five readings and a refusal | D02 |
| MG-13 | all | a backslash in a filename: three readings | D06 |
| MG-14 | five parsers | pass `../../etc/cron.d/x` to the application unchanged | F02, P01 |
| MG-15 | busboy | decodes UTF-8 filenames as Latin-1 | F06 |
| MG-16 | formidable, Rack, PHP | two files under one name without Content-Type: three readings | F09 |
| MG-17 | formidable | files under one name arrive in the order their writes finish | N07 |
| MG-18 | formidable | picks its parser from the whole Content-Type: boundary `octet-stream` makes the form one file | C05 |
| MG-19 | formidable | the same: a browser boundary containing `JsOn` (about 1 in 80,000) is refused | C05 |

## MG-01 Django ends a part at a delimiter without CRLF

```
--X\r\n
Content-Disposition: form-data; name="a"\r\n
\r\n
1--X\r\n
Content-Disposition: form-data; name="role"\r\n
\r\n
admin\r\n
--X--\r\n
```

| Parsers | Reading |
|---|---|
| Django | `a=1`, `role=admin` |
| undici | refuses |
| the other nine | `a` = `1--X\r\nContent-Disposition: form-data; name="role"\r\n\r\nadmin` |

RFC 2046 defines the delimiter as CRLF `--` boundary. Django's
`BoundaryIter._find_boundary` (django/http/multipartparser.py, lines 657-679
in 6.1.4) searches for `--X` alone and then steps back over a CRLF only if one
is there. A field value that contains `--` + boundary therefore splits into
more fields for Django and stays one value for everyone else. A front end in
any other language that inspects the fields does not see the ones Django acts
on.

## MG-02 Django and PHP keep parsing after the close delimiter

A body that closes with `--X--\r\n` and then carries another part:

| Parsers | Reading |
|---|---|
| Django, PHP | `a=1`, `role=admin` |
| undici | refuses (it allows nothing after the close delimiter) |
| the other eight | `a=1` |

RFC 2046 calls whatever follows the close delimiter an epilogue, to be
ignored. Django's `Parser.__iter__` (lines 755-761) iterates over every
stretch between `--X` occurrences and has no notion of the close delimiter;
PHP behaves the same way in this run.

## MG-03 withheld

An availability issue in a Node form parser. multiguard rejects the request
that triggers it (rule H04), so a deployment that puts multiguard in front of
that parser is not exposed. The reproducer and the analysis are kept out of
this public repository until the maintainers have been told.

## MG-04 `Content-Transfer-Encoding: base64` on a field

RFC 7578 section 4.7 deprecates the header. With `aGVsbG8=` as the value:

| Parsers | Reading |
|---|---|
| Django, undici | `hello` (decoded) |
| formidable | `aGVs` |
| the other eight | `aGVsbG8=` |

formidable decodes the part's base64 and then passes the decoded bytes through
a `StringDecoder` built for the part's transfer encoding (`_handlePart`, dist
line 1316), which encodes them back to base64 and never flushes the last
incomplete group.

## MG-05 undici refuses content that contains the bare boundary

undici's `multipartFormDataParser` (Node's `Request.formData()` and
`Response.formData()`) looks for the end of a part with
`input.indexOf(boundary.subarray(2), position)`: the boundary string without
the leading dashes and without the CRLF. If a part's content contains the
boundary string anywhere, the search stops there, the CRLF check that follows
fails, and the whole body is refused. With boundary `X`, the value `aXb`
refuses the form; the other ten parsers read `a=aXb`. Producers pick boundaries
that do not occur in the content with dashes before them, not without, so a
legitimate upload can be refused.

## MG-06 undici strips a leading BOM from field values

undici decodes field values with the WHATWG "UTF-8 decode", which drops a
leading byte order mark; the ten others keep the three bytes. A value that
starts with a BOM is a different string to undici than to a front end in any
other language.

## MG-07 a part without a name

`Content-Disposition: form-data` alone:

| Parsers | Reading |
|---|---|
| Rack | raises NoMethodError (`undefined method '+' for nil`, rack/multipart/parser.rb:447) |
| Starlette, undici | refuse |
| Go's form, Django, PHP | drop the part |
| Go's reader | a part named `""` |
| Werkzeug, busboy, multer | a value under no name (`None`, `undefined`) |
| formidable | a field named `"null"` |

## MG-08 an empty part Content-Type

`Content-Type: ` (empty) on a field makes Rack 3.2.9 raise NoMethodError
(`undefined method 'strip!' for nil`, rack/multipart/parser.rb:629) instead of
a parse error; the ten others read the field.

## MG-09 a field declared `charset=utf-16`

Rack raises `Encoding::CompatibilityError` (rack/query_parser.rb:136); busboy
emits the field with the value `undefined`; the other nine hand over the raw
bytes.

## MG-10 PHP truncates names at NUL

A field named `role\0x`: PHP sees `role`; Go, busboy and multer refuse the
header; the other six keep `role\0x`. A filter that looks for `role` misses it
everywhere but PHP.

## MG-11 `filename*=`

RFC 7578 section 4.2 forbids the RFC 5987 form. `filename*=UTF-8''evil.php`:

| Parsers | Reading |
|---|---|
| Go (both), Werkzeug, Django, busboy, Rack | a file named `evil.php` |
| Starlette, formidable, multer, PHP | a plain field `f` |
| undici | refuses |

## MG-12 a bare quote in a filename

`filename="a"b.txt"`, which the `form-data` package (axios in Node) sent for
the filename `a"b.txt` up to 4.0.5; 4.0.6 (2026-06-12) encodes the quote as
`%22` like browsers do.

| Parsers | Reading |
|---|---|
| Go's reader | a part with no name |
| Go's form, busboy | no parts |
| Starlette, Django, formidable | file `a"b.txt` |
| Werkzeug, multer, Rack, PHP | file `a` |
| undici | refuses |

## MG-13 a backslash in a filename

`filename="a\b.txt"` (Go's `multipart.Writer` and Ruby's Net::HTTP escape a
quote this way):

| Parsers | Reading |
|---|---|
| Go (both), Starlette, undici, multer | `a\b.txt` |
| Werkzeug | `ab.txt` |
| Django, busboy, formidable, Rack, PHP | `b.txt` |

## MG-14 paths in filenames

`filename="../../etc/cron.d/x"`: Go (both), Django, busboy, Rack and PHP hand
the application `x`; Starlette, Werkzeug, formidable, undici and multer hand
it the path unchanged. A check done on one side does not hold on the other.
Werkzeug documents `secure_filename` for this; multiguard's
`filename::sanitize` gives one answer for all of them.

## MG-15 busboy decodes UTF-8 filenames as Latin-1

busboy's default `defParamCharset` is `latin1`, so the filename `한.txt` sent
as UTF-8 by every producer we captured (Chromium, curl, requests, Go, Node,
Ruby) becomes `í\u0095\u009c.txt`. The option exists; the default is
what Express applications get through multer.js.

## MG-16 files without a Content-Type, under one name

Two parts named `f` with filenames and no Content-Type: formidable makes both
plain fields (it decides file or field by Content-Type, not by filename); Rack
and PHP keep only the second file; the other eight list both files.

## MG-17 formidable shuffles files that share a name

`<input type="file" multiple>` sends several files under one name. formidable
3.5.4 lists them in the order their temporary files finish writing, not in
body order. `formidable_order.js` parses one body with four files of 1 MB,
768 KB, 512 KB and 256 KB twenty times: in our runs 19 or 20 of 20 came back
out of order, in up to 12 different orders. An application that pairs
`files.photos[i]` with the i-th caption gets the wrong pairs. The oracle
records such files sorted, so the record stays reproducible, and rule N07
rejects repeated names for formidable.

## MG-18 and MG-19 formidable picks its parser from the whole Content-Type

formidable runs every plugin whose keyword occurs anywhere in the request's
Content-Type value (`/octet-stream/i`, `/urlencoded/i`, `/multipart/i`,
`/json/i`, dist lines 620, 735, 775, 972), boundary parameter included, all
of them on the same body. So:

- MG-18: boundary `octet-stream`: the form becomes a single file named `file`
  holding the raw request body; the fields are gone.
- MG-19: a boundary that contains `json` in any case: formidable runs
  `JSON.parse` on the multipart body and refuses the request. Safari and
  Chromium boundaries are `----WebKitFormBoundary` plus 16 characters from
  a 64-entry alphanumeric table (WebKit's `generateUniqueBoundaryString`), so
  13 windows each match `json` with probability (2/64)^4: about 1 form
  submission in 80,000 fails for no visible reason. Firefox, curl, Go,
  Python and Node producers use hex or decimal boundaries and never hit it.

This is how multiguard found it: a fresh-seed run (65,000 requests from seed
5,000,000) produced one request that multiguard accepted and formidable
refused, with the boundary `sXCOJsOnZTb1...`. Rule C05 now rejects boundaries
containing `json`, `octet-stream` or `urlencoded` for formidable.
