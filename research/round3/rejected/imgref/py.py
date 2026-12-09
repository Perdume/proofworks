import json, sys
sys.path.insert(0, '/tmp/r2/py/lib')
from docker.utils import parse_repository_tag; from docker.auth import resolve_repository_name
refs = json.load(open('refs.json')); out = []
for s in refs:
    try:
        repo, tag = parse_repository_tag(s); reg, path = resolve_repository_name(repo)
        d = ''
        if tag and tag.startswith('sha256:') or (tag and ':' in tag and '@' in s): d, tag = tag, ''
        if '@' in repo: repo, d = repo.split('@', 1)
        out.append([reg, path, tag or '', d])
    except Exception as e: out.append('ERR')
json.dump({'python docker-py 7.2 (parse_repository_tag+resolve_repository_name)': out}, open('o_py.json', 'w'))
