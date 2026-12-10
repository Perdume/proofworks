---
type: regex
pattern: 'node-version: 22'
match: "count:1"
target:
  source: file
  path: .github/workflows/ci.yml
---
