#!/usr/bin/env python3
"""Capture server for real multipart producers: every POST /<producer>/<form>
is appended to OUT as `producer \\t form \\t content-type hex \\t body hex`.
GET /form.html serves the browser test page.

  capture.py PORT OUT
"""
import http.server
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = sys.argv[2]


class H(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        body = open(os.path.join(HERE, "form.html"), "rb").read()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        n = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(n)
        ct = self.headers.get("Content-Type", "").encode("latin-1")
        parts = self.path.strip("/").split("/")
        producer, form = (parts + ["?"])[:2]
        with open(OUT, "a") as f:
            f.write(f"{producer}\t{form}\t{ct.hex()}\t{body.hex()}\n")
        self.send_response(200)
        self.send_header("Content-Length", "2")
        self.end_headers()
        self.wfile.write(b"ok")


http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), H).serve_forever()
