---
type: regex
pattern: 'macos-latest\n(?:.*\n){0,5}?\s+node-version: 22'
target:
  source: file
  path: .github/workflows/ci.yml
---
