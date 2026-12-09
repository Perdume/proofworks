// Tomcat 11 Rfc6265CookieProcessor on one Cookie header per input line (hex),
// followed by what org.apache.catalina.connector.Request.convertCookies does:
// the name must pass jakarta.servlet.http.Cookie's name check, the value is
// decoded as UTF-8 (the processor's charset) and unescaped.
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.util.HexFormat;
import org.apache.tomcat.util.http.MimeHeaders;
import org.apache.tomcat.util.http.Rfc6265CookieProcessor;
import org.apache.tomcat.util.http.ServerCookie;
import org.apache.tomcat.util.http.ServerCookies;

public class Oracle {
    static String unescape(String s) {
        if (s.indexOf('\\') == -1) return s;
        StringBuilder buf = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c != '\\') { buf.append(c); continue; }
            if (++i >= s.length()) throw new IllegalArgumentException();
            buf.append(s.charAt(i));
        }
        return buf.toString();
    }

    public static void main(String[] args) throws IOException {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.US_ASCII));
        PrintWriter out = new PrintWriter(new BufferedWriter(new OutputStreamWriter(System.out, StandardCharsets.US_ASCII)));
        HexFormat hx = HexFormat.of();
        Rfc6265CookieProcessor p = new Rfc6265CookieProcessor();
        String line;
        while ((line = in.readLine()) != null) {
            byte[] b = hx.parseHex(line.trim());
            MimeHeaders headers = new MimeHeaders();
            headers.addValue("Cookie").setBytes(b, 0, b.length);
            ServerCookies sc = new ServerCookies(4);
            p.parseCookieHeader(headers, sc);
            StringBuilder o = new StringBuilder("{\"ok\":[");
            boolean first = true;
            for (int i = 0; i < sc.getCookieCount(); i++) {
                ServerCookie s = sc.getCookie(i);
                String name, value;
                try {
                    name = s.getName().toString();
                    new jakarta.servlet.http.Cookie(name, null);
                    s.getValue().getByteChunk().setCharset(p.getCharset());
                    value = unescape(s.getValue().toString());
                } catch (IllegalArgumentException e) {
                    continue;
                }
                if (!first) o.append(',');
                first = false;
                o.append("[\"").append(hx.formatHex(name.getBytes(StandardCharsets.UTF_8))).append("\",\"")
                 .append(hx.formatHex(value.getBytes(StandardCharsets.UTF_8))).append("\"]");
            }
            o.append("]}");
            out.println(o);
        }
        out.flush();
    }
}
