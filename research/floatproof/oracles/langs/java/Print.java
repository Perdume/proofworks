// Double.toString / Float.toString (JDK 19+: shortest, closest; JDK-4511638).
// stdin: "<width> <bits hex>" lines.
import java.io.*;

public class Print {
    public static void main(String[] a) throws IOException {
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in));
        PrintWriter out = new PrintWriter(new BufferedWriter(new OutputStreamWriter(System.out)));
        out.println("# java " + System.getProperty("java.version"));
        String l;
        while ((l = in.readLine()) != null) {
            String[] f = l.split(" ");
            long bits = Long.parseUnsignedLong(f[1], 16);
            if (f[0].equals("f32")) out.println(Float.toString(Float.intBitsToFloat((int) bits)));
            else out.println(Double.toString(Double.longBitsToDouble(bits)));
        }
        out.flush();
    }
}
