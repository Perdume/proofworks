# LibreOffice (already installed, driven through `import uno`) as the oracle for cfbkit:
# its own compound file reader (com.sun.star.embed.OLESimpleStorage) lists streams, and
# its import filters open the files cfbkit writes. One soffice process serves a whole run.
import hashlib, os, subprocess, tempfile, time
import uno
from com.sun.star.beans import PropertyValue


def P(n, v):
    p = PropertyValue(); p.Name, p.Value = n, v; return p


def show(path):
    """Stream path as cfbkit prints it: control characters, DEL and backslash as \\xNN."""
    return "".join(f"\\x{ord(c):02x}" if ord(c) < 0x20 or c in "\x7f\\" else c for c in path)


class LO:
    def __init__(self, port=2095):
        self.profile = tempfile.mkdtemp(prefix="lo_cfbkit_")
        self.proc = subprocess.Popen(["soffice", "--headless", "--invisible", "--norestore",
                                      f"-env:UserInstallation=file://{self.profile}",
                                      f"--accept=socket,host=127.0.0.1,port={port};urp;"],
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        ctx = uno.getComponentContext()
        res = ctx.ServiceManager.createInstanceWithContext("com.sun.star.bridge.UnoUrlResolver", ctx)
        for _ in range(120):
            try:
                self.ctx = res.resolve(f"uno:socket,host=127.0.0.1,port={port};urp;StarOffice.ComponentContext"); break
            except Exception:
                time.sleep(0.5)
        else:
            raise RuntimeError("soffice did not start")
        self.smgr = self.ctx.ServiceManager
        self.desk = self.smgr.createInstanceWithContext("com.sun.star.frame.Desktop", self.ctx)

    def __enter__(self):
        return self

    def __exit__(self, *a):
        try:
            self.desk.terminate()
        except Exception:
            pass
        self.proc.terminate()
        try:
            self.proc.wait(timeout=30)
        except subprocess.TimeoutExpired:
            self.proc.kill()

    def ls(self, path):
        """[(shown path, size or None for a storage, sha256 hex or None)], sorted; raises on a file LO cannot read."""
        sfa = self.smgr.createInstanceWithContext("com.sun.star.ucb.SimpleFileAccess", self.ctx)
        st = sfa.openFileRead(uno.systemPathToFileUrl(os.path.abspath(path)))
        ole = self.smgr.createInstanceWithArgumentsAndContext("com.sun.star.embed.OLESimpleStorage", (st,), self.ctx)
        out = []
        def walk(node, prefix):
            for n in node.getElementNames():
                v = node.getByName(n)
                if hasattr(v, "readBytes"):
                    data = bytearray()
                    while True:
                        k, chunk = v.readBytes(None, 1 << 20)
                        if k == 0:
                            break
                        data += chunk.value
                    out.append((show(prefix + n), len(data), hashlib.sha256(data).hexdigest()))
                else:
                    out.append((show(prefix + n) + "/", None, None))
                    walk(v, prefix + n + "/")
        walk(ole, "")
        st.closeInput()
        return sorted(out)

    def load(self, path, password=None):
        props = [P("Hidden", True)] + ([P("Password", password)] if password else [])
        return self.desk.loadComponentFromURL(uno.systemPathToFileUrl(os.path.abspath(path)), "_blank", 0, tuple(props))

    def new(self, kind):
        return self.desk.loadComponentFromURL(f"private:factory/{kind}", "_blank", 0, (P("Hidden", True),))

    def store(self, doc, path, flt, password=None, options=None):
        props = [P("FilterName", flt)]
        if password:
            props.append(P("Password", password))
        if options:
            props.append(P("FilterOptions", options))
        doc.storeToURL(uno.systemPathToFileUrl(os.path.abspath(path)), tuple(props))

    def to_csv(self, src, dst, password=None):
        """Opens src (with password) and writes its first sheet as UTF-8 CSV; False when LO cannot open it."""
        doc = self.load(src, password)
        if doc is None:
            return False
        try:
            self.store(doc, dst, "Text - txt - csv (StarCalc)", options="44,34,76")
        finally:
            doc.close(True)
        return True

    def to_text(self, src, dst):
        """Opens a text document and writes it as UTF-8 plain text."""
        doc = self.load(src)
        if doc is None:
            return False
        try:
            self.store(doc, dst, "Text (encoded)", options="UTF8")
        finally:
            doc.close(True)
        return True


def sha256(path):
    return hashlib.sha256(open(path, "rb").read()).hexdigest()
