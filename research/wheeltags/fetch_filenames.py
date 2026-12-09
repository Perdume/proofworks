#!/usr/bin/env python3
"""One-off: collect real wheel file names from PyPI (input for gen.py).

    python3 -I fetch_filenames.py > pypi_wheels.txt

Takes every .whl file name of every release of the packages below from the
PyPI JSON API and keeps, in sorted order, the first file name of each distinct
tag string (the tags decide compatibility), plus every file name with a build
tag, a version string that is not in normal form, or a project name that is
not lowercase [a-z0-9_]. Collected 2026-12-09 (15,561 wheel names, 2,336
distinct tag strings). The output is committed; gen.py never touches the
network.
"""
import json
import re
import sys
import urllib.request

from packaging.version import Version

PACKAGES = """
numpy scipy pandas torch cryptography pydantic-core lxml pillow orjson grpcio
psycopg2-binary matplotlib uvloop regex pyyaml markupsafe cffi charset-normalizer
aiohttp msgpack ujson numba llvmlite onnxruntime polars ruff uv tokenizers
safetensors jiter rpds-py zstandard psutil greenlet frozenlist multidict yarl
pyarrow scikit-learn shapely h5py cython coverage debugpy wrapt pymupdf
opencv-python simplejson pycryptodome bcrypt kiwisolver pyzmq gevent lz4
cramjam brotli xxhash mypy black pygame tornado pywin32 pyobjc-core
watchdog websockets pymssql mysqlclient tensorflow jaxlib ray duckdb
hiredis pycurl netifaces cmake ninja triton protobuf
""".split()

def main():
    out = set()
    for pkg in PACKAGES:
        url = f"https://pypi.org/pypi/{pkg}/json"
        with urllib.request.urlopen(url, timeout=60) as r:
            data = json.load(r)
        seen = set()
        for _ver, files in data["releases"].items():
            for f in files:
                fn = f["filename"]
                if not fn.endswith(".whl"):
                    continue
                parts = fn[:-4].split("-")
                tag = "-".join(parts[-3:])
                if tag in seen:
                    continue
                seen.add(tag)
                out.add(fn)
        print(f"{pkg}: {len(seen)} tag strings", file=sys.stderr)
    seen = set()
    for fn in sorted(out):
        parts = fn[:-4].split("-")
        tag = "-".join(parts[-3:])
        odd = (
            len(parts) == 6
            or str(Version(parts[1])) != parts[1]
            or not re.fullmatch(r"[a-z0-9_]+", parts[0])
        )
        if tag not in seen or odd:
            seen.add(tag)
            print(fn)

if __name__ == "__main__":
    main()
