// Go oracle for crates/globdiff: path.Match, filepath.Match and the
// .dockerignore reading of BuildKit.
//
//	go run . < groups.jsonl > answers.jsonl
//
// Input: one JSON object per line, {"p": pattern, "f": [paths], "dir": tree}.
// Output: one line per input line, {"gopath": "01E..", "gofilepath": ..., "dockerignore": ...};
// per path '1' match, '0' no match, 'E' an error, '-' not recorded.
//
// gopath, gofilepath: path.Match(pattern, path) and filepath.Match(pattern, path).
//
// dockerignore: "dir" is a directory holding the group's paths as files and
// directories and a .dockerignore whose only line is the pattern (written by
// gen.py). It is read with moby/patternmatcher's ignorefile.ReadAll (as
// BuildKit's dockerui frontend reads it) and the directory is walked through
// tonistiigi/fsutil's FilterFS with those ExcludePatterns (as BuildKit's
// filesync sends the build context). A path is '1' when it is left out of the
// context, '0' when it is sent, 'E' when the walk fails (the pattern is
// rejected). Empty "dir": not recorded. Versions: go.mod (the ones BuildKit
// v0.35.1 pins).
package main

import (
	"bufio"
	"context"
	"encoding/json"
	"io/fs"
	"os"
	"path"
	"path/filepath"
	"strings"

	"github.com/moby/patternmatcher/ignorefile"
	"github.com/tonistiigi/fsutil"
)

type group struct {
	P   string   `json:"p"`
	F   []string `json:"f"`
	Dir string   `json:"dir"`
}

func one(m func(string, string) (bool, error), p string, f []string) string {
	var b strings.Builder
	for _, x := range f {
		ok, err := m(p, x)
		switch {
		case err != nil:
			b.WriteByte('E')
		case ok:
			b.WriteByte('1')
		default:
			b.WriteByte('0')
		}
	}
	return b.String()
}

// sent walks dir as BuildKit sends it and returns the paths sent (files and
// directories, slash-separated, relative), or an error.
func sent(dir string) (map[string]bool, error) {
	var excludes []string
	if f, err := os.Open(filepath.Join(dir, ".dockerignore")); err == nil {
		excludes, err = ignorefile.ReadAll(f)
		f.Close()
		if err != nil {
			return nil, err
		}
	}
	base, err := fsutil.NewFS(dir)
	if err != nil {
		return nil, err
	}
	filtered, err := fsutil.NewFilterFS(base, &fsutil.FilterOpt{ExcludePatterns: excludes})
	if err != nil {
		return nil, err
	}
	out := map[string]bool{}
	err = filtered.Walk(context.Background(), "", func(p string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		out[filepath.ToSlash(p)] = true
		return nil
	})
	if err != nil {
		return nil, err
	}
	return out, nil
}

// relOK: a path the tree can hold (gen.py's rel_ok): relative, without
// empty, `.` or `..` components.
func relOK(q string) bool {
	if q == "" || strings.HasPrefix(q, "/") {
		return false
	}
	for _, c := range strings.Split(q, "/") {
		if c == "" || c == "." || c == ".." {
			return false
		}
	}
	return true
}

func docker(g group) string {
	if g.Dir == "" {
		return strings.Repeat("-", len(g.F))
	}
	s, err := sent(g.Dir)
	var b strings.Builder
	for _, x := range g.F {
		q := strings.TrimSuffix(x, "/")
		switch {
		case !relOK(q):
			b.WriteByte('-')
		case err != nil:
			b.WriteByte('E')
		case s[q]:
			b.WriteByte('0')
		default:
			b.WriteByte('1')
		}
	}
	return b.String()
}

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<26)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	enc := json.NewEncoder(out)
	enc.SetEscapeHTML(false)
	for in.Scan() {
		var g group
		if err := json.Unmarshal(in.Bytes(), &g); err != nil {
			panic(err)
		}
		if err := enc.Encode(map[string]string{
			"gopath":       one(path.Match, g.P, g.F),
			"gofilepath":   one(filepath.Match, g.P, g.F),
			"dockerignore": docker(g),
		}); err != nil {
			panic(err)
		}
	}
	if err := in.Err(); err != nil {
		panic(err)
	}
}
