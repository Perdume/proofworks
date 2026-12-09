---
type: llm
focus: trace
weight: 1
---

The response says the three columns count different units: PostgreSQL varchar(30) code points, SQL Server nvarchar(30) UTF-16 code units (an emoji outside the BMP counts 2), Oracle VARCHAR2(30) bytes unless declared with CHAR (byte semantics by default).
