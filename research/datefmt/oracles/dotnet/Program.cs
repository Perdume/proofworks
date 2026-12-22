// datefmt oracle: .NET custom and standard date and time format strings.
//
//   dotnet run -c Release -- CONTEXTS PATTERNS > out.tsv
//
// The instant (FromUnixTimeSeconds + ticks, so nanoseconds are truncated to
// the 100 ns tick) is converted to the context's zone with TimeZoneInfo (IANA
// ids, the system tz database) and printed with DateTimeOffset.ToString
// (pattern, culture): CultureInfo "en", "en-US" or "en-GB" (system ICU). A
// FormatException is "!ERR format" (or "!ERR pattern" when every context
// throws); the one-line versions file is written by record.sh.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;

static class Probe
{
    static string Unesc(string s)
    {
        var b = new StringBuilder();
        for (int i = 0; i < s.Length; i++)
        {
            if (s[i] == '\\' && i + 1 < s.Length)
            {
                i++;
                b.Append(s[i] switch { 't' => '\t', 'n' => '\n', 'r' => '\r', var c => c });
            }
            else b.Append(s[i]);
        }
        return b.ToString();
    }

    static string Esc(string s) => s.Replace("\\", "\\\\").Replace("\t", "\\t").Replace("\n", "\\n").Replace("\r", "\\r");

    static IEnumerable<string> Lines(string path) => File.ReadAllText(path, Encoding.UTF8).Split('\n').Where(l => l.Length > 0);

    // The long date of en-GB (D, f and F) follows the system's ICU: "dddd d MMMM yyyy" with ICU 74 (Ubuntu
    // 24.04), "dddd, d MMMM yyyy" with ICU 78 (Ubuntu 26.04). The record has the first on either.
    static CultureInfo Culture(string name)
    {
        var c = (CultureInfo)CultureInfo.GetCultureInfo(name).Clone();
        if (name == "en-GB") c.DateTimeFormat.LongDatePattern = "dddd d MMMM yyyy";
        return c;
    }

    static int Main(string[] args)
    {
        if (args.Length == 1 && args[0] == "--version")
        {
            Console.WriteLine($".NET {Environment.Version}");
            return 0;
        }
        var cultures = new[] { "en", "en-US", "en-GB" }.ToDictionary(n => n, Culture);
        var ctx = new List<(DateTimeOffset t, CultureInfo c)>();
        foreach (var l in Lines(args[0]))
        {
            var f = l.Split('\t');
            var utc = DateTimeOffset.FromUnixTimeSeconds(long.Parse(f[1])).AddTicks(long.Parse(f[2]) / 100);
            var tz = TimeZoneInfo.FindSystemTimeZoneById(f[3]);
            ctx.Add((TimeZoneInfo.ConvertTime(utc, tz), cultures[f[4]]));
        }
        var stdout = new StreamWriter(Console.OpenStandardOutput(), new UTF8Encoding(false));
        foreach (var line in Lines(args[1]))
        {
            var p = Unesc(line);
            var fields = new List<string>();
            int errs = 0;
            foreach (var (t, c) in ctx)
            {
                try { fields.Add(Esc(t.ToString(p, c))); }
                catch (FormatException) { errs++; fields.Add("!ERR format"); }
            }
            stdout.Write(errs == ctx.Count ? "!ERR pattern" : string.Join("\t", fields));
            stdout.Write('\n');
        }
        stdout.Flush();
        return 0;
    }
}
