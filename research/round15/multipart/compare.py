import json
go=json.load(open("/tmp/probe_r15/mp/o_go.json"))["go mime/multipart"]
py=json.load(open("/tmp/probe_r15/mp/o_py.json"))["python-multipart 0.0.34"]
def summ(v):
    if isinstance(v,str): return "REJECT("+v.split(':')[1]+")"
    return "|".join(f"{p['name']}:{p.get('filename')}={p['value']}" for p in v)
print(f"{'case':<22}{'Go':<34}{'Python':<34}{'DIV'}")
for k in go:
    g=summ(go[k]); p=summ(py[k]); d="  <<<" if g!=p else ""
    print(f"{k:<22}{g[:32]:<34}{p[:32]:<34}{d}")
