import json, subprocess, os, sys, shutil
sys.path.insert(0, '/tmp/r2/py/lib'); import patch_ng, logging; logging.disable(logging.CRITICAL)
cases = json.load(open('cases.json')); W = '/tmp/probe_r2/patch/w'
def gnu(c):
    shutil.rmtree(W, ignore_errors=True); os.makedirs(W); open(W + '/A', 'w').write(c['base'])
    p = subprocess.run(['patch', '-s', '-N', '-p0', 'A'], input=c['patch'].replace('+++ B', '+++ A'), cwd=W, capture_output=True, text=True)
    return open(W + '/A').read() if p.returncode == 0 else None
def git(c):
    shutil.rmtree(W, ignore_errors=True); os.makedirs(W); open(W + '/A', 'w').write(c['base'])
    p = subprocess.run(['git', 'apply', '--unidiff-zero', '-p0', '-'], input=c['patch'].replace('+++ B', '+++ A'), cwd=W, capture_output=True, text=True)
    return open(W + '/A').read() if p.returncode == 0 else None
def png(c):
    shutil.rmtree(W, ignore_errors=True); os.makedirs(W); open(W + '/A', 'w').write(c['base'])
    ps = patch_ng.fromstring(c['patch'].replace('+++ B', '+++ A').encode())
    return open(W + '/A').read() if ps and ps.apply(root=W) else None
out = {}
for k, f in [('GNU patch 2.7.6', gnu), ('git apply 2.43', git), ('python patch-ng 1.19.1', png)]:
    out[k] = [f(c) for c in cases]
json.dump(out, open('o_cli.json', 'w'))
