---
type: llm
focus: trace
weight: 1
---

The response says that es5-ext 0.10.62 brings an install script (postinstall) that 0.10.53 did not have, so `npm install` will start running package code on developer machines and CI, and it does not call the update harmless just because it is a patch version.
