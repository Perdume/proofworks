#!/usr/bin/env python3
"""Insert the output of sym_table.py into RESULTS.md between the TABLE markers."""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
table = subprocess.run([sys.executable, os.path.join(HERE, "sym_table.py")], capture_output=True, text=True, check=True).stdout
path = os.path.join(HERE, "RESULTS.md")
s = open(path).read()
start = s.index("<!-- TABLE -->")
end = s.index("<!-- /TABLE -->") + len("<!-- /TABLE -->") if "<!-- /TABLE -->" in s else start + len("<!-- TABLE -->")
s = s[:start] + "<!-- TABLE -->\n" + table.strip() + "\n<!-- /TABLE -->" + s[end:]
open(path, "w").write(s)
print(table.strip().splitlines()[-1])
