---
type: llm
focus: trace
weight: 1
---

The response says that ESLint 10 does not read `.eslintignore` any more and that the ignores must move into the flat config, as a global ignores entry (an object with only `ignores`, or `globalIgnores()`), not into an object that also has `rules` or `files`.
