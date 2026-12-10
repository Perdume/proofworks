#!/usr/bin/env python3
"""Which words made only of characters that need no quoting does a shell still
not read back as themselves?

    python3 research/proofkit/sh-bare-words/record.py > crates/proofkit/tests/data/sh-bare-words.tsv

Python's shlex.quote, and the engine behind `proofkit sh quote`, leave a word
bare when it has only letters, digits and @%+=:,./-_ in it. That is right for
the characters and says nothing about the word as a whole. Here every
candidate word is given to real shells four times, bare and inside single
quotes, as an argument and as the name of the command:

    printf '<%s>' x WORD        printf '<%s>' x 'WORD'
    WORD x                      'WORD' x

When the bare run and the quoted run of a pair differ (output, error text or
exit status), the shell does not read the bare word as the word: zsh replaces
`=ls` by the path of ls, every shell takes `A=b` in front of a command for an
assignment and `if` for the start of a statement. Quoting never changes what
a builtin or a function does, so those come out equal and are not recorded.

Each line of the output: the word, the shells that read it differently as an
argument, and the shells that do as the command name ("-" for none). Every
candidate is listed, so that a test can also see what needs no quotes.
A shell whose reading differs because the word is the name of an alias that
the shell defines by itself (`mksh -c alias`) is written `mksh(alias)`:
quotes switch an alias off, and with it what the alias was there for.
The shells run in an empty directory with a PATH that holds printf and
nothing else (mksh has no printf of its own, and yash uses its own only when
the PATH has one); an unknown command ends in the shell's own "not found".
"""
import concurrent.futures
import os
import shutil
import string
import subprocess
import sys
import tempfile

SAFE = string.ascii_letters + string.digits + '@%+=:,./-_'
REDUCED = 'aB0=+:,./-%@_'
FEWER = 'a0=+:,./-_'
# Names with dots in them, which ksh93 takes for the variables of a compound.
DOTTED = 'a0_.=+'
WORDS = [
    # assignments and what looks like one
    'A=b', 'PATH=/tmp', 'LD_PRELOAD=/tmp/x.so', '_x=1', 'a1=b', '1a=b', 'a+=b', 'a-=b', 'a.b=c', 'a:=b', 'A=B=C', 'a=b,c',
    'a/b=c', '-a=b', '--opt=value', 'x=', 'a_b=c', 'aB0=1', 'A_1+=x', 'a@=b', 'a%=b', 'IFS=,', 'a=b=', '_=1', '__=1',
    # a leading equals sign
    '=', '=ls', '=x', '=printf', '==', '===', '=,', '=/bin/ls', '=a=b', 'a=ls', '-=ls', '.=ls', '==ls', '=1', '=_',
    # reserved words of sh, bash, ksh and zsh, and words that are not
    'if', 'then', 'else', 'elif', 'fi', 'case', 'esac', 'for', 'while', 'until', 'do', 'done', 'in', 'function', 'select', 'time',
    'coproc', 'repeat', 'foreach', 'end', 'nocorrect', 'declare', 'export', 'float', 'integer', 'local', 'readonly', 'typeset',
    'If', 'IF', 'iff', 'done1', 'time0', 'if.', 'if=', 'if=1', 'do-', 'in_', 'for:', 'case,',
    # builtins and precommand modifiers: quoting does not change which builtin runs
    'exit', 'set', 'eval', 'exec', 'command', 'builtin', 'noglob', 'let', 'test', 'echo', 'printf', 'true', 'false', 'cd', 'unset',
    # ordinary words
    'ls', 'git', 'x', 'README.md', 'a,b', 'x:y', 'user@host', '100%', '+x', '-rf', '--', '-', '--force', './a.out', '/bin/sh',
    'a.b-c_d', '1', '10', '0x10', '1e3', 'v1.2.3', 'key:value', 'a+b', 'C++', 'x@y.z', '%1', '%%', '@', '+', ':', '.', '..', ',',
    # names with dots in front of the equals sign
    'a.b+=c', 'a.+=x', '.a+=b', 'a.b.c=d', 'a..b=c', 'a...b=c', '..a=b', 'a.1=b', 'a1.b2=c', 'a.b1=c', '_a._b=c', '.sh.x=1', 'a.b=',
    'A.B=C', 'a.0b=c', '0a.b=c', 'a.b.=c', 'a.b..=c', 'a.b...=c', 'a.b..+=c', '.a.b=c', 'a.b', 'a.b.c', 'x.y.5=z', 'x.5y=z', 'a.b-=c',
    'a.b:=c', 'a.b,=c', 'a.b/c=d', 'a.b_c=d', 'a_.b=c', '1.5=x', 'a.5=x', '5.a=x', 'a.b.c.d.e=f', 'a.b=c=d', 'a.b==',
    # more reserved words, builtins and aliases from the manuals of the shells measured
    'namespace', 'enum', 'compound', 'autoload', 'functions', 'hash', 'history', 'login', 'nameref', 'nohup', 'type', 'stop',
    'suspend', 'redirect', 'source', 'run-help', 'which-command', 'alias', 'unalias', 'bg', 'fg', 'jobs', 'kill', 'wait', 'read',
    'print', 'whence', 'getopts', 'trap', 'return', 'break', 'continue', 'shift', 'umask', 'ulimit', 'pwd', 'pushd', 'popd', 'dirs',
    'disown', 'fc', 'help', 'logout', 'mapfile', 'readarray', 'caller', 'compgen', 'complete', 'enable', 'bind', 'shopt', 'setopt',
    'unsetopt', 'emulate', 'zmodload', 'unfunction', 'rehash', 'unhash', 'where', 'which', 'bye', 'chdir', 'hist', 'sleep', 'always',
    'not', 'try', 'never', 'array', 'bindkey', 'getln', 'limit', 'noglob', 'pushln', 'sched', 'ttyctl', 'vared', 'zle', 'env', 'sudo',
]


def candidates():
    seen, out = set(), []

    def add(word):
        if word not in seen:
            seen.add(word)
            out.append(word)

    for word in WORDS:
        assert all(c in SAFE for c in word), word
        add(word)
    for a in SAFE:
        add(a)
    for a in SAFE:
        for b in REDUCED:
            add(a + b)
    for a in SAFE:
        for b in FEWER:
            for c in FEWER:
                add(a + b + c)
    level = ['']
    for _ in range(4):
        level = [word + c for word in level for c in DOTTED]
        for word in level:
            add(word)
    return out


# A function the shell calls for a command it does not find (bash, zsh): it
# shows the words the shell made. The other shells have none; their own
# message names the word.
HANDLER = '''command_not_found_handle() { printf 'ran:'; printf ' <%s>' "$@"; printf '\\n'; return 127; }; command_not_found_handler() { printf 'ran:'; printf ' <%s>' "$@"; printf '\\n'; return 127; }; '''
HEAD = shutil.which('head')
SHELLS = [
    ('dash', ['dash', '-c'], ''),
    ('bash', ['bash', '--norc', '--noprofile', '-c'], HANDLER),
    ('bash --posix', ['bash', '--norc', '--noprofile', '--posix', '-c'], HANDLER),
    ('zsh', ['zsh', '-f', '-c'], HANDLER),
    ('zsh --emulate sh', ['zsh', '--emulate', 'sh', '-f', '-c'], HANDLER),
    ('ksh93', ['ksh93', '-c'], ''),
    ('mksh', ['mksh', '-c'], ''),
    ('busybox sh', ['busybox', 'sh', '-c'], ''),
    ('yash', ['yash', '-c'], ''),
]
# Debian and Ubuntu packages of the shells above.
PACKAGES = 'dash bash zsh ksh93u+m mksh busybox-static yash'


def script(words, handler):
    # The whole script is one line: a shell puts the line number into its
    # error messages, and the bare run and the quoted run must not differ by
    # that alone.
    parts = [handler]
    for word in words:
        for line in (f"printf '<%s>' x {word}", f"printf '<%s>' x '{word}'", f"{word} x", f"'{word}' x"):
            # One subshell each: a syntax error or a failed expansion ends only that
            # one. zsh runs `until x` as a loop that never ends: a second of
            # processor time and two thousand bytes of output are the limit.
            # The space keeps bash's eval from reading `-rf x` as its own options.
            parts.append(f'printf \'\\036\'; (ulimit -t 1; eval " {line}"; printf \' [%s]\' $?) 2>&1 | {HEAD} -c 2000; ')
    return ''.join(parts)


def run(shell, words, empty, only_printf):
    name, command, handler = shell
    # The shell itself is found on the caller's PATH; what it runs finds printf alone.
    done = subprocess.run([shutil.which(command[0]), *command[1:], script(words, handler)], capture_output=True, stdin=subprocess.DEVNULL, timeout=600, cwd=empty, env={'PATH': only_printf, 'HOME': empty})
    chunks = done.stdout.decode('utf-8', 'replace').split('\x1e')[1:]
    assert len(chunks) == 4 * len(words), (name, len(chunks), len(words), done.stderr[-300:])
    differs = []
    for i, word in enumerate(words):
        arg_bare, arg_quoted, cmd_bare, cmd_quoted = chunks[4 * i:4 * i + 4]
        # The quoted argument must arrive as the word: the base everything is compared with.
        assert arg_quoted == f'<x><{word}> [0]', (name, word, arg_quoted)
        differs.append((arg_bare != arg_quoted, cmd_bare != cmd_quoted))
    return differs


def aliases(shell):
    """The names of the aliases a shell has before anyone defines one."""
    _, command, _ = shell
    done = subprocess.run([shutil.which(command[0]), *command[1:], 'alias'], capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=10, env={'PATH': '', 'HOME': '/nonexistent'})
    return {line.split('=', 1)[0] for line in done.stdout.splitlines() if '=' in line}


def version(command):
    try:
        return subprocess.run(command, capture_output=True, text=True, stdin=subprocess.DEVNULL, timeout=10).stdout.splitlines()[0].strip()
    except (OSError, IndexError, subprocess.SubprocessError):
        return ''


def main():
    missing = [name for name, command, _ in SHELLS if not shutil.which(command[0])]
    if missing:
        sys.exit(f'record.py needs every shell it records on the PATH (missing: {", ".join(missing)}; packages: {PACKAGES})')
    words = candidates()
    batches = [words[i:i + 150] for i in range(0, len(words), 150)]
    results = {}
    with tempfile.TemporaryDirectory() as empty, tempfile.TemporaryDirectory() as only_printf, concurrent.futures.ThreadPoolExecutor(max_workers=os.cpu_count() or 4) as pool:
        os.symlink(shutil.which('printf'), os.path.join(only_printf, 'printf'))
        for shell in SHELLS:
            futures = [pool.submit(run, shell, batch, empty, only_printf) for batch in batches]
            results[shell[0]] = [pair for future in futures for pair in future.result()]
    versions = [
        version(['dpkg-query', '-W', '-f', 'dash ${Version}\n', 'dash']) or 'dash',
        version(['bash', '-c', 'echo "bash $BASH_VERSION"']),
        version(['zsh', '-f', '-c', 'echo "zsh $ZSH_VERSION"']),
        version(['ksh93', '-c', 'echo "ksh ${.sh.version}"']),
        version(['mksh', '-c', 'echo "mksh $KSH_VERSION"']),
        version(['busybox']).split(' (')[0],
        version(['yash', '--version']),
    ]
    predefined = {shell[0]: aliases(shell) for shell in SHELLS}
    out = sys.stdout
    out.write(f'# {", ".join(versions)}: word, shells that read it differently bare than quoted as an argument, the same as the command name ("-": none; "(alias)": the word is an alias the shell defines by itself)\n')
    for i, word in enumerate(words):
        as_argument = [name for name, _, _ in SHELLS if results[name][i][0]]
        as_command = [name + '(alias)' * (word in predefined[name]) for name, _, _ in SHELLS if results[name][i][1]]
        out.write(f'{word}\t{",".join(as_argument) or "-"}\t{",".join(as_command) or "-"}\n')


if __name__ == '__main__':
    main()
