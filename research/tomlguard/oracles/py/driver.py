"""Python TOML parsers for tomlguard's oracle record.

usage: driver.py PARSER DOCS.json > OUT.json
PARSER: tomllib (stdlib) | tomli | tomlkit | toml (uiri/toml)
DOCS.json: [[name, text], ...]; OUT.json: {name: {"ok": true, "v": V} | {"ok": false, "e": msg}}
V is the tagged form described in research/tomlguard/README.md.
"""
import datetime
import json
import os
import struct
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "site"))


def bits(f):
    if f != f:
        return "nan"
    return struct.pack(">d", f).hex()


def tag(v):
    if isinstance(v, bool):
        return ["b", bool(v)]
    if isinstance(v, int):
        return ["i", str(int(v))]
    if isinstance(v, float):
        return ["f", bits(float(v))]
    if isinstance(v, str):
        return ["s", str(v)]
    if isinstance(v, datetime.datetime):
        s = v.isoformat()
        return ["dt", s]
    if isinstance(v, (datetime.date, datetime.time)):
        return ["dt", v.isoformat()]
    if isinstance(v, dict):
        return ["t", {str(k): tag(x) for k, x in v.items()}]
    if isinstance(v, (list, tuple)):
        return ["a", [tag(x) for x in v]]
    return ["?", repr(v)]


def loader(name):
    if name == "tomllib":
        import tomllib
        return tomllib.loads
    if name == "tomli":
        import tomli
        return tomli.loads
    if name == "tomlkit":
        import tomlkit
        return lambda s: tomlkit.parse(s).unwrap()
    if name == "toml":
        import toml
        return toml.loads
    raise SystemExit("unknown parser " + name)


def main():
    load = loader(sys.argv[1])
    docs = json.load(open(sys.argv[2], encoding="utf-8"))
    out = {}
    for name, text in docs:
        try:
            out[name] = {"ok": True, "v": tag(load(text))}
        except RecursionError:
            out[name] = {"ok": False, "e": "RecursionError"}
        except Exception as e:  # noqa: BLE001 - any rejection counts
            out[name] = {"ok": False, "e": (type(e).__name__ + ": " + str(e)).splitlines()[0][:200]}
    json.dump(out, sys.stdout, ensure_ascii=False, sort_keys=True)


main()
