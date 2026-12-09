// The go command's reading of go.mod and go.sum files: the oracle for
// lockdiff's Go parsers.
//
//	go run . inventory OUT_DIR < list   (each line: "<ident>\t<gomod|gosum>\t<file>")
//
// go.mod: `go mod edit -json FILE`, the go command's own strict parser
// (golang.org/x/mod/modfile.Parse plus its checks). go.sum: readGoSum and the
// hash choice of haveModSumLocked, copied below from Go 1.24.7
// (src/cmd/go/internal/modfetch/fetch.go, BSD license, see the comment
// there), with base.Fatalf turned into an error.
//
// Writes OUT_DIR/<ident>.tsv in the columns of ../cargo/inventory.py:
//
//	name  version  source  hosts  hashes  flags
//
// go.mod: one line per require (source registry; local or replaced when a
// replace directive applies: the version-specific one first, then the
// path-wide one, as modload.Replacement does), plus `go` and `toolchain` as
// packages; `!direct` lines for the requires without `// indirect` and for
// go and toolchain. go.sum: one line per module version, hashes
// `zip=...` and `go.mod=...` (the hashes the go command may accept: those up
// to the first h1: one), flag `metadata` when there is no zip hash. A file
// the go command refuses is the single line `!error`.
package main

import (
	"bufio"
	"bytes"
	"encoding/json"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"sort"
	"strings"
)

type modVersion struct{ Path, Version string }

type goModJSON struct {
	Go        string
	Toolchain string
	Require   []struct {
		Path     string
		Version  string
		Indirect bool
	}
	Replace []struct{ Old, New modVersion }
}

func gomod(file string) string {
	out, err := exec.Command("go", "mod", "edit", "-json", file).Output()
	if err != nil {
		return "!error\n"
	}
	var m goModJSON
	if err := json.Unmarshal(out, &m); err != nil {
		return "!error\n"
	}
	replace := map[modVersion]modVersion{}
	for _, r := range m.Replace {
		replace[r.Old] = r.New
	}
	var rows, direct []string
	for _, r := range m.Require {
		src := "registry"
		rep, ok := replace[modVersion{r.Path, r.Version}]
		if !ok {
			rep, ok = replace[modVersion{Path: r.Path}]
		}
		if ok {
			if rep.Version == "" {
				src = "local"
			} else {
				src = "replaced"
			}
		}
		rows = append(rows, strings.Join([]string{r.Path, r.Version, src, "", "", ""}, "\t"))
		if !r.Indirect {
			direct = append(direct, "!direct\t"+r.Path+"\t"+r.Version)
		}
	}
	for _, p := range []struct{ name, v string }{{"go", m.Go}, {"toolchain", m.Toolchain}} {
		if p.v != "" {
			rows = append(rows, strings.Join([]string{p.name, p.v, "registry", "", "", ""}, "\t"))
			direct = append(direct, "!direct\t"+p.name+"\t"+p.v)
		}
	}
	return lines(rows, direct)
}

func lines(rows, direct []string) string {
	sort.Strings(rows)
	sort.Strings(direct)
	var b strings.Builder
	seen := map[string]bool{}
	for _, r := range append(rows, direct...) {
		if strings.HasPrefix(r, "!") && seen[r] {
			continue
		}
		seen[r] = true
		b.WriteString(r + "\n")
	}
	return b.String()
}

// emptyGoModHash is the hash of a 1-file tree containing a 0-length go.mod.
// A bug caused us to write these into go.sum files for non-modules.
// We detect and remove them.
const emptyGoModHash = "h1:G7mAYYxgmS0lVkHyy2hEOLQCFB0DlQFTMLWggykrydY="

// readGoSum parses data, which is the content of file,
// and adds it to goSum.m. The goSum lock must be held.
func readGoSum(dst map[modVersion][]string, file string, data []byte) error {
	lineno := 0
	for len(data) > 0 {
		var line []byte
		lineno++
		i := bytes.IndexByte(data, '\n')
		if i < 0 {
			line, data = data, nil
		} else {
			line, data = data[:i], data[i+1:]
		}
		f := strings.Fields(string(line))
		if len(f) == 0 {
			// blank line; skip it
			continue
		}
		if len(f) != 3 {
			return fmt.Errorf("malformed go.sum:\n%s:%d: wrong number of fields %v\n", file, lineno, len(f))
		}
		if f[2] == emptyGoModHash {
			// Old bug; drop it.
			continue
		}
		mod := modVersion{Path: f[0], Version: f[1]}
		dst[mod] = append(dst[mod], f[2])
	}
	return nil
}

// accepted: the hashes haveModSumLocked may match before it stops at the
// first h1: hash, without repeats.
func accepted(hs []string) []string {
	var out []string
	for _, h := range hs {
		dup := false
		for _, o := range out {
			dup = dup || o == h
		}
		if !dup {
			out = append(out, h)
		}
		if strings.HasPrefix(h, "h1:") {
			break
		}
	}
	return out
}

func gosum(file string) string {
	data, err := os.ReadFile(file)
	if err != nil {
		return "!error\n"
	}
	m := map[modVersion][]string{}
	if err := readGoSum(m, file, data); err != nil {
		return "!error\n"
	}
	type sums struct{ zip, mod []string }
	all := map[modVersion]*sums{}
	for k, hs := range m {
		v, isMod := strings.CutSuffix(k.Version, "/go.mod")
		key := modVersion{k.Path, v}
		if all[key] == nil {
			all[key] = &sums{}
		}
		if isMod {
			all[key].mod = hs
		} else {
			all[key].zip = hs
		}
	}
	var rows []string
	for k, s := range all {
		var hashes []string
		for _, h := range accepted(s.zip) {
			hashes = append(hashes, "zip="+h)
		}
		for _, h := range accepted(s.mod) {
			hashes = append(hashes, "go.mod="+h)
		}
		sort.Strings(hashes)
		flags := ""
		if len(s.zip) == 0 {
			flags = "metadata"
		}
		rows = append(rows, strings.Join([]string{k.Path, k.Version, "registry", "", strings.Join(hashes, " "), flags}, "\t"))
	}
	return lines(rows, nil)
}

func inventory(out string) {
	if err := os.MkdirAll(out, 0o755); err != nil {
		panic(err)
	}
	sc := bufio.NewScanner(os.Stdin)
	for sc.Scan() {
		f := strings.Split(sc.Text(), "\t")
		if len(f) != 3 {
			continue
		}
		var text string
		if f[1] == "gomod" {
			text = gomod(f[2])
		} else {
			text = gosum(f[2])
		}
		if err := os.WriteFile(filepath.Join(out, f[0]+".tsv"), []byte(text), 0o644); err != nil {
			panic(err)
		}
	}
}
