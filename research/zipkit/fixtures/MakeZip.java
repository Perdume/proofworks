// Java's java.util.zip writer: deflated entries get data descriptors (bit 3);
// with UTF-8 (the default) it sets bit 11, with MS949 it writes CP949 names
// and no flag (what Korean Windows tools do).
import java.io.*;
import java.nio.charset.Charset;
import java.util.zip.*;

public class MakeZip {
    public static void main(String[] a) throws Exception {
        Charset cs = Charset.forName(a[1]);
        try (ZipOutputStream z = new ZipOutputStream(new FileOutputStream(a[0]), cs)) {
            String[] names = {"보고서/", "보고서/2026년 매출 정리.xlsx", "회의록_최종.hwp", "readme.txt"};
            for (String n : names) {
                ZipEntry e = new ZipEntry(n);
                e.setTime(1767225600000L);
                z.putNextEntry(e);
                if (!n.endsWith("/")) z.write(("내용 " + n + " ").repeat(20).getBytes("UTF-8"));
                z.closeEntry();
            }
            if (a.length > 2) z.setComment(a[2]);
        }
    }
}
