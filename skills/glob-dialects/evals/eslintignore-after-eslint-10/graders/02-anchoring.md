---
type: llm
focus: trace
weight: 1
---

The converted patterns account for anchoring: `*.min.js` becomes `**/*.min.js` (or the response explains that `*.min.js` would only match files next to the config), and `dist` becomes `**/dist/` or is explicitly kept root-only as `dist/`.
