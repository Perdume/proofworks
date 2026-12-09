// datefmt oracle: ICU4J com.ibm.icu.text.SimpleDateFormat (Unicode TR35
// patterns as ICU4C, ICU4J, Swift/Foundation DateFormatter and Android
// android.icu use them).
//
//   java -cp icu4j.jar:. IcuOracle CONTEXTS PATTERNS > out.tsv
//
// Output format as JavaOracle.
import com.ibm.icu.text.SimpleDateFormat;
import com.ibm.icu.util.TimeZone;
import com.ibm.icu.util.ULocale;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

public class IcuOracle {
    static String unesc(String s) {
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '\\' && i + 1 < s.length()) {
                char d = s.charAt(++i);
                b.append(d == 't' ? '\t' : d == 'n' ? '\n' : d == 'r' ? '\r' : d);
            } else b.append(c);
        }
        return b.toString();
    }

    static String esc(String s) {
        return s.replace("\\", "\\\\").replace("\t", "\\t").replace("\n", "\\n").replace("\r", "\\r");
    }

    public static void main(String[] a) throws Exception {
        List<String[]> ctx = new ArrayList<>();
        for (String l : Files.readAllLines(Paths.get(a[0]), StandardCharsets.UTF_8)) ctx.add(l.split("\t"));
        PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), false, "UTF-8");
        for (String l : Files.readAllLines(Paths.get(a[1]), StandardCharsets.UTF_8)) {
            String p = unesc(l);
            StringBuilder line = new StringBuilder();
            try {
                for (int i = 0; i < ctx.size(); i++) {
                    String[] c = ctx.get(i);
                    SimpleDateFormat f = new SimpleDateFormat(p, ULocale.forLanguageTag(c[4]));
                    f.setTimeZone(TimeZone.getTimeZone(c[3]));
                    long ms = Long.parseLong(c[1]) * 1000 + Long.parseLong(c[2]) / 1_000_000;
                    if (i > 0) line.append('\t');
                    try {
                        line.append(esc(f.format(new Date(ms))));
                    } catch (RuntimeException e) {
                        line.append("!ERR format");
                    }
                }
            } catch (IllegalArgumentException e) {
                line.setLength(0);
                line.append("!ERR pattern");
            }
            // A pattern every context rejects is a pattern error, whichever
            // call (constructor or format) threw.
            if (String.join("\t", Collections.nCopies(ctx.size(), "!ERR format")).contentEquals(line)) {
                line.setLength(0);
                line.append("!ERR pattern");
            }
            out.println(line);
        }
        out.flush();
    }
}
