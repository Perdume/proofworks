// The Java side of OP-10's java.time part: runs the real java.time on the cases
// that `fastdate javatime-model` runs through the Rust transcription, in the same
// output format, so the two can be compared line by line (boundaries) or by
// digest (random cases).
//
//   java Harness.java lines FILE                 one output line per case line
//   java Harness.java random N SEED [--print]    N generated cases; prints the SHA-256 of the output
//
// Case lines: "E epochDay" runs LocalDate.ofEpochDay and prints year, month and
// day; "T year month day" runs LocalDate.of(...).toEpochDay(); "L year" runs
// IsoChronology.INSTANCE.isLeapYear. An exception prints ERR.
import java.io.BufferedReader;
import java.io.BufferedWriter;
import java.io.FileReader;
import java.io.InputStreamReader;
import java.io.OutputStreamWriter;
import java.nio.charset.StandardCharsets;
import java.security.MessageDigest;
import java.time.DateTimeException;
import java.time.LocalDate;
import java.time.chrono.IsoChronology;

public class Harness {
    static final long EMIN = -365243219162L, EMAX = 365241780471L;

    static long s;

    static long next() {
        s += 0x9E3779B97F4A7C15L;
        long z = s;
        z = (z ^ (z >>> 30)) * 0xBF58476D1CE4E5B9L;
        z = (z ^ (z >>> 27)) * 0x94D049BB133111EBL;
        return z ^ (z >>> 31);
    }

    // The same generator as `random_case` in crates/fastdate/src/bin/fastdate/javatime.rs.
    static String randomCase() {
        long a = next(), b = next(), c = next();
        switch ((int) Long.remainderUnsigned(a, 3)) {
            case 0: {
                long e;
                switch ((int) ((a >>> 8) % 6)) {
                    case 0: e = b; break;
                    case 1: e = EMIN + (b >> 40); break;
                    case 2: e = EMAX + (b >> 40); break;
                    case 3: e = b >> 25; break;
                    case 4: e = b >> 44; break;
                    default: e = EMIN + Long.remainderUnsigned(b, EMAX - EMIN + 1);
                }
                return "E " + e;
            }
            case 1: {
                long y;
                switch ((int) ((a >>> 8) % 5)) {
                    case 0: y = (int) (b >>> 32); break;
                    case 1: y = -999_999_999L + Long.remainderUnsigned(b, 1000) - 1; break;
                    case 2: y = 999_999_999L - Long.remainderUnsigned(b, 1000) + 1; break;
                    case 3: y = b % 1_000_000_000L; break;
                    default: y = b >> 50;
                }
                long m = 1 + Long.remainderUnsigned(c, 12), d = 1 + (c >>> 8) % 31;
                if ((a >>> 16) % 16 == 0) {
                    m = Long.remainderUnsigned(c, 15) - 1;
                }
                return "T " + y + " " + m + " " + d;
            }
            default:
                return "L " + b;
        }
    }

    static String run(String line) {
        String[] w = line.trim().split("\\s+");
        switch (w[0]) {
            case "E": {
                long e = Long.parseLong(w[1]);
                try {
                    LocalDate d = LocalDate.ofEpochDay(e);
                    return "E " + e + " -> " + d.getYear() + " " + d.getMonthValue() + " " + d.getDayOfMonth();
                } catch (DateTimeException x) {
                    return "E " + e + " -> ERR";
                }
            }
            case "T": {
                long y = Long.parseLong(w[1]), m = Long.parseLong(w[2]), d = Long.parseLong(w[3]);
                String head = "T " + y + " " + m + " " + d + " -> ";
                try {
                    return head + LocalDate.of(Math.toIntExact(y), Math.toIntExact(m), Math.toIntExact(d)).toEpochDay();
                } catch (DateTimeException | ArithmeticException x) {
                    return head + "ERR";
                }
            }
            case "L": {
                long y = Long.parseLong(w[1]);
                return "L " + y + " -> " + (IsoChronology.INSTANCE.isLeapYear(y) ? 1 : 0);
            }
            default:
                throw new IllegalArgumentException("cannot parse " + line);
        }
    }

    public static void main(String[] args) throws Exception {
        BufferedWriter out = new BufferedWriter(new OutputStreamWriter(System.out, StandardCharsets.UTF_8));
        if (args.length >= 3 && args[0].equals("random")) {
            long n = Long.parseLong(args[1]);
            s = Long.parseUnsignedLong(args[2]);
            boolean print = args.length > 3 && args[3].equals("--print");
            MessageDigest h = MessageDigest.getInstance("SHA-256");
            for (long i = 0; i < n; i++) {
                String line = run(randomCase());
                h.update((line + "\n").getBytes(StandardCharsets.UTF_8));
                if (print) {
                    out.write(line);
                    out.newLine();
                }
            }
            StringBuilder hex = new StringBuilder();
            for (byte x : h.digest()) {
                hex.append(String.format("%02x", x));
            }
            out.write("cases " + n + " seed " + args[2] + " sha256 " + hex);
            out.newLine();
        } else if (args.length == 2 && args[0].equals("lines")) {
            BufferedReader in = args[1].equals("-")
                ? new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8))
                : new BufferedReader(new FileReader(args[1], StandardCharsets.UTF_8));
            for (String line; (line = in.readLine()) != null; ) {
                if (line.isBlank() || line.startsWith("#")) {
                    continue;
                }
                out.write(run(line));
                out.newLine();
            }
        } else {
            System.err.println("usage: Harness lines FILE | random N SEED [--print]");
            System.exit(2);
        }
        out.flush();
    }
}
