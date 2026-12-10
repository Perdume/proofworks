// Node oracles for the protocanon differential.
//
//   node oracle.js es   SET.pb    @bufbuild/protobuf (protobuf-es v2), registry from the set
//   node oracle.js pbjs SET.pb    protobufjs, Root.fromDescriptor
//
// Reads lines "TYPE HEX" on stdin, writes "OK <dump>" or "ERR <reason>".
"use strict";
const fs = require("fs");
const readline = require("readline");

const [mode, setPath] = process.argv.slice(2);
const setBytes = fs.readFileSync(setPath);

const f32 = new DataView(new ArrayBuffer(8));
function floatBits(x) {
  f32.setFloat32(0, x, true);
  return "\"f:" + f32.getUint32(0, true).toString(16).padStart(8, "0") + "\"";
}
function doubleBits(x) {
  f32.setFloat64(0, x, true);
  return "\"d:" + f32.getBigUint64(0, true).toString(16).padStart(16, "0") + "\"";
}
const hex = (b) => Buffer.from(b).toString("hex");
const utf8 = (s) => Buffer.from(s, "utf8").toString("hex");

function varint(v) {
  v = BigInt.asUintN(64, BigInt(v));
  const out = [];
  while (v >= 0x80n) {
    out.push(Number(v & 0x7fn) | 0x80);
    v >>= 7n;
  }
  out.push(Number(v));
  return Buffer.from(out);
}

let decode;

if (mode === "es") {
  const { fromBinary, createFileRegistry, ScalarType } = require("@bufbuild/protobuf");
  const { FileDescriptorSetSchema } = require("@bufbuild/protobuf/wkt");
  const { reflect } = require("@bufbuild/protobuf/reflect");
  const reg = createFileRegistry(fromBinary(FileDescriptorSetSchema, setBytes));
  const scalar = (t, v) => {
    switch (t) {
      case ScalarType.BOOL: return v ? "\"b:1\"" : "\"b:0\"";
      case ScalarType.FLOAT: return floatBits(v);
      case ScalarType.DOUBLE: return doubleBits(v);
      case ScalarType.STRING: return "\"s:" + utf8(v) + "\"";
      case ScalarType.BYTES: return "\"y:" + hex(v) + "\"";
      default: return "\"i:" + BigInt(v).toString() + "\"";
    }
  };
  const value = (f, kind, v, t, en) => {
    if (kind === "message") return message(v);
    if (kind === "enum") return "\"e:" + v + "\"";
    return scalar(t, v);
  };
  const message = (r) => {
    const parts = [];
    const fields = [...r.fields].sort((a, b) => a.number - b.number);
    for (const f of fields) {
      if (!r.isSet(f)) continue;
      const v = r.get(f);
      let body;
      if (f.fieldKind === "list") {
        body = "{\"r\":[" + [...v].map((x) => value(f, f.listKind, x, f.scalar)).join(",") + "]}";
      } else if (f.fieldKind === "map") {
        const items = [];
        for (const [k, x] of v) items.push("[" + scalar(f.mapKey, k) + "," + value(f, f.mapKind, x, f.scalar) + "]");
        body = "{\"m\":[" + items.join(",") + "]}";
      } else {
        body = value(f, f.fieldKind, v, f.scalar);
      }
      parts.push("[" + f.number + "," + body + "]");
    }
    let out = "{\"f\":[" + parts.join(",") + "]";
    const u = r.getUnknown();
    if (u && u.length) {
      out += ",\"u\":\"" + u.map((x) => hex(Buffer.concat([varint((x.no << 3) | x.wireType), Buffer.from(x.data)]))).join("") + "\"";
    }
    return out + "}";
  };
  decode = (name, bytes) => {
    const desc = reg.getMessage(name);
    return message(reflect(desc, fromBinary(desc, bytes)));
  };
} else {
  const protobuf = require("protobufjs");
  require("protobufjs/ext/descriptor");
  const root = protobuf.Root.fromDescriptor(setBytes);
  root.resolveAll();
  const util = protobuf.util;
  const INTS = new Set(["int32", "sint32", "sfixed32", "uint32", "fixed32"]);
  const LONGS = new Set(["int64", "sint64", "sfixed64", "uint64", "fixed64"]);
  const UNSIGNED = new Set(["uint64", "fixed64"]);
  const scalar = (type, v, resolved) => {
    if (resolved instanceof protobuf.Enum) return "\"e:" + v + "\"";
    if (resolved instanceof protobuf.Type) return message(resolved, v);
    if (type === "bool") return v ? "\"b:1\"" : "\"b:0\"";
    if (type === "float") return floatBits(v);
    if (type === "double") return doubleBits(v);
    if (type === "string") return "\"s:" + utf8(v) + "\"";
    if (type === "bytes") return "\"y:" + hex(v) + "\"";
    if (INTS.has(type)) return "\"i:" + v + "\"";
    if (LONGS.has(type)) {
      if (typeof v === "object" && v !== null) {
        const l = util.Long.fromBits(v.low >>> 0, v.high >>> 0, UNSIGNED.has(type));
        return "\"i:" + l.toString() + "\"";
      }
      return "\"i:" + BigInt(v).toString() + "\"";
    }
    return "\"?\"";
  };
  const mapKey = (type, k) => {
    if (LONGS.has(type)) {
      const l = typeof k === "string" && k.length === 8 && !/^-?\d+$/.test(k) ? util.LongBits.fromHash(k).toLong(UNSIGNED.has(type)) : util.Long.fromValue(k);
      return "\"i:" + util.Long.fromValue(l).toString() + "\"";
    }
    if (type === "bool") return k === "true" || k === true ? "\"b:1\"" : "\"b:0\"";
    if (type === "string") return "\"s:" + utf8(k) + "\"";
    if (type === "uint32" || type === "fixed32") return "\"i:" + (Number(k) >>> 0) + "\"";
    return "\"i:" + (Number(k) | 0) + "\"";
  };
  const own = (o, k) => Object.prototype.hasOwnProperty.call(o, k);
  // proto3 implicit presence: a decoded default value is "not set".
  const isDefault = (type, v, resolved) => {
    if (resolved instanceof protobuf.Type) return false;
    if (typeof v === "number") return v === 0 && !Object.is(v, -0);
    if (typeof v === "boolean") return v === false;
    if (typeof v === "string") return v === "";
    if (v instanceof Uint8Array) return v.length === 0;
    if (typeof v === "object" && v !== null && "low" in v) return v.low === 0 && v.high === 0;
    return false;
  };
  const message = (T, m) => {
    const parts = [];
    for (const f of [...T.fieldsArray].sort((a, b) => a.id - b.id)) {
      if (!own(m, f.name)) continue;
      const v = m[f.name];
      if (v === null || v === undefined) continue;
      if (!f.repeated && !f.map && !f.hasPresence && isDefault(f.type, v, f.resolvedType)) continue;
      let body;
      if (f.map) {
        const keys = Object.keys(v);
        if (!keys.length) continue;
        body = "{\"m\":[" + keys.map((k) => "[" + mapKey(f.keyType, k) + "," + scalar(f.type, v[k], f.resolvedType) + "]").join(",") + "]}";
      } else if (f.repeated) {
        if (!v.length) continue;
        body = "{\"r\":[" + v.map((x) => scalar(f.type, x, f.resolvedType)).join(",") + "]}";
      } else {
        body = scalar(f.type, v, f.resolvedType);
      }
      parts.push("[" + f.id + "," + body + "]");
    }
    let out = "{\"f\":[" + parts.join(",") + "]";
    if (m.$unknowns && m.$unknowns.length) out += ",\"u\":\"" + m.$unknowns.map(hex).join("") + "\"";
    return out + "}";
  };
  decode = (name, bytes) => {
    const T = root.lookupType(name);
    return message(T, T.decode(bytes));
  };
}

const out = [];
const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on("line", (line) => {
  line = line.trim();
  if (!line) return;
  const sp = line.indexOf(" ");
  const name = sp < 0 ? line : line.slice(0, sp);
  const bytes = Buffer.from(sp < 0 ? "" : line.slice(sp + 1), "hex");
  try {
    out.push("OK " + decode(name, new Uint8Array(bytes)));
  } catch (e) {
    out.push("ERR " + String(e && e.message).replace(/\n/g, " "));
  }
  if (out.length >= 1000) process.stdout.write(out.splice(0).join("\n") + "\n");
});
rl.on("close", () => {
  if (out.length) process.stdout.write(out.join("\n") + "\n");
});
