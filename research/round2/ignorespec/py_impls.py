import json, sys, os, tempfile, time
sys.path.insert(0, '/tmp/r2/py/lib')
import pathspec, gitignore_parser
def ps_gitignore(pats, files):
    s = pathspec.GitIgnoreSpec.from_lines(pats)
    return sorted(f for f in files if s.match_file(f))
def ps_gitwildmatch(pats, files):
    s = pathspec.PathSpec.from_lines('gitwildmatch', pats)
    return sorted(f for f in files if s.match_file(f))
def gp(pats, files):
    d = '/tmp/probe_r2/gitignore/gp'; os.makedirs(d, exist_ok=True)
    open(d + '/.gitignore', 'w').write('\n'.join(pats) + '\n')
    m = gitignore_parser.parse_gitignore(d + '/.gitignore', base_dir=d)
    return sorted(f for f in files if m(os.path.join(d, f)))
IMPLS = {'pathspec.GitIgnoreSpec': ps_gitignore, 'pathspec.gitwildmatch': ps_gitwildmatch, 'gitignore_parser': gp}
out = {k: [] for k in IMPLS}
cases = [json.loads(l) for l in open('cases.jsonl')]
for name, fn in IMPLS.items():
    t = time.time()
    for c in cases:
        try: r = fn(c['pats'], c['files'])
        except Exception as e: r = 'ERR:' + type(e).__name__
        out[name].append(r)
    print(name, f'{len(cases)/(time.time()-t):.0f} cases/s', file=sys.stderr)
json.dump(out, open('out_py.json', 'w'))
