// Java oracle for the protocanon differential: protobuf-java 4.36.2.
//
//   java Main gen          generated code (protoc --java_out)
//   java Main dyn SET.pb   DynamicMessage from the descriptor set
//
// Reads lines "TYPE HEX" on stdin, writes "OK <dump>" or "ERR <reason>".
import com.google.protobuf.*;
import com.google.protobuf.Descriptors.*;
import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

public class Main {
  static final char[] D = "0123456789abcdef".toCharArray();

  static String hex(byte[] b) {
    StringBuilder s = new StringBuilder();
    for (byte x : b) s.append(D[(x >> 4) & 15]).append(D[x & 15]);
    return s.toString();
  }

  static byte[] unhex(String h) {
    byte[] o = new byte[h.length() / 2];
    for (int i = 0; i < o.length; i++) o[i] = (byte) Integer.parseInt(h.substring(2 * i, 2 * i + 2), 16);
    return o;
  }

  static void scalar(StringBuilder o, FieldDescriptor fd, Object v) {
    switch (fd.getType()) {
      case INT32: case SINT32: case SFIXED32: o.append("\"i:").append((int) (Integer) v).append('"'); break;
      case INT64: case SINT64: case SFIXED64: o.append("\"i:").append((long) (Long) v).append('"'); break;
      case UINT32: case FIXED32: o.append("\"i:").append(Integer.toUnsignedString((Integer) v)).append('"'); break;
      case UINT64: case FIXED64: o.append("\"i:").append(Long.toUnsignedString((Long) v)).append('"'); break;
      case BOOL: o.append((Boolean) v ? "\"b:1\"" : "\"b:0\""); break;
      case ENUM: o.append("\"e:").append(((EnumValueDescriptor) v).getNumber()).append('"'); break;
      case FLOAT: o.append(String.format("\"f:%08x\"", Float.floatToRawIntBits((Float) v))); break;
      case DOUBLE: o.append(String.format("\"d:%016x\"", Double.doubleToRawLongBits((Double) v))); break;
      case STRING: o.append("\"s:").append(hex(((String) v).getBytes(StandardCharsets.UTF_8))).append('"'); break;
      case BYTES: o.append("\"y:").append(hex(((ByteString) v).toByteArray())).append('"'); break;
      default: message(o, (Message) v);
    }
  }

  static void message(StringBuilder o, Message m) {
    o.append("{\"f\":[");
    boolean first = true;
    for (Map.Entry<FieldDescriptor, Object> e : m.getAllFields().entrySet()) {
      FieldDescriptor fd = e.getKey();
      if (!first) o.append(',');
      first = false;
      o.append('[').append(fd.getNumber()).append(',');
      if (fd.isMapField()) {
        o.append("{\"m\":[");
        boolean f2 = true;
        for (Object x : (List<?>) e.getValue()) {
          Message entry = (Message) x;
          Descriptor ed = fd.getMessageType();
          if (!f2) o.append(',');
          f2 = false;
          o.append('[');
          scalar(o, ed.findFieldByNumber(1), entry.getField(ed.findFieldByNumber(1)));
          o.append(',');
          scalar(o, ed.findFieldByNumber(2), entry.getField(ed.findFieldByNumber(2)));
          o.append(']');
        }
        o.append("]}");
      } else if (fd.isRepeated()) {
        o.append("{\"r\":[");
        boolean f2 = true;
        for (Object x : (List<?>) e.getValue()) {
          if (!f2) o.append(',');
          f2 = false;
          scalar(o, fd, x);
        }
        o.append("]}");
      } else {
        scalar(o, fd, e.getValue());
      }
      o.append(']');
    }
    o.append(']');
    byte[] u = m.getUnknownFields().toByteArray();
    if (u.length > 0) o.append(",\"u\":\"").append(hex(u)).append('"');
    o.append('}');
  }

  static void collect(Map<String, Descriptor> out, Descriptor d) {
    out.put(d.getFullName(), d);
    for (Descriptor n : d.getNestedTypes()) collect(out, n);
  }

  public static void main(String[] args) throws Exception {
    String mode = args.length > 0 ? args[0] : "gen";
    Map<String, Descriptor> types = new HashMap<>();
    Map<String, Message> protos = new HashMap<>();
    if (mode.equals("dyn")) {
      DescriptorProtos.FileDescriptorSet set = DescriptorProtos.FileDescriptorSet.parseFrom(Files.readAllBytes(Paths.get(args[1])));
      Map<String, FileDescriptor> built = new HashMap<>();
      for (DescriptorProtos.FileDescriptorProto fp : set.getFileList()) {
        List<FileDescriptor> deps = new ArrayList<>();
        for (String dep : fp.getDependencyList()) deps.add(built.get(dep));
        FileDescriptor fd = FileDescriptor.buildFrom(fp, deps.toArray(new FileDescriptor[0]));
        built.put(fp.getName(), fd);
        for (Descriptor d : fd.getMessageTypes()) collect(types, d);
      }
      for (Map.Entry<String, Descriptor> e : types.entrySet()) protos.put(e.getKey(), DynamicMessage.getDefaultInstance(e.getValue()));
    } else {
      for (FileDescriptor fd : new FileDescriptor[] {pc3.Pc3.getDescriptor(), pc2.Pc2.getDescriptor(), pce.Pce.getDescriptor()}) {
        for (Descriptor d : fd.getMessageTypes()) collect(types, d);
      }
      for (Map.Entry<String, Descriptor> e : types.entrySet()) {
        Descriptor d = e.getValue();
        if (d.getOptions().getMapEntry()) continue;
        String outer = d.getFile().getPackage() + "." + Character.toUpperCase(d.getFile().getPackage().charAt(0)) + d.getFile().getPackage().substring(1);
        String rel = d.getFullName().substring(d.getFile().getPackage().length() + 1).replace('.', '$');
        Class<?> c = Class.forName(outer + "$" + rel);
        protos.put(e.getKey(), (Message) c.getMethod("getDefaultInstance").invoke(null));
      }
    }
    BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
    PrintWriter out = new PrintWriter(new BufferedWriter(new OutputStreamWriter(System.out, StandardCharsets.UTF_8)));
    String line;
    while ((line = in.readLine()) != null) {
      line = line.trim();
      if (line.isEmpty()) continue;
      int sp = line.indexOf(' ');
      String name = sp < 0 ? line : line.substring(0, sp);
      byte[] b = unhex(sp < 0 ? "" : line.substring(sp + 1));
      Message m;
      try {
        m = protos.get(name).getParserForType().parseFrom(b);
      } catch (Throwable t) {
        out.println("ERR " + t.getClass().getSimpleName() + ": " + String.valueOf(t.getMessage()).replace('\n', ' '));
        continue;
      }
      StringBuilder o = new StringBuilder();
      message(o, m);
      out.println("OK " + o);
    }
    out.flush();
  }
}
