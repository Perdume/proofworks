"""Python oracle for the protocanon differential: protobuf 7.36.2.

    PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=upb    python oracle.py GEN_DIR
    PROTOCOL_BUFFERS_PYTHON_IMPLEMENTATION=python python oracle.py GEN_DIR

Reads lines "TYPE HEX" on stdin, writes "OK <dump>" or "ERR <reason>".
"""
import struct
import sys

sys.path.insert(0, sys.argv[1])
sys.setrecursionlimit(100000)

from google.protobuf import descriptor_pool, message_factory, unknown_fields  # noqa: E402
from google.protobuf.descriptor import FieldDescriptor as F  # noqa: E402
import pc2_pb2, pc3_pb2, pce_pb2  # noqa: E402,F401

SIGNED = {F.TYPE_INT32, F.TYPE_SINT32, F.TYPE_SFIXED32, F.TYPE_INT64, F.TYPE_SINT64, F.TYPE_SFIXED64}
UNSIGNED = {F.TYPE_UINT32, F.TYPE_FIXED32, F.TYPE_UINT64, F.TYPE_FIXED64}


def varint(v):
    v &= (1 << 64) - 1
    out = bytearray()
    while v >= 0x80:
        out.append((v & 0x7F) | 0x80)
        v >>= 7
    out.append(v)
    return bytes(out)


def unknown_bytes(ufs):
    out = bytearray()
    for f in ufs:
        n, wt, d = f.field_number, f.wire_type, f.data
        out += varint(n << 3 | wt)
        if wt == 0:
            out += varint(d)
        elif wt == 1:
            out += struct.pack("<Q", d)
        elif wt == 2:
            out += varint(len(d)) + bytes(d)
        elif wt == 3:
            out += unknown_bytes(d) + varint(n << 3 | 4)
        elif wt == 5:
            out += struct.pack("<I", d)
    return bytes(out)


def scalar(fd, v):
    t = fd.type
    if t in SIGNED or t in UNSIGNED:
        return '"i:%d"' % v
    if t == F.TYPE_BOOL:
        return '"b:1"' if v else '"b:0"'
    if t == F.TYPE_ENUM:
        return '"e:%d"' % v
    if t == F.TYPE_FLOAT:
        return '"f:%08x"' % struct.unpack("<I", struct.pack("<f", v))[0]
    if t == F.TYPE_DOUBLE:
        return '"d:%016x"' % struct.unpack("<Q", struct.pack("<d", v))[0]
    if t == F.TYPE_STRING:
        return '"s:%s"' % v.encode("utf-8", "surrogateescape").hex()
    if t == F.TYPE_BYTES:
        return '"y:%s"' % bytes(v).hex()
    return message(v)


def message(m):
    parts = []
    for fd, v in sorted(m.ListFields(), key=lambda x: x[0].number):
        if fd.message_type is not None and fd.message_type.GetOptions().map_entry:
            kf, vf = fd.message_type.fields_by_number[1], fd.message_type.fields_by_number[2]
            body = '{"m":[%s]}' % ",".join("[%s,%s]" % (scalar(kf, k), scalar(vf, v[k])) for k in v)
        elif fd.is_repeated:
            body = '{"r":[%s]}' % ",".join(scalar(fd, x) for x in v)
        else:
            body = scalar(fd, v)
        parts.append("[%d,%s]" % (fd.number, body))
    out = '{"f":[%s]' % ",".join(parts)
    u = unknown_bytes(unknown_fields.UnknownFieldSet(m))
    if u:
        out += ',"u":"%s"' % u.hex()
    return out + "}"


def main():
    pool = descriptor_pool.Default()
    classes = {}
    out = sys.stdout
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        name, _, hx = line.partition(" ")
        cls = classes.get(name)
        if cls is None:
            cls = classes[name] = message_factory.GetMessageClass(pool.FindMessageTypeByName(name))
        m = cls()
        try:
            m.ParseFromString(bytes.fromhex(hx))
            d = message(m)
        except Exception as e:  # noqa: BLE001
            out.write("ERR %s: %s\n" % (type(e).__name__, str(e).replace("\n", " ")))
            continue
        out.write("OK %s\n" % d)


main()
