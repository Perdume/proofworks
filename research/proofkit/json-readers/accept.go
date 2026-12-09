// Go's column of accept.py: for every line of hex on standard input, 1 when
// json.Unmarshal reads the bytes into `any`, 0 when it returns an error.
package main

import (
	"bufio"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
)

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<26)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for in.Scan() {
		doc, err := hex.DecodeString(in.Text())
		if err != nil {
			panic(err)
		}
		var v any
		if json.Unmarshal(doc, &v) == nil {
			fmt.Fprintln(out, 1)
		} else {
			fmt.Fprintln(out, 0)
		}
	}
}
