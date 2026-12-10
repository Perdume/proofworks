# Independent compound file (MS-CFB) writer and reader in plain Python, written from the
# specification without looking at the Rust crate. It writes a different layout from
# cfbkit (directory first, FAT sectors last, sibling lists as right-leaning chains,
# version 3 or 4) so the crate's reader meets a second producer, and it reads files
# so the gate can check cfbkit's output without trusting cfbkit.
import struct

END, FREE, FATSECT, DIFSECT, NOSTREAM = 0xFFFFFFFE, 0xFFFFFFFF, 0xFFFFFFFD, 0xFFFFFFFC, 0xFFFFFFFF


def key(name):
    u = name.encode("utf-16-le")
    return (len(u), [ord(c.upper()) if len(c.upper()) == 1 else ord(c) for c in name])


def write_cfb(streams, version=4, storages=()):
    """streams: {path: bytes}; storages: extra (empty) storage paths. Returns bytes."""
    ssz = 512 if version == 3 else 4096
    per = ssz // 4
    nodes = {"": {"kind": 5, "kids": [], "data": b""}}
    for path in list(storages) + list(streams):
        parts = path.split("/")
        for i in range(1, len(parts) + 1):
            p = "/".join(parts[:i])
            if p not in nodes:
                leaf = i == len(parts) and path in streams
                nodes[p] = {"kind": 2 if leaf else 1, "kids": [], "data": streams.get(p, b"") if leaf else b""}
                nodes["/".join(parts[:i - 1])]["kids"].append(p)
    order = []
    def visit(p):
        order.append(p)
        for k in sorted(nodes[p]["kids"], key=lambda q: key(q.split("/")[-1])):
            visit(k)
    visit("")
    sid = {p: i for i, p in enumerate(order)}
    mini = [p for p in order if nodes[p]["kind"] == 2 and 0 < len(nodes[p]["data"]) < 4096]
    big = [p for p in order if nodes[p]["kind"] == 2 and len(nodes[p]["data"]) >= 4096]
    ms = b""
    mstart, minifat = {}, []
    for p in mini:
        d = nodes[p]["data"]; n = -(-len(d) // 64); mstart[p] = len(minifat)
        minifat += [len(minifat) + k + 1 for k in range(n - 1)] + [END]
        ms += d + bytes(n * 64 - len(d))
    dir_secs = -(-len(order) * 128 // ssz)
    mf_secs = -(-len(minifat) * 4 // ssz)
    ms_secs = -(-len(ms) // ssz)
    big_secs = sum(-(-len(nodes[p]["data"]) // ssz) for p in big)
    content = dir_secs + mf_secs + ms_secs + big_secs
    nfat = ndif = 0
    while True:
        f = -(-(content + nfat + ndif) // per)
        d = -(-(f - 109) // (per - 1)) if f > 109 else 0
        if (f, d) == (nfat, ndif):
            break
        nfat, ndif = f, d
    total = content + nfat + ndif
    fat = [FREE] * (nfat * per)
    def chain(first, n):
        for k in range(n):
            fat[first + k] = first + k + 1 if k + 1 < n else END
    pos = 0
    dir0 = pos; chain(pos, dir_secs); pos += dir_secs
    mf0 = pos; chain(pos, mf_secs); pos += mf_secs
    ms0 = pos; chain(pos, ms_secs); pos += ms_secs
    bstart = {}
    for p in big:
        n = -(-len(nodes[p]["data"]) // ssz); bstart[p] = pos; chain(pos, n); pos += n
    fat0 = pos
    for k in range(nfat):
        fat[fat0 + k] = FATSECT
    dif0 = fat0 + nfat
    for k in range(ndif):
        fat[dif0 + k] = DIFSECT
    assert dif0 + ndif == total
    sec = [bytes(ssz)] * total
    def put(first, blob):
        blob += bytes(-len(blob) % ssz)
        for k in range(len(blob) // ssz):
            sec[first + k] = blob[k * ssz:(k + 1) * ssz]
    ents = b""
    for p in order:
        n = nodes[p]
        name = "Root Entry" if p == "" else p.split("/")[-1]
        enc = (name + "\0").encode("utf-16-le")
        kids = sorted(n["kids"], key=lambda q: key(q.split("/")[-1]))
        child = sid[kids[0]] if kids else NOSTREAM
        parent = "" if p == "" else "/".join(p.split("/")[:-1])
        sib = sorted(nodes[parent]["kids"], key=lambda q: key(q.split("/")[-1])) if p else []
        right = sid[sib[sib.index(p) + 1]] if p and sib.index(p) + 1 < len(sib) else NOSTREAM
        if n["kind"] == 5:
            start, size = (ms0, len(ms)) if ms else (END, 0)
        elif n["kind"] == 1:
            start, size = 0, 0
        else:
            d = n["data"]; start = END if not d else (mstart[p] if p in mstart else bstart[p]); size = len(d)
        ents += enc.ljust(64, b"\0") + struct.pack("<HBBIII", len(enc), n["kind"], 1, NOSTREAM, right, child)
        ents += bytes(16) + struct.pack("<IQQIQ", 0, 0, 0, start, size)
    while len(ents) % ssz:
        ents += bytes(64) + struct.pack("<HBBIII", 0, 0, 0, NOSTREAM, NOSTREAM, NOSTREAM) + bytes(16 + 4 + 16 + 4 + 8)
    put(dir0, ents)
    put(mf0, struct.pack(f"<{len(minifat)}I", *minifat) + struct.pack("<I", FREE) * ((-len(minifat)) % per))
    put(ms0, ms)
    for p in big:
        put(bstart[p], nodes[p]["data"])
    put(fat0, struct.pack(f"<{len(fat)}I", *fat))
    difat = list(range(fat0, fat0 + nfat))
    for j in range(ndif):
        part = difat[109 + j * (per - 1):109 + (j + 1) * (per - 1)]
        part += [FREE] * (per - 1 - len(part))
        sec[dif0 + j] = struct.pack(f"<{per}I", *part, dif0 + j + 1 if j + 1 < ndif else END)
    hdr = bytes.fromhex("d0cf11e0a1b11ae1") + bytes(16) + struct.pack(
        "<HHHHH6xIIIIIIIII", 0x3E, version, 0xFFFE, 9 if version == 3 else 12, 6,
        dir_secs if version == 4 else 0, nfat, dir0, 0, 4096, mf0 if mf_secs else END, mf_secs, dif0 if ndif else END, ndif)
    head = difat[:109] + [FREE] * (109 - len(difat[:109]))
    hdr += struct.pack("<109I", *head)
    return hdr.ljust(ssz, b"\0") + b"".join(sec)


def read_cfb(b):
    """Returns {path: bytes} for streams and a set of storage paths."""
    shift = struct.unpack_from("<H", b, 30)[0]; ssz = 1 << shift
    nfat, dir0, _, cut, mf0, _, dif0 = struct.unpack_from("<IIIIIII", b, 44)
    s = lambda i: b[(i + 1) * ssz:(i + 2) * ssz]
    difat = list(struct.unpack_from("<109I", b, 76)); d = dif0; seen = set()
    while len(difat) < nfat and d < 0xFFFFFFFA:
        assert d not in seen; seen.add(d)
        x = struct.unpack(f"<{ssz // 4}I", s(d)); difat += x[:-1]; d = x[-1]
    fat = []
    for f in difat[:nfat]:
        fat += struct.unpack(f"<{ssz // 4}I", s(f))
    def chain(i, t, get, size=None):
        out = bytearray(); seen = set()
        while i < 0xFFFFFFFA and (size is None or len(out) < size):
            assert i not in seen; seen.add(i); out += get(i); i = t[i]
        return bytes(out if size is None else out[:size])
    dirs = chain(dir0, fat, s)
    ents = [struct.unpack_from("<64sHBBIII16sIQQIQ", dirs, o) for o in range(0, len(dirs), 128)]
    root = ents[0]
    if shift == 9:
        ents = [e[:-1] + (e[-1] & 0xFFFFFFFF,) for e in ents]
    ms = chain(root[11], fat, s, root[12])
    mfr = chain(mf0, fat, s) if mf0 < 0xFFFFFFFA else b""
    mfat = struct.unpack(f"<{len(mfr) // 4}I", mfr)
    streams, storages = {}, set()
    def tree(i, prefix, out):
        if i == NOSTREAM:
            return
        e = ents[i]; name = e[0][:max(e[1] - 2, 0)].decode("utf-16-le")
        tree(e[4], prefix, out)
        path = prefix + name
        if e[2] == 1:
            storages.add(path); tree(e[6], path + "/", out)
        elif e[2] == 2:
            size = e[12]
            if size < cut:
                out[path] = chain(e[11], mfat, lambda k: ms[k * 64:(k + 1) * 64], size)
            else:
                out[path] = chain(e[11], fat, s, size)
        tree(e[5], prefix, out)
    tree(root[6], "", streams)
    return streams, storages
