#!/usr/bin/env python3
"""Re-run every FINDINGS.md reproducer through the eleven pinned parsers and
check that each still splits them as recorded. With --live, also run the
finding that needs the real library rather than the oracle: formidable still
returns same-name files out of body order (MG-17).

MG-03 is withheld from this public repository until the maintainers have been
told (FINDINGS.md).

  findings.py [--write INDEX.tsv] [--live] [ID...]

--write stores the reproducers as crates/multiguard/corpus/findings/INDEX.tsv
(id, multiguard rule, content type, body, title); tests/findings.rs checks that
multiguard rejects each with that rule.
"""
import argparse
import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, ".."))
sys.path.insert(0, os.path.join(HERE, "..", "oracles"))
from run import ORACLES, run_all  # noqa: E402
from witness import pretty  # noqa: E402

CT = b"multipart/form-data; boundary=X"
END = b"--X--\r\n"


def part(cd, data, *headers):
    return b"--X\r\nContent-Disposition: form-data; " + cd + b"\r\n" + b"".join(h + b"\r\n" for h in headers) + b"\r\n" + data + b"\r\n"


def field(name, data, *headers):
    return part(b'name="' + name + b'"', data, *headers)


def file(fname, data=b"x", ctype=b"text/plain"):
    return part(b'name="f"; filename="' + fname + b'"', data, *([b"Content-Type: " + ctype] if ctype else []))


ALL = set(ORACLES)
OCTET = b'--octet-stream\r\nContent-Disposition: form-data; name="a"\r\n\r\n1\r\n--octet-stream--\r\n'
WEBKIT = b"----WebKitFormBoundaryq4JsOnZx2Vb9ab"


def parts(view):
    """None for a refusal, else [(name, filename or None, data)] as bytes."""
    if view.startswith("E:"):
        return None
    body = view.partition(":")[2]
    out = []
    for ent in filter(None, body.split("|")):
        f = dict(x.split("=", 1) for x in ent.split(";"))
        dec = lambda h: None if h == "-" else bytes.fromhex(h)  # noqa: E731
        out.append((dec(f["n"]), dec(f["f"]), dec(f["d"])))
    return out


# (id, rule multiguard rejects it with, title, content type, body, {oracles: expected parts or None})
# Every oracle must appear in exactly one group.
REST = object()


def F(id, rule, title, body, groups, ct=CT):
    return (id, rule, title, ct, body, groups)


FINDINGS = [
    F("MG-01", "B04", "Django ends a part at `--X` that is not preceded by CRLF: a second field only Django sees",
      b'--X\r\nContent-Disposition: form-data; name="a"\r\n\r\n1--X\r\nContent-Disposition: form-data; name="role"\r\n\r\nadmin\r\n' + END,
      {("django",): [(b"a", None, b"1"), (b"role", None, b"admin")],
       ("undici",): None,
       REST: [(b"a", None, b'1--X\r\nContent-Disposition: form-data; name="role"\r\n\r\nadmin')]}),
    F("MG-02", "B06", "Django and PHP keep parsing after the close delimiter `--X--`: a field only they see",
      field(b"a", b"1") + END + field(b"role", b"admin") + END,
      {("django", "php"): [(b"a", None, b"1"), (b"role", None, b"admin")],
       ("undici",): None,
       REST: [(b"a", None, b"1")]}),
    F("MG-04", "H04", "Content-Transfer-Encoding: base64 on a field: three readings (Django and undici decode it, formidable returns the first 4 base64 characters)",
      field(b"a", b"aGVsbG8=", b"Content-Transfer-Encoding: base64") + END,
      {("django", "undici"): [(b"a", None, b"hello")],
       ("formidable",): [(b"a", None, b"aGVs")],
       REST: [(b"a", None, b"aGVsbG8=")]}),
    F("MG-05", "B08", "undici (Node's Request.formData) searches the bare boundary, without `\\r\\n--`: content that contains it is refused",
      b"--X\r\nContent-Disposition: form-data; name=\"a\"\r\n\r\naXb\r\n" + END,
      {("undici",): None,
       REST: [(b"a", None, b"aXb")]}),
    F("MG-06", "V02", "undici strips a leading UTF-8 BOM from field values; the ten others keep it",
      field(b"a", b"\xef\xbb\xbfhi") + END,
      {("undici",): [(b"a", None, b"hi")],
       REST: [(b"a", None, b"\xef\xbb\xbfhi")]}),
    F("MG-07", "D08", "A Content-Disposition without a name: Rack raises NoMethodError, Werkzeug and busboy file the value under no name, formidable under \"null\"; five readings",
      part(b"", b"x").replace(b"form-data; \r\n", b"form-data\r\n") + END,
      {("rack", "starlette", "undici"): None,
       ("go-form", "django", "php"): [],
       ("go-reader",): [(b"", None, b"x")],
       ("werkzeug", "busboy", "multer"): [(None, None, b"x")],
       ("formidable",): [(b"null", None, b"x")]}),
    F("MG-08", "F09", "An empty `Content-Type:` part header: Rack raises NoMethodError (undefined method `strip!' for nil)",
      field(b"a", b"x", b"Content-Type: ") + END,
      {("rack",): None,
       REST: [(b"a", None, b"x")]}),
    F("MG-09", "F09", "A field declared `charset=utf-16`: Rack raises Encoding::CompatibilityError, busboy hands the application `undefined`",
      field(b"a", b"x\x00", b"Content-Type: text/plain; charset=utf-16") + END,
      {("rack",): None,
       ("busboy",): [(b"a", None, None)],
       REST: [(b"a", None, b"x\x00")]}),
    F("MG-10", "H05", "PHP truncates a field name at NUL: `role\\0x` is `role` to PHP only",
      field(b"role\x00x", b"admin") + END,
      {("php",): [(b"role", None, b"admin")],
       ("go-reader", "go-form", "busboy", "multer"): None,
       REST: [(b"role\x00x", None, b"admin")]}),
    F("MG-11", "D05", "`filename*=` (forbidden by RFC 7578 4.2): a file to five parsers, a plain field to four, refused by undici",
      part(b"name=\"f\"; filename*=UTF-8''evil.php", b"x", b"Content-Type: text/plain") + END,
      {("go-reader", "go-form", "werkzeug", "django", "busboy", "rack"): [(b"f", b"evil.php", b"x")],
       ("starlette", "formidable", "multer", "php"): [(b"f", None, b"x")],
       ("undici",): None}),
    F("MG-12", "D02", "A filename with a bare quote (what form-data <= 4.0.5 sent for `a\"b.txt`): five readings and a refusal",
      file(b'a"b.txt') + END,
      {("go-reader",): [(b"", None, b"x")],
       ("go-form", "busboy"): [],
       ("starlette", "django", "formidable"): [(b"f", b'a"b.txt', b"x")],
       ("werkzeug", "multer", "rack", "php"): [(b"f", b"a", b"x")],
       ("undici",): None}),
    F("MG-13", "D06", "A backslash in a filename: three readings (`a\\b.txt`, `ab.txt`, `b.txt`)",
      file(b"a\\b.txt") + END,
      {("go-reader", "go-form", "starlette", "undici", "multer"): [(b"f", b"a\\b.txt", b"x")],
       ("werkzeug",): [(b"f", b"ab.txt", b"x")],
       ("django", "busboy", "formidable", "rack", "php"): [(b"f", b"b.txt", b"x")]}),
    F("MG-14", "F02", "A path in a filename: five parsers hand `../../etc/cron.d/x` to the application unchanged",
      file(b"../../etc/cron.d/x") + END,
      {("starlette", "werkzeug", "formidable", "undici", "multer"): [(b"f", b"../../etc/cron.d/x", b"x")],
       REST: [(b"f", b"x", b"x")]}),
    F("MG-15", "F06", "A UTF-8 filename: busboy decodes it as Latin-1 (its default defParamCharset)",
      file("한.txt".encode()) + END,
      {("busboy",): [(b"f", "한.txt".encode().decode("latin-1").encode(), b"x")],
       REST: [(b"f", "한.txt".encode(), b"x")]}),
    F("MG-16", "F09", "Two files under one name, without Content-Type: formidable makes them fields, Rack and PHP keep only the last",
      part(b'name="f"; filename="1.txt"', b"one") + part(b'name="f"; filename="2.txt"', b"two") + END,
      {("formidable",): [(b"f", None, b"one"), (b"f", None, b"two")],
       ("rack", "php"): [(b"f", b"2.txt", b"two")],
       REST: [(b"f", b"1.txt", b"one"), (b"f", b"2.txt", b"two")]}),
    # The formidable oracle records same-name files sorted (their real order is random,
    # see --live); with b.bin sent first, sorted order is not body order.
    F("MG-17", "N07", "formidable lists the files of one name in the order their disk writes finish: `<input type=file multiple>` arrives shuffled",
      part(b'name="files"; filename="b.bin"', b"2", b"Content-Type: application/octet-stream")
      + part(b'name="files"; filename="a.bin"', b"1", b"Content-Type: application/octet-stream") + END,
      {("formidable",): [(b"files", b"a.bin", b"1"), (b"files", b"b.bin", b"2")],
       ("rack", "php"): [(b"files", b"a.bin", b"1")],
       REST: [(b"files", b"b.bin", b"2"), (b"files", b"a.bin", b"1")]}),
    F("MG-18", "C05", "formidable picks its parser by searching the whole Content-Type value: with boundary `octet-stream` the form becomes one file holding the raw body",
      OCTET, {("formidable",): [(b"file", None, OCTET)], REST: [(b"a", None, b"1")]},
      ct=b"multipart/form-data; boundary=octet-stream"),
    F("MG-19", "C05", "A Chromium-style boundary that happens to contain `JsOn` (about 1 in 80,000 do): formidable runs its JSON parser on the form and refuses it",
      b"--" + WEBKIT + b'\r\nContent-Disposition: form-data; name="a"\r\n\r\n1\r\n--' + WEBKIT + b"--\r\n",
      {("formidable",): None, REST: [(b"a", None, b"1")]},
      ct=b"multipart/form-data; boundary=" + WEBKIT),
]


def esc(b):
    out = []
    for c in b:
        out.append({0x5c: "\\\\", 0x0d: "\\r", 0x0a: "\\n", 0x09: "\\t"}.get(c, chr(c) if 0x20 <= c < 0x7f else f"\\x{c:02x}"))
    return "".join(out)


def order(runs=20):
    """MG-17 against the real library: RUNS parses of one body with four same-name files."""
    env = dict(os.environ, NODE_PATH=os.path.join(HERE, "..", "oracles", "node", "node_modules"))
    p = subprocess.run(["node", os.path.join(HERE, "formidable_order.js"), str(runs)], capture_output=True, text=True, env=env, timeout=300)
    r = json.loads(p.stdout)
    if r["out_of_order"] == 0:
        sys.exit(f"MG-17: formidable kept body order in all {runs} runs (fixed upstream?)")
    print(f"MG-17  formidable returned 4 same-name files out of body order in {r['out_of_order']} of {runs} parses ({len(r['orders'])} distinct orders)")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("ids", nargs="*")
    ap.add_argument("--write")
    ap.add_argument("--live", action="store_true")
    a = ap.parse_args()
    rows = [f for f in FINDINGS if not a.ids or f[0] in a.ids]
    if a.write:
        with open(a.write, "w") as out:
            out.write("# FINDINGS.md reproducers (research/multiguard/findings/findings.py --write): id, rule, content type, body, title\n")
            for id, rule, title, ct, body, _ in rows:
                out.write(f"{id}\t{rule}\t{esc(ct)}\t{esc(body)}\t{title}\n")
        return
    views = run_all([f"{f[0]}\t{f[3].hex()}\t{f[4].hex()}\n" for f in rows])
    bad = 0
    for id, rule, title, ct, body, groups in rows:
        named = {o for g in groups if g is not REST for o in g}
        assert len(named) == sum(len(g) for g in groups if g is not REST), f"{id}: an oracle in two groups"
        want = {}
        for g, exp in groups.items():
            for o in (ALL - named if g is REST else g):
                want[o] = exp
        assert set(want) == ALL, f"{id}: oracles without expectation: {ALL - set(want)}"
        wrong = [o for o in ORACLES if parts(views[o][id]) != want[o]]
        if wrong:
            bad += 1
            print(f"{id}  CHANGED  {title}")
            for o in wrong:
                print(f"     {o:11} expected {want[o]!r:.120} got {pretty(views[o][id])[:120]}")
        else:
            print(f"{id}  ok  {len({repr(v) for v in want.values()})} readings  {title[:90]}")
    if a.live:
        order()
    if bad:
        sys.exit(f"{bad} of {len(rows)} findings no longer reproduce as recorded")
    print(f"findings: {len(rows)} reproducers split the parsers as recorded")


if __name__ == "__main__":
    main()
