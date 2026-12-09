// Batch driver: SnakeYAML over hex-encoded YAML streams.
//
// usage: java -cp snakeyaml-2.7.jar Batch.java < hexlines > canonical-lines
//
// Each stream is read with new Yaml().loadAll(text) (default LoaderOptions).
// Output: one canonical line per stream (see ../README.md).

import java.io.BufferedReader;
import java.io.InputStreamReader;
import java.io.PrintStream;
import java.math.BigInteger;
import java.nio.charset.StandardCharsets;
import java.text.SimpleDateFormat;
import java.util.ArrayList;
import java.util.Collection;
import java.util.Date;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.TimeZone;
import org.yaml.snakeyaml.Yaml;

public class Batch {
    static String jstr(String s) {
        StringBuilder b = new StringBuilder("\"");
        for (int i = 0; i < s.length(); ) {
            int cp = s.codePointAt(i);
            i += Character.charCount(cp);
            if (cp == '"') b.append("\\\"");
            else if (cp == '\\') b.append("\\\\");
            else if (cp < 0x20 || cp == 0x7f || (cp >= 0xd800 && cp <= 0xdfff)) b.append(String.format("\\u%04x", cp));
            else b.appendCodePoint(cp);
        }
        return b.append('"').toString();
    }

    static String fbits(double d) {
        if (Double.isNaN(d)) return "nan";
        return String.format("%016x", Double.doubleToRawLongBits(d));
    }

    static String utc(Date d) {
        SimpleDateFormat f = new SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss");
        f.setTimeZone(TimeZone.getTimeZone("UTC"));
        long ms = Math.floorMod(d.getTime(), 1000L);
        String s = f.format(d);
        if (ms != 0) s += String.format(".%03d", ms).replaceAll("0+$", "");
        return s + "Z";
    }

    static String hex(byte[] b) {
        StringBuilder s = new StringBuilder();
        for (byte x : b) s.append(String.format("%02x", x & 0xff));
        return s.toString();
    }

    static int cmpBytes(String a, String b) {
        byte[] x = a.getBytes(StandardCharsets.UTF_8), y = b.getBytes(StandardCharsets.UTF_8);
        for (int i = 0; i < Math.min(x.length, y.length); i++) {
            int c = (x[i] & 0xff) - (y[i] & 0xff);
            if (c != 0) return c;
        }
        return x.length - y.length;
    }

    static String canon(Object v) {
        if (v == null) return "null";
        if (v instanceof Boolean) return ((Boolean) v) ? "true" : "false";
        if (v instanceof Integer || v instanceof Long || v instanceof BigInteger) return "{\"int\":\"" + v + "\"}";
        if (v instanceof Double) return "{\"float\":\"" + fbits((Double) v) + "\"}";
        if (v instanceof Float) return "{\"float\":\"" + fbits(((Float) v).doubleValue()) + "\"}";
        if (v instanceof String) return jstr((String) v);
        if (v instanceof byte[]) return "{\"binary\":\"" + hex((byte[]) v) + "\"}";
        if (v instanceof Date) return "{\"time\":\"" + utc((Date) v) + "\"}";
        if (v instanceof Map) {
            List<String> e = new ArrayList<>();
            for (Map.Entry<?, ?> en : ((Map<?, ?>) v).entrySet()) e.add("[" + canon(en.getKey()) + "," + canon(en.getValue()) + "]");
            e.sort(Batch::cmpBytes);
            return "{\"map\":[" + String.join(",", e) + "]}";
        }
        if (v instanceof Set) {
            List<String> e = new ArrayList<>();
            for (Object o : (Set<?>) v) e.add(canon(o));
            e.sort(Batch::cmpBytes);
            return "{\"set\":[" + String.join(",", e) + "]}";
        }
        if (v instanceof Object[]) {
            List<String> e = new ArrayList<>();
            for (Object o : (Object[]) v) e.add(canon(o));
            return "{\"pair\":[" + String.join(",", e) + "]}";
        }
        if (v instanceof Collection) {
            List<String> e = new ArrayList<>();
            for (Object o : (Collection<?>) v) e.add(canon(o));
            return "[" + String.join(",", e) + "]";
        }
        return "{\"other\":" + jstr(v.getClass().getName()) + "}";
    }

    public static void main(String[] args) throws Exception {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        PrintStream out = new PrintStream(System.out, false, StandardCharsets.UTF_8);
        String line;
        while ((line = in.readLine()) != null) {
            line = line.trim();
            byte[] raw = new byte[line.length() / 2];
            for (int i = 0; i < raw.length; i++) raw[i] = (byte) Integer.parseInt(line.substring(2 * i, 2 * i + 2), 16);
            String text = new String(raw, StandardCharsets.UTF_8);
            String res;
            try {
                List<String> docs = new ArrayList<>();
                for (Object d : new Yaml().loadAll(text)) docs.add(canon(d));
                res = "[" + String.join(",", docs) + "]";
            } catch (Throwable e) {
                String msg = String.valueOf(e.getMessage()).replace('\n', ' ');
                if (msg.length() > 300) msg = msg.substring(0, 300);
                res = "{\"error\":" + jstr(e.getClass().getSimpleName() + ": " + msg) + "}";
            }
            out.println(res);
        }
        out.flush();
    }
}
