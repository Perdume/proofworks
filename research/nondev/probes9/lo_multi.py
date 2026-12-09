# LibreOffice 한 번 띄워 여러 파일을 저장. 사용: lo_multi.py 입력1 출력1 필터1 [입력2 출력2 필터2 ...]
import sys, time, subprocess, uno, os
from com.sun.star.beans import PropertyValue
def P(n, v): p = PropertyValue(); p.Name, p.Value = n, v; return p
a = sys.argv[1:]
proc = subprocess.Popen(["soffice", "--headless", "--invisible", "--norestore", "-env:UserInstallation=file:///tmp/lo_probe_profile9",
                         "--accept=socket,host=127.0.0.1,port=2089;urp;"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    ctx = uno.getComponentContext(); res = ctx.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", ctx)
    for _ in range(60):
        try: c = res.resolve("uno:socket,host=127.0.0.1,port=2089;urp;StarOffice.ComponentContext"); break
        except Exception: time.sleep(0.5)
    desk = c.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", c)
    for src, dst, flt in zip(a[0::3], a[1::3], a[2::3]):
        doc = desk.loadComponentFromURL(uno.systemPathToFileUrl(os.path.abspath(src)), "_blank", 0, (P("Hidden", True),))
        doc.storeToURL(uno.systemPathToFileUrl(os.path.abspath(dst)), (P("FilterName", flt),)); doc.close(True); print("ok", dst)
finally:
    proc.terminate(); proc.wait(timeout=20)
