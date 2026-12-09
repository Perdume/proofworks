"""Python framework probe: Starlette, FastAPI, Flask-CORS, django-cors-headers.

    python3 probe.py ../cases.json <framework>    framework: starlette | fastapi | flask | django

Prints JSON lines (see ../run.py): one "meta", one "config" per config and one
"row" per config x request. Apps are driven in process with the framework's
own request path (raw ASGI for Starlette/FastAPI, the WSGI test client for
Flask and Django) so the headers are exactly what the middleware emitted.
"""

import asyncio
import importlib.metadata as md
import json
import logging
import sys

logging.disable(logging.CRITICAL)

ROUTE_METHODS = ["GET", "POST", "PUT", "DELETE", "PATCH"]
HANDLER_HEADERS = {"X-Handler": "hit", "X-Total-Count": "5"}


def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")


def call_text(name, kw):
    args = ", ".join(f"{k}={v!r}" for k, v in kw.items())
    return f"{name}({args})"


# ---------------------------------------------------------------- Starlette / FastAPI

def starlette_kwargs(cfg):
    kw = {}
    o = cfg["origins"]
    if o == "*":
        kw["allow_origins"] = ["*"]
    elif isinstance(o, list):
        kw["allow_origins"] = o
    elif isinstance(o, dict):
        kw["allow_origin_regex"] = o["regex"]
    if cfg.get("credentials"):
        kw["allow_credentials"] = True
    for key, name in (("methods", "allow_methods"), ("headers", "allow_headers"), ("expose", "expose_headers")):
        v = cfg.get(key)
        if v == "*":
            kw[name] = ["*"]
        elif v is not None:
            kw[name] = v
    if cfg.get("max_age") is not None:
        kw["max_age"] = cfg["max_age"]
    if cfg.get("private_network"):
        kw["allow_private_network"] = True
    return kw


def build_starlette(kw):
    from starlette.applications import Starlette
    from starlette.middleware import Middleware
    from starlette.middleware.cors import CORSMiddleware
    from starlette.responses import PlainTextResponse
    from starlette.routing import Route

    async def r(request):
        return PlainTextResponse("ok", headers=HANDLER_HEADERS)

    async def boom(request):
        raise RuntimeError("boom")

    return Starlette(
        routes=[Route("/r", r, methods=ROUTE_METHODS), Route("/boom", boom)],
        middleware=[Middleware(CORSMiddleware, **kw)],
    )


def build_fastapi(kw):
    from fastapi import FastAPI
    from fastapi.middleware.cors import CORSMiddleware
    from fastapi.responses import PlainTextResponse

    app = FastAPI()

    @app.api_route("/r", methods=ROUTE_METHODS)
    def r():
        return PlainTextResponse("ok", headers=HANDLER_HEADERS)

    @app.get("/boom")
    def boom():
        raise RuntimeError("boom")

    app.add_middleware(CORSMiddleware, **kw)
    return app


async def asgi_call(app, req):
    headers = [(b"host", b"api.example")]
    headers += [(k.lower().encode("latin-1"), v.encode("latin-1")) for k, v in req["headers"].items()]
    body = req.get("body", "").encode()
    if body:
        headers.append((b"content-length", str(len(body)).encode()))
    scope = {
        "type": "http", "asgi": {"version": "3.0"}, "http_version": "1.1",
        "method": req["method"], "scheme": "http", "path": req["path"],
        "raw_path": req["path"].encode(), "query_string": b"", "root_path": "",
        "headers": headers, "client": ("127.0.0.1", 50000), "server": ("api.example", 80),
    }
    state = {"sent_body": False}

    async def receive():
        if not state["sent_body"]:
            state["sent_body"] = True
            return {"type": "http.request", "body": body, "more_body": False}
        return {"type": "http.disconnect"}

    sent = []

    async def send(message):
        sent.append(message)

    try:
        await app(scope, receive, send)
    except Exception:
        pass  # ServerErrorMiddleware re-raises after it has sent the 500
    start = next((m for m in sent if m["type"] == "http.response.start"), None)
    if start is None:
        return "no-response", []
    return start["status"], [(k.decode("latin-1"), v.decode("latin-1")) for k, v in start.get("headers", [])]


def run_asgi(cases, fw, builder, mw_name):
    for cfg in cases["configs"]:
        kw = starlette_kwargs(cfg)
        emit({"type": "config", "config": cfg["id"], "native": call_text(mw_name, kw)})
        app = builder(kw)
        for req in cases["requests"]:
            status, headers = asyncio.run(asgi_call(app, req))
            emit({"type": "row", "config": cfg["id"], "request": req["id"], "status": status, "headers": headers})


# ---------------------------------------------------------------- Flask-CORS

def flask_kwargs(cfg):
    kw = {}
    o = cfg["origins"]
    if o == "*":
        kw["origins"] = "*"
    elif isinstance(o, list):
        kw["origins"] = o
    elif isinstance(o, dict):
        kw["origins"] = [o["regex"]]
    if cfg.get("credentials"):
        kw["supports_credentials"] = True
    for key, name in (("methods", "methods"), ("headers", "allow_headers"), ("expose", "expose_headers")):
        v = cfg.get(key)
        if v is not None:
            kw[name] = v
    if cfg.get("max_age") is not None:
        kw["max_age"] = cfg["max_age"]
    if cfg.get("private_network"):
        kw["allow_private_network"] = True
    return kw


def run_flask(cases):
    from flask import Flask, Response
    from flask_cors import CORS

    for cfg in cases["configs"]:
        kw = flask_kwargs(cfg)
        emit({"type": "config", "config": cfg["id"], "native": call_text("CORS", {"app": "app", **kw}).replace("app='app'", "app")})
        app = Flask(__name__)

        @app.route("/r", methods=ROUTE_METHODS)
        def r():
            return Response("ok", mimetype="text/plain", headers=HANDLER_HEADERS)

        @app.route("/boom")
        def boom():
            raise RuntimeError("boom")

        CORS(app, **kw)
        client = app.test_client()
        for req in cases["requests"]:
            hdrs = dict(req["headers"])
            resp = client.open(req["path"], method=req["method"], headers=hdrs, data=req.get("body"))
            emit({"type": "row", "config": cfg["id"], "request": req["id"], "status": resp.status_code,
                  "headers": [(k, v) for k, v in resp.headers.items()]})


# ---------------------------------------------------------------- django-cors-headers

def django_settings(cfg):
    s = {}
    o = cfg["origins"]
    if o == "*":
        s["CORS_ALLOW_ALL_ORIGINS"] = True
    elif isinstance(o, list):
        s["CORS_ALLOWED_ORIGINS"] = o
    elif isinstance(o, dict):
        s["CORS_ALLOWED_ORIGIN_REGEXES"] = [o["regex"]]
    if cfg.get("credentials"):
        s["CORS_ALLOW_CREDENTIALS"] = True
    for key, name in (("methods", "CORS_ALLOW_METHODS"), ("headers", "CORS_ALLOW_HEADERS"), ("expose", "CORS_EXPOSE_HEADERS")):
        v = cfg.get(key)
        if v == "*":
            s[name] = ["*"]
        elif v is not None:
            s[name] = v
    if cfg.get("max_age") is not None:
        s["CORS_PREFLIGHT_MAX_AGE"] = cfg["max_age"]
    if cfg.get("private_network"):
        s["CORS_ALLOW_PRIVATE_NETWORK"] = True
    return s


def django_urls():
    from django.http import HttpResponse
    from django.urls import path
    from django.views.decorators.http import require_http_methods

    @require_http_methods(ROUTE_METHODS)
    def r(request):
        resp = HttpResponse("ok", content_type="text/plain")
        for k, v in HANDLER_HEADERS.items():
            resp[k] = v
        return resp

    def boom(request):
        raise RuntimeError("boom")

    return [path("r", r), path("boom", boom)]


urlpatterns = []


def run_django(cases):
    import django
    from django.conf import settings

    settings.configure(
        DEBUG=False,
        SECRET_KEY="probe",
        ALLOWED_HOSTS=["*"],
        ROOT_URLCONF=__name__,
        INSTALLED_APPS=["corsheaders"],
        MIDDLEWARE=["corsheaders.middleware.CorsMiddleware", "django.middleware.common.CommonMiddleware"],
        LOGGING_CONFIG=None,
        USE_TZ=True,
    )
    django.setup()
    urlpatterns[:] = django_urls()
    from django.test import Client
    from django.test.utils import override_settings

    for cfg in cases["configs"]:
        s = django_settings(cfg)
        emit({"type": "config", "config": cfg["id"],
              "native": "; ".join(f"{k} = {v!r}" for k, v in s.items()) or "(no CORS_* settings)"})
        with override_settings(**s):
            client = Client(raise_request_exception=False)
            for req in cases["requests"]:
                hdrs = dict(req["headers"])
                ct = hdrs.pop("Content-Type", "application/octet-stream")
                resp = client.generic(req["method"], req["path"], data=req.get("body", ""), content_type=ct, headers=hdrs)
                emit({"type": "row", "config": cfg["id"], "request": req["id"], "status": resp.status_code,
                      "headers": [(k, v) for k, v in resp.items()]})


# ---------------------------------------------------------------- main

PACKAGES = {
    "starlette": ["starlette"],
    "fastapi": ["fastapi", "starlette"],
    "flask": ["flask", "flask-cors", "werkzeug"],
    "django": ["django", "django-cors-headers"],
}


def main():
    cases = json.load(open(sys.argv[1], encoding="utf-8"))
    fw = sys.argv[2]
    emit({"type": "meta", "framework": fw, "versions": {p: md.version(p) for p in PACKAGES[fw]}})
    if fw == "starlette":
        run_asgi(cases, fw, build_starlette, "CORSMiddleware")
    elif fw == "fastapi":
        run_asgi(cases, fw, build_fastapi, "CORSMiddleware")
    elif fw == "flask":
        run_flask(cases)
    elif fw == "django":
        run_django(cases)
    else:
        sys.exit(f"probe.py: unknown framework {fw!r}")


if __name__ == "__main__":
    main()
