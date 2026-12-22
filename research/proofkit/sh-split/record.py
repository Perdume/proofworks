#!/usr/bin/env python3
"""Into which commands and words do real shells split a line?

    python3 research/proofkit/sh-split/record.py > crates/proofkit/tests/data/sh-split.tsv

`proofkit sh split` reads quotes, backslashes, blanks and line breaks, and
nothing else of the shell's grammar. So every line here is made of those and of
characters that mean nothing where they stand: no expansion, no operator, no
comment, and no backslash at the very end (which POSIX leaves unspecified).
Each is run by every shell as the argument of `sh -c`, behind the definition of
a function `w` that prints the words it is given; `w` is the first word of the
line and the first after every line break that can end a command.

Each line of the output: the line as a JSON string, and its commands as a JSON
array of arrays of words, or `null` when the line is refused (a quote that is
never closed). A line that two shells read in two ways is not recorded, and is
named on standard error.
"""
import concurrent.futures
import json
import os
import random
import shutil
import subprocess
import sys

SHELLS = [
    ('dash', ['dash', '-c']),
    ('bash', ['bash', '--norc', '--noprofile', '-c']),
    ('bash --posix', ['bash', '--norc', '--noprofile', '--posix', '-c']),
    ('zsh', ['zsh', '-f', '-c']),
    ('zsh --emulate sh', ['zsh', '--emulate', 'sh', '-f', '-c']),
    ('ksh93', ['ksh93', '-c']),
    ('mksh', ['mksh', '-c']),
    ('busybox sh', ['busybox', 'sh', '-c']),
    ('yash', ['yash', '-c']),
]
# Debian and Ubuntu packages of the shells above.
PACKAGES = 'dash bash zsh ksh93u+m mksh busybox-static yash'
# Their number, then the words: printf as a program, because the shells' own
# ones differ (mksh has none, ksh93's loses words when a format ends in \0).
SHOW = "w() { /usr/bin/printf '%s\\0' \"$#\" \"$@\"; }\n"
ENV = {'PATH': '/usr/bin:/bin', 'HOME': '/nonexistent', 'LC_ALL': 'C.UTF-8'}


def lines():
    out = []
    # Every ASCII character but NUL: escaped outside quotes and in both kinds
    # of quotes, and as it is wherever it stands for itself.
    for code in range(1, 128):
        c = chr(code)
        out += [f'w a\\{c}b', f'w "a\\{c}b"', f"w 'a\\{c}b'" + ("'" if c == "'" else '')]
        if c not in '$`"\\':
            out.append(f'w "a{c}b"')
        if c != "'":
            out.append(f"w 'a{c}b'")
        if c.isalnum() or c in '%+,-./:=@^_]}' or code < 32 and c != '\n' or code == 127:
            out.append(f'w a{c}b {c}')
    # Around the line and between commands.
    out += ['', ' ', '\n', '\n\n \n', 'w', ' w ', '\n\nw a\n\n', 'w a\nw b', 'w a \n\n \t\nw b\n', "w 'a\nw b'", 'w "a\nw b"', 'w a\\\nw b', 'w a \\\nw b', 'w a\\\n\nw b', 'w a\r\nw b\r\n', "w ''", 'w ""', "w '' \"\"''", "w a''b \"\"c", "w 'a", 'w "a', 'w "a\\"', "w 'a\\'", 'w a"b\nw c']
    pick = random.Random(20261222)
    pieces = list('ab\u00e9\ud55c\u00a0\r\v\f') + [' ', ' ', '\t', "'", "'", '"', '"', "''", '""', '\nw ', '\nw ', '\n\nw '] + ['\\' + c for c in '$`"\'\\\n\n \tnab!*~;|&<>#(\r']
    while len(out) < 3000:
        out.append('w ' + ''.join(pick.choice(pieces) for _ in range(pick.randint(1, 14))))
    return list(dict.fromkeys(out))


def read(command, line):
    """The commands a shell makes of a line, or None when it refuses it."""
    done = subprocess.run([shutil.which(command[0]), *command[1:], SHOW + line], capture_output=True, stdin=subprocess.DEVNULL, timeout=20, env=ENV)
    if done.returncode != 0:
        return None
    parts = done.stdout.decode('utf-8', 'surrogateescape').split('\0')
    assert parts.pop() == '', (command, line)
    commands = []
    while parts:
        count = int(parts.pop(0))
        commands.append(['w'] + parts[:count])
        del parts[:count]
    return commands


def version(command):
    try:
        return subprocess.run(command, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=10).stdout.splitlines()[0].strip()
    except (OSError, IndexError, subprocess.SubprocessError):
        return ''


def main():
    missing = [name for name, command in SHELLS if not shutil.which(command[0])]
    if missing:
        sys.exit(f'record.py needs every shell it records on the PATH (missing: {", ".join(missing)}; packages: {PACKAGES})')
    corpus = lines()
    with concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        readings = [list(pool.map(lambda line, command=command: read(command, line), corpus)) for _, command in SHELLS]
    versions = [
        version(['dpkg-query', '-W', '-f', 'dash ${Version}\n', 'dash']) or 'dash',
        version(['bash', '-c', 'echo "bash $BASH_VERSION"']),
        version(['zsh', '-f', '-c', 'echo "zsh $ZSH_VERSION"']),
        version(['ksh93', '-c', 'echo "ksh ${.sh.version}"']),
        version(['mksh', '-c', 'echo "mksh $KSH_VERSION"']),
        version(['busybox']).split(' (')[0],
        version(['yash', '--version']),
    ]
    out = sys.stdout
    out.write(f'# {", ".join(versions)}: a line and the commands all of them split it into, each as its words, in JSON (null: refused)\n')
    kept = 0
    for i, line in enumerate(corpus):
        found = [reading[i] for reading in readings]
        if any(other != found[0] for other in found):
            by_reading = {}
            for (name, _), one in zip(SHELLS, found):
                by_reading.setdefault(json.dumps(one), []).append(name)
            sys.stderr.write(f'{json.dumps(line)}: ' + '; '.join(f'{one} for {", ".join(names)}' for one, names in by_reading.items()) + '\n')
            continue
        kept += 1
        out.write(f'{json.dumps(line)}\t{json.dumps(found[0], separators=(",", ":"))}\n')
    sys.stderr.write(f'{kept} of {len(corpus)} lines are read alike by all nine\n')


if __name__ == '__main__':
    main()
