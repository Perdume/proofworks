# ripgrep's real walker (ignore::WalkBuilder) vs git on the same on-disk trees
import json, os, subprocess, shutil, time
cases = [json.loads(l) for l in open('cases.jsonl')][:1500]
bad = []; t = time.time()
for c in cases:
    d = '/tmp/probe_r2/gitignore/rw'; shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    subprocess.run(['git', 'init', '-q', d], check=True)
    for f in c['files']:
        os.makedirs(os.path.dirname(os.path.join(d, f)), exist_ok=True); open(os.path.join(d, f), 'w').close()
    open(d + '/.gitignore', 'w').write('\n'.join(c['pats']) + '\n')
    out = subprocess.run(['rg', '--files', '--hidden', '-0', '--no-ignore-global', '--no-ignore-parent', '--glob', '!.git'], cwd=d, capture_output=True).stdout.decode()
    listed = set(x.removeprefix('./') for x in out.split('\0') if x)
    ign = sorted(f for f in c['files'] if f not in listed)
    if ign != c['git']: bad.append((c['pats'], sorted(set(ign) ^ set(c['git']))))
print(f'ripgrep 14.1.0 walker: wrong {len(bad)}/{len(cases)} ({100*len(bad)/len(cases):.1f}%) in {time.time()-t:.0f}s')
for b in [b for b in bad if len(b[0]) == 1][:10]: print('  ', b)
