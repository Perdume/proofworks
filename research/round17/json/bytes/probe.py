import json, sys
cases = json.load(open(sys.argv[1]))
def show(v):
    return json.dumps(v, ensure_ascii=True, sort_keys=True)
for name, hexdoc in cases:
    doc = bytes.fromhex(hexdoc)
    row = [name]
    for how in ("loads(bytes)", "loads(bytes.decode())", "loads(bytes.decode(errors=replace))"):
        try:
            if how == "loads(bytes)":
                v = json.loads(doc)
            elif how == "loads(bytes.decode())":
                v = json.loads(doc.decode("utf-8"))
            else:
                v = json.loads(doc.decode("utf-8", "replace"))
            row.append("ok " + show(v))
        except Exception as e:
            row.append("ERR " + type(e).__name__)
    print("\t".join(row))
