import java.nio.charset.StandardCharsets;
import java.text.BreakIterator;
import java.util.function.ToIntFunction;

public class Cut {
    /** The longest start of text at most max long, cut between grapheme clusters
     *  (BreakIterator: Unicode 15.0 in Java 21). unitLength measures one cluster:
     *  String::length for UTF-16 units, s -> s.codePointCount(0, s.length()) for
     *  code points, s -> s.getBytes(UTF_8).length for UTF-8 bytes, s -> 1 for clusters. */
    static String cut(String text, int max, ToIntFunction<String> unitLength) {
        BreakIterator b = BreakIterator.getCharacterInstance();
        b.setText(text);
        int used = 0, end = 0;
        for (int start = b.first(), next = b.next(); next != BreakIterator.DONE; start = next, next = b.next()) {
            int n = unitLength.applyAsInt(text.substring(start, next));
            if (used + n > max) break;
            used += n;
            end = next;
        }
        return text.substring(0, end);
    }

    public static void main(String[] a) throws Exception { // cut.sh: lines "UNIT MAX HEX..." in, hex out
        var r = new java.io.BufferedReader(new java.io.InputStreamReader(System.in));
        for (String line; (line = r.readLine()) != null; ) {
            if (line.isBlank()) continue;
            String[] f = line.trim().split(" ");
            StringBuilder sb = new StringBuilder();
            for (int i = 2; i < f.length; i++) sb.appendCodePoint(Integer.parseInt(f[i], 16));
            ToIntFunction<String> u = switch (f[0]) {
                case "utf16" -> String::length;
                case "code_points" -> s -> s.codePointCount(0, s.length());
                case "utf8" -> s -> s.getBytes(StandardCharsets.UTF_8).length;
                default -> s -> 1;
            };
            String out = cut(sb.toString(), Integer.parseInt(f[1]), u);
            System.out.println(String.join(" ", out.codePoints().mapToObj(c -> String.format("%04X", c)).toList()));
        }
    }
}
