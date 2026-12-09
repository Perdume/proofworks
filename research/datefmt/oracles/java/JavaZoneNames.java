// datefmt zone-name oracle: the names java.time DateTimeFormatter and
// java.text.SimpleDateFormat print for each zone in ZONES, at a January and
// a July instant of 2025, per locale.
//
//   java JavaZoneNames ZONES > names.tsv
//
// Output lines: zone, locale, UTC offset in seconds, "<dialect> <token>", name.
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.text.SimpleDateFormat;
import java.time.*;
import java.time.format.DateTimeFormatter;
import java.util.*;

public class JavaZoneNames {
    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), false, "UTF-8");
        String[] locales = {"en", "en-US", "en-GB"};
        long[] at = {Instant.parse("2025-01-15T12:00:00Z").getEpochSecond(), Instant.parse("2025-07-15T12:00:00Z").getEpochSecond()};
        for (String zone : Files.readAllLines(Paths.get(a[0]), StandardCharsets.UTF_8)) {
            if (zone.isEmpty()) continue;
            ZoneId id = ZoneId.of(zone);
            for (String loc : locales) {
                Locale l = Locale.forLanguageTag(loc);
                for (long s : at) {
                    ZonedDateTime z = Instant.ofEpochSecond(s).atZone(id);
                    int off = z.getOffset().getTotalSeconds();
                    for (String t : new String[] {"z", "zzzz", "v", "vvvv"})
                        out.println(zone + "\t" + loc + "\t" + off + "\tjava " + t + "\t" + DateTimeFormatter.ofPattern(t, l).format(z));
                    for (String t : new String[] {"z", "zzzz"}) {
                        SimpleDateFormat f = new SimpleDateFormat(t, l);
                        f.setTimeZone(java.util.TimeZone.getTimeZone(zone));
                        out.println(zone + "\t" + loc + "\t" + off + "\tsdf " + t + "\t" + f.format(new Date(s * 1000)));
                    }
                }
            }
        }
        out.flush();
    }
}
