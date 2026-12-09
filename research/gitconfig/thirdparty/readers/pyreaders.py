"""Read config files with dulwich or GitPython.

Usage: python -I pyreaders.py dulwich|gitpython DOCS.bin OUT.bin

DOCS.bin: repeated [u32le len][bytes]. OUT.bin, per document:
b'E' [u32 len][message]  or  b'O' [u32 n] n x ([u32][key] [u8 has] [u32][value]).
Keys are canonicalized the way git spells them (section and name in
lower case, subsection as written); values are what each library's lookup
returns.
"""
import io
import struct
import sys


def docs(path):
    data = open(path, "rb").read()
    i = 0
    while i < len(data):
        (n,) = struct.unpack_from("<I", data, i)
        i += 4
        yield data[i : i + n]
        i += n


def dulwich_read(doc):
    from dulwich.config import ConfigFile

    c = ConfigFile.from_file(io.BytesIO(doc), expand_includes=False)
    out = []
    for s in c.sections():
        prefix = s[0].lower() + (b"." + s[1] if len(s) > 1 else b"")
        for k, v in c.items(s):
            out.append((prefix + b"." + k.lower(), v))
    return out


def header_key(h):
    # GitPython keeps the header text: `name "sub"` or `name.sub`.
    if '"' in h:
        name, _, rest = h.partition('"')
        sub = rest[: rest.rfind('"')] if rest.rfind('"') >= 0 else rest
        sub = sub.replace('\\"', '"').replace("\\\\", "\\")
        return name.strip().lower() + "." + sub
    return h.lower()


def gitpython_read(doc):
    import git.config

    f = io.BytesIO(doc)
    f.name = "doc"
    p = git.config.GitConfigParser(f, read_only=True)
    out = []
    for s in p.sections():
        for k, vs in p.items_all(s):
            for v in vs:
                key = (header_key(s) + "." + k.lower()).encode("utf-8", "surrogateescape")
                out.append((key, None if v is None else v.encode("utf-8", "surrogateescape")))
    return out


def main():
    which, src, dst = sys.argv[1:4]
    read = {"dulwich": dulwich_read, "gitpython": gitpython_read}[which]
    with open(dst, "wb") as o:
        for d in docs(src):
            try:
                entries = read(d)
            except Exception as e:  # noqa: BLE001 - any failure is a reject
                m = (type(e).__name__ + ": " + str(e)).encode("utf-8", "replace")[:300]
                o.write(b"E" + struct.pack("<I", len(m)) + m)
                continue
            o.write(b"O" + struct.pack("<I", len(entries)))
            for k, v in entries:
                o.write(struct.pack("<I", len(k)) + k)
                if v is None:
                    o.write(b"\0" + struct.pack("<I", 0))
                else:
                    o.write(b"\1" + struct.pack("<I", len(v)) + v)


main()
