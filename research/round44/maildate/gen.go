// Secondary cross-check for crates/maildate. Reads inputs.txt (one Date: value
// per line, written by gen.py) and prints, per line, Go net/mail.ParseDate's
// Unix result as "<index>\t<unix>" or "<index>\tERR".
//
// Go net/mail is NOT the gate oracle: it zeroes the RFC 5322 §4.3 named zones
// (EST/PDT/MST...), rejects a bogus day-of-week, and rejects "Z". It therefore
// only agrees with Python (the gold oracle) on numeric-offset dates with a
// valid day-of-week, which is what xcheck.py verifies.
//
// Run:  go run gen.go > go_out.tsv
package main

import (
	"bufio"
	"fmt"
	"net/mail"
	"os"
)

func main() {
	f, err := os.Open("inputs.txt")
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	defer f.Close()
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 0, 64*1024), 1024*1024)
	i := 0
	for sc.Scan() {
		line := sc.Text()
		t, err := mail.ParseDate(line)
		if err != nil {
			fmt.Printf("%d\tERR\n", i)
		} else {
			fmt.Printf("%d\t%d\n", i, t.Unix())
		}
		i++
	}
}
