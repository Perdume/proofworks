#!/usr/bin/env python3
"""Deterministic case generator for composespec.

Writes JSON Lines (one case per line, sorted by id) to the path given as the
first argument (default: ../../crates/composespec/tests/data/cases.jsonl).

A case is what `docker compose [-f ...] [--env-file ...] [--profile ...]
[-p ...] [--project-directory ...] config` is given:

  {"id", "dir", "files": {relpath: content, "sub/": mkdir}, "env", "cwd",
   "config_files", "env_files", "profiles", "project_name", "project_dir"}

`dir` is an absolute scratch directory the oracle materializes the files in
(removed first). Every random choice comes from per-family random.Random
seeds, so the output is byte-identical on every run.
"""
import json
import os
import random
import sys

ROOT = "/tmp/composespec-cases"
CASES = []


def case(id_, files, env=None, cwd="", config_files=(), env_files=(), profiles=(), project_name="", project_dir=""):
    CASES.append({
        "id": id_,
        "dir": ROOT + "/" + id_,
        "files": files,
        "env": env or {},
        "cwd": cwd,
        "config_files": list(config_files),
        "env_files": list(env_files),
        "profiles": list(profiles),
        "project_name": project_name,
        "project_dir": project_dir,
    })


def q(s):
    """A YAML double-quoted scalar (JSON string syntax is valid YAML)."""
    return json.dumps(s, ensure_ascii=False)


def svc_yaml(services, top=""):
    out = ["services:"]
    for name, body in services:
        out.append("  %s:" % name)
        for line in body:
            out.append("    " + line)
    return "\n".join(out) + "\n" + top


# ---------------------------------------------------------------------------
# interpolation
# ---------------------------------------------------------------------------
SET_VARS = {"A": "alpha", "B": "b2", "EMPTY": "", "UNI": "h\u00e9llo \u2713", "SP": " a b ", "NUM": "8080", "DOL": "x$y"}
UNSET = ["U1", "U2", "NOPE"]


def interp_expr(r, depth=0):
    var = r.choice(list(SET_VARS) + UNSET)
    word = r.choice(["def", "", "x y", "1", "${B}", "$A", "a:b", "-", "}", "${U1:-in}"] if depth == 0 else ["d", "", "z"])
    k = r.randrange(16)
    if k == 0:
        return "$" + var
    if k == 1:
        return "${%s}" % var
    if k in (2, 3):
        return "${%s:-%s}" % (var, word)
    if k == 4:
        return "${%s-%s}" % (var, word)
    if k == 5:
        return "${%s:+%s}" % (var, word)
    if k == 6:
        return "${%s+%s}" % (var, word)
    if k == 7:
        return "${%s:?%s}" % (var, r.choice(["need it", "", "msg"]))
    if k == 8:
        return "${%s?%s}" % (var, r.choice(["required", ""]))
    if k == 9:
        return "$$"
    if k == 10:
        return "$$" + var
    if k == 11 and depth == 0:
        return "${%s:-%s}" % (var, interp_expr(r, 1))
    if k == 12:
        return r.choice(["${", "${}", "$", "${A:x}", "${1A}", "${A B}", "$-", "${A:-", "$}"])
    if k == 13:
        return "${%s:-%s}" % (var, "${%s}" % r.choice(UNSET + ["A"]))
    if k == 14:
        return "$" + var + r.choice(["_x", "-x", ".x", "x"])
    return "${%s:+${%s}}" % (var, r.choice(list(SET_VARS)))


def interp_template(r):
    parts = []
    for _ in range(r.randint(1, 3)):
        if r.random() < 0.4:
            parts.append(r.choice(["pre-", "/p/", "x", " ", "a:", "\u00fc"]))
        parts.append(interp_expr(r))
    return "".join(parts)


def gen_interp():
    r = random.Random(1001)
    places = [
        lambda t: ["image: " + q(t)],
        lambda t: ["image: a", "labels:", "  l: " + q(t)],
        lambda t: ["image: a", "environment:", "  E: " + q(t)],
        lambda t: ["image: a", "environment:", "  - " + q("E=" + t)],
        lambda t: ["image: a", "command: " + q(t)],
        lambda t: ["image: a", "working_dir: " + q("/w" + t)],
        lambda t: ["image: a", "hostname: " + q(t)],
        lambda t: ["image: a", "entrypoint: [" + q(t) + ", b]"],
        lambda t: ["image: a", "x-ext: " + q(t)],
        lambda t: ["image: a", "labels: [" + q("k=" + t) + "]"],
    ]
    for i in range(700):
        t = interp_template(r)
        body = r.choice(places)(t)
        mode = r.randrange(4)
        env, files = {}, {}
        names = list(SET_VARS)
        r.shuffle(names)
        shell = names[: r.randint(0, len(names))]
        for n in shell:
            env[n] = SET_VARS[n]
        if mode >= 2:
            dot = [n for n in names if n not in shell or r.random() < 0.3]
            lines = []
            for n in dot:
                v = SET_VARS[n] if n not in env else "dot-" + SET_VARS[n]
                lines.append("%s=%s" % (n, json.dumps(v, ensure_ascii=False) if r.random() < 0.5 else "'" + v.replace("'", "") + "'"))
            files[".env"] = "\n".join(lines) + "\n"
        files["compose.yaml"] = svc_yaml([("web", body)])
        case("interp-%04d" % i, files, env=env)


# ---------------------------------------------------------------------------
# .env / env_file / environment precedence
# ---------------------------------------------------------------------------
DOTENV_LINES = [
    "K1=v1", "K2='single quoted'", 'K3="double\\nquoted"', "export K4=exported", "K5=", "K6", "# comment",
    "K7=with # hash", "K8=${K1}-ref", "K9=${UNDEF:-dflt}", "K10=  spaced  ", 'K11="a ${K1} b"', "K12='${K1}'",
    "K13=a=b=c", "K14=\u00fcnicode", "", "K15=${SHELLV}", "K16=$K1", 'K17="multi\nline"', "K1=override",
]


def dotenv(r, n):
    return "\n".join(r.sample(DOTENV_LINES, n)) + "\n"


def gen_envprec():
    r = random.Random(2002)
    for i in range(400):
        files = {}
        env = {}
        if r.random() < 0.6:
            env["SHELLV"] = "from-shell"
        if r.random() < 0.3:
            env["K1"] = "shell-k1"
        body = ["image: a"]
        k = r.randrange(6)
        if k <= 1:
            files["app.env"] = dotenv(r, r.randint(1, 6))
            body.append("env_file: app.env" if k == 0 else "env_file: [app.env]")
        elif k == 2:
            files["a.env"] = dotenv(r, r.randint(1, 4))
            files["b.env"] = dotenv(r, r.randint(1, 4))
            body += ["env_file:", "  - a.env", "  - path: b.env", "    required: %s" % r.choice(["true", "false"])]
        elif k == 3:
            body += ["env_file:", "  - path: missing.env", "    required: %s" % r.choice(["true", "false"])]
            if r.random() < 0.5:
                files["sub/x.env"] = dotenv(r, 2)
                body += ["  - sub/x.env"]
        elif k == 4:
            files["app.env"] = dotenv(r, 3)
            body += ["env_file:", "  - path: app.env", "    format: %s" % r.choice(["raw", "weird", "dotenv"])]
        if r.random() < 0.7:
            if r.random() < 0.5:
                body.append("environment:")
                for kk in r.sample(["K1", "K2", "SHELLV", "NEW", "K5", "K6", "COMPOSE_PROJECT_NAME", "PWD"], r.randint(1, 4)):
                    body.append("  - " + r.choice([kk, kk + "=set-" + kk, kk + "=", kk + "=${K1:-x}"]))
            else:
                body.append("environment:")
                for kk in r.sample(["K1", "K2", "SHELLV", "NEW", "K5", "EMPTYV"], r.randint(1, 4)):
                    body.append("  %s: %s" % (kk, r.choice(["", "null", "v", "1", "true", "${SHELLV:-d}", "'01'"])))
        if r.random() < 0.5:
            files[".env"] = dotenv(r, r.randint(1, 5))
        env_files = []
        if r.random() < 0.25:
            files["alt.env"] = dotenv(r, r.randint(1, 4))
            env_files = ["alt.env"] if r.random() < 0.7 else ["alt.env", ".env"]
        if r.random() < 0.2:
            body.append("labels: {from: \"${K1:-none}/${K8:-none}\"}")
        files["compose.yaml"] = svc_yaml([("web", body)])
        case("envprec-%04d" % i, files, env=env, env_files=env_files)


# ---------------------------------------------------------------------------
# typed fields
# ---------------------------------------------------------------------------
FIELDS = {
    "ports": ["['80']", "['8080:80']", "['127.0.0.1:8080:80/udp']", "['8000-8001:80-81']", "[80, '443:443']",
              "['[::1]:80:80']", "[{target: 80, published: '8080', protocol: tcp, mode: host}]", "['x:80']",
              "['80/sctp']", "['65536']", "['9090-9091:8080']", "[{target: 80, published: 8080, name: web, app_protocol: http}]",
              "['0.0.0.0:80:80']", "['80-79']"],
    "expose": ["['80', 443]", "['8000-8002']", "[80/tcp]"],
    "volumes": ["['./data:/data']", "['data:/data:ro']", "['/abs:/x:rw,z']", "['~/h:/h']", "['/tmp:/tmp:nocopy']",
                "[{type: bind, source: ./s, target: /t, bind: {create_host_path: true}}]",
                "[{type: volume, source: v, target: /v, volume: {nocopy: true, subpath: sp}}]",
                "[{type: tmpfs, target: /t, tmpfs: {size: 10m, mode: 0755}}]", "['/only']", "['a:b:c:d']",
                "[{type: bind, source: ../up, target: /u, read_only: true}]", "['.:/code:cached']", "[{type: npipe, source: x, target: y}]"],
    "mem_limit": ["1g", "512m", "1073741824", "'1.5gb'", "100k", "1b", "x", "-1", "0"],
    "memswap_limit": ["-1", "2g", "0"],
    "shm_size": ["64m", "'2gb'", "1024"],
    "cpus": ["0.5", "'1.5'", "2", "'x'", "0.000000001", "1e3"],
    "cpu_shares": ["512", "'1024'"],
    "stop_grace_period": ["10s", "1m30s", "'1h'", "500ms", "1.5s", "x", "10"],
    "healthcheck": ["{test: [CMD, curl, -f, http://x], interval: 30s, timeout: 10s, retries: 3, start_period: 40s}",
                    "{test: curl -f x}", "{disable: true}", "{test: [NONE]}", "{test: [CMD-SHELL, 'exit 0'], start_interval: 5s}",
                    "{interval: 1m}", "{test: ['CMD'], retries: -1}"],
    "ulimits": ["{nofile: {soft: 1024, hard: 2048}}", "{nproc: 65535}", "{core: {soft: 0, hard: 0}, memlock: -1}", "{nofile: {soft: 1}}"],
    "deploy": ["{replicas: 2}", "{resources: {limits: {cpus: '0.5', memory: 50M}, reservations: {memory: 20M}}}",
               "{mode: global}", "{restart_policy: {condition: on-failure, delay: 5s, max_attempts: 3}}",
               "{labels: [a=b]}", "{placement: {constraints: [node.role == manager]}}",
               "{resources: {reservations: {devices: [{capabilities: [gpu], count: all}]}}}",
               "{resources: {reservations: {devices: [{capabilities: [gpu], count: 2, driver: nvidia}]}}}",
               "{update_config: {parallelism: 2, delay: 10s, order: stop-first}}", "{replicas: -1}"],
    "devices": ["['/dev/sda:/dev/xvda:rwm']", "['/dev/a']", "['/dev/a:/dev/b']", "[{source: /dev/x, target: /dev/y, permissions: r}]", "['a:b:c:d']"],
    "extra_hosts": ["['somehost:162.242.195.82']", "['h=1.2.3.4']", "{h: 1.2.3.4}", "['h:::1']", "{a: [1.1.1.1, 2.2.2.2]}", "['bad']"],
    "sysctls": ["{net.core.somaxconn: 1024}", "['net.ipv4.tcp_syncookies=0']", "['a']"],
    "tmpfs": ["/run", "['/run', '/tmp:size=64m']"],
    "logging": ["{driver: syslog, options: {syslog-address: 'tcp://x:123'}}", "{options: {max-size: 10m}}"],
    "build": [".", "./dir", "{context: ., dockerfile: Dockerfile.dev, args: [A=1, B], target: prod}",
              "{context: ., args: {X: 1, Y: null}}", "{context: https://github.com/x/y.git}", "{dockerfile_inline: 'FROM a'}",
              "{context: ., ssh: [default], cache_from: [a], platforms: [linux/amd64]}", "{context: ., ssh: {mykey: /k}}",
              "{context: ., secrets: [s1]}", "{context: ., additional_contexts: {b: ../b}}", "{context: ., shm_size: 1g, network: host}"],
    "command": ["echo hi", "[echo, hi]", "'sh -c \"a && b\"'", "''", "[]", "'a \"b c\" d\\\\ e'", "'unterminated \"q'", "'a; b | c'"],
    "entrypoint": ["/bin/sh", "[/bin/sh, -c]", "''", "[]"],
    "restart": ["always", "unless-stopped", "on-failure:3", "'no'", "no"],
    "pull_policy": ["always", "missing", "if_not_present", "build", "every_12h", "daily"],
    "networks": ["[front, back]", "{front: {aliases: [x], ipv4_address: 172.16.238.10}, back: null}", "{front: {priority: 100, mac_address: '02:42:ac:11:65:43'}}", "[undefinednet]"],
    "network_mode": ["host", "none", "service:other", "'container:x'"],
    "depends_on": ["[other]", "{other: {condition: service_healthy}}", "{other: {condition: service_started, restart: true, required: false}}", "[missing]", "[web]"],
    "dns": ["8.8.8.8", "[8.8.8.8, 1.1.1.1]"],
    "cap_add": ["[ALL]", "[NET_ADMIN, SYS_TIME]"],
    "security_opt": ["['label:user:USER']"],
    "user": ["'1000:1000'", "root", "1000"],
    "init": ["true", "false"],
    "privileged": ["true", "'true'", "yes"],
    "read_only": ["true", "on"],
    "tty": ["true"],
    "stdin_open": ["true"],
    "scale": ["2", "0"],
    "platform": ["linux/arm64"],
    "secrets": ["[s1]", "[{source: s1, target: /run/x, mode: 0400, uid: '1000'}]", "[nosuch]"],
    "configs": ["[c1]", "[{source: c1, target: /etc/c, mode: 0440}]"],
    "labels": ["[a=b, c]", "{a: 1, b: true, c: null, d: 1.5}", "['a=b=c', 'x=']"],
    "annotations": ["{a: b}", "[a=b]"],
    "group_add": ["[mail, 1000]"],
    "blkio_config": ["{weight: 300, device_read_bps: [{path: /dev/sda, rate: 12mb}]}"],
    "cpu_count": ["2"],
    "cpu_period": ["'100000'", "100000"],
    "cpu_quota": ["'50000'"],
    "cpu_rt_runtime": ["'400ms'", "95000"],
    "pids_limit": ["100", "-1"],
    "oom_score_adj": ["-500"],
    "storage_opt": ["{size: 1G}"],
    "gpus": ["all", "[{driver: nvidia, count: 1}]"],
    "develop": ["{watch: [{path: ./src, action: sync, target: /src, ignore: [node_modules/]}]}", "{watch: [{path: ., action: rebuild}]}", "{watch: [{path: ., action: sync}]}"],
    "post_start": ["[{command: [echo, hi], user: root}]"],
    "attach": ["false"],
    "mac_address": ["'02:42:ac:11:65:43'"],
    "stop_signal": ["SIGUSR1"],
    "use_api_socket": ["true"],
    "models": ["[m1]", "{m1: {endpoint_var: URL, model_var: M}}"],
    "provider": ["{type: awesomecloud, options: {type: mysql, size: 256}}"],
    "label_file": ["./labels.env", "[./labels.env, ./missing.env]"],
    "container_name": ["my-web", "'bad name'"],
    "volumes_from": ["[other]", "['container:x:ro']"],
    "links": ["[other]", "['other:alias']"],
    "external_links": ["[redis_1]"],
    "isolation": ["default"],
    "domainname": ["example.com"],
    "env_file": ["missing.env", "[{path: missing.env, required: false}]"],
    "credential_spec": ["{file: my.json}"],
    "cgroup": ["host", "private"],
    "ipc": ["host", "'service:other'"],
    "pid": ["host"],
    "uts": ["host"],
    "userns_mode": ["host"],
    "runtime": ["runc"],
    "image": ["'nginx:1.25'", "'redis@sha256:0123456789012345678901234567890123456789012345678901234567890123'", "''", "'UPPER'"],
}

# Values compose rejects on their own. A case holds at most one of them: when a
# service has several bad attributes, which error compose reports depends on Go's
# randomized map iteration order (transform, validation and consistency checks all
# range over maps), so the oracle's answer would not be reproducible.
INVALID = {
    ("command", "'unterminated \"q'"), ("cpu_rt_runtime", "'400ms'"), ("cpus", "'x'"), ("depends_on", "[missing]"),
    ("depends_on", "[web]"), ("deploy", "{replicas: -1}"), ("develop", "{watch: [{path: ., action: sync}]}"),
    ("devices", "['a:b:c:d']"), ("env_file", "missing.env"), ("extra_hosts", "['bad']"),
    ("healthcheck", "{test: ['CMD'], retries: -1}"), ("image", "''"), ("label_file", "[./labels.env, ./missing.env]"),
    ("mem_limit", "x"), ("mem_limit", "-1"), ("networks", "[undefinednet]"), ("ports", "['x:80']"), ("ports", "['65536']"),
    ("ports", "['80-79']"), ("secrets", "[nosuch]"), ("stop_grace_period", "x"), ("stop_grace_period", "10"),
    ("ulimits", "{nofile: {soft: 1}}"), ("user", "1000"), ("volumes", "['data:/data:ro']"),
    ("volumes", "[{type: volume, source: v, target: /v, volume: {nocopy: true, subpath: sp}}]"),
}

TOP = {
    "s1": "secrets:\n  s1:\n    file: ./secret.txt\n",
    "c1": "configs:\n  c1:\n    content: |\n      hello ${A:-x}\n",
    "m1": "models:\n  m1:\n    model: ai/smollm2\n",
    "front": "networks:\n  front: {}\n  back:\n    driver: bridge\n",
}


def gen_fields():
    r = random.Random(3003)
    keys = sorted(FIELDS)
    i = 0
    # every value of every field once
    for k in keys:
        for v in FIELDS[k]:
            emit_field_case(r, i, [(k, v)])
            i += 1
    # random combinations
    for _ in range(700):
        chosen = r.sample(keys, r.randint(2, 5))
        kvs, bad = [], 0
        for k in chosen:
            vals = [v for v in FIELDS[k] if bad == 0 or (k, v) not in INVALID]
            if not vals:
                continue
            v = r.choice(vals)
            bad += (k, v) in INVALID
            kvs.append((k, v))
        emit_field_case(r, i, kvs)
        i += 1


def emit_field_case(r, i, kvs):
    body = []
    if not any(k in ("image", "build") for k, _ in kvs):
        body.append("image: a")
    for k, v in kvs:
        body.append("%s: %s" % (k, v))
    services = [("web", body)]
    text = " ".join(v for _, v in kvs)
    if "other" in text or any(k in ("network_mode", "ipc") for k, _ in kvs):
        services.append(("other", ["image: b"]))
    top = ""
    if "s1" in text:
        top += TOP["s1"]
    if "c1" in text:
        top += TOP["c1"]
    if "m1" in text:
        top += TOP["m1"]
    if "front" in text:
        top += TOP["front"]
    files = {"compose.yaml": svc_yaml(services, top)}
    if "labels.env" in text:
        files["labels.env"] = "L1=one\nL2=${A:-two}\n"
    env = {"A": "alpha"} if r.random() < 0.5 else {}
    case("fields-%04d" % i, files, env=env)


# ---------------------------------------------------------------------------
# scalar emission (labels values through go-yaml's encoder)
# ---------------------------------------------------------------------------
ATOMS = ["", " ", "a", "yes", "No", "on", "OFF", "y", "n", "~", "null", "Null", "true", "1", "-1", "0x1F", "0o17", "017",
         "1e3", "1_000", "1:20", "190:20:30", ".5", "+.5", "1.", ".inf", "-.Inf", ".nan", "<<", "=", "-", "--", "---", "...",
         "? x", "- x", ": x", "x:", "x: y", "x #y", "#x", "&a", "*a", "!t", "|", ">", "%x", "@x", "`x", "'", '"', "{", "}", "[",
         "]", ",", "a,b", "\t", "\n", "a\nb", "a\n", "\na", " a", "a ", "a\tb", "\u00e9", "\u4e2d\u6587", "\U0001F600",
         "\u0085", "\u00a0", "\u2028", "\ufeff", "\x7f", "\x01", "\\", "\\n", "2024-01-02", "2024-01-02T10:00:00Z", "12:30",
         "0", "00", "+1", "0b101", "1.5e+300", "x" * 90, ("word " * 20).strip(), "a" * 130, "%", "$$", "\r", "a\r\nb"]


def gen_scalars():
    r = random.Random(4004)
    for i in range(450):
        n = r.randint(1, 4)
        lines = ["image: a", "labels:"]
        for j in range(n):
            s = "".join(r.choice(ATOMS) for _ in range(r.randint(1, 3)))
            lines.append("  k%d: %s" % (j, q(s.replace("$", "$$"))))
        if r.random() < 0.3:
            k = "".join(r.choice(ATOMS) for _ in range(r.randint(1, 2)))
            lines.append("  %s: v" % q(k.replace("$", "$$")))
        case("scalars-%04d" % i, {"compose.yaml": svc_yaml([("web", lines)])})


# ---------------------------------------------------------------------------
# multi-file merge, !reset, !override
# ---------------------------------------------------------------------------
MERGE_ATTRS = {
    "image": ["a", "b:2"],
    "command": ["[a, b]", "x y", "[c]"],
    "entrypoint": ["[/e]", "/f"],
    "environment": ["{A: 1, B: 2}", "[A=3, C=4]", "{B: null}"],
    "labels": ["{l1: a}", "[l2=b, l1=c]"],
    "ports": ["['80:80']", "['80:80', '443:443']", "['8080:80']", "[{target: 80, published: '81'}]"],
    "expose": ["['1']", "['1', '2']"],
    "volumes": ["['./a:/data']", "['./b:/data:ro']", "['v:/other']", "[{type: volume, source: v, target: /data}]"],
    "dns": ["[1.1.1.1]", "8.8.8.8"],
    "networks": ["[n1]", "{n1: {aliases: [x]}}", "{n2: {}}"],
    "depends_on": ["[db]", "{db: {condition: service_healthy}}"],
    "build": [".", "{context: ., args: {X: 1}}", "{args: [Y=2]}"],
    "secrets": ["[s1]", "[{source: s1, target: t}]"],
    "extra_hosts": ["['h:1.1.1.1']", "{h: 2.2.2.2}"],
    "ulimits": ["{nofile: 10}", "{nofile: {soft: 1, hard: 2}}"],
    "healthcheck": ["{test: [CMD, a]}", "{interval: 5s}"],
    "deploy": ["{replicas: 2}", "{resources: {limits: {memory: 10m}}}"],
    "env_file": ["e1.env", "[e2.env]"],
    "profiles": ["[p1]", "[p2]"],
    "logging": ["{driver: json-file}", "{options: {max-size: 1m}}"],
    "cap_add": ["[A]", "[B, A]"],
    "devices": ["['/dev/a:/dev/a']", "['/dev/b:/dev/a']"],
    "dns_search": ["[a.com]"],
    "tmpfs": ["[/t]", "/u"],
}


def merge_file(r, attrs, tags):
    body = []
    for k in attrs:
        v = r.choice(MERGE_ATTRS[k])
        tag = ""
        if tags and r.random() < 0.25:
            tag = r.choice(["!reset ", "!override "])
            if tag == "!reset " and r.random() < 0.5:
                v = r.choice(["null", "[]", "{}"])
        body.append("%s: %s%s" % (k, tag, v))
    return body


def gen_merge():
    r = random.Random(5005)
    keys = sorted(MERGE_ATTRS)
    top0 = "networks:\n  n1: {}\n  n2: {}\nsecrets:\n  s1: {file: ./s.txt}\nvolumes:\n  v: {}\n"
    for i in range(450):
        nfiles = r.randint(2, 3)
        texts = []
        for f in range(nfiles):
            services = []
            for sname in ["web", "db"] if f == 0 else ["web", "db"][: r.randint(1, 2)]:
                attrs = r.sample([k for k in keys if sname == "web" or k != "depends_on"], r.randint(1, 5))
                body = merge_file(r, attrs, f > 0)
                if f == 0 and not any(a in ("image", "build") for a in attrs):
                    body.insert(0, "image: base")
                if f > 0 and sname == "web" and r.random() < 0.05:
                    services.append((sname, ["!reset"]))
                    continue
                services.append((sname, body))
            texts.append(svc_yaml(services, top0 if f == 0 else ""))
        files = {"e1.env": "E1=1\n", "e2.env": "E2=2\n"}
        if r.random() < 0.5:
            names = ["compose.yaml"] + ["over%d.yaml" % k for k in range(1, nfiles)]
            cfg = names
        else:
            names = ["compose.yaml", "compose.override.yaml"][:nfiles]
            if nfiles == 3:
                names.append("third.yaml")
                cfg = names
            else:
                cfg = []
        for n, t in zip(names, texts):
            files[n] = t
        prof = ["p1"] if r.random() < 0.3 else []
        case("merge-%04d" % i, files, config_files=cfg, profiles=prof)


# ---------------------------------------------------------------------------
# extends
# ---------------------------------------------------------------------------
def gen_extends():
    r = random.Random(6006)
    for i in range(250):
        files = {}
        k = r.randrange(7)
        base_attrs = r.sample(sorted(MERGE_ATTRS), r.randint(1, 4))
        base = merge_file(r, base_attrs, False)
        if not any(a in ("image", "build") for a in base_attrs):
            base.insert(0, "image: base")
        child = merge_file(r, r.sample(sorted(MERGE_ATTRS), r.randint(0, 3)), False)
        top = "networks:\n  n1: {}\n  n2: {}\nsecrets:\n  s1: {file: ./s.txt}\nvolumes:\n  v: {}\n"
        files["e1.env"] = "E1=1\n"
        files["e2.env"] = "E2=2\n"
        if k == 0:
            files["compose.yaml"] = svc_yaml([("base", base), ("db", ["image: d"]), ("web", ["extends: base"] + child)], top)
        elif k == 1:
            files["compose.yaml"] = svc_yaml([("base", base), ("db", ["image: d"]), ("web", ["extends: {service: base}"] + child)], top)
        elif k == 2:
            files["common/base.yaml"] = svc_yaml([("base", base + ["volumes: ['./data:/d']", "env_file: [b.env]", "build: ."])])
            files["common/b.env"] = "B=1\n"
            files["compose.yaml"] = svc_yaml([("db", ["image: d"]), ("web", ["extends: {file: common/base.yaml, service: base}"] + child)], top)
        elif k == 3:
            files["compose.yaml"] = svc_yaml([("a", ["extends: a", "image: x"]), ("web", ["image: w"])])
        elif k == 4:
            files["compose.yaml"] = svc_yaml([("web", ["extends: {service: nosuch}"] + child)], top)
        elif k == 5:
            files["compose.yaml"] = svc_yaml([("base", base), ("mid", ["extends: base", "labels: {m: 1}"]), ("db", ["image: d"]),
                                              ("web", ["extends: mid"] + child)], top)
        else:
            files["other.yaml"] = svc_yaml([("base", base)])
            files["compose.yaml"] = svc_yaml([("db", ["image: d"]), ("web", ["extends:", "  file: ${F:-other.yaml}", "  service: base"] + child)], top)
        case("extends-%04d" % i, files)


# ---------------------------------------------------------------------------
# profiles
# ---------------------------------------------------------------------------
def gen_profiles():
    r = random.Random(7007)
    for i in range(200):
        services = []
        names = ["web", "db", "cache", "tool"]
        for n in names:
            body = ["image: " + n]
            if r.random() < 0.6:
                body.append("profiles: [%s]" % ", ".join(r.sample(["dev", "test", "debug", '"${P:-dev}"'], r.randint(1, 2))))
            if n == "web" and r.random() < 0.5:
                dep = r.choice([x for x in names if x != n])
                body.append("depends_on: [%s]" % dep if r.random() < 0.6 else "depends_on: {%s: {condition: service_started, required: false}}" % dep)
            services.append((n, body))
        env = {}
        prof = []
        k = r.randrange(4)
        if k == 1:
            prof = r.sample(["dev", "test", "debug", "*", "none"], r.randint(1, 2))
        elif k == 2:
            env["COMPOSE_PROFILES"] = ",".join(r.sample(["dev", "test", "debug", "*"], r.randint(1, 2)))
        elif k == 3:
            env["COMPOSE_PROFILES"] = "test"
            prof = ["debug"]
        if r.random() < 0.3:
            env["P"] = "test"
        case("profiles-%04d" % i, {"compose.yaml": svc_yaml(services)}, env=env, profiles=prof)


# ---------------------------------------------------------------------------
# schema errors
# ---------------------------------------------------------------------------
BAD = [
    ("services.web", "foo: 1"), ("services.web", "image: [a]"), ("services.web", "ports: 80"), ("services.web", "build: {foo: 1}"),
    ("top", "foo: 1"), ("services.web", "restart: [x]"), ("services.web", "pull_policy: sometimes"), ("services.web", "cpu_count: -1"),
    ("services.web", "depends_on: {db: {restart: true}}"), ("services.web", "x-n: .nan"), ("services.web", "x-i: .inf"),
    ("services.web", "deploy: {mode: 5}"), ("services.web", "healthcheck: {test: 5}"), ("services.web", "ulimits: {nofile: {soft: 1}}"),
    ("services.web", "networks: {n: {aliases: 5}}"), ("services.web", "volumes: [{type: bind}]"), ("services.web", "volumes: [{type: weird, target: /x}]"),
    ("top", "volumes: {v: {external: {name: x}, driver: y}}"), ("services.web", "secrets: [{source: 5}]"), ("top", "version: 3"),
    ("top", "name: 5"), ("services.web", "ports: [{target: x}]"), ("services.web", "expose: [true]"), ("services.web", "depends_on: [1]"),
    ("services.web", "develop: {watch: [{path: x}]}"), ("services.web", "mem_limit: true"), ("services.web", "cpus: [1]"),
    ("services.web", "extra_hosts: 5"), ("services.web", "logging: {driver: x, options: {a: [1]}}"), ("top", "configs: {c: {}}"),
    ("top", "secrets: {s: {file: x, environment: y}}"), ("services.web", "gpus: 5"), ("services.web", "blkio_config: {weight: x}"),
    ("services.web", "environment: [1, [2]]"), ("services.web", "labels: {a: [1]}"), ("services.web", "command: {a: 1}"),
    ("services.web", "healthcheck: {retries: x}"), ("services.web", "stop_grace_period: 5"), ("services.web", "x-ok: {any: [1]}"),
    ("top", "x-top: 1"), ("top", "networks: {n: {ipam: {config: [{subnet: 1}]}}}"), ("top", "networks: {n: {foo: 1}}"),
    ("services.web", "deploy: {resources: {limits: {cpus: [1]}}}"), ("services.web", "ports: ['80', '80']"),
    ("services.web", "dns: [1, 1]"), ("services.web", "cap_add: [A, A]"), ("services.web", "volumes: [{type: volume, target: /x, foo: 1}]"),
    ("services.web", "build: {context: ., args: [[1]]}"), ("services.web", "scale: x"), ("services.web", "privileged: 'yes'"),
    ("services.web", "init: 1"), ("services.web", "user: 5"), ("services.web", "working_dir: 5"), ("services.web", "image: 5"),
    ("services.web", "image: true"), ("services.web", "image: 1.5"), ("services.web", "image: null"), ("services.web", "env_file: [{required: true}]"),
    ("top", "services: []"), ("top", "include: 5"), ("top", "volumes: []"), ("services.web", "post_start: [{user: x}]"),
    ("services.web", "models: [1]"), ("services.web", "provider: {}"), ("services.web", "provider: {type: x, options: {a: [1, {b: 2}]}}"),
]


def gen_schema():
    i = 0
    for where, line in BAD:
        # the bad attribute in `web`, then in `db` next to valid attributes
        for variant in range(2):
            if where == "top":
                if line.startswith("services:"):
                    text = line + "\n"
                else:
                    text = svc_yaml([("web", ["image: a"]), ("db", ["image: d"])], line + "\n")
                    if variant:
                        text = line + "\n" + svc_yaml([("web", ["image: a", "ports: ['80']"])])
            else:
                key = line.split(":", 1)[0]
                bad = [l for l in ["image: a"] if not l.startswith(key + ":")] + [line]
                if variant:
                    text = svc_yaml([("web", ["image: a", "labels: [a=b]"]), ("db", bad + ["environment: {A: 1}"])])
                else:
                    text = svc_yaml([("web", bad), ("db", ["image: d"])])
            case("schema-%04d" % i, {"compose.yaml": text})
            i += 1


# ---------------------------------------------------------------------------
# project name, file discovery, directories, top-level resources
# ---------------------------------------------------------------------------
def gen_project():
    r = random.Random(9009)
    simple = svc_yaml([("web", ["image: a", "build: ./ctx", "volumes: ['./d:/d']", "env_file: [{path: e.env, required: false}]"])])
    for i in range(220):
        files = {}
        env = {}
        cfg = []
        cwd = ""
        pname = ""
        pdir = ""
        k = r.randrange(10)
        sub = r.choice(["App_Dir", "my.app", "x", "UPPER", "-dash", "123", "a b", "\u00e9t\u00e9"])
        if k == 0:
            files[sub + "/compose.yaml"] = simple
            cwd = sub
        elif k == 1:
            files[sub + "/docker-compose.yml"] = simple
            files[sub + "/docker-compose.override.yml"] = svc_yaml([("web", ["labels: {o: 1}"])])
            cwd = sub
        elif k == 2:
            files["compose.yaml"] = simple
            files["compose.yml"] = svc_yaml([("other", ["image: o"])])
        elif k == 3:
            files["a/one.yaml"] = simple
            files["b/two.yaml"] = svc_yaml([("web", ["volumes: ['./two:/two']"])])
            cfg = ["a/one.yaml", "b/two.yaml"]
        elif k == 4:
            files["a/one.yaml"] = simple
            files["b/two.yaml"] = svc_yaml([("web", ["labels: [x=1]"])])
            env["COMPOSE_FILE"] = r.choice(["a/one.yaml:b/two.yaml", "a/one.yaml", "a/one.yaml;b/two.yaml"])
            if r.random() < 0.5:
                env["COMPOSE_PATH_SEPARATOR"] = ";"
        elif k == 5:
            files["deep/sub/compose.yaml"] = simple
            cwd = "deep/sub/inner/" if r.random() < 0.5 else "deep/sub"
            files["deep/sub/inner/"] = ""
        elif k == 6:
            files["compose.yaml"] = simple
            pdir = r.choice(["proj", "./proj", "../elsewhere"])
            files["proj/"] = ""
            files["proj/.env"] = "ENVV=fromproj\nCOMPOSE_PROJECT_NAME=dotname\n"
        elif k == 7:
            files["compose.yaml"] = "name: ${N:-fromfile}\n" + simple
            if r.random() < 0.5:
                env["N"] = r.choice(["Valid_Name", "bad name", "UP", "ok-1"])
        elif k == 8:
            files["compose.yaml"] = simple
            files[".env"] = "COMPOSE_PROJECT_NAME=%s\n" % r.choice(["fromdotenv", "Bad Name", ""])
        else:
            files["compose.yaml"] = simple
        if r.random() < 0.3:
            pname = r.choice(["cli", "Cli_Name", "a.b", "-x", "ok1"])
        if r.random() < 0.2:
            env["COMPOSE_PROJECT_NAME"] = r.choice(["envname", "Env Name"])
        case("project-%04d" % i, files, env=env, cwd=cwd, config_files=cfg, project_name=pname, project_dir=pdir)


RES_INVALID = {"{external: true, driver: x}", "{external: true, labels: [a=b]}", "{content: inline}"}

RES = {
    "networks": ["{}", "{driver: overlay, attachable: true}", "{external: true}", "{external: true, name: real}",
                 "{external: {name: legacy}}", "{name: custom, labels: [a=b]}", "{ipam: {driver: default, config: [{subnet: 172.28.0.0/16, gateway: 172.28.0.1}]}}",
                 "{internal: true, enable_ipv6: true}", "{driver_opts: {com.docker.network.bridge.name: br0}}", "{external: true, driver: x}"],
    "volumes": ["{}", "{driver: local}", "{external: true}", "{name: '${A:-vol}'}", "{driver_opts: {type: nfs, o: 'addr=1.2.3.4'}}",
                "{labels: {a: b}}", "{external: {name: oldstyle}}", "{external: true, labels: [a=b]}"],
    "secrets": ["{file: ./s.txt}", "{environment: A}", "{external: true}", "{name: n, file: s.txt}", "{content: inline}"],
    "configs": ["{file: ./c.conf}", "{content: 'x: ${A:-1}'}", "{environment: A}", "{external: true, name: cfg}"],
}


def gen_resources():
    r = random.Random(1010)
    for i in range(260):
        top = []
        web = ["image: a"]
        bad = 0
        for sect in r.sample(sorted(RES), r.randint(1, 3)):
            top.append(sect + ":")
            names = []
            for j in range(r.randint(1, 3)):
                n = "%s%d" % (sect[0], j)
                names.append(n)
                v = r.choice([x for x in RES[sect] if bad == 0 or x not in RES_INVALID])
                bad += v in RES_INVALID
                top.append("  %s: %s" % (n, v))
            used = [n for n in names if r.random() < 0.6]
            if not used:
                continue
            if sect == "networks":
                web.append("networks: [%s]" % ", ".join(used))
            elif sect == "volumes":
                web.append("volumes: [%s]" % ", ".join("%s:/m%s" % (n, n) for n in used))
            else:
                web.append("%s: [%s]" % (sect, ", ".join(used)))
        env = {"A": "alpha"}
        case("resources-%04d" % i, {"compose.yaml": svc_yaml([("web", web)], "\n".join(top) + "\n")}, env=env)

# ---------------------------------------------------------------------------
# the docker compose layer: Swarm-only attribute warnings, the `raw` env_file
# format, the COMPOSE_* export of the env-file pre-pass, go-connections port
# specs
# ---------------------------------------------------------------------------
DEPLOY = {
    "mode": ["replicated", "global"], "replicas": ["2"], "labels": ["{com.example.a: b}", "[x=1]"],
    "update_config": ["{parallelism: 2, delay: 10s}", "{}"], "rollback_config": ["{failure_action: pause}"],
    "endpoint_mode": ["vip", "dnsrr"], "placement": ["{constraints: [node.role==manager]}",
                                                     "{preferences: [{spread: node.labels.zone}], max_replicas_per_node: 1}"],
    "resources": ["{limits: {cpus: '0.5', memory: 50M}}"], "restart_policy": ["{condition: on-failure}"],
    "x-deploy-ext": ["{a: 1}"],
}
LONG_PORTS = ["{target: 80, mode: host}", "{target: 80, protocol: udp, mode: host, published: '8080'}",
              "{target: 81, mode: ingress}", "{target: '82', mode: host}", "{target: 83, published: 9000-9001, mode: host, protocol: tcp}",
              "{target: 84, host_ip: 127.0.0.1, mode: host, name: web}", "{target: 85, x-p: 1, mode: host}"]
CLUSTER_VOLS = ["{type: cluster, source: data, target: /data}", "{type: cluster, target: /nosrc}",
                "{type: volume, source: data, target: /v}", "{type: bind, source: ./b, target: /b}",
                "{type: cluster, source: 'grp:shared', target: /g, read_only: true}"]
RAW_LINES = ["A=1", "B= spaced ", "  LEAD=x", "\tTAB=y", "# comment", "", "   ", "K1", "SHELLV", "NEW", "UNSETX",
             "Q='quoted'", 'D="dq"', "I=${A}", "E=", "M=a=b=c", "CR=x\r", "U=h\u00e9llo", "\u00a0NBSP=1",
             "#K1=no", "LOWER=v", "lower=w"]
RAW_BAD = ["=novalue", "BAD KEY=1", "BADTAB\t=1", "NO SPACE", " =x", "export X=1"]
PORT_SPECS = ["80", "+80", "0080", "80-80", "80-81", "8000-8001:80-81", "8000-8002:80-81", "8000-8010:80", "0",
              "65535", "65536", "80-", "-80", "80-79", "x", "::1:80:80", "[::1]:80:80", "[::1:80:80", "1.2.3.4::80",
              "1.2.3.4:8080:80", "999.1.1.1:80:80", "80/TCP", "80/udp", "80/tcp/x", "80/", "/tcp", ":80", "80:",
              "127.0.0.1:80:80/sctp", "a:b:c:d:80:80", "8080:80/Udp", "80/xyz", "+1-+2", "1_000"]


def gen_docker():
    r = random.Random(1212)
    # Swarm-only attributes
    for i in range(220):
        files = {}
        services = []
        top = []
        names = r.sample(["web", "a.b", "db", "z", "S_2", "app-1"], r.randint(1, 3))
        for name in names:
            body = ["image: a"]
            if r.random() < 0.7:
                body.append("deploy:")
                for d in r.sample(sorted(DEPLOY), r.randint(1, 4)):
                    body.append("  %s: %s" % (d, r.choice(DEPLOY[d])))
            if r.random() < 0.25:
                body.append("credential_spec: %s" % r.choice(["{file: spec.json}", "{registry: reg}", "{config: cfg}"]))
            if r.random() < 0.4:
                ps = r.sample(LONG_PORTS, r.randint(1, 3))
                if r.random() < 0.3:
                    ps.append(q(r.choice(["8080:80", "80", "127.0.0.1:81:81/udp"])))
                body.append("ports: [%s]" % ", ".join(ps))
            if r.random() < 0.3:
                body.append("volumes: [%s]" % ", ".join(r.sample(CLUSTER_VOLS, r.randint(1, 2))))
            if r.random() < 0.2:
                body.append("x-svc: {deploy: {mode: global}}")
            if r.random() < 0.15:
                body.append("configs: [cfg]")
            services.append((name, body))
        if r.random() < 0.4:
            files["c.conf"] = "c\n"
            top.append("configs:")
            top.append("  cfg: {file: ./c.conf%s}" % r.choice(["", ", labels: {a: b}", ", labels: [l=1], x-c: 1"]))
            if r.random() < 0.3:
                top.append("  my.cfg: {content: x, labels: {k: v}}")
        elif any("cfg" in " ".join(b) for _, b in services):
            files["c.conf"] = "c\n"
            top += ["configs:", "  cfg: {file: ./c.conf}"]
        if r.random() < 0.4:
            files["s.txt"] = "s\n"
            top.append("secrets:")
            top.append("  sec: {file: ./s.txt%s}" % r.choice(["", ", labels: [a=b]", ", driver_opts: {o: 1}", ", labels: {a: b}, driver_opts: {o: x}"]))
        if any("data" in " ".join(b) for _, b in services):
            top += ["volumes:", "  data: {}"]
        if r.random() < 0.2:
            top.append("x-top: {deploy: {mode: global}}")
        files["compose.yaml"] = svc_yaml(services, "\n".join(top) + ("\n" if top else ""))
        case("docker-swarm-%04d" % i, files, env={"A": "alpha"})
    # the raw env_file format
    for i in range(140):
        lines = r.sample(RAW_LINES, r.randint(1, 8))
        if r.random() < 0.15:
            lines.insert(r.randrange(len(lines) + 1), r.choice(RAW_BAD))
        text = r.choice(["\n", "\r\n"]).join(lines) + r.choice(["\n", "", "\r\n"])
        if r.random() < 0.1:
            text = "\ufeff" + text
        files = {"raw.env": text}
        env = {}
        if r.random() < 0.5:
            env["SHELLV"] = "from-shell"
        if r.random() < 0.3:
            files[".env"] = "K1=from-dotenv\nA=dot\n"
        body = ["image: a", "env_file:", "  - path: raw.env", "    format: raw"]
        if r.random() < 0.4:
            files["plain.env"] = "P=1\nQ=${A:-none}\n"
            body.insert(1 if r.random() < 0.5 else 4, "")
            body = [b for b in body if b]
            body.append("  - plain.env" if r.random() < 0.5 else "  - {path: plain.env, format: .env}")
        if r.random() < 0.5:
            body.append("environment: {NEW: from-environment, A: '${A:-unset}'}")
        files["compose.yaml"] = svc_yaml([("web", body)])
        case("docker-raw-%04d" % i, files, env=env)
    # COMPOSE_* exported by the env-file pre-pass
    for i in range(160):
        files = {}
        env = {}
        cwd = ""
        cfg = []
        env_files = []
        pdir = ""
        dot = []
        for k, vals in (("COMPOSE_PROJECT_NAME", ["dotname", "Bad Name", ""]),
                        ("COMPOSE_PROFILES", ["p1", "p1,p2", ""]),
                        ("COMPOSE_FILE", ["other.yaml", "compose.yaml:other.yaml", "missing.yaml"]),
                        ("COMPOSE_DISABLE_ENV_FILE", ["true", "false", "bogus", "1"]),
                        ("COMPOSE_PATH_SEPARATOR", [";", ""]),
                        ("COMPOSE_COMPATIBILITY", ["true"]),
                        ("COMPOSE_X", ["${PWD}", "${HOME:-nohome}", "${UNSETV}"]),
                        ("DOTV", ["dot-value", "${COMPOSE_PROJECT_NAME:-np}"])):
            if r.random() < 0.3:
                dot.append("%s=%s" % (k, r.choice(vals)))
        if not dot:
            dot.append("COMPOSE_PROFILES=p1")
        main = svc_yaml([("web", ["image: a", "environment: [DOTV, COMPOSE_X, COMPOSE_PROJECT_NAME]"]),
                         ("prof", ["image: p", "profiles: [p1]"])])
        k = r.randrange(5)
        if k == 0:
            files["compose.yaml"] = main
            files[".env"] = "\n".join(dot) + "\n"
        elif k == 1:
            files["compose.yaml"] = main
            files["alt.env"] = "\n".join(dot) + "\n"
            env_files = ["alt.env"]
            if r.random() < 0.4:
                files[".env"] = "DOTV=from-default\n"
        elif k == 2:
            # discovery walks up from cwd: the pre-pass reads cwd/.env, the main pass the
            # project directory's
            files["compose.yaml"] = main
            files[".env"] = "\n".join(dot) + "\n"
            files["sub/"] = ""
            if r.random() < 0.5:
                files["sub/.env"] = "COMPOSE_PROFILES=p1\nDOTV=from-sub\n"
            cwd = "sub"
        elif k == 3:
            files["proj/compose.yaml"] = main
            files["proj/.env"] = "\n".join(dot) + "\n"
            cfg = ["proj/compose.yaml"]
            if r.random() < 0.5:
                pdir = "proj"
        else:
            files["compose.yaml"] = main
            files[".env"] = "\n".join(dot) + "\n"
            pdir = "."
        if r.random() < 0.3 or any(l.startswith("COMPOSE_FILE") for l in dot):
            files["other.yaml"] = svc_yaml([("other", ["image: o"])])
        if r.random() < 0.3:
            env[r.choice(["COMPOSE_PROJECT_NAME", "COMPOSE_PROFILES", "COMPOSE_DISABLE_ENV_FILE", "COMPOSE_X"])] = r.choice(["shellval", "false", ""])
        if r.random() < 0.3:
            env["PWD"] = "/somewhere"
        case("docker-export-%04d" % i, files, env=env, cwd=cwd, config_files=cfg, env_files=env_files, project_dir=pdir)
    # go-connections v0.8.2 port specs
    for i in range(120):
        specs = r.sample(PORT_SPECS, r.randint(1, 2))
        files = {"compose.yaml": svc_yaml([("web", ["image: a", "ports: [%s]" % ", ".join(q(s) for s in specs)])])}
        case("docker-ports-%04d" % i, files)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../crates/composespec/tests/data/cases.jsonl")
    for g in (gen_interp, gen_envprec, gen_fields, gen_scalars, gen_merge, gen_extends, gen_profiles, gen_schema, gen_project, gen_resources, gen_docker):
        g()
    ids = [c["id"] for c in CASES]
    assert len(ids) == len(set(ids)), "duplicate ids"
    CASES.sort(key=lambda c: c["id"])
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    with open(out, "w", encoding="utf-8", newline="\n") as f:
        for c in CASES:
            f.write(json.dumps(c, ensure_ascii=False, sort_keys=True) + "\n")
    print("%d cases -> %s" % (len(CASES), out), file=sys.stderr)


if __name__ == "__main__":
    main()
