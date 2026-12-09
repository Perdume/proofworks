# Generate random (gitignore, file tree) cases; ground truth = real git.
import json, os, random, subprocess, shutil, sys
R = random.Random(int(sys.argv[2]) if len(sys.argv) > 2 else 1)
SEG = ['a','b','ab','*','?','**','a*','*b','[ab]','[!a]','\\*','.c','*.c','#a','!a','a ','a\\ ','[a-]','\\a']
NAMES = ['a','b','ab','ba','.c','x.c','#a','!a','a ','*','[ab]','-']
def pat():
    p = '/'.join(R.choice(SEG) for _ in range(R.choice([1,1,2,3])))
    if R.random() < .25: p = '/' + p
    if R.random() < .25: p += '/'
    if R.random() < .3: p = '!' + p
    if R.random() < .05: p += ' '
    return p
def tree():
    fs = set()
    for _ in range(R.randint(4, 10)):
        fs.add('/'.join(R.choice(NAMES) for _ in range(R.randint(1, 3))))
    # a file cannot also be a dir
    return sorted(f for f in fs if not any(g.startswith(f + '/') for g in fs))
def truth(pats, files, d='/tmp/probe_r2/gitignore/w'):
    shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    subprocess.run(['git','init','-q',d], check=True)
    for f in files:
        os.makedirs(os.path.dirname(os.path.join(d, f)), exist_ok=True)
        open(os.path.join(d, f), 'w').close()
    open(os.path.join(d, '.gitignore'), 'w').write('\n'.join(pats) + '\n')
    out = subprocess.run(['git','-C',d,'-c','core.quotePath=false','ls-files','-z','-o','-i','--exclude-standard'],
                         capture_output=True, check=True).stdout.decode()
    return sorted(x for x in out.split('\0') if x and x != '.gitignore')
n = int(sys.argv[1])
with open('cases.jsonl', 'w') as o:
    for i in range(n):
        pats = [pat() for _ in range(R.randint(1, 4))]
        files = tree()
        o.write(json.dumps({'id': i, 'pats': pats, 'files': files, 'git': truth(pats, files)}) + '\n')
