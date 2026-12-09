// The Go side of OP-10: runs the real time package on the cases that
// `fastdate gotime-model` runs through the Rust transcription, in the same
// output format, so the two can be compared line by line (boundaries) or by
// digest (random cases).
//
//	go run . lines FILE                 # one output line per case line
//	go run . random N SEED [--print]    # N generated cases; prints the SHA-256 of the output
//
// Case lines: "U sec nsec off" runs time.Unix(sec, nsec).In(loc) and prints
// Date, YearDay, Weekday, ISOWeek, Clock and Unix; "D y m d hh mi ss ns off"
// runs time.Date(y, m, d, hh, mi, ss, ns, loc) and prints Unix, Nanosecond and
// Date. off is "utc" (time.UTC) or a time.FixedZone offset in seconds.
package main

import (
	"bufio"
	"crypto/sha256"
	"fmt"
	"math"
	"os"
	"runtime"
	"strconv"
	"strings"
	"time"
)

const absoluteToUnix int64 = -9223372028741760000

type splitMix struct{ s uint64 }

func (r *splitMix) next() uint64 {
	r.s += 0x9E3779B97F4A7C15
	z := r.s
	z = (z ^ (z >> 30)) * 0xBF58476D1CE4E5B9
	z = (z ^ (z >> 27)) * 0x94D049BB133111EB
	return z ^ (z >> 31)
}

type zone struct {
	utc bool
	off int64
}

func (z zone) String() string {
	if z.utc {
		return "utc"
	}
	return strconv.FormatInt(z.off, 10)
}

func (z zone) loc() *time.Location {
	if z.utc {
		return time.UTC
	}
	return time.FixedZone("", int(z.off))
}

func runU(sec, nsec int64, z zone) string {
	t := time.Unix(sec, nsec).In(z.loc())
	y, m, d := t.Date()
	iy, iw := t.ISOWeek()
	hh, mi, ss := t.Clock()
	return fmt.Sprintf("U %d %d %s -> %d %d %d %d %d %d %d %d %d %d %d",
		sec, nsec, z, y, int(m), d, t.YearDay(), int(t.Weekday()), iy, iw, hh, mi, ss, t.Unix())
}

func runD(y, m, d, hh, mi, ss, ns int64, z zone) string {
	t := time.Date(int(y), time.Month(m), int(d), int(hh), int(mi), int(ss), int(ns), z.loc())
	y2, m2, d2 := t.Date()
	return fmt.Sprintf("D %d %d %d %d %d %d %d %s -> %d %d %d %d %d",
		y, m, d, hh, mi, ss, ns, z, t.Unix(), t.Nanosecond(), y2, int(m2), d2)
}

// randomCase mirrors random_case in crates/fastdate/src/bin/fastdate/gotime.rs.
func randomCase(r *splitMix, i uint64) string {
	a, b, c := r.next(), r.next(), r.next()
	z := zone{utc: true}
	switch (a >> 16) % 4 {
	case 1:
		z = zone{off: int64((c>>40)%100001) - 50000}
	case 2:
		z = zone{off: int64(c) >> 30}
	}
	if i%2 == 0 {
		var sec int64
		switch a % 8 {
		case 0, 1:
			sec = int64(b)
		case 2:
			sec = absoluteToUnix + (int64(b) >> 30)
		case 3:
			sec = math.MaxInt64 - int64(b>>31)
		case 4:
			sec = math.MinInt64 + int64(b>>31)
		case 5:
			sec = int64(b) >> 20
		case 6:
			sec = int64(b) >> 32
		default:
			sec = int64(b) >> 1
		}
		var nsec int64
		if (a>>8)%4 == 0 {
			nsec = int64(c) >> 20
		} else {
			nsec = int64(c % 1000000000)
		}
		return runU(sec, nsec, z)
	}
	var y int64
	switch a % 6 {
	case 0:
		y = int64(b) >> 24
	case 1:
		y = -292277022400 + (int64(b) >> 52)
	case 2:
		y = 292277026596 + (int64(b) >> 52)
	case 3:
		y = int64(b) >> 50
	case 4:
		y = int64(b)
	default:
		y = -292277022400 - int64(b>>55)
	}
	m, d, hh := 1+int64(c%12), 1+int64((c>>8)%31), int64((c>>16)%24)
	mi, ss, ns := int64((c>>24)%60), int64((c>>32)%60), int64(c>>40)
	if (a>>8)%8 == 0 {
		d = int64((c>>20)%1000) - 500
		hh = int64((c>>30)%100) - 50
		m = int64((c>>50)%40) - 20
	}
	return runD(y, m, d, hh, mi, ss, ns, z)
}

func parseZone(s string) (zone, error) {
	if s == "utc" {
		return zone{utc: true}, nil
	}
	v, err := strconv.ParseInt(s, 10, 64)
	return zone{off: v}, err
}

func runLine(line string) (string, error) {
	w := strings.Fields(line)
	n := make([]int64, len(w))
	for i := 1; i < len(w)-1; i++ {
		v, err := strconv.ParseInt(w[i], 10, 64)
		if err != nil {
			return "", err
		}
		n[i] = v
	}
	switch {
	case len(w) == 4 && w[0] == "U":
		z, err := parseZone(w[3])
		if err != nil {
			return "", err
		}
		return runU(n[1], n[2], z), nil
	case len(w) == 9 && w[0] == "D":
		z, err := parseZone(w[8])
		if err != nil {
			return "", err
		}
		return runD(n[1], n[2], n[3], n[4], n[5], n[6], n[7], z), nil
	}
	return "", fmt.Errorf("cannot parse %q", line)
}

func main() {
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	if len(os.Args) >= 3 && os.Args[1] == "lines" {
		f, err := os.Open(os.Args[2])
		if err != nil {
			fmt.Fprintln(os.Stderr, err)
			os.Exit(1)
		}
		sc := bufio.NewScanner(f)
		for sc.Scan() {
			line := sc.Text()
			if strings.TrimSpace(line) == "" || strings.HasPrefix(line, "#") {
				continue
			}
			res, err := runLine(line)
			if err != nil {
				fmt.Fprintln(os.Stderr, err)
				os.Exit(1)
			}
			fmt.Fprintln(out, res)
		}
		return
	}
	if len(os.Args) >= 4 && os.Args[1] == "random" {
		n, err1 := strconv.ParseUint(os.Args[2], 10, 64)
		seed, err2 := strconv.ParseUint(os.Args[3], 10, 64)
		if err1 != nil || err2 != nil {
			fmt.Fprintln(os.Stderr, "random N SEED")
			os.Exit(2)
		}
		print := len(os.Args) >= 5 && os.Args[4] == "--print"
		r := &splitMix{seed}
		h := sha256.New()
		for i := uint64(0); i < n; i++ {
			line := randomCase(r, i)
			h.Write([]byte(line))
			h.Write([]byte{'\n'})
			if print {
				fmt.Fprintln(out, line)
			}
		}
		fmt.Fprintf(out, "cases %d seed %d sha256 %x\n", n, seed, h.Sum(nil))
		fmt.Fprintf(os.Stderr, "harness: %s\n", runtime.Version())
		return
	}
	fmt.Fprintln(os.Stderr, "usage: harness lines FILE | random N SEED [--print]")
	os.Exit(2)
}
