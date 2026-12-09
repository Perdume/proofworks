"""The reader-model corpus: YAML streams on which the pinned readers are run.

python3 -I corpus.py [--seed N] [--random N]   prints the cases as JSON lines

Deterministic for a seed. Groups (the `group` field):

  value    `k: S` for curated plain scalars S (booleans in every case
           variant, nulls, integers in every base, sexagesimal, floats,
           special floats, merge and value indicators, symbols, versions)
  key      `S: v` for the same scalars as mapping keys
  random   `k: S` for random number-like tokens built to hit the edges of
           each reader's patterns (signs, underscores, prefixes, exponents,
           colons, case)
  time     `k: S` for timestamps: valid dates and times in every format the
           readers know, and a few invalid ones
  tagged   `k: !!tag S` and custom tags
  struct   merge keys, duplicate keys, key collisions, anchors and aliases,
           documents, nesting
  file     whole configuration files of the kinds the readers are used for
"""
import argparse
import json
import random

BOOL_WORDS = ['y', 'n', 'yes', 'no', 'true', 'false', 'on', 'off']
NULL_WORDS = ['~', 'null', 'none', 'nil']


def case_variants(w):
    out = {w, w.lower(), w.upper(), w.capitalize()}
    if len(w) > 1:
        out.add(w[0].lower() + w[1:].upper())
        out.add(''.join(c.upper() if i % 2 else c.lower() for i, c in enumerate(w)))
    return sorted(out)


CURATED = []
for w in BOOL_WORDS + NULL_WORDS:
    CURATED += case_variants(w)
CURATED += [
    # integers
    '0', '00', '000', '07', '08', '09', '010', '0777', '0o10', '0O10', '0o777', '0o8', '0x1F', '0X1F', '0x1f', '0xff_ff',
    '0xG', '0x', '0o', '0b', '0b101', '0B101', '0b102', '-0b101', '+0b101', '-0x1F', '+0x1F', '-0o10', '+0o10',
    '-010', '+010', '-0', '+0', '-0.0', '+0.0', '1_000', '1__000', '_1000', '1000_', '1,000', '1,000,000', '0_7', '0_8',
    '00_7', '1_0.5', '9223372036854775807', '9223372036854775808', '-9223372036854775808', '-9223372036854775809',
    '18446744073709551615', '18446744073709551616', '9007199254740993', '123456789012345678901234567890',
    '0x7FFFFFFF', '0x80000000', '0xFFFFFFFF', '0x100000000', '0xFFFFFFFFFFFFFFFF', '0x10000000000000000',
    '012345678', '0123', '01_23',
    # sexagesimal
    '1:30', '1:30:00', '12:30:45', '190:20:30', '1:60', '1:5', '1:05', '-1:30', '+1:30', '0:30', '01:30', '1:30.5',
    '190:20:30.15', '1:30:', '1::30', '24:00', '99:99', '1:2:3:4', '1_0:30', '1:3_0',
    # floats
    '1.0', '1.', '.5', '0.5', '1.10', '3.10', '1.2.3', '1.10.0', '6.8523015e+5', '685.230_15e+03', '685_230.15',
    '1e3', '1E3', '1e+3', '1e-3', '1.0e3', '1.0e+3', '1.0E+3', '1.e+3', '.5e3', '.5e+3', '-.5', '+.5', '-1.5e-3',
    '1e400', '-1e400', '1e-400', '2.5e-324', '0.1', '1_000.5', '1,000.5', '1.5_', '._5', '.5_5', '1e3_0', '1e_3',
    '0x1p4', '1.5f', '1d', 'Infinity', '-Infinity', 'inf', '-inf', 'NaN', 'nan',
    '.inf', '.Inf', '.INF', '.iNf', '+.inf', '+.Inf', '-.inf', '-.Inf', '-.INF', '.nan', '.NaN', '.NAN', '.nAn',
    '-.nan', '+.nan', '.infinity',
    # versions and things that look like numbers
    'v1', 'v1.2', '1.2.3-rc1', '3.10.0', '2.7', '10', '1e', 'e3', '0e0', '0e', '1.0.0', '1_2_3', '+', '-', '.', '..',
    '+1', '+-1', '--1', '0..1', '1-2', '1/2', '127.0.0.1', '::1', '1:2::3', '0.0.0.0', '8080:80', '22:22', '80:80',
    '3000:3000', '443:443/tcp',
    # indicators and specials
    '<<', '=', ':sym', ':a', ':"quoted"', ":'q'", ':1', ':', '::', 'a:b', '@x', '`x`', '%x', 'x%', '!', 'x!',
    '~x', 'x~', 'nulls', 'True1', 'yes!', 'Y2K', 'NO_PROXY', 'null-ish', '<<<', '<', '=x', '==',
    # strings that some readers might take as dates
    '2001-12-14', '2001-12-14t21:59:43.10-05:00', '2001-12-14 21:59:43.10 -5', '2001-12-15T02:59:43.1Z',
    '2002-12-14', '20011214', '2001-1-2', '2001-12', '12-14', '2001/12/14',
]
seen = set()
CURATED = [s for s in CURATED if not (s in seen or seen.add(s))]

HEX = '0123456789abcdefABCDEF'


def rand_digits(r, n, alphabet='0123456789', under=0.15):
    out = []
    for i in range(n):
        if out and r.random() < under:
            out.append('_')
        out.append(r.choice(alphabet))
    if r.random() < 0.05:
        out.append('_')
    if r.random() < 0.05:
        out.insert(0, '_')
    return ''.join(out)


def rand_token(r):
    sign = r.choice(['', '', '', '-', '+'])
    k = r.random()
    if k < 0.25:  # decimal / octal-looking integers
        lead = r.choice(['', '', '0', '00'])
        return sign + lead + rand_digits(r, r.randint(1, 6))
    if k < 0.40:  # prefixed integers
        p = r.choice(['0x', '0X', '0o', '0O', '0b', '0B', '0x', '0o', '0b'])
        alpha = {'x': HEX, 'o': '01234567', 'b': '01'}[p[1].lower()]
        if r.random() < 0.15:
            alpha += r.choice(['8', '9', 'g', '2'])
        return sign + p + rand_digits(r, r.randint(0, 6), alpha)
    if k < 0.65:  # floats
        ip = rand_digits(r, r.randint(0, 4)) if r.random() < 0.85 else ''
        fp = rand_digits(r, r.randint(0, 4))
        s = sign + ip
        if r.random() < 0.8:
            s += '.' + fp
        if r.random() < 0.35:
            s += r.choice('eE') + r.choice(['', '+', '-']) + rand_digits(r, r.randint(0, 3), under=0.05)
        return s
    if k < 0.80:  # sexagesimal
        s = sign + rand_digits(r, r.randint(1, 3), under=0.1)
        for _ in range(r.randint(1, 3)):
            s += ':' + str(r.randint(0, 99)).zfill(r.choice([1, 2, 2]))
        if r.random() < 0.3:
            s += '.' + rand_digits(r, r.randint(0, 3))
        return s
    if k < 0.90:  # words in odd case
        w = r.choice(BOOL_WORDS + NULL_WORDS + ['inf', 'nan', 'infinity', 'Infinity'])
        w = ''.join(c.upper() if r.random() < 0.5 else c for c in w)
        return r.choice(['', '', '.', '+.', '-.', sign]) + w
    alphabet = '0123456789._:+-eExXoObB'
    return ''.join(r.choice(alphabet) for _ in range(r.randint(1, 7)))


def plain_ok(s):
    """A plain scalar that stays one plain scalar in `k: S` (block context)."""
    if not s or s != s.strip():
        return False
    if s[0] in '?:-' and (len(s) == 1 or s[1] == ' '):
        return s == '-' and False
    if s[0] in ',[]{}#&*!|>\'"%@`':
        return False
    if ': ' in s or ' #' in s or s.endswith(':') or '\t' in s:
        return False
    return True


def time_cases(r):
    out = [
        '2001-12-14', '2002-12-14', '1970-01-01', '2000-02-29', '2100-02-28', '1999-12-31',
        '2001-12-14t21:59:43.10-05:00', '2001-12-14T21:59:43.10-05:00', '2001-12-14 21:59:43.10 -5',
        '2001-12-14 21:59:43.10', '2001-12-15T02:59:43.1Z', '2001-12-15 2:59:43.10', '2001-12-15T02:59:43Z',
        '2001-12-15T02:59:43+00:00', '2001-12-15T02:59:43.123456789Z', '2001-12-15T02:59:43.1234567Z',
        '2001-12-15T02:59:43.000Z', '2001-12-15T02:59:43.Z', '2001-12-15T02:59:43.', '2001-12-15T02:59:43+05',
        '2001-12-15T02:59:43+0530', '2001-12-15T02:59:43+05:30', '2001-12-15T02:59:43 +05:30', '2001-12-15T02:59:43  Z',
        '2001-1-2', '2001-1-2T3:04:05Z', '2001-01-02T03:04:05Z', '2001-1-02', '2001-01-2', '2001-12-15t2:59:43Z',
        '2001-12-15T02:59Z', '2001-12-15T02:59:43', '2001-12-15 02:59:43', '2001-12-15  02:59:43',
        # invalid calendar values: some readers refuse, some normalize, some keep a string
        '2001-13-01', '2001-02-29', '2001-02-30', '2001-04-31', '2001-00-10', '2001-01-00', '2001-12-15T24:00:00Z',
        '2001-12-15T23:60:00Z', '2001-12-15T23:59:60Z', '2001-12-15T02:59:43+24:00',
    ]
    for _ in range(60):
        y, mo, d = r.randint(1971, 2098), r.randint(1, 12), r.randint(1, 28)
        h, mi, s = r.randint(0, 23), r.randint(0, 59), r.randint(0, 59)
        date = f'{y:04d}-' + (f'{mo:02d}' if r.random() < 0.7 else str(mo)) + '-' + (f'{d:02d}' if r.random() < 0.7 else str(d))
        k = r.random()
        if k < 0.25:
            out.append(date)
            continue
        sep = r.choice(['T', 't', ' ', '  '])
        hh = f'{h:02d}' if r.random() < 0.7 else str(h)
        t = f'{hh}:{mi:02d}:{s:02d}'
        if r.random() < 0.5:
            t += '.' + ''.join(r.choice('0123456789') for _ in range(r.randint(0, 9)))
        tz = r.choice(['', 'Z', ' Z', '+01:00', '-05:00', '+5', '-8', ' +09:00', '+05:30', ' -3:30'])
        out.append(date + sep + t + tz)
    return out


# Explicit tags, each with the values it is used with in practice: any text
# under !!str and the non-specific !, valid values under the typed tags
# (and the 1.1 spellings a 1.2 reader refuses), custom tags as in
# CloudFormation and Compose.
ANY = ['10', '010', '0o10', '0x1F', '1_000', '1.5', '1e3', '.inf', 'yes', 'true', 'on', '~', 'null', '', 'abc',
       '2001-12-14', '1:30', '"010"', "'yes'"]
TAGGED = [
    ('!!str', ANY), ('!', ANY),
    ('!Ref', ['x', '10', 'yes', '']), ('!reset', ['x', '']), ('!override', ['x']),
    ('!!int', ['10', '-5', '010', '0o10', '0x1F', '1_000', '"10"']),
    ('!!float', ['1.5', '10', '1e3', '.inf', '-.inf', '010', '"1.5"']),
    ('!!bool', ['true', 'false', 'yes', 'on', 'True', '"true"']),
    ('!!null', ['~', 'null', '']),
    ('!!timestamp', ['2001-12-14', '2001-12-14T21:59:43Z', '2001-12-14 21:59:43.10 -5']),
    ('!!binary', ['aGVsbG8=', 'SGVsbG8gV29ybGQ=', '""']),
]

STRUCT = [
    # merge keys
    'a: &a {x: 1, y: 2}\nb:\n  <<: *a\n  y: 3\n',
    'a: &a {x: 1}\nc: &c {z: 3}\nb:\n  <<: [*a, *c]\n  w: 4\n',
    'a: &a {x: 1, y: 1}\nc: &c {y: 2}\nb:\n  <<: [*a, *c]\n',
    'b:\n  y: 3\n  <<: {x: 1, y: 2}\n',
    'b:\n  <<: {x: 1}\n  <<: {y: 2}\n',
    'b:\n  <<: 1\n',
    'b:\n  <<: [1, 2]\n',
    'b:\n  <<: ~\n',
    'b:\n  "<<": {x: 1}\n',
    "b:\n  '<<': {x: 1}\n",
    'b:\n  !!merge <<: {x: 1}\n',
    'b:\n  <<: {<<: {x: 1}, y: 2}\n',
    'a: &a [1, 2]\nb:\n  <<: *a\n',
    'b: [<<]\n',
    'b: {<<: {x: 1}}\n',
    '<<: {x: 1}\ny: 2\n',
    # duplicate keys
    'a: 1\na: 2\n',
    'k:\n  a: 1\n  a: 2\n',
    'k:\n  a: 1\n  A: 2\n',
    'k:\n  name: 1\n  Name: 2\n',
    'k:\n  1: a\n  "1": b\n',
    'k:\n  1: a\n  1.0: b\n',
    'k:\n  1: a\n  0x1: b\n',
    'k:\n  1: a\n  01: b\n',
    'k:\n  true: a\n  1: b\n',
    'k:\n  yes: a\n  on: b\n',
    'k:\n  yes: a\n  true: b\n',
    'k:\n  on: a\n  "on": b\n',
    'k:\n  ~: a\n  null: b\n',
    'k:\n  ~: a\n  "null": b\n',
    'k:\n  0: a\n  false: b\n',
    'k:\n  0: a\n  -0: b\n',
    'k:\n  1.5: a\n  1.50: b\n',
    'k:\n  .nan: a\n  .nan: b\n',
    'k:\n  a: 1\n  "a": 2\n',
    'k:\n  a: 1\n  !!str a: 2\n',
    # keys of every kind
    'k:\n  ~: a\n',
    'k:\n  null: a\n',
    'k:\n  "": a\n',
    'k:\n  : a\n',
    'k:\n  1: a\n',
    'k:\n  1.5: a\n',
    'k:\n  3.14159265358979: a\n',
    'k:\n  0.1: a\n',
    'k:\n  1e3: a\n',
    'k:\n  .inf: a\n',
    'k:\n  true: a\n',
    'k:\n  no: a\n',
    'k:\n  2001-12-14: a\n',
    'k:\n  010: a\n',
    'k:\n  0x10: a\n',
    'k:\n  9223372036854775808: a\n',
    'k:\n  -1: a\n',
    'k:\n  [1, 2]: a\n',
    'k:\n  {a: 1}: b\n',
    'k:\n  ? [a]\n  : b\n',
    'on:\n  push:\n    branches: [main]\n',
    'jobs:\n  t:\n    on: x\n    off: y\n    yes: z\n    no: w\n',
    # anchors and aliases
    'a: &x 1\nb: *x\n',
    'a: &x [1, 2]\nb: *x\n',
    'a: &x {p: q}\nb: *x\n',
    'a: &x yes\nb: *x\n',
    'a: &x 010\nb: *x\n',
    'a: &x\nb: *x\n',
    'a: &x 1\na2: &x 2\nb: *x\n',
    # documents
    'a: 1\n---\nb: 2\n',
    '---\na: 1\n...\n---\nb: 2\n',
    '--- \na: 1\n',
    '---\n',
    '',
    '# only a comment\n',
    'a: 1\n---\n',
    '---\n---\na: 1\n',
    '--- # c\na: 1\n',
    '%YAML 1.1\n---\nk: no\n',
    '%YAML 1.1\n---\nk: 010\n',
    '%YAML 1.2\n---\nk: no\n',
    # top-level shapes
    '- a\n- b\n',
    '[1, 2]\n',
    'just a string\n',
    '42\n',
    'no\n',
    '~\n',
    # quoting keeps strings
    'k: "no"\n',
    "k: 'no'\n",
    'k: "010"\n',
    'k: |\n  no\n',
    'k: >\n  010\n',
    'k: "1:30"\n',
    'k: "2001-12-14"\n',
    'k: !!str no\n',
    'k: ! no\n',
    'k: "<<"\n',
    # empty values
    'k:\n',
    'k: \n',
    'k: []\n',
    'k: {}\n',
    'k: [~, null, ]\n',
    'k:\n  - \n  -\n',
    # sequences of mixed values
    'k: [yes, no, on, off, y, n, 010, 0o10, 1_000, 1:30, 1e3, 2001-12-14, ~, <<, =]\n',
    'k: {a: yes, b: 010, c: 1:30}\n',
    # strings with special characters
    'k: "tab\\there"\n',
    'k: "nul\\0x"\n',
    'k: "\\u00e9t\\u00e9"\n',
    'k: "\\U0001F600"\n',
    'k: caf\u00e9\n',
    'k: "line\\nbreak"\n',
    'k: !!binary aGVsbG8=\n',
    'k: !!binary |\n  aGVs\n  bG8=\n',
    'k: !!binary //79\n',
    'k: !!binary ""\n',
    'k: !!binary "QQ==QQ=="\n',
    # stream structure: document end markers, empty and comment-only streams
    # (a second `...` in a row is a syntax error to ruamel, so not here)
    '\n',
    ' \n',
    '  \n\n',
    '# c',
    '\ufeff# c\n',
    'a: 1\n...\n',
    'a: 1\n...\n# trailing\n',
    '---\n...\n',
]

FILES = [
    # Kubernetes
    'apiVersion: v1\nkind: ConfigMap\nmetadata:\n  name: app\ndata:\n  DEBUG: no\n  REPLICAS: 010\n  RATIO: 1.10\n'
    '  PORTS: 8080:80\n  COUNTRY: NO\n  ENABLED: "true"\n',
    'apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: web\n  labels:\n    tier: on\nspec:\n  replicas: 3\n'
    '  template:\n    spec:\n      containers:\n        - name: web\n          image: nginx:1.27\n          env:\n'
    '            - name: FEATURE\n              value: yes\n            - name: PORT\n              value: 0800\n',
    'apiVersion: v1\nkind: Service\nmetadata: {name: a}\nspec:\n  ports:\n    - port: 80\n      targetPort: 8080\n'
    '---\napiVersion: v1\nkind: ConfigMap\nmetadata: {name: b}\ndata:\n  x: off\n',
    # Docker Compose
    'services:\n  web:\n    image: nginx\n    ports:\n      - 80:80\n      - 22:22\n      - "443:443"\n'
    '    environment:\n      DEBUG: yes\n      LEVEL: 010\n    healthcheck:\n      interval: 1m30s\n',
    'x-common: &common\n  restart: always\n  environment:\n    TZ: UTC\nservices:\n  a:\n    <<: *common\n'
    '    image: a\n  b:\n    <<: *common\n    image: b\n    restart: no\n',
    'services:\n  app:\n    image: app\n    environment: !reset {}\n    ports: !override\n      - 8080:80\n',
    # GitHub Actions
    'name: ci\non:\n  push:\n    branches: [main]\njobs:\n  test:\n    runs-on: ubuntu-latest\n    strategy:\n'
    '      matrix:\n        python: [3.8, 3.9, 3.10, 3.11]\n    steps:\n      - uses: actions/checkout@v4\n',
    'on: [push, pull_request]\nenv:\n  CI: true\n  FORCE: yes\njobs:\n  a:\n    runs-on: ubuntu-latest\n'
    '    timeout-minutes: 010\n    steps:\n      - run: echo hi\n',
    # Ansible
    '- hosts: all\n  become: yes\n  gather_facts: no\n  vars:\n    mode: 0644\n    country: NO\n'
    '    version: 1.10\n  tasks:\n    - name: copy\n      copy: {src: a, dest: b, mode: 0755}\n',
    # Helm values
    'image:\n  tag: 1.20\n  pullPolicy: IfNotPresent\ningress:\n  enabled: off\n'
    'resources: {}\nnodeSelector: {}\nserviceAccount:\n  create: y\n',
    # OpenAPI / misc
    'openapi: 3.0.0\ninfo:\n  version: 1.0\n  title: api\npaths:\n  /a:\n    get:\n      responses:\n'
    '        200:\n          description: ok\n        default:\n          description: err\n',
    # CloudFormation style tags
    'Resources:\n  B:\n    Type: AWS::S3::Bucket\n    Properties:\n      BucketName: !Sub "${AWS::StackName}-b"\n'
    '      Tags:\n        - Key: on\n          Value: !Ref Env\n',
    # Home Assistant style
    'homeassistant:\n  name: Home\n  unit_system: metric\n  time_zone: Europe/Oslo\n  country: NO\n',
    # pnpm / npm style
    'lockfileVersion: 9.0\nsettings:\n  autoInstallPeers: true\nimporters:\n  .:\n    dependencies:\n'
    '      left-pad:\n        specifier: 1.3.0\n        version: 1.3.0\n',
    # mkdocs / jekyll
    'site_name: docs\nnav:\n  - Home: index.md\ntheme:\n  name: material\n  features: [navigation.tabs]\n'
    'date: 2024-01-15\npublished: yes\n',
]


def build(seed=1, nrandom=3000):
    r = random.Random(seed)
    cases = []

    def add(group, text):
        cases.append({'group': group, 'yaml': text})

    for s in CURATED:
        if plain_ok(s):
            add('value', f'k: {s}\n')
    for s in CURATED:
        if plain_ok(s) and s not in ('<<',):
            add('key', f'{s}: v\n')
    seen = set(CURATED)
    n = 0
    while n < nrandom:
        t = rand_token(r)
        if t in seen or not plain_ok(t):
            continue
        # timestamps come from their own group
        if len(t) >= 5 and t[:4].isdigit() and t[4] == '-':
            continue
        seen.add(t)
        add('random', f'k: {t}\n')
        n += 1
    for t in time_cases(r):
        if t not in seen:
            seen.add(t)
            add('time', f'k: {t}\n')
    for tag, values in TAGGED:
        for s in values:
            add('tagged', f'k: {tag} {s}\n'.replace(' \n', '\n'))
    for s in STRUCT:
        add('struct', s)
    for s in FILES:
        add('file', s)
    for i, c in enumerate(cases):
        c['id'] = i
    return cases


if __name__ == '__main__':
    ap = argparse.ArgumentParser()
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--random', type=int, default=3000)
    a = ap.parse_args()
    for c in build(a.seed, a.random):
        print(json.dumps(c, ensure_ascii=False))
