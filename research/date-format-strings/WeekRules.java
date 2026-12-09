// Which datefmt locale (-l en or -l en-GB) reproduces java.time's week fields
// in the default locales servers and developer machines commonly run with.
// Run: java WeekRules.java   (record.sh writes weekfields.txt)
import java.time.LocalDate;
import java.time.format.DateTimeFormatter;
import java.util.Locale;

public class WeekRules {
    public static void main(String[] args) {
        String[] tags = {"en", "en-US", "en-GB", "ko-KR", "ja-JP", "zh-CN", "zh-TW", "de-DE",
                         "fr-FR", "es-ES", "pt-BR", "ru-RU", "en-IN", "en-AU", "und"};
        LocalDate[] days = {LocalDate.of(2025, 12, 28), LocalDate.of(2025, 12, 29), LocalDate.of(2027, 1, 1)};
        System.out.println("# locale\tfirst day\tminimal days\tYYYY-MM-dd on 2025-12-28, 2025-12-29, 2027-01-01\t"
                + "java " + System.getProperty("java.version"));
        for (String tag : tags) {
            Locale l = Locale.forLanguageTag(tag);
            java.time.temporal.WeekFields w = java.time.temporal.WeekFields.of(l);
            DateTimeFormatter f = DateTimeFormatter.ofPattern("YYYY-MM-dd", l);
            StringBuilder sb = new StringBuilder();
            for (LocalDate d : days) sb.append(sb.length() == 0 ? "" : " ").append(f.format(d));
            System.out.println(tag + "\t" + w.getFirstDayOfWeek() + "\t" + w.getMinimalDaysInFirstWeek() + "\t" + sb);
        }
    }
}
