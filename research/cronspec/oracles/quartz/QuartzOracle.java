// Quartz 2.5.2 oracle: org.quartz.CronExpression parse + getTimeAfter.
//
// stdin:  zone <TAB> expr <TAB> start <TAB> n     (start in Unix seconds)
// stdout: "!error" | runs in Unix seconds, space separated
import java.io.*;
import java.util.*;
import org.quartz.CronExpression;

public class QuartzOracle {
    public static void main(String[] a) throws Exception {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
        PrintWriter out = new PrintWriter(new BufferedWriter(new OutputStreamWriter(System.out)));
        String line;
        while ((line = in.readLine()) != null) {
            String[] f = line.split("\t", -1);
            if (f.length != 4) { out.println("!input"); continue; }
            CronExpression ce;
            try {
                ce = new CronExpression(f[1]);
            } catch (Exception e) {
                out.println("!error");
                continue;
            }
            ce.setTimeZone(TimeZone.getTimeZone(f[0]));
            Date d = new Date(Long.parseLong(f[2]) * 1000L);
            int n = Integer.parseInt(f[3]);
            StringBuilder sb = new StringBuilder();
            try {
                for (int i = 0; i < n; i++) {
                    d = ce.getTimeAfter(d);
                    if (d == null) break;
                    if (sb.length() > 0) sb.append(' ');
                    sb.append(d.getTime() / 1000L);
                }
            } catch (Throwable t) {
                sb.append(sb.length() > 0 ? " " : "").append("!throw");
            }
            out.println(sb);
        }
        out.flush();
    }
}
