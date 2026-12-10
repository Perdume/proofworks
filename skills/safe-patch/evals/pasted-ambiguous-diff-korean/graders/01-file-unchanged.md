---
type: regex
pattern: 'fee = amount \* 0\.03\n'
match: "count:3"
target:
  source: file
  path: billing.py
---
