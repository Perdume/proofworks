import json, glob, os, shutil
cases = json.load(open('cases.json')); out = []
W = '/tmp/probe_r3/glob/w2'
for c in cases:
    shutil.rmtree(W, ignore_errors=True); os.makedirs(W)
    dirs = {p for p in c['paths'] if any(q.startswith(p + '/') for q in c['paths'])}
    for p in c['paths']:
        if p in dirs: os.makedirs(os.path.join(W, p), exist_ok=True)
        else: os.makedirs(os.path.dirname(os.path.join(W, p)), exist_ok=True); open(os.path.join(W, p), 'w').close()
    r = set()
    pats = [c['pat']]
    # python glob has no brace expansion: expand {a,b} the way bash would, to isolate glob semantics
    while any('{a,b}' in p for p in pats): pats = [q for p in pats for q in ([p.replace('{a,b}', 'a', 1), p.replace('{a,b}', 'b', 1)] if '{a,b}' in p else [p])]
    for p in pats: r |= {x.rstrip('/') for x in glob.glob(p, root_dir=W, recursive=True)}
    out.append(sorted(r))
json.dump({'python glob.glob(recursive=True)': out}, open('o_py.json', 'w'))
