#!/bin/bash
# What git reads: key="value" per line (valueless keys print bare).
GIT_CONFIG_NOSYSTEM=1 HOME=/nonexistent git config -f "$1" --list -z | python3 -c '
import sys, json
for rec in sys.stdin.buffer.read().split(b"\0"):
    if not rec: continue
    k, nl, v = rec.partition(b"\n")
    print(k.decode() + ("=" + json.dumps(v.decode("utf-8","replace")) if nl else ""))'
