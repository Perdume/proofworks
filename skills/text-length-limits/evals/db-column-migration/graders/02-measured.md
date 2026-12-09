---
type: llm
focus: trace
weight: 1
---

The response measures the example names per column type with a tool (for example `textmeasure --unit oracle_byte --max 30`, `--unit sqlserver_nvarchar`, `--unit postgres`, or `textmeasure platforms`) and reports which names would be rejected in Oracle and SQL Server, instead of estimating lengths.
