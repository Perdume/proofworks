// What Go's encoding/json makes of bytes that are not plain UTF-8 text.
//
//	go run research/proofkit/json-readers/encoding.go
package main

import (
	"encoding/json"
	"fmt"
	"runtime"
)

func main() {
	cases := []struct {
		name     string
		document string
	}{
		{"a wrong byte inside a string", "[\"a\xffb\"]"},
		{"a truncated sequence inside a string", "[\"a\xe2\x82\"]"},
		{"a wrong byte outside a string", "[1,\xff2]"},
		{"a byte order mark", "\xef\xbb\xbf{\"a\":1}"},
	}
	for _, c := range cases {
		var v any
		if err := json.Unmarshal([]byte(c.document), &v); err != nil {
			fmt.Printf("%s json.Unmarshal: %s: refuses (%v)\n", runtime.Version(), c.name, err)
		} else {
			fmt.Printf("%s json.Unmarshal: %s: reads %q\n", runtime.Version(), c.name, fmt.Sprint(v))
		}
	}
}
