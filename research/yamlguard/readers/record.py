"""Run the pinned YAML readers over the corpus and record what each one reads.

python3 -I record.py            write crates/yamlguard/tests/data/readers.tsv
python3 -I record.py --check    re-run and fail unless the file is byte-identical
python3 -I record.py --errors   list each reader's error messages by class

Needs the readers installed by install.sh. Every reader gets every case as a
hex line on stdin and answers one canonical line (README.md). Errors are
reduced to a class (ERROR_CLASSES) so that the record does not depend on
message wording; a message that matches no class stops the run.

Cases on which any reader reports a syntax error are left out of the record:
the reader models start from yamlguard's YAML 1.2 parser and model what each
reader makes of a well-formed stream, not where each parser draws the line
on malformed input (that is the parser record of research/yamlguard/diff).
"""
import argparse
import binascii
import json
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, '..', '..', '..'))
OUT = os.path.join(ROOT, 'crates', 'yamlguard', 'tests', 'data', 'readers.tsv')
sys.path.insert(0, HERE)
import corpus  # noqa: E402

BIN = os.path.join(HERE, 'bin')
READERS = {
    'pyyaml': [os.path.join(BIN, 'venv', 'bin', 'python'), '-I', os.path.join(HERE, 'py', 'batch.py'), 'pyyaml'],
    'ruamel': [os.path.join(BIN, 'venv', 'bin', 'python'), '-I', os.path.join(HERE, 'py', 'batch.py'), 'ruamel'],
    'psych': ['ruby', os.path.join(HERE, 'ruby', 'batch.rb'), 'load'],
    'snakeyaml': ['java', '-cp', os.path.join(BIN, 'snakeyaml.jar'), os.path.join(HERE, 'java', 'Batch.java')],
    'goyaml-v2': [os.path.join(BIN, 'readers-go'), 'goyaml-v2'],
    'goyaml-v3': [os.path.join(BIN, 'readers-go'), 'goyaml-v3'],
    'k8s': [os.path.join(BIN, 'readers-go'), 'k8s'],
    'compose': [os.path.join(BIN, 'readers-go'), 'compose'],
    'js-yaml-4.1': ['node', os.path.join(HERE, 'node', 'batch.mjs'), 'js-yaml-4.1'],
    'js-yaml-4.3': ['node', os.path.join(HERE, 'node', 'batch.mjs'), 'js-yaml-4.3'],
    'js-yaml-5': ['node', os.path.join(HERE, 'node', 'batch.mjs'), 'js-yaml-5'],
    'yaml': ['node', os.path.join(HERE, 'node', 'batch.mjs'), 'yaml'],
    'actions': ['node', os.path.join(HERE, 'node', 'batch.mjs'), 'actions'],
}

# (class, regex on "<exception type>: <message>"), first match wins.
ERROR_CLASSES = [
    ('syntax', r'^(ScannerError|ParserError|ComposerError|ReaderError|Psych::SyntaxError|ScannerException|ParserException'
               r'|ComposerException|ReaderException|YAMLError: |\*yaml\.(ParserError|ScannerError)|\*errors\.errorString: yaml: line'
               r'|\*fmt\.wrapError: failed to parse compose\.yaml: yaml: line|\*yaml\.YAMLSyntaxError'
               r'|YAMLException: (end of the stream|bad indentation|can not read|unexpected end|missed comma|incomplete explicit'
               r'|a line break is expected|end of the stream or a document separator|duplication of|unknown escape|expected valid'
               r'|cannot read|deficient indentation|name of an alias|unidentified alias|tab characters|directive)'
               r'|Error: (BAD_|BLOCK_|MISSING_|MULTILINE_|UNEXPECTED_|TAB_AS_|IMPOSSIBLE|DUPLICATE_ANCHOR|BAD_ALIAS|UNEXPECTED_TOKEN|TAG_RESOLVE_FAILED: Could not resolve tag)'
               r'|ExpectedEndError)'),
    ('separator', r'invalid Yaml document separator'),
    ('version', r'(incompatible YAML document|found incompatible)'),
    ('multiple-documents', r'(Source contains multiple documents|expected a single document in the stream|Expected end of reader)'),
    ('duplicate-key', r'(DuplicateKeyError|already defined|duplicated mapping key|DUPLICATE_KEY|DuplicateKey|duplicate key)'),
    ('aliases-disabled', r'(Psych::AliasesNotEnabled|Psych::BadAlias|Alias parsing was not enabled)'),
    ('disallowed-class', r'Psych::DisallowedClass'),
    ('merge', r'(expected a mapping or list of mappings for merging|map merge requires map or sequence of maps|cannot merge mappings'
              r'|MERGE_KEY|merge key|expected a mapping for merging|Merge sources must be)'),
    ('constructor', r'(could not determine a constructor for the tag|Can\'t construct a java object for|unknown tag !<'
                    r'|unknown (scalar|mapping|sequence) tag'
                    r'|Invalid tag)'),
    ('non-string-key', r'non-string key'),
    ('unsupported-key', r'(unsupported map key|found unhashable key|unhashable type|nested mappings are not allowed in compact'
                        r'|cannot use .* as a map key|invalid map key|Object-based mappings|complex key)'),
    ('json-unsupported', r'json: unsupported value'),
    ('nondeterministic', r'nondeterministic'),
    # compose-go on a stream with no mapping; the Actions driver on a stream
    # with no document (the workflow parser yields no value at all)
    ('empty-file', r'(empty compose file|ReaderError: unexpected event)'),
    ('top-level', r'top-level object must be a mapping'),
    ('bad-value', r'(cannot decode|cannot construct|cannot unmarshal|ValueError|invalid literal|NumberFormatException'
                  r'|ConstructorError: while constructing|ConstructorException|cannot resolve|Psych::|ArgumentError|TypeError'
                  r'|YAMLException|Error: |OverflowError|binascii|Incorrect padding|IllegalArgumentException|not a valid|invalid base64)'),
    ('panic', r'^panic: '),
]


def classify(reader, msg):
    for cls, rx in ERROR_CLASSES:
        if re.search(rx, msg):
            return cls
    return None


def run_reader(name, texts):
    data = ''.join(binascii.hexlify(t.encode('utf-8')).decode() + '\n' for t in texts)
    env = dict(os.environ)
    env.pop('JAVA_TOOL_OPTIONS', None)
    env.pop('_JAVA_OPTIONS', None)
    p = subprocess.run(READERS[name], input=data, capture_output=True, text=True, env=env, timeout=900)
    lines = p.stdout.splitlines()
    if p.returncode != 0 or len(lines) != len(texts):
        sys.exit(f'{name}: exit {p.returncode}, {len(lines)} lines for {len(texts)} cases\n{p.stderr[-3000:]}')
    return lines


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--check', action='store_true')
    ap.add_argument('--errors', action='store_true')
    ap.add_argument('--out', default=OUT)
    a = ap.parse_args()

    cases = corpus.build()
    texts = [c['yaml'] for c in cases]
    outs = {name: run_reader(name, texts) for name in READERS}

    unknown = []
    by_class = {}
    for name, lines in outs.items():
        for i, line in enumerate(lines):
            if line.startswith('{"error":'):
                msg = json.loads(line)['error']
                cls = classify(name, msg)
                by_class.setdefault((name, cls), set()).add(msg[:160])
                if cls is None:
                    unknown.append((name, cases[i]['yaml'], msg))
                lines[i] = '{"error":"%s"}' % cls
    if a.errors:
        for (name, cls), msgs in sorted(by_class.items(), key=lambda x: (x[0][0], str(x[0][1]))):
            print(f'== {name} {cls} ({len(msgs)})')
            for m in sorted(msgs)[:12]:
                print('   ', m)
    if unknown:
        for name, y, msg in unknown[:40]:
            print(f'unclassified: {name}: {y!r}: {msg}', file=sys.stderr)
        sys.exit(f'{len(unknown)} unclassified error messages')

    rows = []
    dropped = {}
    kept = 0
    for i, c in enumerate(cases):
        got = {name: outs[name][i] for name in READERS}
        if any(v == '{"error":"syntax"}' for v in got.values()):
            dropped[c['group']] = dropped.get(c['group'], 0) + 1
            continue
        kept += 1
        groups = {}
        for name in READERS:
            groups.setdefault(got[name], []).append(name)
        first = True
        for canon, names in sorted(groups.items(), key=lambda g: list(READERS).index(g[1][0])):
            rows.append('\t'.join([str(c['id']), c['group'] if first else '', ','.join(names), canon,
                                   json.dumps(c['yaml'], ensure_ascii=False) if first else '']))
            first = False

    pins = open(os.path.join(HERE, 'pins.txt')).read().strip() if os.path.exists(os.path.join(HERE, 'pins.txt')) else ''
    head = [
        '# yamlguard reader-model corpus: research/yamlguard/readers/record.py (corpus.py seed 1)',
        '# readers: ' + ' '.join(READERS),
        '# pins: ' + pins.replace('\n', '; '),
        f'# {len(cases)} cases, {kept} kept; left out for a syntax error in some reader: '
        + (', '.join(f'{g} {n}' for g, n in sorted(dropped.items())) or 'none'),
        '# id\tgroup\treaders\tcanonical\tinput (JSON string, on the first row of a case)',
    ]
    text = '\n'.join(head + rows) + '\n'
    if a.check:
        old = open(a.out, encoding='utf-8').read()
        if old != text:
            new = a.out + '.new'
            open(new, 'w', encoding='utf-8').write(text)
            sys.exit(f'record differs from {a.out} (new record in {new})')
        print(f'record: {kept} cases, byte-identical')
    else:
        open(a.out, 'w', encoding='utf-8').write(text)
        print(f'record: {len(cases)} cases, {kept} kept, {len(rows)} rows -> {os.path.relpath(a.out, ROOT)}')


if __name__ == '__main__':
    main()
