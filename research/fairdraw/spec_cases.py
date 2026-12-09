"""The typed inputs of drawproof SPEC.md's examples (research/drawproof/vectors.py) as the
plan JSON the fairdraw page sends, for the fairdraw gate (crates/fairdraw/tests/gate.rs).

    python3 -I research/fairdraw/spec_cases.py --write   write crates/fairdraw/tests/data/spec-cases.json
    python3 -I research/fairdraw/spec_cases.py --check   exit 1 if the committed file differs

Each case: the plan (title, notes, kind, beacon, roster and slots exactly as typed, with the
byte order mark, CR LF and stray spaces of the `groups` example), the public value as typed,
and the record the Python reference implementation makes from them.
"""
import json
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.normpath(os.path.join(HERE, '..', '..'))
sys.path.insert(0, os.path.join(ROOT, 'research', 'drawproof'))
import vectors  # noqa: E402

OUT = os.path.join(ROOT, 'crates', 'fairdraw', 'tests', 'data', 'spec-cases.json')


def kind(c):
    k = c['kind']
    if k == 'pick':
        return {'name': 'pick', 'count': c['params']}
    if k == 'groups':
        return {'name': 'groups', 'groups': c['params']}
    if k == 'tiers':
        return {'name': 'tiers', 'tiers': [{'size': s, 'label': l} for s, l in c['params']]}
    return {'name': k}


def cases():
    out = []
    for name, c in vectors.CASES.items():
        plan = {'title': c['title'], 'notes': c['notes'], 'kind': kind(c), 'beacon_format': c['beacon_format'],
                'beacon': c['beacon'], 'roster': c['roster_text'], 'secret': c['secret']}
        if c['slots_text'] is not None:
            plan['slots'] = c['slots_text']
        out.append({'name': name, 'plan': plan, 'beacon_value': c['beacon_value'], 'record': vectors.record(name)})
    return out


def main():
    text = json.dumps(cases(), ensure_ascii=False, indent=1) + '\n'
    if '--write' in sys.argv:
        open(OUT, 'w', encoding='utf-8', newline='\n').write(text)
        print('spec_cases: wrote %s' % os.path.relpath(OUT, ROOT))
    elif '--check' in sys.argv:
        if open(OUT, encoding='utf-8').read() != text:
            sys.exit('spec_cases: crates/fairdraw/tests/data/spec-cases.json differs from the Python reference; run --write')
        print('spec_cases: %d SPEC.md cases equal to the Python reference' % len(json.loads(text)))
    else:
        sys.exit(__doc__)


main()
