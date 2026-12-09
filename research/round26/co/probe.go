// GitHub CODEOWNERS oracle: hmarr/codeowners v1.2.1 (the de-facto reference
// implementation of GitHub's CODEOWNERS algorithm). Reads a JSON array of
// suites from argv[1], prints "label\tpath\towners" (last-match-wins; owners
// comma-joined, empty if unowned).
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"strings"

	"github.com/hmarr/codeowners"
)

type Suite struct {
	Label string   `json:"label"`
	Text  string   `json:"text"`
	Paths []string `json:"paths"`
}

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	var suites []Suite
	if err := json.Unmarshal(data, &suites); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	var b strings.Builder
	for _, s := range suites {
		rs, err := codeowners.ParseFile(strings.NewReader(s.Text))
		if err != nil {
			fmt.Fprintf(os.Stderr, "PARSEERR %s: %v\n", s.Label, err)
			os.Exit(1)
		}
		for _, p := range s.Paths {
			r, _ := rs.Match(p)
			owners := ""
			if r != nil {
				parts := make([]string, 0, len(r.Owners))
				for _, o := range r.Owners {
					parts = append(parts, o.String())
				}
				owners = strings.Join(parts, ",")
			}
			b.WriteString(s.Label)
			b.WriteByte('\t')
			b.WriteString(p)
			b.WriteByte('\t')
			b.WriteString(owners)
			b.WriteByte('\n')
		}
	}
	fmt.Print(b.String())
}
