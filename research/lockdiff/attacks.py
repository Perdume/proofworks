#!/usr/bin/env python3
"""Derive the security-signal fixtures from the npm-generated basic lockfiles.

usage: python3 -I attacks.py DATA_DIR

DATA_DIR is crates/lockdiff/tests/data. Reads npm/basic-v3.json and
npm/basic-v2.json (written by npm 12.2.3 and npm 8.19.4), applies one
documented edit per case and writes signals/<case>.json. Every edit is a text
edit on npm's own output, so each fixture differs from a real lockfile in
exactly the lines a malicious or careless commit would touch.

The cases and the signal each must raise are listed in CASES; the Rust test
crates/lockdiff/tests/signals.rs asserts them, and oracle-drift checks that
npm 12 reads every fixture as lockdiff does (tests/data/signals/*.inv.tsv).
"""
import json
import os
import sys

MS_2_1_2_INTEGRITY = 'sha512-sGkPx+VjMtmA6MX27oA4FBFELFCZZ4S4XqeGOXCv68tT+jb3vk/RyaKWP0PTKyWtmLSM0b+adUTEvbs1PEaH2w=='
GIT_SHA = '1c1e3c3a6c2d5b5b4f4b8e4f0d6d7e5c9a3b2f10'

def entry_block(text, loc):
    """(start, end) of the JSON object text of packages[loc] in npm's 2-space layout."""
    key = f'    "{loc}": {{\n'
    start = text.index(key)
    end = text.index('\n    }', start) + len('\n    }')
    return start, end

def edit_entry(text, loc, fn):
    s, e = entry_block(text, loc)
    head = f'    "{loc}": '
    obj = json.loads(text[s + len(head):e])
    obj = fn(obj)
    body = json.dumps(obj, indent=2).replace('\n', '\n    ')
    return text[:s] + head + body + text[e:]

def set_fields(**kv):
    def f(o):
        for k, v in kv.items():
            if v is None:
                o.pop(k, None)
            else:
                o[k] = v
        return o
    return f

def case_integrity_changed(v3, v2):
    # same ms@2.1.3, the integrity of another tarball
    return v3, edit_entry(v3, 'node_modules/ms', set_fields(integrity=MS_2_1_2_INTEGRITY))

def case_resolved_mismatch(v3, v2):
    # the entry says ms@2.1.3; the URL fetches ms-evil
    return v3, edit_entry(v3, 'node_modules/ms', set_fields(
        resolved='https://registry.npmjs.org/ms-evil/-/ms-evil-2.1.3.tgz'))

def case_new_host_userinfo(v3, v2):
    # reads as registry.npmjs.org; the WHATWG host (what npm fetches) is evil.example
    return v3, edit_entry(v3, 'node_modules/debug', set_fields(
        resolved='https://registry.npmjs.org@evil.example/debug/-/debug-4.4.3.tgz'))

def case_new_host_lookalike(v3, v2):
    return v3, edit_entry(v3, 'node_modules/chalk', set_fields(
        resolved='https://registry.npmjs.org.evil.example/chalk/-/chalk-4.1.2.tgz'))

def case_duplicate_key(v3, v2):
    # a second "resolved" after the first: JSON.parse keeps the last one
    s, e = entry_block(v3, 'node_modules/ms')
    block = v3[s:e]
    line = '      "resolved": "https://registry.npmjs.org/ms/-/ms-2.1.3.tgz",\n'
    assert line in block
    evil = '      "resolved": "https://evil.example/ms/-/ms-2.1.3.tgz",\n'
    block = block.replace('      "license": "MIT"\n', '      "license": "MIT",\n' + evil.rstrip(',\n') + '\n')
    return v3, v3[:s] + block + v3[e:]

def case_sections_disagree(v3, v2):
    # npm 8 wrote both sections; edit only the v1 `dependencies` copy of ms
    d = json.loads(v2)
    d['dependencies']['ms']['version'] = '2.1.2'
    d['dependencies']['ms']['resolved'] = 'https://registry.npmjs.org/ms/-/ms-2.1.2.tgz'
    d['dependencies']['ms']['integrity'] = MS_2_1_2_INTEGRITY
    return v2, json.dumps(d, indent=2) + '\n'

def case_install_script(v3, v2):
    return v3, edit_entry(v3, 'node_modules/chalk', set_fields(hasInstallScript=True))

def case_git_source(v3, v2):
    return v3, edit_entry(v3, 'node_modules/ms', set_fields(
        resolved=f'git+ssh://git@github.com/vercel/ms.git#{GIT_SHA}', integrity=None))

def case_integrity_removed(v3, v2):
    return v3, edit_entry(v3, 'node_modules/chalk', set_fields(integrity=None))

def case_range_mismatch(v3, v2):
    # the root pins ms 2.1.3; the lockfile installs 3.0.0-canary.1
    return v3, edit_entry(v3, 'node_modules/ms', set_fields(
        version='3.0.0-canary.1',
        resolved='https://registry.npmjs.org/ms/-/ms-3.0.0-canary.1.tgz',
        integrity='sha512-kh8ARjh8rMN7Du2igDRO9QJnqCb2xYTJxyQYK7vJJS4TvLLmsbyhiKpSW+t+y26gyOyMd0riphX0GeWKU3ky5g=='))

def case_insecure_url(v3, v2):
    return v3, edit_entry(v3, 'node_modules/semver', set_fields(
        resolved='http://registry.npmjs.org/semver/-/semver-7.8.6.tgz'))

def case_integrity_missing(v3, v2):
    # a new transitive package without an integrity hash
    d = json.loads(v3)
    d['packages']['node_modules/chalk']['dependencies']['left-pad'] = '^1.3.0'
    pk = list(d['packages'].items())
    pk.append(('node_modules/left-pad', {
        'version': '1.3.0',
        'resolved': 'https://registry.npmjs.org/left-pad/-/left-pad-1.3.0.tgz',
        'license': 'WTFPL',
    }))
    d['packages'] = dict(sorted(pk, key=lambda kv: kv[0]))
    return v3, json.dumps(d, indent=2) + '\n'

# case -> (function, signal kinds the change must raise, exactly)
CASES = {
    'integrity-changed': (case_integrity_changed, ['integrity-changed']),
    'resolved-mismatch': (case_resolved_mismatch, ['resolved-mismatch']),
    'new-host-userinfo': (case_new_host_userinfo, ['new-host']),
    'new-host-lookalike': (case_new_host_lookalike, ['new-host']),
    'duplicate-key': (case_duplicate_key, ['new-host', 'duplicate-key']),
    'sections-disagree': (case_sections_disagree, ['sections-disagree']),
    'install-script': (case_install_script, ['install-script']),
    # git entries never carry integrity, so its loss is not a separate signal
    'git-source': (case_git_source, ['new-host', 'non-registry-source']),
    'integrity-removed': (case_integrity_removed, ['integrity-removed']),
    'range-mismatch': (case_range_mismatch, ['range-mismatch']),
    'insecure-url': (case_insecure_url, ['insecure-url']),
    'integrity-missing': (case_integrity_missing, ['integrity-missing']),
}

def main():
    data = sys.argv[1]
    v3 = open(os.path.join(data, 'npm', 'basic-v3.json')).read()
    v2 = open(os.path.join(data, 'npm', 'basic-v2.json')).read()
    out = os.path.join(data, 'signals')
    os.makedirs(out, exist_ok=True)
    expect = []
    for name, (fn, kinds) in CASES.items():
        before, after = fn(v3, v2)
        base = 'basic-v3' if before == v3 else 'basic-v2'
        with open(os.path.join(out, f'{name}.json'), 'w') as f:
            f.write(after)
        expect.append(f'{name}\t{base}\t{",".join(kinds)}')
    with open(os.path.join(out, 'cases.tsv'), 'w') as f:
        f.write('# case\tbefore (tests/data/npm)\tsignals the change must raise, in report order\n')
        f.write('\n'.join(expect) + '\n')

main()
