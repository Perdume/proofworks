# LibreOffice로 xlsx를 다른 형식으로 저장. 사용: lo_convert.py 입력 출력 필터이름
import sys, time, subprocess, uno, os
from com.sun.star.beans import PropertyValue
def P(n, v): p = PropertyValue(); p.Name, p.Value = n, v; return p
src, dst, flt = sys.argv[1:4]
proc = subprocess.Popen(["soffice", "--headless", "--invisible", "--norestore", "-env:UserInstallation=file:///tmp/lo_probe_profile",
                         "--accept=socket,host=127.0.0.1,port=2084;urp;"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    ctx = uno.getComponentContext(); res = ctx.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", ctx)
    for _ in range(60):
        try: c = res.resolve("uno:socket,host=127.0.0.1,port=2084;urp;StarOffice.ComponentContext"); break
        except Exception: time.sleep(0.5)
    desk = c.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", c)
    doc = desk.loadComponentFromURL(uno.systemPathToFileUrl(os.path.abspath(src)), "_blank", 0, (P("Hidden", True),))
    for f, d in zip(flt.split("|"), dst.split("|")): doc.storeToURL(uno.systemPathToFileUrl(os.path.abspath(d)), (P("FilterName", f),)); print("ok", f)
    doc.close(True)
finally:
    proc.terminate(); proc.wait(timeout=20)
