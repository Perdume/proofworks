/**
 * Character.isLetterOrDigit(char) of this JDK for every UTF-16 code unit, as
 * ranges (Jakarta Mail's InternetAddress checks domain characters with it).
 *   java JavaProps.java > java_props.txt
 */
public class JavaProps {
    public static void main(String[] args) {
        StringBuilder sb = new StringBuilder();
        int n = 0, start = -1;
        for (int c = 0; c <= 0x10000; c++) {
            boolean in = c < 0x10000 && Character.isLetterOrDigit((char) c);
            if (in && start < 0) start = c;
            if (!in && start >= 0) {
                sb.append(String.format("%X %X%n", start, c - 1));
                n++;
                start = -1;
            }
        }
        System.out.println("# java " + System.getProperty("java.version") + " Character.isLetterOrDigit(char)");
        System.out.println("LD " + n);
        System.out.print(sb);
    }
}
