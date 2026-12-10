// How deep Go's encoding/json reads nested arrays and objects.
//
// Writes n_go.tsv in the current directory. Run with: go run nesting_go.go
// The documents and the rows are those of nesting_py.py.
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"strings"
)

var shapes = []string{"arrays", "arrays-empty", "objects", "array-first", "object-first"}
var depths = []int{1, 129, 1000, 5000, 9997, 9998, 9999, 10000, 10001, 10002}

const searchTo = 1 << 20

func document(shape string, depth int) string {
	isArray := func(level int) bool {
		switch shape {
		case "arrays", "arrays-empty":
			return true
		case "objects":
			return false
		}
		return (level%2 == 0) == (shape == "array-first")
	}
	var b strings.Builder
	for level := 0; level < depth; level++ {
		if isArray(level) {
			b.WriteString("[")
		} else {
			b.WriteString(`{"a":`)
		}
	}
	if shape != "arrays-empty" {
		b.WriteString("1")
	}
	for level := depth - 1; level >= 0; level-- {
		if isArray(level) {
			b.WriteString("]")
		} else {
			b.WriteString("}")
		}
	}
	return b.String()
}

func fnv1a(s string) uint32 {
	h := uint32(0x811C9DC5)
	for i := 0; i < len(s); i++ {
		h = (h ^ uint32(s[i])) * 0x01000193
	}
	return h
}

// reads reports whether Unmarshal takes the document. The only refusal these
// documents can meet is the nesting limit; anything else stops the probe.
func reads(doc string) bool {
	var v interface{}
	err := json.Unmarshal([]byte(doc), &v)
	if err == nil {
		return true
	}
	if !strings.Contains(err.Error(), "exceeded max depth") {
		panic(err)
	}
	return false
}

func main() {
	var out strings.Builder
	rows := 0
	for _, shape := range shapes {
		for _, depth := range depths {
			doc := document(shape, depth)
			answer := "refused"
			if reads(doc) {
				answer = "read"
			}
			fmt.Fprintf(&out, "point\t%s\t%d\t%d\t%08x\t%s\n", shape, depth, len(doc), fnv1a(doc), answer)
			rows++
		}
	}
	for _, shape := range shapes {
		// The deepest document first: if that one is read, there is no limit to find.
		lo, hi, mid := 1, searchTo+1, searchTo
		for lo < hi {
			if reads(document(shape, mid)) {
				lo = mid + 1
			} else {
				hi = mid
			}
			mid = (lo + hi) / 2
		}
		limit := "none"
		if lo <= searchTo {
			limit = fmt.Sprint(lo)
		}
		fmt.Fprintf(&out, "limit\t%s\t%s\n", shape, limit)
		rows++
	}
	if err := os.WriteFile("n_go.tsv", []byte(out.String()), 0644); err != nil {
		panic(err)
	}
	fmt.Println("go nesting done:", rows, "rows")
}
