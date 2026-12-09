// datefmt oracle: java.time DateTimeFormatter (mode dtf) and
// java.text.SimpleDateFormat (mode sdf).
//
//   java JavaOracle dtf|sdf CONTEXTS PATTERNS > out.tsv
//
// One output line per pattern: "!ERR pattern" when the library rejects the
// pattern, else one tab-separated field per context ("!ERR format" when
// formatting that context throws). Fields are escaped like the inputs
// (backslash, tab, newline, carriage return).
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.text.SimpleDateFormat;
import java.time.*;
import java.time.format.DateTimeFormatter;
import java.util.*;

public class JavaOracle {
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
        String mode = a[0];
        List<String[]> ctx = new ArrayList<>();
        for (String l : Files.readAllLines(Paths.get(a[1]), StandardCharsets.UTF_8)) ctx.add(l.split("\t"));
        PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), false, "UTF-8");
        for (String l : Files.readAllLines(Paths.get(a[2]), StandardCharsets.UTF_8)) {
            String p = unesc(l);
            StringBuilder line = new StringBuilder();
            try {
                if (mode.equals("dtf")) {
                    Map<String, DateTimeFormatter> fs = new HashMap<>();
                    for (String[] c : ctx) fs.put(c[4], DateTimeFormatter.ofPattern(p, Locale.forLanguageTag(c[4])));
                    for (int i = 0; i < ctx.size(); i++) {
                        String[] c = ctx.get(i);
                        ZonedDateTime z = Instant.ofEpochSecond(Long.parseLong(c[1]), Long.parseLong(c[2])).atZone(ZoneId.of(c[3]));
                        if (i > 0) line.append('\t');
                        try {
                            line.append(esc(fs.get(c[4]).format(z)));
                        } catch (RuntimeException e) {
                            line.append("!ERR format");
                        }
                    }
                } else {
                    for (int i = 0; i < ctx.size(); i++) {
                        String[] c = ctx.get(i);
                        SimpleDateFormat f = new SimpleDateFormat(p, Locale.forLanguageTag(c[4]));
                        f.setTimeZone(TimeZone.getTimeZone(c[3]));
                        long ms = Long.parseLong(c[1]) * 1000 + Long.parseLong(c[2]) / 1_000_000;
                        if (i > 0) line.append('\t');
                        try {
                            line.append(esc(f.format(new Date(ms))));
                        } catch (RuntimeException e) {
                            line.append("!ERR format");
                        }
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
