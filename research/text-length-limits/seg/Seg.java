// Java: BreakIterator.getCharacterInstance() (arg "bi") or regex \X (arg "x").
import java.io.*; import java.text.BreakIterator; import java.util.regex.*;
public class Seg { public static void main(String[] a) throws Exception {
  boolean x = a.length > 0 && a[0].equals("x"); Pattern p = Pattern.compile("\\X");
  BufferedReader r = new BufferedReader(new InputStreamReader(System.in)); StringBuilder out = new StringBuilder(); String line;
  while ((line = r.readLine()) != null) { line = line.trim(); if (line.isEmpty()) continue;
    StringBuilder sb = new StringBuilder(); for (String h : line.split(" ")) sb.appendCodePoint(Integer.parseInt(h, 16));
    String s = sb.toString(); StringBuilder o = new StringBuilder();
    if (x) { Matcher m = p.matcher(s); while (m.find()) { if (o.length() > 0) o.append(' '); o.append(s.codePointCount(m.start(), m.end())); } }
    else { BreakIterator b = BreakIterator.getCharacterInstance(); b.setText(s); int st = b.first();
      for (int e = b.next(); e != BreakIterator.DONE; st = e, e = b.next()) { if (o.length() > 0) o.append(' '); o.append(s.codePointCount(st, e)); } }
    out.append(o).append('\n'); }
  System.out.print(out); } }
