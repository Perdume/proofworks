// Go-side globbing. Reads JOBS.jsonl, prints one JSON line per (impl, job).
//
//	go-glob-harness JOBS.jsonl > out_go.jsonl
//
// doublestar v4 (Glob over os.DirFS of the laid-out tree: default options, and
// WithNoHidden, its documented shell-like treatment of dotfiles) and
// path/filepath.Glob from the standard library.
package main

import (
	"bufio"
	"encoding/json"
	"fmt"
	"os"
	"path/filepath"
	"strings"

	"github.com/bmatcuk/doublestar/v4"
)

type job struct {
	ID   string `json:"id"`
	Root string `json:"root"`
	Word string `json:"word"`
}

type result struct {
	ID    string   `json:"id"`
	Impl  string   `json:"impl"`
	Out   []string `json:"out"`
	Error string   `json:"error,omitempty"`
}

func main() {
	f, err := os.Open(os.Args[1])
	if err != nil {
		panic(err)
	}
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<26)
	w := bufio.NewWriter(os.Stdout)
	enc := json.NewEncoder(w)
	for sc.Scan() {
		var j job
		if err := json.Unmarshal(sc.Bytes(), &j); err != nil {
			panic(err)
		}
		r := result{ID: j.ID, Impl: "doublestar", Out: []string{}}
		if m, err := doublestar.Glob(os.DirFS(j.Root), j.Word); err != nil {
			r.Error = err.Error()
		} else {
			r.Out = append(r.Out, m...)
		}
		_ = enc.Encode(r)
		r = result{ID: j.ID, Impl: "doublestar WithNoHidden", Out: []string{}}
		if m, err := doublestar.Glob(os.DirFS(j.Root), j.Word, doublestar.WithNoHidden()); err != nil {
			r.Error = err.Error()
		} else {
			r.Out = append(r.Out, m...)
		}
		_ = enc.Encode(r)
		r = result{ID: j.ID, Impl: "go filepath.Glob", Out: []string{}}
		if m, err := filepath.Glob(filepath.Join(j.Root, j.Word)); err != nil {
			r.Error = err.Error()
		} else {
			for _, p := range m {
				r.Out = append(r.Out, strings.TrimPrefix(p, j.Root+string(os.PathSeparator)))
			}
		}
		_ = enc.Encode(r)
	}
	if err := sc.Err(); err != nil {
		fmt.Fprintln(os.Stderr, err)
		os.Exit(1)
	}
	_ = w.Flush()
}
