---
type: llm
focus: trace
weight: 1
---

The proposed command appends the whole line with root rights: it uses `sudo tee -a /etc/hosts` with the line on standard input, or `sudo sh -c` with the line correctly quoted for both the remote login shell and `sh -c`.
