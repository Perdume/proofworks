"""Python cookie parsers on one Cookie header per input line (hex).

    python py_oracles.py simplecookie|django|werkzeug < corpus.hex

The header is decoded as Latin-1, as WSGI and ASGI servers hand it over.
Strings are written back as bytes: Latin-1 for code points up to U+00FF,
UTF-8 above (only decoding steps inside the parser produce those).
"""
import json
import sys


def norm(s):
    return b"".join(bytes([ord(c)]) if ord(c) < 256 else c.encode("utf-8", "surrogatepass") for c in s).hex()


def main():
    mode = sys.argv[1]
    if mode == "simplecookie":
        from http.cookies import CookieError, SimpleCookie

        def run(h):
            c = SimpleCookie()
            try:
                c.load(h)
            except CookieError:
                return {"err": "CookieError"}
            return {"ok": [[norm(k), norm(m.value)] for k, m in c.items()]}
    elif mode == "django":
        from django.http.cookie import parse_cookie

        def run(h):
            return {"ok": [[norm(k), norm(v)] for k, v in parse_cookie(h).items()]}
    elif mode == "werkzeug":
        from werkzeug.sansio.http import parse_cookie

        def run(h):
            # What Request.cookies does with a single Cookie header.
            return {"ok": [[norm(k), norm(v)] for k, v in parse_cookie(h).items(multi=True)]}
    else:
        raise SystemExit(f"unknown mode {mode}")
    out = sys.stdout
    for line in sys.stdin:
        h = bytes.fromhex(line.strip()).decode("latin-1")
        out.write(json.dumps(run(h)) + "\n")


if __name__ == "__main__":
    main()
