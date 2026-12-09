// OpenJDK java.util.Base64 decoders over the corpus. Usage: java JavaOracle.java CORPUS OUTDIR
import java.io.*;
import java.nio.file.*;
import java.util.*;

public class JavaOracle {
    static String hex(byte[] b) {
        StringBuilder sb = new StringBuilder(b.length * 2);
        for (byte x : b) sb.append(String.format("%02x", x & 0xff));
        return sb.toString();
    }
    static byte[] unhex(String s) {
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte) Integer.parseInt(s.substring(2 * i, 2 * i + 2), 16);
        return b;
    }
    public static void main(String[] a) throws Exception {
        List<byte[]> cases = new ArrayList<>();
        for (String l : Files.readAllLines(Paths.get(a[0]))) cases.add(unhex(l));
        String[] names = {"java", "java-url", "java-mime"};
        Base64.Decoder[] decs = {Base64.getDecoder(), Base64.getUrlDecoder(), Base64.getMimeDecoder()};
        for (int k = 0; k < names.length; k++) {
            try (BufferedWriter w = Files.newBufferedWriter(Paths.get(a[1], names[k] + ".txt"))) {
                for (byte[] c : cases) {
                    try {
                        w.write(hex(decs[k].decode(c)));
                    } catch (IllegalArgumentException | IndexOutOfBoundsException e) {
                        w.write("E");
                    }
                    w.write("\n");
                }
            }
        }
        System.err.println("java " + System.getProperty("java.version"));
    }
}
