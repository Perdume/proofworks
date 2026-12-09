"""Python producers: requests, httpx, urllib3.   python py_producers.py BASE_URL"""
import json
import os
import sys

import httpx
import requests
import urllib3

base = sys.argv[1]
forms = {k: v for k, v in json.load(open(os.path.join(os.path.dirname(__file__), "forms.json"))).items() if not k.startswith("_")}


def content(spec):
    if spec == "png":
        return b"\x89PNG\r\n\x1a\n"
    if spec == "bytes:0-255":
        return bytes(range(256))
    return spec.encode()


for name, f in forms.items():
    data = [(n, v) for n, v in f["fields"]]
    files = [(n, (fn, content(c), t)) for n, fn, t, c in f["files"]]
    requests.post(f"{base}/requests/{name}", data=data, files=files)
    httpx.post(f"{base}/httpx/{name}", data=dict(data) if len({n for n, _ in data}) == len(data) else {n: [v for m, v in data if m == n] for n, _ in data}, files=files)
    fields = data + [(n, (fn, content(c), t)) for n, fn, t, c in f["files"]]
    body, ct = urllib3.encode_multipart_formdata(fields)
    urllib3.request("POST", f"{base}/urllib3/{name}", body=body, headers={"Content-Type": ct})
