// Go's encoding/json on each document of cases.json (cases.py says how the
// values are written): json.Unmarshal, and one Decode call of a
// json.NewDecoder over the bytes, which is how an HTTP handler reads a
// request body. Writes b_go.tsv.
package main

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"math"
	"os"
	"sort"
	"strconv"
	"strings"
)

func text(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range s {
		switch {
		case r == '"' || r == '\\':
			b.WriteByte('\\')
			b.WriteRune(r)
		case r >= 0x20 && r < 0x7f:
			b.WriteRune(r)
		default:
			fmt.Fprintf(&b, "\\u{%X}", r)
		}
	}
	b.WriteByte('"')
	return b.String()
}

func render(v any) string {
	switch x := v.(type) {
	case nil:
		return "null"
	case bool:
		return strconv.FormatBool(x)
	case float64:
		switch {
		case math.IsNaN(x):
			return "NaN"
		case math.IsInf(x, 1):
			return "Infinity"
		case math.IsInf(x, -1):
			return "-Infinity"
		case x == 0:
			return "0"
		case x == math.Trunc(x) && math.Abs(x) < 1e21:
			return strconv.FormatFloat(x, 'f', 0, 64)
		}
		return strconv.FormatFloat(x, 'g', -1, 64)
	case string:
		return text(x)
	case []any:
		parts := make([]string, len(x))
		for i, e := range x {
			parts[i] = render(e)
		}
		return "[" + strings.Join(parts, ",") + "]"
	case map[string]any:
		keys := make([]string, 0, len(x))
		for k := range x {
			keys = append(keys, k)
		}
		sort.Strings(keys) // byte order of UTF-8 is code point order
		parts := make([]string, len(keys))
		for i, k := range keys {
			parts[i] = text(k) + ":" + render(x[k])
		}
		return "{" + strings.Join(parts, ",") + "}"
	}
	panic(fmt.Sprintf("unexpected %T", v))
}

type reader struct {
	name string
	read func([]byte) (any, error)
}

var readers = []reader{
	{"go-unmarshal", func(doc []byte) (any, error) {
		var v any
		err := json.Unmarshal(doc, &v)
		return v, err
	}},
	{"go-decoder", func(doc []byte) (any, error) {
		var v any
		err := json.NewDecoder(bytes.NewReader(doc)).Decode(&v)
		return v, err
	}},
}

func main() {
	raw, err := os.ReadFile("cases.json")
	if err != nil {
		panic(err)
	}
	var cases [][2]string
	if err := json.Unmarshal(raw, &cases); err != nil {
		panic(err)
	}
	var out strings.Builder
	out.WriteString("name\thex")
	for _, r := range readers {
		out.WriteString("\t" + r.name)
	}
	out.WriteString("\n")
	for _, c := range cases {
		doc, err := hex.DecodeString(c[1])
		if err != nil {
			panic(err)
		}
		out.WriteString(c[0] + "\t" + c[1])
		for _, r := range readers {
			if v, err := r.read(doc); err != nil {
				out.WriteString("\trefused")
			} else {
				out.WriteString("\t" + render(v))
			}
		}
		out.WriteString("\n")
	}
	if err := os.WriteFile("b_go.tsv", []byte(out.String()), 0o644); err != nil {
		panic(err)
	}
	fmt.Printf("go: %d documents\n", len(cases))
}
