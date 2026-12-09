// datefmt zone-name oracle for ICU4J (see JavaZoneNames).
//
//   java -cp icu4j.jar:. IcuZoneNames ZONES > names.tsv
//
// ICU prints generic names (v, vvvv) in a partial-location form, "EET
// (Egypt)", while the zone's offset differs from its metazone's reference
// zone. For each zone and locale the oracle also prints the reference zone
// ("icu golden" rows, offset column 0) and, at the first noon of 2024-2037
// where the offsets differ, the partial names ("icu v partial", "icu vvvv
// partial").
import com.ibm.icu.text.SimpleDateFormat;
import com.ibm.icu.text.TimeZoneNames;
import com.ibm.icu.util.TimeZone;
import com.ibm.icu.util.ULocale;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.util.*;

public class IcuZoneNames {
    public static void main(String[] a) throws Exception {
        PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), false, "UTF-8");
        String[] locales = {"en", "en-US", "en-GB"};
        long[] at = {1736942400L, 1752580800L}; // 2025-01-15T12:00Z, 2025-07-15T12:00Z
        for (String zone : Files.readAllLines(Paths.get(a[0]), StandardCharsets.UTF_8)) {
            if (zone.isEmpty()) continue;
            TimeZone tz = TimeZone.getTimeZone(zone);
            for (String loc : locales) {
                ULocale l = ULocale.forLanguageTag(loc);
                TimeZoneNames tzn = TimeZoneNames.getInstance(l);
                String mz = tzn.getMetaZoneID(zone, 1752580800000L);
                String region = l.getCountry().isEmpty() ? ULocale.addLikelySubtags(l).getCountry() : l.getCountry();
                String golden = mz == null ? null : tzn.getReferenceZoneID(mz, region);
                if (golden != null && !golden.equals(zone)) {
                    out.println(zone + "\t" + loc + "\t0\ticu golden\t" + golden);
                    TimeZone g = TimeZone.getTimeZone(golden);
                    for (long d = 1704110400L; d < 2145960000L; d += 86400) {
                        if (tz.getOffset(d * 1000) != g.getOffset(d * 1000)) {
                            int off = tz.getOffset(d * 1000) / 1000;
                            for (String t : new String[] {"v", "vvvv"}) {
                                SimpleDateFormat f = new SimpleDateFormat(t, l);
                                f.setTimeZone(tz);
                                out.println(zone + "\t" + loc + "\t" + off + "\ticu " + t + " partial\t" + f.format(new Date(d * 1000)));
                            }
                            break;
                        }
                    }
                }
                for (long s : at) {
                    int off = tz.getOffset(s * 1000) / 1000;
                    for (String t : new String[] {"z", "zzzz", "v", "vvvv", "V", "VVV", "VVVV"}) {
                        SimpleDateFormat f = new SimpleDateFormat(t, l);
                        f.setTimeZone(tz);
                        out.println(zone + "\t" + loc + "\t" + off + "\ticu " + t + "\t" + f.format(new Date(s * 1000)));
                    }
                }
            }
        }
        out.flush();
    }
}
