#!/usr/bin/env python3
"""http.sslCAInfo, sslCAPath, sslCert, sslKey and sslBackend: what git does
when the file a dotfile names is not on this machine, or the TLS library
is another.

A local HTTPS server (a certificate from a fresh CA, made with the openssl
command) answers every request with 404, and a plain HTTP server the
same. `git ls-remote URL` runs under each configuration, from a global
config file, with HOME and the config otherwise empty. 404 means git got
through TLS ("repository not found"); anything else is the TLS setup
failing, and git's message says how.

usage: probe.py OUT.tsv   (GIT=... selects git; for a build tree, also
GIT_EXEC_PATH=<tree> after `make git-remote-http git-remote-https`)

OUT.tsv: case, configuration (`;`-separated, as written in the file),
environment, scheme (https|http), exit status, git's first message (the
port and the temporary directory replaced by PORT and $W), and whether
git got through TLS (`reached` when the server answered 404)."""
import http.server, os, shutil, ssl, subprocess, sys, tempfile, threading

GIT = shutil.which(os.environ.get("GIT", "git"))
W = tempfile.mkdtemp()
HOME = f"{W}/home"
os.makedirs(HOME)


def sh(*args):
    subprocess.run(args, cwd=W, check=True, capture_output=True)


# A CA, a server certificate for 127.0.0.1, and a client certificate.
sh("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "ca.key",
   "-out", "ca.pem", "-days", "2", "-subj", "/CN=probe CA")
for name, ext in (("server", "subjectAltName=IP:127.0.0.1"), ("client", "")):
    sh("openssl", "req", "-newkey", "rsa:2048", "-nodes", "-keyout", f"{name}.key",
       "-out", f"{name}.csr", "-subj", f"/CN={name}")
    extfile = f"{W}/{name}.ext"
    open(extfile, "w").write(ext + "\n")
    sh("openssl", "x509", "-req", "-in", f"{name}.csr", "-CA", "ca.pem", "-CAkey", "ca.key",
       "-CAcreateserial", "-out", f"{name}.pem", "-days", "2", "-extfile", extfile)
shutil.copy(f"{W}/ca.pem", f"{HOME}/ca.pem")
open(f"{W}/garbage.pem", "w").write("not a certificate\n")
os.makedirs(f"{W}/capath")


class NotFound(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(404)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def log_message(self, *a):
        pass


def serve(tls):
    s = http.server.ThreadingHTTPServer(("127.0.0.1", 0), NotFound)
    if tls:
        ctx = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
        ctx.load_cert_chain(f"{W}/server.pem", f"{W}/server.key")
        s.socket = ctx.wrap_socket(s.socket, server_side=True)
    threading.Thread(target=s.serve_forever, daemon=True).start()
    return s.server_address[1]


PORTS = {"https": serve(True), "http": serve(False)}
base = {k: v for k, v in os.environ.items() if not k.startswith(("GIT_", "SSL_", "CURL_"))}
if "GIT_EXEC_PATH" in os.environ:
    base["GIT_EXEC_PATH"] = os.environ["GIT_EXEC_PATH"]
base.update(GIT_CONFIG_NOSYSTEM="1", HOME=HOME, GIT_TERMINAL_PROMPT="0", LC_ALL="C",
            XDG_CONFIG_HOME=f"{HOME}/.config")


def run(case, config, env=(), scheme="https"):
    port = PORTS[scheme]
    url = f"{scheme}://127.0.0.1:{port}/r.git"
    text = "".join(f"{line}\n" for line in config).replace("$W", W).replace("PORT", str(port))
    open(f"{HOME}/.gitconfig", "w").write(text)
    e = dict(base, **{k: v.replace("$W", W) for k, v in env})
    p = subprocess.run([GIT, "ls-remote", url], env=e, capture_output=True, timeout=60)
    out = p.stderr.decode(errors="replace").replace(W, "$W").replace(str(port), "PORT")
    first = next((l.strip() for l in out.splitlines() if l.strip()), "")
    reached = "reached" if "not found" in out else "-"
    return (case, "; ".join(l.strip() for l in config), " ".join(f"{k}={v}" for k, v in env), scheme,
            str(p.returncode), first, reached)


H = "[http]"
CA = "\tsslCAInfo = $W/ca.pem"
CASES = [
    ("nothing", []),
    ("cainfo", [H, CA]),
    ("cainfo missing", [H, "\tsslCAInfo = $W/no-such.pem"]),
    ("cainfo missing, no verify", [H, "\tsslCAInfo = $W/no-such.pem", "\tsslVerify = false"]),
    ("no verify", [H, "\tsslVerify = false"]),
    ("cainfo ~", [H, "\tsslCAInfo = ~/ca.pem"]),
    ("cainfo directory", [H, "\tsslCAInfo = $W/capath"]),
    ("cainfo not a certificate", [H, "\tsslCAInfo = $W/garbage.pem"]),
    ("cainfo empty", [H, "\tsslCAInfo ="]),
    ("cainfo :(optional) missing", [H, "\tsslCAInfo = :(optional)$W/no-such.pem"]),
    ("cainfo :(optional)", [H, "\tsslCAInfo = :(optional)$W/ca.pem"]),
    ("cert :(optional) missing", [H, CA, "\tsslCert = :(optional)$W/no-such.pem",
                                  "\tsslKey = $W/client.key"]),
    ("capath missing", [H, "\tsslCAPath = $W/no-such-dir"]),
    ("capath missing, cainfo", [H, CA, "\tsslCAPath = $W/no-such-dir"]),
    ("capath empty dir, cainfo", [H, CA, "\tsslCAPath = $W/capath"]),
    ("cert", [H, CA, "\tsslCert = $W/client.pem", "\tsslKey = $W/client.key"]),
    ("cert missing", [H, CA, "\tsslCert = $W/no-such.pem", "\tsslKey = $W/client.key"]),
    ("key missing", [H, CA, "\tsslCert = $W/client.pem", "\tsslKey = $W/no-such.key"]),
    ("key missing, no cert", [H, CA, "\tsslKey = $W/no-such.key"]),
    ("cert with key inside", [H, CA, "\tsslCert = $W/both.pem"]),
    ("cert empty", [H, CA, "\tsslCert ="]),
    ("key empty", [H, CA, "\tsslCert = $W/client.pem", "\tsslKey ="]),
    ("cert missing, no verify", [H, "\tsslVerify = false", "\tsslCert = $W/no-such.pem"]),
    ("cainfo missing, other URL", ['[http "https://other.example"]',
                                   "\tsslCAInfo = $W/no-such.pem"]),
    ("cainfo missing, this URL", ['[http "https://127.0.0.1:PORT"]',
                                  "\tsslCAInfo = $W/no-such.pem"]),
    ("cainfo, then missing for this URL", [H, CA, '[http "https://127.0.0.1:PORT"]',
                                            "\tsslCAInfo = $W/no-such.pem"]),
    ("cainfo missing, no verify for this URL", [H, "\tsslCAInfo = $W/no-such.pem",
                                                '[http "https://127.0.0.1:PORT"]',
                                                "\tsslVerify = false"]),
    ("cainfo missing, no verify for other URL", [H, "\tsslCAInfo = $W/no-such.pem",
                                                 '[http "https://other.example"]',
                                                 "\tsslVerify = false"]),
]
for b in ("openssl", "gnutls", "schannel", "secure-transport", "OpenSSL", "GnuTLS", ""):
    CASES.append((f"backend {b or 'empty'}", [H, CA, f"\tsslBackend = {b}"]))

open(f"{W}/both.pem", "w").write(open(f"{W}/client.pem").read() + open(f"{W}/client.key").read())
rows = []
for case, config in CASES:
    rows.append(run(case, config))
# Plain HTTP: is the TLS configuration read at all?
for case in ("cainfo missing", "cert missing", "backend schannel", "backend openssl"):
    rows.append(run(case, dict(CASES)[case], scheme="http"))
# The environment over the configuration.
rows.append(run("cainfo missing, GIT_SSL_CAINFO", dict(CASES)["cainfo missing"],
                env=(("GIT_SSL_CAINFO", "$W/ca.pem"),)))
rows.append(run("nothing, GIT_SSL_CAINFO missing", [],
                env=(("GIT_SSL_CAINFO", "$W/no-such.pem"),)))
rows.append(run("cainfo missing, GIT_SSL_NO_VERIFY", dict(CASES)["cainfo missing"],
                env=(("GIT_SSL_NO_VERIFY", "1"),)))
rows.append(run("cert missing, GIT_SSL_CERT", dict(CASES)["cert missing"],
                env=(("GIT_SSL_CERT", "$W/client.pem"),)))
rows.append(run("key missing, GIT_SSL_KEY", dict(CASES)["key missing"],
                env=(("GIT_SSL_KEY", "$W/client.key"),)))

version = subprocess.run([GIT, "version"], capture_output=True, text=True).stdout.strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: case, configuration, environment, scheme, exit status, "
            "first message, reached the server\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
shutil.rmtree(W)
