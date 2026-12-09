// Replay oracle for the Go checks in crates/pathguard/src/idiom.rs. Each
// function is the check's code as the catalog shows it: Unix checks use
// path/filepath on this host, Windows checks use winpath (the toolchain's
// GOOS=windows filepath source, see ../extract) and path.Clean.
//
//	cd research/pathguard/go && go run ./extract && go run ./idioms
//
// writes ../../../crates/pathguard/tests/data/idioms-go.tsv.
package main

import (
	"bufio"
	"errors"
	"fmt"
	"os"
	"path"
	"path/filepath"
	"strings"

	"pathguardprobe/winpath"
)

const (
	base  = "/srv/app"
	wbase = `C:\srv\app`
)

var errBlocked = errors.New("blocked")

type check struct {
	id, os string
	fn     func(base, p string) (string, error)
}

var checks = []check{
	{"go.join-hasprefix", "posix", func(base, p string) (string, error) {
		full := filepath.Join(base, p)
		if !strings.HasPrefix(full, base) {
			return "", errBlocked
		}
		return full, nil
	}},
	{"go.join-hasprefix-sep", "posix", func(base, p string) (string, error) {
		full := filepath.Join(base, p)
		if !strings.HasPrefix(full, base+string(filepath.Separator)) {
			return "", errBlocked
		}
		return full, nil
	}},
	{"go.islocal", "posix", func(base, p string) (string, error) {
		if !filepath.IsLocal(p) {
			return "", errBlocked
		}
		return filepath.Join(base, p), nil
	}},
	{"go.rel", "posix", func(base, p string) (string, error) {
		full := filepath.Join(base, p)
		rel, err := filepath.Rel(base, full)
		if err != nil || rel == ".." || strings.HasPrefix(rel, "../") {
			return "", errBlocked
		}
		return full, nil
	}},
	{"go.clean-rooted", "posix", func(base, p string) (string, error) {
		return filepath.Join(base, path.Clean("/"+p)), nil
	}},
	{"go.win.join-hasprefix-sep", "windows", func(base, p string) (string, error) {
		full := winpath.Join(base, p)
		if !strings.HasPrefix(full, base+`\`) {
			return "", errBlocked
		}
		return full, nil
	}},
	{"go.win.islocal", "windows", func(base, p string) (string, error) {
		// The stubbed syscall.FullPath answers "not a device" for names
		// like NUL.txt, as Windows versions that accept them do.
		if !winpath.IsLocal(p) {
			return "", errBlocked
		}
		return winpath.Join(base, p), nil
	}},
	{"go.win.rel", "windows", func(base, p string) (string, error) {
		full := winpath.Join(base, p)
		rel, err := winpath.Rel(base, full)
		if err != nil || rel == ".." || strings.HasPrefix(rel, `..\`) {
			return "", errBlocked
		}
		return full, nil
	}},
	{"go.win.clean-rooted", "windows", func(base, p string) (string, error) {
		return winpath.Join(base, path.Clean("/"+p)), nil
	}},
}

func main() {
	f, err := os.Open("../idiom_cases.tsv")
	if err != nil {
		panic(err)
	}
	var cases [][2]string
	sc := bufio.NewScanner(f)
	for sc.Scan() {
		os_, p, _ := strings.Cut(sc.Text(), "\t")
		cases = append(cases, [2]string{os_, p})
	}
	f.Close()
	out, err := os.Create("../../../crates/pathguard/tests/data/idioms-go.tsv")
	if err != nil {
		panic(err)
	}
	w := bufio.NewWriter(out)
	n := 0
	for _, c := range checks {
		b := base
		if c.os == "windows" {
			b = wbase
		}
		for _, cs := range cases {
			if cs[0] != c.os {
				continue
			}
			full, err := c.fn(b, cs[1])
			o := "opens:" + full
			if err == errBlocked {
				o = "blocked"
			}
			fmt.Fprintf(w, "%s\t%s\t%s\n", c.id, cs[1], o)
			n++
		}
	}
	if err := w.Flush(); err != nil {
		panic(err)
	}
	out.Close()
	fmt.Fprintf(os.Stderr, "idioms-go.tsv: %d rows\n", n)
}
