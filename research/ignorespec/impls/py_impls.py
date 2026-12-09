"""Python-side implementations. Prints one JSON line per (impl, case).

    python3 py_impls.py OUTDIR/manifest.jsonl > out_py.jsonl

single-list libraries (only cases whose one ignore file is the top .gitignore):
  pathspec.GitIgnoreSpec, pathspec.gitwildmatch  (pathspec 1.1.1)
  gitignore_parser                               (0.1.13)
whole-repository implementations (every case):
  libgit2 (pygit2 Repository.path_is_ignored), dulwich (IgnoreFilterManager)
"""
import json
import logging
import os
import sys
import warnings

sys.path.insert(0, os.path.join(os.environ.get('ORACLES', '/tmp/ignorespec-oracles'), 'py'))
import dulwich.ignore  # noqa: E402
import dulwich.repo  # noqa: E402
import gitignore_parser  # noqa: E402
import pathspec  # noqa: E402
import pygit2  # noqa: E402


def ps_gitignore(c):
    s = pathspec.GitIgnoreSpec.from_lines(c['gitignore'].splitlines())
    return [f for f in c['files'] if s.match_file(f)]


def ps_gitwildmatch(c):
    s = pathspec.PathSpec.from_lines('gitwildmatch', c['gitignore'].splitlines())
    return [f for f in c['files'] if s.match_file(f)]


def gip(c):
    m = gitignore_parser.parse_gitignore(os.path.join(c['dir'], '.gitignore'), base_dir=c['dir'])
    return [f for f in c['files'] if m(os.path.join(c['dir'], f))]


def libgit2(c):
    pygit2.settings.search_path[pygit2.enums.ConfigLevel.GLOBAL] = c['home']
    r = pygit2.Repository(c['dir'])
    return [f for f in c['files'] if r.path_is_ignored(f)]


def dulwich_(c):
    r = dulwich.repo.Repo(c['dir'])
    m = dulwich.ignore.IgnoreFilterManager.from_repo(r)
    return [f for f in c['files'] if m.is_ignored(f)]


SINGLE = {'pathspec.GitIgnoreSpec': ps_gitignore, 'pathspec.gitwildmatch': ps_gitwildmatch, 'gitignore_parser': gip}
REPO = {'libgit2': libgit2, 'dulwich': dulwich_}

def isolated(fn, c):
    """Run fn in a child process: libgit2 can crash the interpreter."""
    r, w = os.pipe()
    pid = os.fork()
    if pid == 0:
        os.close(r)
        try:
            out = {'ignored': sorted(fn(c))}
        except Exception as e:
            out = {'error': f'{type(e).__name__}: {str(e)[:80]}'}
        os.write(w, json.dumps(out).encode())
        os._exit(0)
    os.close(w)
    data = b''
    while True:
        chunk = os.read(r, 65536)
        if not chunk:
            break
        data += chunk
    os.close(r)
    _, status = os.waitpid(pid, 0)
    if os.WIFSIGNALED(status):
        return {'error': f'crash: signal {os.WTERMSIG(status)}'}
    return json.loads(data)


warnings.simplefilter('ignore')
logging.disable(logging.CRITICAL)
for line in open(sys.argv[1]):
    c = json.loads(line)
    os.environ['HOME'] = c['home']
    for name, fn in list(SINGLE.items()) + list(REPO.items()):
        if name in SINGLE and not c['single']:
            continue
        if name == 'libgit2':
            res = isolated(fn, c)
        else:
            try:
                res = {'ignored': sorted(fn(c))}
            except Exception as e:  # an exception on valid input is a finding too
                res = {'error': f'{type(e).__name__}: {str(e)[:80]}'}
        print(json.dumps({'impl': name, 'id': c['id'], **res}), flush=True)
