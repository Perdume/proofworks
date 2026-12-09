"""Run every real cookie parser on a corpus.

    python3 -I run.py --oracles /tmp/cookieguard-oracles --corpus corpus.hex --out DIR [MODEL...]

Writes DIR/<model>.jsonl, one line per corpus line:
{"ok": [[name_hex, value_hex_or_null], ...]} or {"err": "..."}.
"""
import argparse
import concurrent.futures
import http.client
import json
import os
import socket
import subprocess
import sys
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
MODELS = ["go", "python", "django", "werkzeug", "node-cookie-0.7", "node-cookie-2", "rack", "tomcat", "php",
          "rust-cookie"]


def command(model, o):
    env = dict(os.environ)
    if model == "go":
        return [str(o / "go-oracle")], env
    if model in ("python", "django", "werkzeug"):
        mode = {"python": "simplecookie"}.get(model, model)
        return [str(o / "venv/bin/python"), "-I", str(HERE / "py_oracles.py"), mode], env
    if model.startswith("node-cookie"):
        return ["node", str(o / "node/run.mjs"), model.split("-")[-1]], env
    if model == "rack":
        env["GEM_HOME"] = env["GEM_PATH"] = str(o / "gems")
        return ["ruby", str(HERE / "rack.rb")], env
    if model == "tomcat":
        jar = next((o / "tomcat").glob("tomcat-embed-core-*.jar"))
        return ["java", "-cp", f"{o / 'tomcat'}:{jar}", "Oracle"], env
    if model == "rust-cookie":
        return [str(o / "rust-target/release/rustcookie-oracle")], env
    raise SystemExit(model)


def run_php(corpus, out_path):
    """PHP's $_COOKIE through the built-in web server (the cookie parser runs in
    the SAPI layer, so a real request is needed)."""
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    env = dict(os.environ, PHP_CLI_SERVER_WORKERS="4")
    srv = subprocess.Popen(["php", "-n", "-S", f"127.0.0.1:{port}",
                            str(HERE / "php/router.php")],
                           env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for _ in range(100):
            try:
                socket.create_connection(("127.0.0.1", port), timeout=0.2).close()
                break
            except OSError:
                time.sleep(0.05)

        def one(h):
            req = b"GET / HTTP/1.1\r\nHost: x\r\nConnection: close\r\nCookie: " + h + b"\r\n\r\n"
            for attempt in range(5):
                try:
                    with socket.create_connection(("127.0.0.1", port), timeout=10) as c:
                        c.sendall(req)
                        data = b""
                        while chunk := c.recv(65536):
                            data += chunk
                    body = data.split(b"\r\n\r\n", 1)[1]
                    return json.loads(body)
                except (OSError, IndexError, ValueError):
                    time.sleep(0.1 * (attempt + 1))
            raise RuntimeError(f"php failed on {h!r}")

        with concurrent.futures.ThreadPoolExecutor(8) as ex:
            results = list(ex.map(one, corpus))
        with open(out_path, "w") as f:
            for r in results:
                f.write(json.dumps(r) + "\n")
    finally:
        srv.terminate()
        srv.wait()


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--oracles", default="/tmp/cookieguard-oracles", type=Path)
    ap.add_argument("--corpus", required=True, type=Path)
    ap.add_argument("--out", required=True, type=Path)
    ap.add_argument("models", nargs="*")
    a = ap.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    data = a.corpus.read_bytes()
    n = data.count(b"\n")
    for model in a.models or MODELS:
        t = time.time()
        path = a.out / f"{model}.jsonl"
        if model == "php":
            run_php([bytes.fromhex(l) for l in data.decode().split("\n")[:-1]], path)
        else:
            cmd, env = command(model, a.oracles)
            with open(path, "wb") as f:
                subprocess.run(cmd, input=data, stdout=f, env=env, check=True)
        got = path.read_bytes().count(b"\n")
        if got != n:
            raise SystemExit(f"{model}: {got} results for {n} headers")
        print(f"{model}: {n} headers in {time.time() - t:.1f}s", file=sys.stderr)


if __name__ == "__main__":
    main()
