"""Ground truth: git itself. Writes each doc to a temp file, runs
`git config -f F --list -z`, returns the canonical {key: [values]} multimap."""
import json, subprocess, tempfile, os

docs = json.load(open("/tmp/probe_r5/gitconfig/docs.json"))
out = []
env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME="/tmp")
for d in docs:
    fd, path = tempfile.mkstemp(suffix=".gitconfig")
    os.write(fd, d.encode())
    os.close(fd)
    p = subprocess.run(["git", "config", "-f", path, "--list", "-z"],
                       capture_output=True, env=env)
    os.unlink(path)
    if p.returncode != 0:
        out.append("ERR")
        continue
    m = {}
    for rec in p.stdout.decode("utf-8", "replace").split("\0"):
        if not rec:
            continue
        k, _, v = rec.partition("\n")
        m.setdefault(k, []).append(v)
    out.append(m)
json.dump({"git 2.43.0 (oracle)": out}, open("/tmp/probe_r5/gitconfig/o_git.json", "w"), ensure_ascii=False)
print("git oracle done", sum(1 for x in out if x == "ERR"), "errors")
