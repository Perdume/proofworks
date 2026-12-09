// Go oracle: path/filepath on Unix (the host) and on Windows (winpath, the
// toolchain's own GOOS=windows source extracted by ./extract), path.Clean,
// and url.PathUnescape.
//
//	cd research/pathguard/go && go run ./extract && go run .
//
// writes ../../../crates/pathguard/tests/data/go.tsv.
package main

import (
	"bufio"
	"encoding/hex"
	"fmt"
	"net/url"
	"os"
	"path"
	"path/filepath"
	"strings"
	"unicode/utf8"

	"pathguardprobe/winpath"
)

const (
	B = "/srv/app"
	W = `C:\srv\app`
)

var cols = []string{
	"unix.Join", "unix.Clean", "unix.IsAbs", "unix.IsLocal", "unix.Rel", "unix.JoinCleanRooted",
	"windows.Join", "windows.Clean", "windows.IsAbs", "windows.IsLocal", "windows.VolumeName",
	"windows.Rel", "windows.JoinCleanRooted", "PathUnescape",
}

func b(v bool) string {
	if v {
		return "T"
	}
	return "F"
}

func rel(f func(string, string) (string, error), base, targ string) string {
	r, err := f(base, targ)
	if err != nil {
		return "!err"
	}
	return r
}

func text(v string) string {
	if !utf8.ValidString(v) {
		return "~hex:" + hex.EncodeToString([]byte(v))
	}
	return v
}

func main() {
	f, err := os.Open("../cases.txt")
	check(err)
	defer f.Close()
	out, err := os.Create("../../../crates/pathguard/tests/data/go.tsv")
	check(err)
	w := bufio.NewWriter(out)
	fmt.Fprintf(w, "# input\t%s\n", strings.Join(cols, "\t"))
	sc := bufio.NewScanner(f)
	n := 0
	for sc.Scan() {
		p := sc.Text()
		uj := filepath.Join(B, p)
		wj := winpath.Join(W, p)
		before := winpath.FullPathCalls
		wl := b(winpath.IsLocal(p))
		if winpath.FullPathCalls != before {
			wl = "?" // reserved base name with an extension: Windows-version dependent
		}
		unesc, err := url.PathUnescape(p)
		if err != nil {
			unesc = "!err"
		}
		vals := []string{
			uj, filepath.Clean(p), b(filepath.IsAbs(p)), b(filepath.IsLocal(p)),
			rel(filepath.Rel, B, uj), filepath.Join(B, path.Clean("/"+p)),
			wj, winpath.Clean(p), b(winpath.IsAbs(p)), wl, winpath.VolumeName(p),
			rel(winpath.Rel, W, wj), winpath.Join(W, path.Clean("/"+p)), text(unesc),
		}
		for _, v := range vals {
			if strings.ContainsAny(v, "\t\n") {
				panic("separator in output for " + p)
			}
		}
		fmt.Fprintf(w, "%s\t%s\n", p, strings.Join(vals, "\t"))
		n++
	}
	check(sc.Err())
	check(w.Flush())
	check(out.Close())
	fmt.Fprintf(os.Stderr, "go.tsv: %d rows\n", n)
}

func check(err error) {
	if err != nil {
		panic(err)
	}
}
