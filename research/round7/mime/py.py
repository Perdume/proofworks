import json
from email.message import Message

cases = json.load(open("/tmp/probe_r7/mime/cases.json"))
out = []
for c in cases:
    try:
        m = Message()
        m["content-type"] = c["input"]
        essence = m.get_content_type()          # lowercased type/subtype, default text/plain
        charset = m.get_content_charset()         # None if absent
        # distinguish "no header understood": if get_content_type falls back we still report it
        out.append({"essence": essence, "charset": charset})
    except Exception as e:
        out.append({"essence": "ERR", "charset": None})
json.dump({"python email.message": out}, open("/tmp/probe_r7/mime/o_py.json", "w"))
print("py done")
