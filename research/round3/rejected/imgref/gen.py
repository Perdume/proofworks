import json, random
R = random.Random(8)
H = '0123456789abcdef'
REG = ['', '', '', 'docker.io/', 'index.docker.io/', 'registry-1.docker.io/', 'localhost/', 'localhost:5000/', 'gcr.io/', 'GCR.io/', 'ghcr.io/',
       'my.reg:443/', '[::1]:5000/', '127.0.0.1:5000/', 'reg_x.io/', 'a.b.c/', 'host:5000/', 'Docker.io/', 'docker.io:443/', 'xn--bcher-kva.de/']
PATH = ['foo', 'library/foo', 'foo/bar', 'Foo', 'foo__bar', 'foo--bar', 'foo..bar', 'foo.bar', 'foo/bar/baz', 'f', '-foo', 'foo-', 'foo_', 'foo___bar', 'foo/Bar', 'library', 'foo//bar', 'foo/', 'ubuntu']
TAG = ['', '', ':latest', ':v1.0', ':TAG', ':-bad', ':' + 'x' * 128, ':' + 'x' * 129, ':.x', ':_x', ':', ':v1:v2']
DIG = ['', '', '', '@sha256:' + 'a' * 64, '@sha256:' + 'a' * 63, '@sha512:' + 'b' * 128, '@sha256:' + 'A' * 64, '@md5:' + 'c' * 32, '@', '@sha256:' + 'g' * 64]
refs = sorted({R.choice(REG) + R.choice(PATH) + R.choice(TAG) + R.choice(DIG) for _ in range(3000)})
json.dump(refs, open('refs.json', 'w')); print(len(refs), 'refs')
