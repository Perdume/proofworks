// Secondary cross-check for crates/base85 (Ascii85 encode). Reads enc_inputs.txt
// (one hex-encoded input per line, from gen.py) and prints "<hex>\t<ascii85>"
// using Go's encoding/ascii85 — which agrees with Python base64.a85encode (and
// therefore with crates/base85) on every encoding. (Go is NOT the gate oracle:
// its DECODER overflows silently on overlong groups, where Python/base85 are
// strict.)
//
// Run:  go run gen.go > go_enc.tsv   (then: python3 -I xcheck.py)
package main

import (
	"bufio"
	"encoding/ascii85"
	"encoding/hex"
	"fmt"
	"os"
)

func main() {
	f, err := os.Open("enc_inputs.txt")
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	defer f.Close()
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		h := sc.Text()
		b, err := hex.DecodeString(h)
		if err != nil {
			fmt.Fprintln(os.Stderr, "bad hex:", h)
			os.Exit(1)
		}
		d := make([]byte, ascii85.MaxEncodedLen(len(b)))
		n := ascii85.Encode(d, b)
		fmt.Printf("%s\t%s\n", h, string(d[:n]))
	}
}
