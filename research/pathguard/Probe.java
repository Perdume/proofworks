// Java oracle: java.nio.file.Path on the default (Unix) file system, and
// URLDecoder. Run with `java Probe.java` next to cases.txt; writes
// ../../crates/pathguard/tests/data/java.tsv. Windows semantics
// (sun.nio.fs.WindowsPath) exist only in a Windows JDK and are not modelled.

import java.io.IOException;
import java.net.URLDecoder;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.function.Supplier;

public class Probe {
    static final String B = "/srv/app";

    static String b(boolean v) {
        return v ? "T" : "F";
    }

    static String guard(Supplier<String> f) {
        try {
            return f.get();
        } catch (RuntimeException e) {
            return "!" + e.getClass().getSimpleName();
        }
    }

    public static void main(String[] args) throws IOException {
        Path here = Path.of(System.getProperty("user.dir"));
        List<String> cases = Files.readAllLines(here.resolve("cases.txt"), StandardCharsets.UTF_8);
        List<String> out = new ArrayList<>();
        out.add("# input\tresolve\tresolve.normalize\tresolve.startsWith\tnormalize.startsWith\tURLDecoder.decode");
        Path base = Path.of(B);
        for (String p : cases) {
            String[] v = new String[5];
            Path r = null;
            try {
                r = base.resolve(p);
            } catch (RuntimeException e) {
                String err = "!" + e.getClass().getSimpleName();
                v[0] = err;
                v[1] = err;
                v[2] = err;
                v[3] = err;
            }
            if (r != null) {
                Path n = r.normalize();
                v[0] = r.toString();
                v[1] = n.toString();
                v[2] = b(r.startsWith(base));
                v[3] = b(n.startsWith(base));
            }
            v[4] = guard(() -> URLDecoder.decode(p, StandardCharsets.UTF_8));
            for (String s : v) {
                if (s.contains("\t") || s.contains("\n")) {
                    throw new IllegalStateException("separator in output for " + p);
                }
            }
            out.add(p + "\t" + String.join("\t", v));
        }
        Files.write(here.resolve("../../crates/pathguard/tests/data/java.tsv").normalize(), out, StandardCharsets.UTF_8);
        System.err.println("java.tsv: " + cases.size() + " rows");
    }
}
