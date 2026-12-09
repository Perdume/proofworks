// Real-Go oracle for floatproof's model of Go's uscale printing and parsing.
// Built and run by ../run_go.sh with GOTOOLCHAIN pinned (go1.27.5).
//
//	gouscale check     stdin lines, each checked against the real strconv:
//	                     f <f64|f32> <bits hex> <digits>e<exp>        FormatFloat(x, 'e', -1, w)
//	                     p <f64|f32> <d> <p> <bits hex>[ range]        ParseFloat("<d>e<p>", w)
//	gouscale f32all    every positive finite f32: FormatFloat(x, 'e', -1, 32)
//	                   reduced to digits and exponent, FNV-1a 64 per 2^24 patterns
//	                   (128 lines "chunk hash"), and ParseFloat of each output
//	                   must give x back
package main

import (
	"bufio"
	"errors"
	"fmt"
	"math"
	"os"
	"runtime"
	"strconv"
	"strings"
	"sync"
)

// digits turns FormatFloat's 'e' output ("d.ddde±xx") into digits and a
// decimal exponent with no trailing zeros, the form floatproof prints.
func digits(s string) (uint64, int) {
	mant, exp, _ := strings.Cut(s, "e")
	e, err := strconv.Atoi(exp)
	if err != nil {
		panic(s)
	}
	int_, frac, _ := strings.Cut(mant, ".")
	all := int_ + frac
	e -= len(frac)
	d, err := strconv.ParseUint(all, 10, 64)
	if err != nil {
		panic(s)
	}
	for d != 0 && d%10 == 0 {
		d /= 10
		e++
	}
	return d, e
}

func format(w string, bits uint64) string {
	if w == "f32" {
		return strconv.FormatFloat(float64(math.Float32frombits(uint32(bits))), 'e', -1, 32)
	}
	return strconv.FormatFloat(math.Float64frombits(bits), 'e', -1, 64)
}

func check() int {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	bad, n := 0, 0
	for in.Scan() {
		f := strings.Fields(in.Text())
		if len(f) == 0 || f[0] == "#" {
			continue
		}
		n++
		switch f[0] {
		case "f":
			bits, _ := strconv.ParseUint(f[2], 16, 64)
			d, e := digits(format(f[1], bits))
			got := fmt.Sprintf("%de%d", d, e)
			if got != f[3] {
				bad++
				if bad <= 10 {
					fmt.Printf("MISMATCH format %s %s: Go %s model %s\n", f[1], f[2], got, f[3])
				}
			}
		case "p":
			size := 64
			if f[1] == "f32" {
				size = 32
			}
			x, err := strconv.ParseFloat(f[2]+"e"+f[3], size)
			var bits uint64
			if size == 32 {
				bits = uint64(math.Float32bits(float32(x)))
			} else {
				bits = math.Float64bits(x)
			}
			got := strconv.FormatUint(bits, 16)
			if errors.Is(err, strconv.ErrRange) {
				got += " range"
			} else if err != nil {
				got += " " + err.Error()
			}
			want := strings.Join(f[4:], " ")
			if got != want {
				bad++
				if bad <= 10 {
					fmt.Printf("MISMATCH parse %s %se%s: Go %s model %s\n", f[1], f[2], f[3], got, want)
				}
			}
		default:
			panic(in.Text())
		}
	}
	fmt.Printf("%s: %d lines, %d mismatches\n", runtime.Version(), n, bad)
	if bad != 0 {
		return 1
	}
	return 0
}

func f32all() int {
	const chunks = 128
	sums := make([]uint64, chunks)
	bad := make([]int, chunks)
	var wg sync.WaitGroup
	next := make(chan int, chunks)
	for c := 0; c < chunks; c++ {
		next <- c
	}
	close(next)
	for t := 0; t < runtime.NumCPU(); t++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			buf := make([]byte, 0, 64)
			for c := range next {
				h := uint64(14695981039346656037)
				for low := uint32(0); low < 1<<24; low++ {
					bits := uint32(c)<<24 | low
					if bits == 0 || bits >= 0x7f800000 {
						continue
					}
					s := strconv.FormatFloat(float64(math.Float32frombits(bits)), 'e', -1, 32)
					y, err := strconv.ParseFloat(s, 32)
					if err != nil || math.Float32bits(float32(y)) != bits {
						bad[c]++
					}
					d, e := digits(s)
					buf = strconv.AppendUint(buf[:0], d, 10)
					buf = append(buf, 'e')
					buf = strconv.AppendInt(buf, int64(e), 10)
					buf = append(buf, '\n')
					for _, b := range buf {
						h ^= uint64(b)
						h *= 1099511628211
					}
				}
				sums[c] = h
			}
		}()
	}
	wg.Wait()
	total := 0
	for c := 0; c < chunks; c++ {
		fmt.Printf("%d %016x\n", c, sums[c])
		total += bad[c]
	}
	fmt.Fprintf(os.Stderr, "%s: f32 read-back failures: %d\n", runtime.Version(), total)
	if total != 0 {
		return 1
	}
	return 0
}

func main() {
	if len(os.Args) < 2 {
		fmt.Fprintln(os.Stderr, "usage: gouscale check|f32all")
		os.Exit(2)
	}
	switch os.Args[1] {
	case "check":
		os.Exit(check())
	case "f32all":
		os.Exit(f32all())
	}
	os.Exit(2)
}
