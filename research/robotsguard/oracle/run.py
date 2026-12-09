"""Run every pinned robotsguard oracle over a case file and merge the answers.

  python3 -I oracle/run.py CASES OUT [--gprobe PATH] [--python VER=PATH ...]

CASES is gen_cases.py output. OUT gets one line per case line:

  F <hex body>\t<google events>\t<py results ...>
  Q <hex agent> <hex url>\t<google>\t<py results ...>

where the Python columns are in MODELS order. Interpreters not given with
--python are found with `uv python find <version>` (pins.env), except the 3.13
line, which is the python3 running this script (the repository pin).
"""
import os
import platform
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
MODELS = ['python3.12', 'python3.13.8', 'python3.13.15', 'python3.14.1', 'python3.14.5']
PIN_KEYS = {'python3.12': 'PY_312', 'python3.13.8': 'PY_3138', 'python3.13.15': 'PY_31315',
            'python3.14.1': 'PY_3141', 'python3.14.5': 'PY_3145'}


def pins():
    out = {}
    with open(os.path.join(HERE, 'pins.env'), encoding='utf-8') as f:
        for line in f:
            line = line.strip()
            if line and not line.startswith('#') and '=' in line:
                k, v = line.split('=', 1)
                out[k] = v
    return out


def find_python(model, given):
    if model in given:
        return given[model]
    ver = pins()[PIN_KEYS[model]]
    if model == 'python3.13.15':
        v = sys.version_info
        if (v[0], v[1]) != (3, 13) or v[2] < 15:
            sys.exit('run.py: run under CPython 3.13.15 or later 3.13 (this is %s)' % platform.python_version())
        return sys.executable
    r = subprocess.run(['uv', 'python', 'find', ver], capture_output=True, text=True)
    if r.returncode != 0 or not r.stdout.strip():
        sys.exit('run.py: CPython %s not found (uv python install %s)' % (ver, ver))
    return r.stdout.strip()


def version(py):
    return subprocess.run([py, '-c', 'import platform; print(platform.python_version())'],
                          capture_output=True, text=True, check=True).stdout.strip()


def run(cmd, data):
    r = subprocess.run(cmd, input=data, capture_output=True)
    if r.returncode != 0:
        sys.exit('run.py: %s failed: %s' % (cmd[0], r.stderr.decode(errors='replace')[-2000:]))
    return r.stdout.decode('ascii').splitlines()


def main():
    args = sys.argv[1:]
    cases, out = args[0], args[1]
    gprobe = None
    given = {}
    i = 2
    while i < len(args):
        if args[i] == '--gprobe':
            gprobe = args[i + 1]
            i += 2
        elif args[i] == '--python':
            k, v = args[i + 1].split('=', 1)
            given[k] = v
            i += 2
        else:
            sys.exit('run.py: unknown argument %s' % args[i])
    with open(cases, 'rb') as f:
        data = f.read()
    case_lines = data.decode('ascii').splitlines()
    cols = [run([gprobe], data)]
    used = ['google/robotstxt']
    for m in MODELS:
        py = find_python(m, given)
        cols.append(run([py, '-I', os.path.join(HERE, 'py_probe.py')], data))
        used.append('%s=CPython %s' % (m, version(py)))
    for c in cols:
        if len(c) != len(case_lines):
            sys.exit('run.py: an oracle answered %d of %d lines' % (len(c), len(case_lines)))
    with open(out, 'w', encoding='ascii', newline='\n') as f:
        for k, line in enumerate(case_lines):
            answers = []
            for c in cols:
                a = c[k]
                if a[0] != line[0]:
                    sys.exit('run.py: answer kind mismatch at line %d' % (k + 1))
                answers.append(a[2:] if len(a) > 2 else '')
            f.write(line + '\t' + '\t'.join(answers) + '\n')
    print('run.py: %d lines; oracles: %s' % (len(case_lines), '; '.join(used)))


main()
