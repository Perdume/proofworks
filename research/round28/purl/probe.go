// Package URL oracle: github.com/package-url/packageurl-go v0.1.7 (the clean,
// spec string-split implementation used by Syft/Grype). Reads a JSON array of
// purl strings from argv[1]; prints a JSON array of results
// {input, valid, canonical, type, namespace, name, version, qualifiers, subpath}.
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"unicode/utf8"

	"github.com/package-url/packageurl-go"
)

type Result struct {
	Input      string `json:"input"`
	Valid      bool   `json:"valid"`
	Canonical  string `json:"canonical"`
	Type       string `json:"type"`
	Namespace  string `json:"namespace"`
	Name       string `json:"name"`
	Version    string `json:"version"`
	Qualifiers string `json:"qualifiers"`
	Subpath    string `json:"subpath"`
	// Utf8Ok is false when any decoded component (incl. a qualifier value) is
	// not valid UTF-8. packageurl-go keeps raw bytes; our Rust port requires
	// UTF-8, so gen.py drops these (pathological) cases from the differential.
	Utf8Ok bool `json:"utf8_ok"`
}

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	var inputs []string
	if err := json.Unmarshal(data, &inputs); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	out := make([]Result, 0, len(inputs))
	for _, s := range inputs {
		p, err := packageurl.FromString(s)
		if err != nil {
			out = append(out, Result{Input: s, Valid: false})
			continue
		}
		utf8ok := utf8.ValidString(p.Namespace) && utf8.ValidString(p.Name) &&
			utf8.ValidString(p.Version) && utf8.ValidString(p.Subpath)
		for _, q := range p.Qualifiers {
			if !utf8.ValidString(q.Value) {
				utf8ok = false
			}
		}
		out = append(out, Result{
			Input:      s,
			Valid:      true,
			Canonical:  p.ToString(),
			Type:       p.Type,
			Namespace:  p.Namespace,
			Name:       p.Name,
			Version:    p.Version,
			Qualifiers: p.Qualifiers.String(),
			Subpath:    p.Subpath,
			Utf8Ok:     utf8ok,
		})
	}
	enc := json.NewEncoder(os.Stdout)
	enc.Encode(out)
}
