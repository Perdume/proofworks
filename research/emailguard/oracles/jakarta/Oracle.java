import jakarta.mail.internet.InternetAddress;

import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;

/**
 * Jakarta Mail oracle on each hex line of stdin.
 *   java Oracle jakarta            new InternetAddress(s).getAddress()
 *   java Oracle jakarta-validate   the same, then validate()
 * Output: {"a": "<hex of the UTF-8 address>"} or {"r": 1, "e": "<message>"}.
 */
public class Oracle {
    public static void main(String[] args) throws Exception {
        boolean validate = args.length > 0 && args[0].equals("jakarta-validate");
        HexFormat hex = HexFormat.of();
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        BufferedWriter out = new BufferedWriter(new OutputStreamWriter(System.out, StandardCharsets.UTF_8));
        String line;
        while ((line = in.readLine()) != null) {
            String s = new String(hex.parseHex(line), StandardCharsets.UTF_8);
            try {
                InternetAddress a = new InternetAddress(s);
                if (validate) a.validate();
                out.write("{\"a\":\"" + hex.formatHex(a.getAddress().getBytes(StandardCharsets.UTF_8)) + "\"}\n");
            } catch (Exception e) {
                String m = String.valueOf(e.getMessage());
                if (m.length() > 150) m = m.substring(0, 150);
                StringBuilder sb = new StringBuilder();
                for (char c : m.toCharArray()) {
                    if (c == '"' || c == '\\') sb.append('\\').append(c);
                    else if (c < 0x20 || c > 0x7e) sb.append(String.format("\\u%04x", (int) c));
                    else sb.append(c);
                }
                out.write("{\"r\":1,\"e\":\"" + sb + "\"}\n");
            }
        }
        out.flush();
    }
}
