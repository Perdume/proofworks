// datefmt oracle: Go time.Time.Format (the standard library of the Go line
// pinned in scripts/oracle-pins.env).
//
//	go run probe.go CONTEXTS PATTERNS > out.tsv
//
// Zones come from time.LoadLocation (the system tz database); the instant
// keeps its nanoseconds. Go layouts have no locale and Format never fails.
package main

import (
	"bufio"
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"
)

func unesc(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		if s[i] == '\\' && i+1 < len(s) {
			i++
			switch s[i] {
			case 't':
				b.WriteByte('\t')
			case 'n':
				b.WriteByte('\n')
			case 'r':
				b.WriteByte('\r')
			default:
				b.WriteByte(s[i])
			}
			continue
		}
		b.WriteByte(s[i])
	}
	return b.String()
}

func esc(s string) string {
	return strings.NewReplacer("\\", "\\\\", "\t", "\\t", "\n", "\\n", "\r", "\\r").Replace(s)
}

func lines(path string) []string {
	data, err := os.ReadFile(path)
	if err != nil {
		panic(err)
	}
	var out []string
	for _, l := range strings.Split(string(data), "\n") {
		if l != "" {
			out = append(out, l)
		}
	}
	return out
}

func main() {
	var times []time.Time
	for _, l := range lines(os.Args[1]) {
		f := strings.Split(l, "\t")
		sec, _ := strconv.ParseInt(f[1], 10, 64)
		ns, _ := strconv.ParseInt(f[2], 10, 64)
		loc, err := time.LoadLocation(f[3])
		if err != nil {
			panic(err)
		}
		times = append(times, time.Unix(sec, ns).In(loc))
	}
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	for _, l := range lines(os.Args[2]) {
		p := unesc(l)
		fields := make([]string, len(times))
		for i, t := range times {
			fields[i] = esc(t.Format(p))
		}
		fmt.Fprintln(w, strings.Join(fields, "\t"))
	}
}
