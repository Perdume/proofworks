// C++ oracle for the protocanon differential: protobuf C++ 36.2.
//
//   oracle-cpp gen          generated code (TcParser tables)
//   oracle-cpp dyn SET.pb   DynamicMessage from the descriptor set
//
// Reads lines "TYPE HEX" on stdin, writes "OK <dump>" or "ERR <reason>".
#include <cstdio>
#include <cstring>
#include <fstream>
#include <iostream>
#include <memory>
#include <sstream>
#include <string>
#include <vector>
#include <algorithm>

#include "google/protobuf/descriptor.h"
#include "google/protobuf/descriptor.pb.h"
#include "google/protobuf/dynamic_message.h"
#include "google/protobuf/message.h"
#include "google/protobuf/unknown_field_set.h"
#include "google/protobuf/io/coded_stream.h"
#include "google/protobuf/io/zero_copy_stream_impl_lite.h"
#include "absl/log/initialize.h"

#include "pc2.pb.h"
#include "pc3.pb.h"
#include "pce.pb.h"

using namespace google::protobuf;

static std::string hex(const std::string& s) {
  static const char* d = "0123456789abcdef";
  std::string o;
  for (unsigned char c : s) { o += d[c >> 4]; o += d[c & 15]; }
  return o;
}

static void dump_msg(std::string& o, const Message& m);

static void scalar(std::string& o, const FieldDescriptor* fd, const Message& m, int idx) {
  const Reflection* r = m.GetReflection();
  char buf[64];
  bool rep = idx >= 0;
  switch (fd->cpp_type()) {
    case FieldDescriptor::CPPTYPE_INT32:
      snprintf(buf, sizeof buf, "\"i:%d\"", rep ? r->GetRepeatedInt32(m, fd, idx) : r->GetInt32(m, fd)); o += buf; break;
    case FieldDescriptor::CPPTYPE_INT64:
      snprintf(buf, sizeof buf, "\"i:%lld\"", (long long)(rep ? r->GetRepeatedInt64(m, fd, idx) : r->GetInt64(m, fd))); o += buf; break;
    case FieldDescriptor::CPPTYPE_UINT32:
      snprintf(buf, sizeof buf, "\"i:%u\"", rep ? r->GetRepeatedUInt32(m, fd, idx) : r->GetUInt32(m, fd)); o += buf; break;
    case FieldDescriptor::CPPTYPE_UINT64:
      snprintf(buf, sizeof buf, "\"i:%llu\"", (unsigned long long)(rep ? r->GetRepeatedUInt64(m, fd, idx) : r->GetUInt64(m, fd))); o += buf; break;
    case FieldDescriptor::CPPTYPE_BOOL:
      o += (rep ? r->GetRepeatedBool(m, fd, idx) : r->GetBool(m, fd)) ? "\"b:1\"" : "\"b:0\""; break;
    case FieldDescriptor::CPPTYPE_ENUM:
      snprintf(buf, sizeof buf, "\"e:%d\"", rep ? r->GetRepeatedEnumValue(m, fd, idx) : r->GetEnumValue(m, fd)); o += buf; break;
    case FieldDescriptor::CPPTYPE_FLOAT: {
      float f = rep ? r->GetRepeatedFloat(m, fd, idx) : r->GetFloat(m, fd);
      uint32_t b; memcpy(&b, &f, 4);
      snprintf(buf, sizeof buf, "\"f:%08x\"", b); o += buf; break;
    }
    case FieldDescriptor::CPPTYPE_DOUBLE: {
      double f = rep ? r->GetRepeatedDouble(m, fd, idx) : r->GetDouble(m, fd);
      uint64_t b; memcpy(&b, &f, 8);
      snprintf(buf, sizeof buf, "\"d:%016llx\"", (unsigned long long)b); o += buf; break;
    }
    case FieldDescriptor::CPPTYPE_STRING: {
      std::string s = rep ? r->GetRepeatedString(m, fd, idx) : r->GetString(m, fd);
      o += fd->type() == FieldDescriptor::TYPE_STRING ? "\"s:" : "\"y:";
      o += hex(s); o += "\""; break;
    }
    case FieldDescriptor::CPPTYPE_MESSAGE:
      dump_msg(o, rep ? r->GetRepeatedMessage(m, fd, idx) : r->GetMessage(m, fd)); break;
  }
}

static void dump_msg(std::string& o, const Message& m) {
  const Reflection* r = m.GetReflection();
  std::vector<const FieldDescriptor*> fs;
  r->ListFields(m, &fs);
  std::sort(fs.begin(), fs.end(), [](auto a, auto b) { return a->number() < b->number(); });
  o += "{\"f\":[";
  bool first = true;
  for (auto fd : fs) {
    if (!first) o += ",";
    first = false;
    o += "[" + std::to_string(fd->number()) + ",";
    if (fd->is_map()) {
      o += "{\"m\":[";
      int n = r->FieldSize(m, fd);
      for (int i = 0; i < n; i++) {
        if (i) o += ",";
        const Message& e = r->GetRepeatedMessage(m, fd, i);
        o += "[";
        scalar(o, e.GetDescriptor()->map_key(), e, -1);
        o += ",";
        scalar(o, e.GetDescriptor()->map_value(), e, -1);
        o += "]";
      }
      o += "]}";
    } else if (fd->is_repeated()) {
      o += "{\"r\":[";
      int n = r->FieldSize(m, fd);
      for (int i = 0; i < n; i++) { if (i) o += ","; scalar(o, fd, m, i); }
      o += "]}";
    } else {
      scalar(o, fd, m, -1);
    }
    o += "]";
  }
  o += "]";
  const UnknownFieldSet& u = r->GetUnknownFields(m);
  if (!u.empty()) {
    std::string s;
    u.SerializeToString(&s);
    o += ",\"u\":\"" + hex(s) + "\"";
  }
  o += "}";
}

static std::string unhex(const std::string& h) {
  std::string o;
  for (size_t i = 0; i + 1 < h.size(); i += 2) o += (char)std::stoi(h.substr(i, 2), nullptr, 16);
  return o;
}

int main(int argc, char** argv) {
  absl::InitializeLog();
  std::string mode = argc > 1 ? argv[1] : "gen";
  DescriptorPool pool;
  std::unique_ptr<DynamicMessageFactory> dyn;
  if (mode == "dyn") {
    std::ifstream f(argv[2], std::ios::binary);
    std::stringstream ss; ss << f.rdbuf();
    FileDescriptorSet set;
    if (!set.ParseFromString(ss.str())) return 3;
    for (auto& file : set.file()) if (!pool.BuildFile(file)) return 4;
    dyn.reset(new DynamicMessageFactory(&pool));
  }
  std::ios::sync_with_stdio(false);
  std::string line;
  while (std::getline(std::cin, line)) {
    if (line.empty()) continue;
    auto sp = line.find(' ');
    std::string name = line.substr(0, sp), bytes = unhex(sp == std::string::npos ? "" : line.substr(sp + 1));
    const Message* proto;
    if (mode == "dyn") {
      proto = dyn->GetPrototype(pool.FindMessageTypeByName(name));
    } else {
      proto = MessageFactory::generated_factory()->GetPrototype(DescriptorPool::generated_pool()->FindMessageTypeByName(name));
    }
    std::unique_ptr<Message> m(proto->New());
    if (!m->ParseFromString(bytes)) {
      std::cout << "ERR parse failed\n";
      continue;
    }
    std::string o;
    dump_msg(o, *m);
    std::cout << "OK " << o << "\n";
  }
  return 0;
}
