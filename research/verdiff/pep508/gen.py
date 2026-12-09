#!/usr/bin/env python3
"""Oracle corpus for verdiff::pep508 (dependency specifiers and markers).

Runs Python `packaging` (pinned in requirements.txt; pip 26.3 vendors the
same 26.3) over requirement strings and writes, under
crates/verdiff/tests/data/:

  pep508-reqs.tsv     id, input, status (ok | invalid), name,
                      canonicalize_name(name), extras (sorted, comma-joined),
                      str(specifier), url, str(marker) ('-' when there is no
                      marker, '!' when str() raises), str(requirement)
  pep508-markers.tsv  id, marker, status (ok | invalid), str(marker),
                      then one character per environment in ENVS:
                      T / F = Marker.evaluate(env), C = UndefinedComparison,
                      N = UndefinedEnvironmentName, X = another exception
  pep508-envs.tsv     the environments, one per line, key=value pairs

Inputs: hand-written edge cases, the real `requires_dist` lines in
requires_dist.txt (fetch_requires.py, committed snapshot) and seeded random
requirements and markers. Deterministic: fixed seeds, no set iteration.
Run with `python3 -I gen.py`.
"""
import os
import random
import warnings
import sys

import packaging
from packaging.markers import InvalidMarker, Marker, UndefinedComparison, UndefinedEnvironmentName
from packaging.requirements import InvalidRequirement, Requirement
from packaging.utils import canonicalize_name

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.normpath(os.path.join(HERE, "..", "..", ".."))
OUT = os.path.join(REPO, "crates", "verdiff", "tests", "data")


def esc(s):
    out = []
    for ch in s:
        o = ord(ch)
        if ch == "\\":
            out.append("\\\\")
        elif ch == "\t":
            out.append("\\t")
        elif ch == "\n":
            out.append("\\n")
        elif ch == "\r":
            out.append("\\r")
        elif o < 0x20 or o == 0x7F or o in (0x85, 0x2028, 0x2029):
            out.append("\\u{%x}" % o)
        else:
            out.append(ch)
    return "".join(out)


def has_surrogate(s):
    return any(0xD800 <= ord(c) <= 0xDFFF for c in s)


def uniq(xs):
    return list(dict.fromkeys(xs))


# ---------------------------------------------------------------------------
# Environments
# ---------------------------------------------------------------------------

KEYS = [
    "implementation_name", "implementation_version", "os_name", "platform_machine",
    "platform_release", "platform_system", "platform_version", "python_full_version",
    "platform_python_implementation", "python_version", "sys_platform", "extra",
]


def env(impl, iver, os_name, machine, release, system, pversion, full, pyimpl, short, plat, extra):
    return dict(zip(KEYS, [impl, iver, os_name, machine, release, system, pversion, full, pyimpl, short, plat, extra]))


ENVS = [
    env("cpython", "3.13.1", "posix", "x86_64", "6.8.0-48-generic", "Linux", "#48-Ubuntu SMP PREEMPT_DYNAMIC", "3.13.1", "CPython", "3.13", "linux", ""),
    env("cpython", "3.8.10", "posix", "aarch64", "5.10.0", "Linux", "#1 SMP", "3.8.10", "CPython", "3.8", "linux", "test"),
    env("cpython", "3.10.12", "nt", "AMD64", "10", "Windows", "10.0.19045", "3.10.12", "CPython", "3.10", "win32", "Socks"),
    env("cpython", "3.12.4", "posix", "arm64", "23.5.0", "Darwin", "Darwin Kernel Version 23.5.0", "3.12.4", "CPython", "3.12", "darwin", "use_chardet.on-py3"),
    env("pypy", "7.3.16", "posix", "x86_64", "6.1.0", "Linux", "#1", "3.10.14", "PyPy", "3.10", "linux", "dev"),
    env("cpython", "3.14.0rc2", "posix", "x86_64", "6.8.0", "Linux", "#1", "3.14.0rc2", "CPython", "3.14", "linux", ""),
    env("cpython", "3.11.9+", "posix", "x86_64", "5.15.0-1057-azure", "Linux", "#64-Ubuntu SMP Tue Feb 6 2024", "3.11.9+", "CPython", "3.11", "linux", "docs"),
    env("cpython", "2.7.18", "posix", "i686", "2.6.32", "Linux", "#1 SMP", "2.7.18", "CPython", "2.7", "linux2", ""),
    env("cpython", "3.9.13", "nt", "x86", "XP", "Windows", "5.1.2600", "3.9.13", "CPython", "3.9", "win32", "all"),
    env("graalpy", "24.1.0", "posix", "x86_64", "6.8.0", "Linux", "#1", "3.11.7", "GraalVM", "3.11", "linux", "test"),
    env("cpython", "3.12.7", "posix", "wasm32", "3.1.58", "Emscripten", "#1", "3.12.7", "CPython", "3.12", "emscripten", ""),
    env("cpython", "3.13.0", "posix", "arm64", "24.1.0", "Darwin", "Darwin Kernel", "3.13.0", "CPython", "3.13", "darwin", "Test"),
    env("cpython", "3.10.0b4", "nt", "ARM64", "11", "Windows", "10.0.22631", "3.10.0b4", "CPython", "3.10", "win32", "dev-release"),
    env("cpython", "3.7.17", "posix", "ppc64le", "4.18.0-553.el8_10.ppc64le", "Linux", "#1 SMP", "3.7.17", "CPython", "3.7", "linux", "socks"),
    env("cpython", "3.12.0a7", "java", "x86_64", "", "Java", "", "3.12.0a7", "Jython", "3.12", "java1.8.0_412", ""),
    env("cpython", "3.4", "posix", "", "", "", "", "3.4", "CPython", "3.4", "cygwin", "a.b"),
]


def evaluate(m, e):
    try:
        return "T" if m.evaluate(dict(e)) else "F"
    except UndefinedComparison:
        return "C"
    except UndefinedEnvironmentName:
        return "N"
    except Exception:
        return "X"


# ---------------------------------------------------------------------------
# Hand-written cases
# ---------------------------------------------------------------------------

HAND_REQS = [
    "requests", "requests>=2.8.1", "requests >= 2.8.1", "requests (>=2.8.1)", "requests(>=2.8.1)",
    "requests[security]", "requests [security,tests] >= 2.8.1, == 2.8.*", "requests[security , tests]",
    "requests[]", "requests[ ]", "requests[security,]", "requests[,security]", "requests[security tests]",
    "requests[security", "requests]", "Requests_Toolbelt.x", "zope.interface", "A", "a-", "-a", "_a", "a_",
    "a..b", "a--b", "1password", "requests==2.8.*", "requests==2.8a1.*", "requests>=2.8.*", "requests~=2",
    "requests~=2.8", "requests>=2.8+local", "requests==2.8+local", "requests==2.8+Local", "requests>=2.8+LOCAL",
    "requests===foo", "requests===foo bar", "requests===1.0,>=1", "requests=== 1.0 ;python_version>'3'",
    "requests>=1,", "requests>=1,,<2", "requests,>=1", "requests >=1 <2", "requests>=1 ,<2", "requests>=1, <2",
    "requests=1.0", "requests>1.0>2.0", "requests<>1.0", "requests^1.0", "requests~1.0", "requests 1.0",
    "requests @ https://example.com/requests-2.0-py3-none-any.whl",
    "requests@https://example.com/requests.whl", "requests @https://example.com/r.whl",
    "requests @ https://example.com/r.whl ; python_version >= '3.8'",
    "requests @ https://example.com/r.whl; python_version >= '3.8'",
    "requests @ https://example.com/r.whl ", "requests @ ", "requests @",
    "requests [socks] @ git+https://github.com/psf/requests@v2.32.0#egg=requests",
    "requests @ file:///tmp/requests", "requests>=1.0 @ https://x/y.whl",
    "requests; python_version < '3.8'", "requests ;python_version<'3.8'", "requests;python_version<'3.8'",
    "requests>=2;python_version<'3.8'", "requests >=2 ; python_version < \"3.8\" and sys_platform == 'win32'",
    "requests; extra == 'socks'", "requests; extra == 'Use_Chardet.On-PY3'", "requests; 'socks' == extra",
    "requests; python_version", "requests;", "requests; ", "requests; python_version < 3.8",
    "requests; os.name == 'nt'", "requests; platform.machine == 'x86_64'", "requests; python_implementation == 'CPython'",
    "requests; platform.python_implementation == 'CPython'", "requests; sys.platform == 'win32'",
    "requests; python_version in '3.8 3.9'", "requests; python_version not in '3.8 3.9'",
    "requests; python_version not  in '3.8'", "requests; python_version notin '3.8'",
    "requests; (python_version < '3.8')", "requests; ((python_version < '3.8'))", "requests; (python_version < '3.8'",
    "requests; python_version < '3.8')", "requests; python_version < '3.8' or", "requests; and python_version < '3.8'",
    "requests; python_version<'3.8'and os_name=='nt'", "requests; python_version<'3.8' andos_name=='nt'",
    "requests; python_version == '3.8' or python_version == '3.9' and os_name == 'nt'",
    "requests; extras == 'x'", "requests; 'x' in extras", "requests; 'x' in dependency_groups",
    "requests; python_version == \"3.8'", "requests; python_version == '3.8\"'", "requests; python_version == '\\x33.8'",
    "requests; python_version == '\\n'", "requests; python_version == 'a\\'b'", "requests; python_version == \"a'b\"",
    "requests; python_version == 'a\"b'", "requests; python_version == '\\d'", "requests; python_version == '\\0'",
    "requests; python_version == '\\N{LATIN SMALL LETTER A}'", "requests; python_version == '\\u00e9'",
    "requests; python_version == '\\U0001F600'", "requests; python_version == '\\777'",
    "requests; python_version == '\\x4'", "requests; python_version == '\\u12'",
    "requests; python_version == '\\\n'", "requests; python_version == \"a\\x22b'\"",
    "requests\t>=1", "requests >=1\t", " requests", "requests ", "\trequests", "requests >=1", "requests>= 1",
    "requests>= 1.0", "requests >= 1.0 , < 2.0 ", "requests==v1.0", "requests==V1.0", "requests==1.0.POST1",
    "requests==1.0-1", "requests~=1.0.post1", "requests~=1.0poſt1", "requests~=1.0preıview1",
    "requests>=1.0.dev0", "requests>1.0.*", "requests!=1.0.*", "requests!=1.0+abc", "requests==1!2.0",
    "requests(>=1)(<2)", "requests (>=1;python_version<'3')", "requests (>=1); python_version<'3'",
    "requests (  >=1 , <2  )", "requests ()", "requests( )", "requests[security](>=1)",
    "requésts", "reqüests>=1", "requestsé", "foo.bar_baz-QUX", "FOO", "foo-1.0",
]

HAND_MARKERS = [
    "python_version < '3.8'", "python_version<'3.8'", "python_version < \"3.8\"", "'3.8' > python_version",
    "python_version > '3.8'", "python_version >= '3.10'", "python_version >= '3.9'", "python_version == '3.10'",
    "python_version == '3.1'", "python_version in '3.10 3.11'", "python_version in '3.1'", "'3.1' in python_version",
    "python_version != '3.10'", "python_version ~= '3.8'", "python_version ~= '3'", "python_version === '3.10'",
    "python_version == '3.*'", "python_version == '3.1*'", "python_version > '3.8.*'", "python_version == '3.10.*'",
    "python_full_version >= '3.11.9'", "python_full_version > '3.11.9'", "python_full_version < '3.14'",
    "python_full_version >= '3.14.0rc1'", "python_full_version < '3.14.0'", "python_full_version == '3.11.9+local'",
    "python_full_version == '3.11.9'", "python_full_version >= '3.11'", "python_full_version != '3.11.9'",
    "platform_release >= '5.10'", "platform_release >= '5.15.0-1057-azure'", "platform_release == '5.15.0-1057-azure'",
    "platform_release < '6'", "platform_release > 'XP'", "platform_release >= 'XP'", "platform_release == 'XP'",
    "implementation_version >= '7.3'", "implementation_version < '3.13'", "implementation_version >= '3.13.1'",
    "sys_platform == 'win32'", "sys_platform != 'win32'", "sys_platform == 'linux'", "sys_platform == 'linux2'",
    "sys_platform >= 'linux'", "sys_platform > 'linux'", "sys_platform <= 'linux'", "sys_platform < 'z'",
    "sys_platform ~= 'linux'", "sys_platform === 'linux'", "sys_platform in 'linux darwin'", "'linux' in sys_platform",
    "sys_platform not in 'win32 cygwin'", "'win' in sys_platform", "sys_platform == 'Win32'",
    "platform_system == 'Windows'", "platform_system == 'windows'", "platform_system != 'Darwin'",
    "platform_machine == 'x86_64'", "platform_machine == 'AMD64'", "platform_machine == 'amd64'",
    "platform_machine in 'x86_64 AMD64'", "platform_machine == 'aarch64' or platform_machine == 'arm64'",
    "platform_machine != 'x86_64' and platform_machine != 'AMD64'", "'arm' in platform_machine",
    "platform_python_implementation == 'CPython'", "platform_python_implementation != 'PyPy'",
    "python_implementation == 'CPython'", "implementation_name == 'cpython'", "implementation_name == 'CPython'",
    "os_name == 'nt'", "os_name == 'posix'", "os.name == 'nt'", "sys.platform == 'darwin'", "platform.machine == 'arm64'",
    "platform.version == '#1'", "platform.python_implementation == 'PyPy'", "platform_version >= '10'",
    "extra == 'test'", "extra == 'TEST'", "extra == 'Test'", "extra == 'socks'", "extra == 'use-chardet-on-py3'",
    "extra == 'use_chardet.on-py3'", "'test' == extra", "extra != 'test'", "extra in 'test dev'", "extra >= 'test'",
    "extra > 'test'", "extra < 'test'", "extra ~= 'test'", "extra == ''", "extra == 'a.b'", "extra == 'a-b'",
    "extras == 'x'", "'x' in extras", "dependency_groups == 'x'", "'x' not in dependency_groups",
    "python_version == python_version", "'3.8' == '3.8'", "'a' == 'b'", "python_version == extra",
    "python_version < '3.8' and sys_platform == 'win32'", "python_version < '3.8' or sys_platform == 'win32'",
    "python_version < '3.8' or python_version > '3.11' and os_name == 'nt'",
    "(python_version < '3.8' or python_version > '3.11') and os_name == 'nt'",
    "python_version < '3.8' and (sys_platform == 'win32' or sys_platform == 'cygwin')",
    "((python_version >= '3.8'))", "( python_version >= '3.8' )", "(python_version >= '3.8') and (os_name == 'nt')",
    "python_version >= '3.8'and os_name == 'nt'", "python_version >= '3.8' andos_name == 'nt'",
    "python_version >= '3.8' and", "and python_version >= '3.8'", "python_version >= '3.8' or or os_name == 'nt'",
    "python_version >= '3.8' && os_name == 'nt'", "python_version >= '3.8' AND os_name == 'nt'",
    "python_version", "python_version <", "< '3.8'", "python_version = '3.8'", "python_version <> '3.8'",
    "python_version << '3.8'", "python_version is '3.8'", "python_versions < '3.8'", "Python_version < '3.8'",
    "python_version < 3.8", "python_version < '3.8", "python_version < '3.8'\"", "python_version\t<\t'3.8'",
    "python_version < '3.8' ", " python_version < '3.8'", "python_version  <  '3.8'", "", " ", "()", "(python_version<'3')",
    "python_version < '3.8' and (os_name == 'nt'", "python_version < '3.8')", "python_version<'3'or os_name=='nt'",
    "python_version<'3'or(os_name=='nt')", "python_version<'3'and(os_name=='nt')", "'nt'==os_name",
    "python_version >= ''", "python_version == ''", "platform_release == ''", "platform_machine == ''",
    "python_version >= '3.8a1'", "python_version > '3.8.dev0'", "python_version >= 'v3.8'", "python_version >= ' 3.8'",
    "python_version >= '3.8 '", "python_version >= '1!3.8'", "python_version == '3.8+local'", "python_version >= '3.8+local'",
    "platform_release >= '6.8.0-48-generic'", "platform_release < '5.10.0'", "platform_release in '5.15'",
    "implementation_version == '3.11.9+'", "implementation_version >= '3.11.9'", "python_full_version >= '3.11.9+'",
    "python_full_version ~= '3.11.0'", "python_full_version === '3.11.9+local'", "python_full_version === '3.11.9+'",
    "python_version ~= '3.10'", "python_version ~= '2.7'", "python_full_version ~= '3.14.0rc1'",
    "sys_platform == \"win32\" and python_version >= \"3.8\" or extra == \"test\"",
    "python_version >= '3.8' and python_version < '3.11' and platform_machine != 'arm64' or extra == 'dev'",
    "platform_system == 'Emscripten'", "sys_platform == 'emscripten'", "platform_machine == 'wasm32'",
    "sys_platform == 'cygwin'", "sys_platform == 'java1.8.0_412'", "'java' in sys_platform", "os_name == 'java'",
    "python_version > '2.7'", "python_version >= '2.7.18'", "python_version == '2.7.18'",
    "python_full_version == '3.4'", "python_full_version == '3.4.0'", "python_version == '3.4.0'",
]


# ---------------------------------------------------------------------------
# Random generation
# ---------------------------------------------------------------------------

VARS = ["python_version", "python_full_version", "os_name", "os.name", "sys_platform", "sys.platform",
        "platform_release", "platform_system", "platform_version", "platform.version", "platform_machine",
        "platform.machine", "platform_python_implementation", "platform.python_implementation",
        "python_implementation", "implementation_name", "implementation_version", "extra", "extras",
        "dependency_groups", "python_versionx", "pythonversion", "platform"]
OPS = ["<", "<=", "==", "!=", ">=", ">", "~=", "===", "in", "not in", "not  in", "=", "<>", "=>", "in2", "IN"]
VALUES = ["3", "3.8", "3.9", "3.10", "3.11", "3.12", "3.13", "3.14", "2.7", "3.1", "3.8.*", "3.10.*", "3.*",
          "3.11.9", "3.11.9+local", "3.14.0rc1", "3.14.0rc2", "3.10.0b4", "3.12.0a7", "3.8.10", "3.13.1", "3.8 3.9",
          "3.10 3.11", "7.3", "7.3.16", "5.10", "5.15.0-1057-azure", "6.8.0", "XP", "10", "11", "24.1.0", "",
          "win32", "linux", "linux2", "darwin", "cygwin", "emscripten", "Windows", "Linux", "Darwin", "Java",
          "x86_64", "AMD64", "arm64", "aarch64", "x86", "i686", "wasm32", "ppc64le", "CPython", "PyPy", "cpython",
          "pypy", "graalpy", "nt", "posix", "java", "test", "Test", "dev", "docs", "socks", "Socks",
          "use-chardet-on-py3", "a.b", "a-b", "all", "dev-release", "win", "lin", "arm", "x86_64 AMD64",
          "3.8 ", " 3.8", "v3.8", "1!3.8", "3.8+local", "3.8a1", "3.8.dev0", "\\x33.8", "\\n", "\\u00e9", "é", "#1"]
WS = ["", " ", " ", " ", "  ", "\t"]


def quote(v, rng):
    if "'" in v and '"' in v:
        return '"' + v.replace('"', "") + '"'
    if "'" in v:
        return '"' + v + '"'
    if '"' in v:
        return "'" + v + "'"
    return rng.choice(["'", '"']).join(["", v, ""])


def rand_atom(rng):
    var = rng.choice(VARS)
    val = quote(rng.choice(VALUES), rng)
    op = rng.choice(OPS)
    r = rng.random()
    if r < 0.82:
        left, right = var, val
    elif r < 0.92:
        left, right = val, var
    elif r < 0.96:
        left, right = var, rng.choice(VARS)
    else:
        left, right = val, quote(rng.choice(VALUES), rng)
    ws = lambda: rng.choice(WS)
    return ws() + left + ws() + op + ws() + right + ws()


def rand_marker(rng, depth=0):
    n = rng.choice([1, 1, 1, 2, 2, 3])
    parts = []
    for i in range(n):
        if depth < 2 and rng.random() < 0.2:
            atom = rng.choice(WS) + "(" + rand_marker(rng, depth + 1) + ")" + rng.choice(WS)
        else:
            atom = rand_atom(rng)
        if i:
            parts.append(rng.choice(["and", "or", "and", "or", "AND", "&&", "or or"]) if rng.random() < 0.08
                         else rng.choice(["and", "or"]))
        parts.append(atom)
    s = " ".join(parts)
    if rng.random() < 0.05:
        i = rng.randrange(len(s) + 1)
        s = s[:i] + rng.choice(["(", ")", "'", '"', " ", ";", "\\", "and", "x"]) + s[i:]
    return s


NAMES = ["requests", "Django", "zope.interface", "typing_extensions", "A", "a1", "1a", "foo-bar_baz.qux",
         "a-", "-a", "a_", "a.", "é", "fooé", "foo bar", "foo_", "x" * 40]
SPECS = ["", ">=1.0", "<2", "==1.0.*", "!=1.3.*", "~=1.4", "~=1.4.5", "~=1", ">1.0", "<=2.0", "===1.0",
         "===foo", "==1.0+local", ">=1.0+local", ">=1.0.*", "==1.0a1.*", "==v1.0", ">= 1.0", "==1.0-1",
         "!=1.0+abc", ">=1.0.dev0", "~=1.0.post1", "=1.0", "^1.0", "~1.0", "1.0", ">=1.0b1", "==1!2.0"]
EXTRAS = ["", "[a]", "[a,b]", "[ a , b ]", "[]", "[ ]", "[a,]", "[,a]", "[a b]", "[A_B.c-D]", "[a", "a]"]
URLS = ["https://example.com/x-1.0-py3-none-any.whl", "git+https://github.com/a/b@v1.0#egg=b",
        "file:///tmp/x", "./local", "https://x/y.whl;sha256=abc", ""]


def rand_req(rng):
    name = rng.choice(NAMES)
    s = rng.choice(WS) + name + rng.choice(WS) + rng.choice(EXTRAS) + rng.choice(WS)
    r = rng.random()
    if r < 0.12:
        s += "@" + rng.choice(WS) + rng.choice(URLS)
        if rng.random() < 0.5:
            s += rng.choice([" ", "", "  "]) + ";" + rand_marker(rng)
    else:
        specs = [rng.choice(SPECS) for _ in range(rng.choice([0, 1, 1, 2, 3]))]
        body = (rng.choice(WS) + "," + rng.choice(WS)).join(specs)
        if rng.random() < 0.15:
            body = "(" + rng.choice(WS) + body + rng.choice(WS) + ")"
        s += body
        if rng.random() < 0.5:
            s += rng.choice(WS) + ";" + rand_marker(rng)
    if rng.random() < 0.06:
        i = rng.randrange(len(s) + 1)
        s = s[:i] + rng.choice(["(", ")", "[", "]", ",", ";", "@", " ", "\t", "'", '"', " "]) + s[i:]
    return s


MUTATE = list("()[],;@ \t'\"\\=<>!~.*+-_") + ["\u00a0", "\u3000", "\u00e9", "\u0131", "\u0130", "\u017f",
          "\u0345", "\u24b6", "\u0660", "\u00b2", "\n", "\r", "and", "or", "in", "not", "extra", "x", "1", "v",
          "\\x41", "\\u00e9", "\\n", "\\'", "post", "dev", "rc", "a1", ".*", "+loc"]


def mutate(s, rng):
    """One to three random edits: insert, delete or replace a character."""
    for _ in range(rng.choice([1, 1, 2, 3])):
        i = rng.randrange(len(s) + 1)
        r = rng.random()
        if r < 0.5 or not s:
            s = s[:i] + rng.choice(MUTATE) + s[i:]
        elif r < 0.75:
            s = s[:i] + s[i + 1:]
        else:
            s = s[:i] + rng.choice(MUTATE) + s[i + 1:]
    return s


# ---------------------------------------------------------------------------
# Writers
# ---------------------------------------------------------------------------


def req_row(i, s):
    try:
        r = Requirement(s)
    except InvalidRequirement:
        return f"{i}\t{esc(s)}\tinvalid\t\t\t\t\t\t\t"
    marker = "-"
    if r.marker is not None:
        try:
            marker = esc(str(r.marker))
        except ValueError:
            marker = "!"
    try:
        whole = esc(str(r))
    except ValueError:
        whole = "!"
    extras = ",".join(sorted(r.extras))
    return "\t".join([str(i), esc(s), "ok", esc(r.name), canonicalize_name(r.name), esc(extras),
                      esc(str(r.specifier)), esc(r.url or ""), marker, whole])


def marker_row(i, s):
    try:
        m = Marker(s)
    except InvalidMarker:
        return f"{i}\t{esc(s)}\tinvalid\t\t"
    try:
        text = esc(str(m))
    except ValueError:
        text = "!"
    return f"{i}\t{esc(s)}\tok\t{text}\t" + "".join(evaluate(m, e) for e in ENVS)


def clean(xs):
    return [x for x in uniq(xs) if not has_surrogate(x) and "\x00" not in x]


def main():
    if len(sys.argv) == 5 and sys.argv[1] == "--fuzz":
        return fuzz(int(sys.argv[2]), int(sys.argv[3]), sys.argv[4])
    assert packaging.__version__ == "26.3", packaging.__version__
    # literal_eval warns about escapes such as "\\d"; the value is what matters.
    warnings.simplefilter("ignore", SyntaxWarning)
    rng = random.Random(508)
    with open(os.path.join(HERE, "requires_dist.txt"), encoding="utf-8") as f:
        real = [line.rstrip("\n") for line in f if not line.startswith("#")]

    reqs = clean(HAND_REQS + real + [rand_req(rng) for _ in range(3000)])
    markers = list(HAND_MARKERS)
    for line in real:
        if ";" in line:
            markers.append(line.split(";", 1)[1])
    markers += [rand_marker(rng) for _ in range(4000)]
    markers = clean(markers)
    write(OUT, reqs, markers)
    print(f"pep508: {len(reqs)} requirements, {len(markers)} markers x {len(ENVS)} environments")


def fuzz(count, seed, out):
    """A larger corpus outside the repository: COUNT random and COUNT mutated
    requirements and markers from SEED, for
    `VERDIFF_PEP508_FUZZ=OUT cargo test --release -p verdiff --test pep508 -- --ignored`."""
    warnings.simplefilter("ignore", SyntaxWarning)
    rng = random.Random(seed)
    with open(os.path.join(HERE, "requires_dist.txt"), encoding="utf-8") as f:
        real = [line.rstrip("\n") for line in f if not line.startswith("#")]
    reqs = [rand_req(rng) for _ in range(count)] + [mutate(rng.choice(real), rng) for _ in range(count)]
    hand = HAND_MARKERS + [r.split(";", 1)[1] for r in real if ";" in r]
    markers = [rand_marker(rng) for _ in range(count)] + [mutate(rng.choice(hand), rng) for _ in range(count)]
    write(out, clean(reqs), clean(markers))
    print(f"pep508 fuzz: {count} x 2 requirements and markers from seed {seed} in {out}")


def write(out, reqs, markers):
    os.makedirs(out, exist_ok=True)
    head = (f"# AUTO-GENERATED by research/verdiff/pep508/gen.py from python packaging {packaging.__version__} "
            f"(CPython {sys.version_info.major}.{sys.version_info.minor}). Do not edit.\n")
    with open(os.path.join(out, "pep508-reqs.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write(head)
        f.write("# id\tinput\tstatus\tname\tcanonical\textras\tspecifier\turl\tmarker\tstr\n")
        for i, s in enumerate(reqs):
            f.write(req_row(i, s) + "\n")
    with open(os.path.join(out, "pep508-markers.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write(head)
        f.write("# id\tmarker\tstatus\tstr\tevaluate() per environment in pep508-envs.tsv (T F, C UndefinedComparison, "
                "N UndefinedEnvironmentName, X other)\n")
        for i, s in enumerate(markers):
            f.write(marker_row(i, s) + "\n")
    with open(os.path.join(out, "pep508-envs.tsv"), "w", encoding="utf-8", newline="\n") as f:
        f.write(head)
        for e in ENVS:
            f.write("\t".join(f"{k}={esc(e[k])}" for k in KEYS) + "\n")


if __name__ == "__main__":
    main()
