#!/usr/bin/env python3
"""Who git says made a commit: user.*, author.*, committer.* and
user.useConfigOnly across the global and the repository config.

git reads six identity keys. author.name/author.email (and
committer.name/committer.email) win over user.name/user.email whatever
file each comes from, so an author.email in ~/.gitconfig beats the
user.email a repository sets for itself. An empty author.* falls back to
user.*; an empty user.* does not fall back to anything. And git copies a
name or email to the commit without '<', '>' and newlines and without
leading or trailing "crud" (whitespace, quotes, , : ; \\). Each case below
writes a global and a repository config (HOME otherwise empty, no system
config, no EMAIL or GIT_* variables unless the case sets them), makes an
empty commit in a new repository and records what git did.

usage: probe.py OUT.tsv   (GIT=... selects git; for a build tree, also
GIT_EXEC_PATH=<tree>)

OUT.tsv: case, global config, repository config, environment (each with
newlines as ' | '), then `ok` with the commit's author and committer, or
git's first fatal line (a tab or newline in what git wrote as \\t or
\\n). The account's own name, login and host are written as GECOS, USER
and HOST where git guessed them."""
import os, pwd, shutil, socket, subprocess, sys, tempfile

GIT = shutil.which(os.environ.get("GIT", "git"))
W = tempfile.mkdtemp()
HOME = f"{W}/home"
os.makedirs(HOME)
os.makedirs(f"{W}/templates")
base = {k: v for k, v in os.environ.items()
        if not k.startswith(("GIT_", "EMAIL")) and k not in ("NAME",)}
if "GIT_EXEC_PATH" in os.environ:
    base["GIT_EXEC_PATH"] = os.environ["GIT_EXEC_PATH"]
base.update(HOME=HOME, GIT_CONFIG_NOSYSTEM="1", LC_ALL="C", XDG_CONFIG_HOME=f"{HOME}/.config",
            GIT_TEMPLATE_DIR=f"{W}/templates")

PW = pwd.getpwuid(os.getuid())
GECOS = PW.pw_gecos.split(",")[0]
HOSTS = sorted({socket.gethostname(), socket.getfqdn()}, key=len, reverse=True)


def anonymize(s):
    for h in HOSTS:
        if h:
            s = s.replace(h, "HOST")
    s = s.replace(f"{PW.pw_name}@", "USER@")
    if GECOS:
        s = s.replace(f"{GECOS} <", "GECOS <").replace(f"'{GECOS}'", "'GECOS'")
    return s


def run(args, cwd, env):
    p = subprocess.run([GIT, *args], cwd=cwd, env=env, capture_output=True, timeout=60)
    return p.stdout.decode(errors="replace"), p.stderr.decode(errors="replace"), p.returncode


U = "[user]\n\tname = Ann\n\temail = ann@home.example\n"
CASES = [
    # (case, global, repository, environment)
    ("user in global", U, "", {}),
    ("repository user.email", U, "[user]\n\temail = ann@work.example\n", {}),
    ("repository user.name", U, "[user]\n\tname = Ann Work\n", {}),
    ("global author.email, repository user.email",
     U + "[author]\n\temail = old@home.example\n", "[user]\n\temail = ann@work.example\n", {}),
    ("global author.name, repository user.name",
     U + "[author]\n\tname = Old Ann\n", "[user]\n\tname = Ann Work\n", {}),
    ("global committer.email, repository user.email",
     U + "[committer]\n\temail = ci@home.example\n", "[user]\n\temail = ann@work.example\n", {}),
    ("global committer.name, repository user.name",
     U + "[committer]\n\tname = CI\n", "[user]\n\tname = Ann Work\n", {}),
    ("global author.email, repository author.email",
     U + "[author]\n\temail = old@home.example\n", "[author]\n\temail = ann@work.example\n", {}),
    ("global author.email, repository empty author.email",
     U + "[author]\n\temail = old@home.example\n", "[author]\n\temail =\n", {}),
    ("global author.email, repository empty quoted author.email",
     U + "[author]\n\temail = old@home.example\n", "[author]\n\temail = \"\"\n", {}),
    ("author.email without user.email", "[user]\n\tname = Ann\n[author]\n\temail = ann@home.example\n", "", {}),
    ("committer.email without user.email", "[user]\n\tname = Ann\n[committer]\n\temail = ann@home.example\n", "", {}),
    ("author.name without user.name", "[user]\n\temail = ann@home.example\n[author]\n\tname = Ann\n", "", {}),
    ("committer.name without user.name", "[user]\n\temail = ann@home.example\n[committer]\n\tname = Ann\n", "", {}),
    ("author and committer without user",
     "[author]\n\tname = Ann\n\temail = ann@home.example\n[committer]\n\tname = Ann\n\temail = ann@home.example\n", "", {}),
    ("empty user.email", "[user]\n\tname = Ann\n\temail =\n", "", {}),
    ("empty quoted user.email", "[user]\n\tname = Ann\n\temail = \"\"\n", "", {}),
    ("empty user.name", "[user]\n\tname =\n\temail = ann@home.example\n", "", {}),
    ("repository empty user.email", U, "[user]\n\temail =\n", {}),
    ("repository empty user.name", U, "[user]\n\tname =\n", {}),
    ("name of spaces", "[user]\n\tname = \"   \"\n\temail = ann@home.example\n", "", {}),
    ("name <>", "[user]\n\tname = <>\n\temail = ann@home.example\n", "", {}),
    ("name of crud", "[user]\n\tname = \",;:'\"\n\temail = ann@home.example\n", "", {}),
    ("name .", "[user]\n\tname = .\n\temail = ann@home.example\n", "", {}),
    ("name -", "[user]\n\tname = -\n\temail = ann@home.example\n", "", {}),
    ("name ending in .", "[user]\n\tname = Ann Jr.\n\temail = ann@home.example\n", "", {}),
    ("name in single quotes", "[user]\n\tname = 'Ann Lee'\n\temail = ann@home.example\n", "", {}),
    ("name in escaped double quotes", "[user]\n\tname = \\\"Ann Lee\\\"\n\temail = ann@home.example\n", "", {}),
    ("name with trailing comma", "[user]\n\tname = Lee, Ann,\n\temail = ann@home.example\n", "", {}),
    ("name with <email>", "[user]\n\tname = Ann <ann@home.example>\n\temail = ann@home.example\n", "", {}),
    ("name with newline", "[user]\n\tname = Ann\\nLee\n\temail = ann@home.example\n", "", {}),
    ("name with tab", "[user]\n\tname = Ann\\tLee\n\temail = ann@home.example\n", "", {}),
    ("name with leading space", "[user]\n\tname = \" Ann\"\n\temail = ann@home.example\n", "", {}),
    ("email in <>", "[user]\n\tname = Ann\n\temail = <ann@home.example>\n", "", {}),
    ("email as name <email>", "[user]\n\tname = Ann\n\temail = Ann Lee <ann@home.example>\n", "", {}),
    ("email in single quotes", "[user]\n\tname = Ann\n\temail = 'ann@home.example'\n", "", {}),
    ("email with trailing space", "[user]\n\tname = Ann\n\temail = \"ann@home.example \"\n", "", {}),
    ("email with space inside", "[user]\n\tname = Ann\n\temail = ann @home.example\n", "", {}),
    ("email of <>", "[user]\n\tname = Ann\n\temail = <>\n", "", {}),
    ("email without @", "[user]\n\tname = Ann\n\temail = ann\n", "", {}),
    ("email with newline", "[user]\n\tname = Ann\n\temail = ann@home\\n.example\n", "", {}),
    ("author.email as name <email>", U + "[author]\n\temail = Ann <ann@home.example>\n", "", {}),
    ("useConfigOnly, no email", "[user]\n\tname = Ann\n\tuseConfigOnly = true\n", "", {}),
    ("useConfigOnly, no name", "[user]\n\temail = ann@home.example\n\tuseConfigOnly = true\n", "", {}),
    ("useConfigOnly, repository user", "[user]\n\tuseConfigOnly = true\n", "[user]\n\tname = Ann\n\temail = ann@work.example\n", {}),
    ("useConfigOnly, EMAIL set", "[user]\n\tname = Ann\n\tuseConfigOnly = true\n", "", {"EMAIL": "ann@env.example"}),
    ("useConfigOnly, author.email only", "[user]\n\tname = Ann\n\tuseConfigOnly = true\n[author]\n\temail = ann@home.example\n", "", {}),
    ("useConfigOnly, empty user.email", "[user]\n\tname = Ann\n\temail =\n\tuseConfigOnly = true\n", "", {}),
    ("useConfigOnly = false in repository", "[user]\n\tname = Ann\n\tuseConfigOnly = true\n", "[user]\n\tuseConfigOnly = false\n", {"EMAIL": "ann@env.example"}),
    ("EMAIL, no user.email", "[user]\n\tname = Ann\n", "", {"EMAIL": "ann@env.example"}),
    ("EMAIL and user.email", U, "", {"EMAIL": "ann@env.example"}),
    ("EMAIL and author.email only", "[user]\n\tname = Ann\n[author]\n\temail = ann@home.example\n", "", {"EMAIL": "ann@env.example"}),
    ("GIT_AUTHOR_EMAIL and author.email", U + "[author]\n\temail = old@home.example\n", "", {"GIT_AUTHOR_EMAIL": "ann@env.example"}),
    ("GIT_COMMITTER_NAME and committer.name", U + "[committer]\n\tname = CI\n", "", {"GIT_COMMITTER_NAME": "Env"}),
    ("no identity", "", "", {}),
    ("name only", "[user]\n\tname = Ann\n", "", {}),
    ("email only", "[user]\n\temail = ann@home.example\n", "", {}),
    ("two user.email, last empty", "[user]\n\tname = Ann\n\temail = ann@home.example\n\temail =\n", "", {}),
    ("two author.email, last empty", U + "[author]\n\temail = old@home.example\n\temail =\n", "", {}),
]


def esc(s):
    """A tab or newline git wrote, as \\t or \\n."""
    return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n")


def flat(s):
    return s.rstrip("\n").replace("\n", " | ").replace("\t", "")


rows = []
for i, (case, glob, repo_cfg, extra) in enumerate(CASES):
    open(f"{HOME}/.gitconfig", "w").write(glob)
    env = dict(base, **extra)
    repo = f"{W}/r{i}"
    run(["init", "-q", repo], W, env)
    with open(f"{repo}/.git/config", "a") as f:
        f.write(repo_cfg)
    out, err, code = run(["commit", "-q", "--allow-empty", "-m", "x"], repo, env)
    if code == 0:
        log, _, _ = run(["log", "-1", "--format=%an%x00%ae%x00%cn%x00%ce"], repo, env)
        an, ae, cn, ce = (esc(x) for x in log.rstrip("\n").split("\0"))
        result = "ok\t" + anonymize(f"{an} <{ae}>\t{cn} <{ce}>")
    else:
        lines = [l for l in err.splitlines() if l.startswith(("fatal:", "error:"))]
        result = anonymize(lines[0] if lines else err.strip().splitlines()[-1]) + "\t-\t-"
    envtext = " ".join(f"{k}={v}" for k, v in extra.items()) or "-"
    rows.append((case, flat(glob) or "-", flat(repo_cfg) or "-", envtext, result))

version = run(["version"], W, base)[0].strip()
with open(sys.argv[1], "w") as f:
    f.write(f"# {version}: case, global config, repository config, environment, "
            "result (ok or git's message), author, committer\n")
    for r in rows:
        f.write("\t".join(r) + "\n")
shutil.rmtree(W)
