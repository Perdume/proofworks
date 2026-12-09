"""Batch driver: PyYAML or ruamel.yaml over hex-encoded YAML streams.

usage: python3 -I batch.py pyyaml|ruamel < hexlines > canonical-lines

Each input line is one YAML stream, hex-encoded UTF-8. Each output line is
the stream as the reader loads it, in the canonical form every driver writes
(see ../README.md): a JSON array with one value per document, or
{"error": "<exception class>: <message>"}.
"""
import binascii
import datetime
import math
import struct
import sys


def jstr(s):
    out = ['"']
    for ch in s:
        o = ord(ch)
        if ch == '"':
            out.append('\\"')
        elif ch == '\\':
            out.append('\\\\')
        elif o < 0x20 or o == 0x7F:
            out.append('\\u%04x' % o)
        elif 0xD800 <= o <= 0xDFFF:
            out.append('\\u%04x' % o)
        else:
            out.append(ch)
    out.append('"')
    return ''.join(out)


def fbits(f):
    if math.isnan(f):
        return 'nan'
    return '%016x' % struct.unpack('>Q', struct.pack('>d', f))[0]


def utc(dt):
    if dt.tzinfo is not None:
        dt = dt.astimezone(datetime.timezone.utc).replace(tzinfo=None)
    s = dt.strftime('%Y-%m-%dT%H:%M:%S')
    if dt.microsecond:
        s += ('.%06d' % dt.microsecond).rstrip('0')
    return s + 'Z'


def canon(v):
    if v is None:
        return 'null'
    if v is True:
        return 'true'
    if v is False:
        return 'false'
    if isinstance(v, int):
        return '{"int":"%d"}' % v
    if isinstance(v, float):
        return '{"float":"%s"}' % fbits(v)
    if isinstance(v, str):
        return jstr(v)
    if isinstance(v, (bytes, bytearray)):
        return '{"binary":"%s"}' % binascii.hexlify(bytes(v)).decode()
    if isinstance(v, datetime.datetime):
        return '{"time":"%s"}' % utc(v)
    if isinstance(v, datetime.date):
        return '{"date":"%s"}' % v.isoformat()
    if isinstance(v, dict):
        return '{"map":[%s]}' % ','.join(sorted('[%s,%s]' % (canon(k), canon(x)) for k, x in v.items()))
    if isinstance(v, (set, frozenset)):
        return '{"set":[%s]}' % ','.join(sorted(canon(k) for k in v))
    if isinstance(v, tuple):
        return '{"pair":[%s]}' % ','.join(canon(x) for x in v)
    if isinstance(v, list):
        return '[%s]' % ','.join(canon(x) for x in v)
    return '{"other":%s}' % jstr(type(v).__name__)


def main():
    which = sys.argv[1]
    if which == 'pyyaml':
        import yaml

        def load_all(text):
            return list(yaml.load_all(text, Loader=yaml.SafeLoader))
    elif which == 'ruamel':
        from ruamel.yaml import YAML

        def load_all(text):
            y = YAML(typ='safe', pure=True)
            return list(y.load_all(text))
    else:
        sys.exit('reader must be pyyaml or ruamel')
    sys.setrecursionlimit(10000)
    out = sys.stdout
    for line in sys.stdin:
        line = line.strip()
        text = binascii.unhexlify(line).decode('utf-8')
        try:
            docs = load_all(text)
            res = '[%s]' % ','.join(canon(d) for d in docs)
        except Exception as e:  # every failure is a verdict
            msg = str(e).replace('\n', ' ')[:300]
            res = '{"error":%s}' % jstr('%s: %s' % (type(e).__name__, msg))
        out.write(res + '\n')
        out.flush()


if __name__ == '__main__':
    main()
