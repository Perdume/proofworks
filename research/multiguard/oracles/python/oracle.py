"""Python oracles for multiguard: the form an application handler sees.

  starlette  Request.form() (Starlette 1.10, python-multipart 0.0.34): FastAPI's path.
             Ordered list of (name, str | UploadFile).                         -> L view
  werkzeug   werkzeug.formparser.parse_form_data (Werkzeug 3.1.9) with Flask's defaults
             (silent=True: a ValueError leaves the form empty): request.form /
             request.files, two MultiDicts.                                    -> M view
  django     WSGIRequest.POST / .FILES (Django 6.1.4), default upload handlers. -> M view

Input lines: id \\t content-type hex \\t body hex. Output: id \\t view (see ../run.py).
Strings an oracle hands the application are reported as their UTF-8 bytes.
"""
import asyncio
import io
import sys


def h(v):
    if v is None:
        return "-"
    if isinstance(v, str):
        v = v.encode("utf-8", "surrogatepass")
    return v.hex()


def short(e):
    s = (type(e).__name__ + ":" + str(e))[:40]
    return "".join(c if " " <= c <= "~" and c not in "|;\t" else "_" for c in s)


def key(n):
    """Sort key of a name; Werkzeug files a part without a name under None."""
    return b"" if n is None else n.encode("utf-8", "surrogatepass")


def m_view(fields, files):
    """fields: [(name, str)], files: [(name, filename, ctype, bytes)] -> M view text."""
    out = []
    for name in sorted({n for n, _ in fields}, key=key):
        for n, v in fields:
            if n == name:
                out.append(f"n={h(n)};f=-;t=-;d={h(v)}")
    for name in sorted({f[0] for f in files}, key=key):
        for n, fn, ct, data in files:
            if n == name:
                out.append(f"n={h(n)};f={h(fn)};t={h(ct)};d={h(data)}")
    return "M:" + "|".join(out)


# ---------------------------------------------------------------- starlette
def starlette_view(ct, body):
    from starlette.datastructures import UploadFile
    from starlette.requests import Request

    async def run():
        sent = False

        async def receive():
            nonlocal sent
            if sent:
                return {"type": "http.disconnect"}
            sent = True
            return {"type": "http.request", "body": body, "more_body": False}

        scope = {"type": "http", "method": "POST", "path": "/", "query_string": b"",
                 "headers": [(b"content-type", ct), (b"content-length", str(len(body)).encode())]}
        req = Request(scope, receive)
        from multipart.multipart import parse_options_header
        if parse_options_header(ct.decode("latin-1"))[0] != b"multipart/form-data":
            return "E:not-multipart"
        form = await req.form()
        parts = []
        for name, v in form.multi_items():
            if isinstance(v, UploadFile):
                data = await v.read()
                t = v.headers.get("content-type")
                parts.append(f"n={h(name)};f={h(v.filename)};t={h(t)};d={h(data)}")
            else:
                parts.append(f"n={h(name)};f=-;t=-;d={h(v)}")
        await form.close()
        return "L:" + "|".join(parts)

    return asyncio.run(run())


# ---------------------------------------------------------------- werkzeug
def werkzeug_view(ct, body):
    from werkzeug.formparser import parse_form_data
    from werkzeug.http import parse_options_header as popt

    if popt(ct.decode("latin-1"))[0] != "multipart/form-data":
        return "E:not-multipart"
    env = {"REQUEST_METHOD": "POST", "CONTENT_TYPE": ct.decode("latin-1"),
           "CONTENT_LENGTH": str(len(body)), "wsgi.input": io.BytesIO(body)}
    _, form, files = parse_form_data(env)
    fl = [(n, v) for n, v in form.items(multi=True)]
    fi = []
    for n, f in files.items(multi=True):
        ctype = f.headers.get("content-type")
        fi.append((n, f.filename, ctype, f.read()))
    return m_view(fl, fi)


# ---------------------------------------------------------------- django
_django_ready = False


def django_view(ct, body):
    global _django_ready
    if not _django_ready:
        from django.conf import settings
        settings.configure(DEBUG=False, USE_TZ=True, DEFAULT_CHARSET="utf-8",
                           FILE_UPLOAD_TEMP_DIR=None)
        import django
        django.setup()
        _django_ready = True
    from django.core.handlers.wsgi import WSGIRequest

    env = {"REQUEST_METHOD": "POST", "CONTENT_TYPE": ct.decode("latin-1"),
           "CONTENT_LENGTH": str(len(body)), "wsgi.input": io.BytesIO(body),
           "PATH_INFO": "/", "SERVER_NAME": "x", "SERVER_PORT": "80", "wsgi.url_scheme": "http"}
    req = WSGIRequest(env)
    if req.content_type != "multipart/form-data":
        return "E:not-multipart"
    post, files = req.POST, req.FILES
    fl = [(n, v) for n, vs in post.lists() for v in vs]
    fi = []
    for n, fs in files.lists():
        for f in fs:
            fi.append((n, f.name, f.content_type, f.read()))
    return m_view(fl, fi)


ORACLES = {"starlette": starlette_view, "werkzeug": werkzeug_view, "django": django_view}


def main():
    fn = ORACLES[sys.argv[1]]
    out = sys.stdout
    for line in sys.stdin:
        cid, cth, bh = line.rstrip("\n").split("\t")
        try:
            v = fn(bytes.fromhex(cth), bytes.fromhex(bh))
        except Exception as e:  # noqa: BLE001 - any refusal is a verdict
            v = "E:" + short(e)
        out.write(f"{cid}\t{v}\n")


if __name__ == "__main__":
    main()
