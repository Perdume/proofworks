# LibreOffice(설치돼 있는 것)로 xlsx에 암호를 걸어 저장하거나, 암호로 열어 CSV로 내보낸다. 사용: lo_encrypt.py enc|dec 입력 출력 암호
import sys, time, subprocess, uno, os
from com.sun.star.beans import PropertyValue
def P(n, v): p = PropertyValue(); p.Name, p.Value = n, v; return p
mode, src, dst, pw = sys.argv[1:5]
proc = subprocess.Popen(["soffice", "--headless", "--invisible", "--norestore", "-env:UserInstallation=file:///tmp/lo_probe_profile",
                         "--accept=socket,host=127.0.0.1,port=2083;urp;"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
try:
    ctx = uno.getComponentContext(); res = ctx.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", ctx)
    for _ in range(60):
        try: c = res.resolve("uno:socket,host=127.0.0.1,port=2083;urp;StarOffice.ComponentContext"); break
        except Exception: time.sleep(0.5)
    desk = c.ServiceManager.createInstanceWithContext("com.sun.star.frame.Desktop", c)
    load = [P("Hidden", True)] + ([P("Password", pw)] if mode == "dec" else [])
    doc = desk.loadComponentFromURL(uno.systemPathToFileUrl(os.path.abspath(src)), "_blank", 0, tuple(load))
    if mode == "enc": doc.storeToURL(uno.systemPathToFileUrl(os.path.abspath(dst)), (P("FilterName", "Calc MS Excel 2007 XML"), P("Password", pw)))
    else: doc.storeToURL(uno.systemPathToFileUrl(os.path.abspath(dst)), (P("FilterName", "Text - txt - csv (StarCalc)"), P("FilterOptions", "44,34,76")))
    doc.close(True); print("ok", mode)
finally:
    proc.terminate(); proc.wait(timeout=20)
