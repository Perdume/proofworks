// Go encoding/base64 decoders over the corpus. Usage: go run . CORPUS OUTDIR
package main

import (
	"bufio"
	"encoding/base64"
	"encoding/hex"
	"fmt"
	"os"
	"runtime"
)

func main() {
	f, err := os.Open(os.Args[1])
	if err != nil {
		panic(err)
	}
	var cases [][]byte
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		b, err := hex.DecodeString(sc.Text())
		if err != nil {
			panic(err)
		}
		cases = append(cases, b)
	}
	encs := []struct {
		name string
		enc  *base64.Encoding
	}{
		{"go-std", base64.StdEncoding},
		{"go-std-strict", base64.StdEncoding.Strict()},
		{"go-rawstd", base64.RawStdEncoding},
		{"go-rawstd-strict", base64.RawStdEncoding.Strict()},
		{"go-url", base64.URLEncoding},
		{"go-url-strict", base64.URLEncoding.Strict()},
		{"go-rawurl", base64.RawURLEncoding},
		{"go-rawurl-strict", base64.RawURLEncoding.Strict()},
	}
	for _, e := range encs {
		out, err := os.Create(os.Args[2] + "/" + e.name + ".txt")
		if err != nil {
			panic(err)
		}
		w := bufio.NewWriter(out)
		for _, c := range cases {
			d, err := e.enc.DecodeString(string(c))
			if err != nil {
				w.WriteString("E\n")
			} else {
				w.WriteString(hex.EncodeToString(d) + "\n")
			}
		}
		w.Flush()
		out.Close()
	}
	fmt.Fprintln(os.Stderr, "go", runtime.Version())
}
