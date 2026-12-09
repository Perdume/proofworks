// Real Go net/url over the differential inputs.
// Output per input: Hostname() <TAB> Port()   (\E = url.Parse error)
package main

import (
	"bufio"
	"fmt"
	"net/url"
	"os"
	"runtime"
	"strconv"
	"strings"
	"unicode/utf8"
)

func esc(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); {
		r, n := utf8.DecodeRuneInString(s[i:])
		if r == utf8.RuneError && n <= 1 {
			fmt.Fprintf(&b, "\\x%02x", s[i])
			i++
			continue
		}
		switch {
		case r == '\\':
			b.WriteString("\\\\")
		case r == '\t':
			b.WriteString("\\t")
		case r == '\n':
			b.WriteString("\\n")
		case r == '\r':
			b.WriteString("\\r")
		case r < 0x20 || r == 0x7f || (r >= 0x80 && r <= 0x9f) || r == 0x2028 || r == 0x2029:
			fmt.Fprintf(&b, "\\u{%x}", r)
		default:
			b.WriteRune(r)
		}
		i += n
	}
	o := b.String()
	if strings.HasPrefix(o, "#") {
		o = "\\u{23}" + o[1:]
	}
	return o
}

func unesc(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); {
		if s[i] != '\\' {
			b.WriteByte(s[i])
			i++
			continue
		}
		switch s[i+1] {
		case 'u':
			j := strings.IndexByte(s[i:], '}') + i
			v, _ := strconv.ParseUint(s[i+3:j], 16, 32)
			b.WriteRune(rune(v))
			i = j + 1
			continue
		case '\\':
			b.WriteByte('\\')
		case 't':
			b.WriteByte('\t')
		case 'n':
			b.WriteByte('\n')
		case 'r':
			b.WriteByte('\r')
		}
		i += 2
	}
	return b.String()
}

func main() {
	in, _ := os.Open(os.Args[1])
	out, _ := os.Create(os.Args[2])
	w := bufio.NewWriter(out)
	defer out.Close()
	defer w.Flush()
	fmt.Fprintf(w, "# %s net/url Parse(input).Hostname() / .Port()\n", runtime.Version())
	sc := bufio.NewScanner(in)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		line := sc.Text()
		if line == "" || strings.HasPrefix(line, "#") {
			continue
		}
		s := unesc(strings.SplitN(line, "\t", 2)[0])
		u, err := url.Parse(s)
		if err != nil {
			fmt.Fprint(w, "\\E\t\\E\n")
			continue
		}
		fmt.Fprintf(w, "%s\t%s\n", esc(u.Hostname()), esc(u.Port()))
	}
}
