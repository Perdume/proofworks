#!/usr/bin/env python3
"""Do shells run a program whose name starts with a dash, a plus or a percent sign?

    python3 research/proofkit/sh-bare-words/first-word.py

record.py asks about the words of a line in a script. Here a line that starts
with such a word is given to each shell in the three ways a program hands one
over: as the argument of `sh -c`, as the argument of `eval`, and on standard
input. A program of every such name lies on the PATH and prints how it was
called. Each row names the shells that do not run it: with the word bare, in
single quotes, and behind `env` (which takes a dash for an option of its own,
so that is asked of the percent sign alone).
"""
import os
import shutil
import subprocess
import sys
import tempfile

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from record import PACKAGES, SHELLS  # noqa: E402

NAMES = ['-n', '-x', '-c', '-o', '-rf', '-', '--', '--opt=v', '--help', '+x', '+o', '+', '%1', '%', '%x']


def runs(command, way, line, where):
    shell = [shutil.which(command[0]), *command[1:-1]]
    script = None
    if way == 'sh -c':
        shell += ['-c', line]
    elif way == 'eval':
        shell += ['-c', 'eval "$1"', 'sh', line]
    else:
        script = line.encode() + b'\n'
    done = subprocess.run(shell, input=script, stdin=None if script else subprocess.DEVNULL, capture_output=True, timeout=10, cwd=where, env={'PATH': f'{where}:/usr/bin:/bin', 'HOME': where})
    return done.stdout == b'ran <a b>'


def main():
    missing = [name for name, command, _ in SHELLS if not shutil.which(command[0])]
    if missing:
        sys.exit(f'first-word.py needs every shell on the PATH (missing: {", ".join(missing)}; packages: {PACKAGES})')
    with tempfile.TemporaryDirectory() as where:
        for name in NAMES:
            path = os.path.join(where, name)
            with open(path, 'w') as program:
                program.write("#!/bin/sh\nprintf ran; printf ' <%s>' \"$@\"\n")
            os.chmod(path, 0o755)
        print('way | word | bare | in single quotes | behind env')
        for way in ('sh -c', 'eval', 'standard input'):
            for name in NAMES:
                cells = []
                for line in (f"{name} 'a b'", f"'{name}' 'a b'", *([f"env {name} 'a b'"] if name[0] == '%' else [])):
                    failed = [shell for shell, command, _ in SHELLS if not runs(command, way, line, where)]
                    cells.append('all run it' if not failed else 'none runs it' if len(failed) == len(SHELLS) else 'not ' + ', '.join(failed))
                print(' | '.join([way, name, *cells]))


if __name__ == '__main__':
    main()
