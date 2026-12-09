// Go net/http: Request.Cookies() on one Cookie header per input line (hex).
package main

import (
	"bufio"
	"encoding/hex"
	"encoding/json"
	"net/http"
	"os"
)

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	enc := json.NewEncoder(out)
	for in.Scan() {
		b, err := hex.DecodeString(in.Text())
		if err != nil {
			panic(err)
		}
		req := &http.Request{Header: http.Header{"Cookie": []string{string(b)}}}
		pairs := [][]any{}
		for _, c := range req.Cookies() {
			pairs = append(pairs, []any{hex.EncodeToString([]byte(c.Name)), hex.EncodeToString([]byte(c.Value))})
		}
		enc.Encode(map[string]any{"ok": pairs})
	}
}
