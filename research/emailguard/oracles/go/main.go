// Go oracle: net/mail.ParseAddress on each hex line of stdin.
// Output: {"a": "<hex of Address.Address>"} or {"r": 1, "e": "<error>"}.
package main

import (
	"bufio"
	"encoding/hex"
	"encoding/json"
	"net/mail"
	"os"
)

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<24)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	enc := json.NewEncoder(out)
	for in.Scan() {
		b, err := hex.DecodeString(in.Text())
		if err != nil {
			panic(err)
		}
		a, err := mail.ParseAddress(string(b))
		if err != nil {
			e := err.Error()
			if len(e) > 200 {
				e = e[:200]
			}
			enc.Encode(map[string]any{"r": 1, "e": e})
			continue
		}
		enc.Encode(map[string]any{"a": hex.EncodeToString([]byte(a.Address))})
	}
}
