"""nginx CORS idiom probe for research/corsguard/frameworks.

    python3 probe.py ../cases.json [NGINX]       (default NGINX: nginx on PATH)

nginx has no CORS module; people paste add_header idioms. Each idiom in
cases.json "extra_configs.nginx" is written into a fresh nginx.conf below,
nginx runs in the foreground on a loopback port in front of a small stdlib
backend (routes as in cases.json "routes"), and every request goes over real
HTTP. Prints JSON lines (see ../run.py).
"""

import http.client
import http.server
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time

# The idioms. {cors_backend} selects the upstream that sends its own
# Access-Control-Allow-Origin: * (nginx-proxy-*); everything else proxies to
# the plain backend.
IDIOMS = {
    "nginx-enable-cors-org": {
        "location": r"""
            if ($request_method = 'OPTIONS') {
                add_header 'Access-Control-Allow-Origin' '*';
                add_header 'Access-Control-Allow-Methods' 'GET, POST, OPTIONS';
                add_header 'Access-Control-Allow-Headers' 'DNT,User-Agent,X-Requested-With,If-Modified-Since,Cache-Control,Content-Type,Range';
                add_header 'Access-Control-Max-Age' 1728000;
                add_header 'Content-Type' 'text/plain; charset=utf-8';
                add_header 'Content-Length' 0;
                return 204;
            }
            if ($request_method = 'POST') {
                add_header 'Access-Control-Allow-Origin' '*' always;
                add_header 'Access-Control-Allow-Methods' 'GET, POST, OPTIONS' always;
                add_header 'Access-Control-Allow-Headers' 'DNT,User-Agent,X-Requested-With,If-Modified-Since,Cache-Control,Content-Type,Range' always;
                add_header 'Access-Control-Expose-Headers' 'Content-Length,Content-Range' always;
            }
            if ($request_method = 'GET') {
                add_header 'Access-Control-Allow-Origin' '*' always;
                add_header 'Access-Control-Allow-Methods' 'GET, POST, OPTIONS' always;
                add_header 'Access-Control-Allow-Headers' 'DNT,User-Agent,X-Requested-With,If-Modified-Since,Cache-Control,Content-Type,Range' always;
                add_header 'Access-Control-Expose-Headers' 'Content-Length,Content-Range' always;
            }
            proxy_pass http://app;
        """,
    },
    "nginx-reflect-creds": {
        "location": r"""
            add_header Access-Control-Allow-Origin $http_origin always;
            add_header Access-Control-Allow-Credentials true always;
            add_header Access-Control-Allow-Methods 'GET, POST, PUT, DELETE, PATCH, OPTIONS' always;
            add_header Access-Control-Allow-Headers $http_access_control_request_headers always;
            if ($request_method = OPTIONS) {
                return 204;
            }
            proxy_pass http://app;
        """,
    },
    "nginx-map-allowlist": {
        "http": r"""
            map $http_origin $cors_origin {
                default "";
                "https://app.example" $http_origin;
                "~^https://.+\.example\.com$" $http_origin;
            }
        """,
        "location": r"""
            add_header Access-Control-Allow-Origin $cors_origin always;
            add_header Access-Control-Allow-Credentials true always;
            add_header Vary Origin always;
            if ($request_method = OPTIONS) {
                add_header Access-Control-Allow-Origin $cors_origin always;
                add_header Access-Control-Allow-Credentials true always;
                add_header Access-Control-Allow-Methods 'GET, POST, PUT, DELETE, PATCH' always;
                add_header Access-Control-Allow-Headers 'Content-Type, Authorization' always;
                add_header Access-Control-Max-Age 600 always;
                add_header Vary Origin always;
                return 204;
            }
            proxy_pass http://app;
        """,
    },
    "nginx-no-always": {
        "location": r"""
            add_header Access-Control-Allow-Origin https://app.example;
            add_header Vary Origin;
            proxy_pass http://app;
        """,
    },
    "nginx-inherit": {
        "server": r"""
            add_header Access-Control-Allow-Origin * always;
            add_header Access-Control-Allow-Methods 'GET, POST, PUT, DELETE, PATCH' always;
        """,
        "location": r"""
            add_header X-Frame-Options DENY always;
            proxy_pass http://app;
        """,
    },
    "nginx-proxy-dup": {
        "location": r"""
            add_header Access-Control-Allow-Origin * always;
            proxy_pass http://app_cors;
        """,
    },
    "nginx-proxy-hide": {
        "location": r"""
            proxy_hide_header Access-Control-Allow-Origin;
            add_header Access-Control-Allow-Origin * always;
            proxy_pass http://app_cors;
        """,
    },
}

CONF = """
daemon off;
master_process off;
worker_processes 1;
error_log {prefix}/error.log crit;
pid {prefix}/nginx.pid;
events {{ worker_connections 64; }}
http {{
    access_log off;
    server_tokens off;
    client_body_temp_path {prefix}/body;
    proxy_temp_path {prefix}/proxy;
    fastcgi_temp_path {prefix}/fastcgi;
    uwsgi_temp_path {prefix}/uwsgi;
    scgi_temp_path {prefix}/scgi;
    upstream app {{ server 127.0.0.1:{backend}; }}
    upstream app_cors {{ server 127.0.0.1:{backend_cors}; }}
{http}
    server {{
        listen 127.0.0.1:{port};
        server_name api.example;
{server}
        location / {{
{location}
        }}
    }}
}}
"""


def emit(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")


def dedent(block):
    lines = [l for l in block.strip("\n").split("\n")]
    pad = min((len(l) - len(l.lstrip()) for l in lines if l.strip()), default=0)
    return "\n".join(l[pad:].rstrip() for l in lines)


def backend(own_cors):
    class Handler(http.server.BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def log_message(self, *a):
            pass

        def answer(self):
            n = int(self.headers.get("Content-Length") or 0)
            if n:
                self.rfile.read(n)
            if self.path == "/r" and self.command in ("GET", "POST", "PUT", "DELETE", "PATCH"):
                status, body, extra = 200, b"ok", [("X-Handler", "hit"), ("X-Total-Count", "5")]
            elif self.path == "/r":
                status, body, extra = 405, b"method not allowed", [("Allow", "GET, POST, PUT, DELETE, PATCH")]
            elif self.path == "/boom":
                status, body, extra = 500, b"internal server error", []
            else:
                status, body, extra = 404, b"not found", []
            self.send_response(status)
            for k, v in extra:
                self.send_header(k, v)
            if own_cors:
                self.send_header("Access-Control-Allow-Origin", "*")
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        do_GET = do_POST = do_PUT = do_DELETE = do_PATCH = do_OPTIONS = answer

    srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    threading.Thread(target=srv.serve_forever, daemon=True).start()
    return srv


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_port(port, proc):
    for _ in range(200):
        if proc.poll() is not None:
            raise SystemExit(f"nginx exited with {proc.returncode}")
        try:
            socket.create_connection(("127.0.0.1", port), timeout=0.2).close()
            return
        except OSError:
            time.sleep(0.02)
    raise SystemExit("nginx did not start listening")


def send(port, req):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=10)
    body = req.get("body", "").encode()
    conn.putrequest(req["method"], req["path"], skip_host=True, skip_accept_encoding=True)
    conn.putheader("Host", "api.example")
    for k, v in req["headers"].items():
        conn.putheader(k, v)
    if body:
        conn.putheader("Content-Length", str(len(body)))
    conn.endheaders(body or None)
    resp = conn.getresponse()
    resp.read()
    conn.close()
    return resp.status, resp.getheaders()


def main():
    cases = json.load(open(sys.argv[1], encoding="utf-8"))
    nginx = sys.argv[2] if len(sys.argv) > 2 else shutil.which("nginx") or "/usr/sbin/nginx"
    v = subprocess.run([nginx, "-v"], capture_output=True, text=True).stderr.strip()
    emit({"type": "meta", "framework": "nginx", "versions": {"nginx": v.split("version: ", 1)[-1]}})
    plain, cors = backend(False), backend(True)
    ids = [c["id"] for c in cases["extra_configs"]["nginx"]]
    assert sorted(ids) == sorted(IDIOMS), "cases.json extra_configs.nginx and IDIOMS differ"
    for cid in ids:
        idiom = IDIOMS[cid]
        native = "\n".join(
            part for part in (
                dedent(idiom["http"]) if "http" in idiom else "",
                "server {\n" + "\n".join("    " + l for l in dedent(idiom["server"]).split("\n")) if "server" in idiom else "",
                "location / {\n" + "\n".join("    " + l for l in dedent(idiom["location"]).split("\n")) + "\n}",
            ) if part
        )
        emit({"type": "config", "config": cid, "native": native})
        with tempfile.TemporaryDirectory(prefix="cors-nginx-") as prefix:
            port = free_port()
            conf = CONF.format(prefix=prefix, port=port, backend=plain.server_address[1],
                               backend_cors=cors.server_address[1], http=idiom.get("http", ""),
                               server=idiom.get("server", ""), location=idiom["location"])
            with open(os.path.join(prefix, "nginx.conf"), "w") as f:
                f.write(conf)
            proc = subprocess.Popen([nginx, "-p", prefix, "-c", os.path.join(prefix, "nginx.conf")],
                                    stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
            try:
                wait_port(port, proc)
                for req in cases["requests"]:
                    status, headers = send(port, req)
                    emit({"type": "row", "config": cid, "request": req["id"], "status": status, "headers": headers})
            finally:
                proc.terminate()
                proc.wait(10)


if __name__ == "__main__":
    main()
