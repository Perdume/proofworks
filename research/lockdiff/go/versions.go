// Go's answers for lockdiff's Go version questions.
//
//	go run . versions < pairs > versions.tsv
//
// Each stdin line is "<a>\t<b>". Output columns:
//
//	a  b  module  canon_a  canon_b  toolchain
//
// module    golang.org/x/mod/semver.Compare(a, b) (-1/0/1) when both are
//           valid module versions (semver.IsValid), else "invalid"
// canon_*   semver.Canonical (without the leading v; "-" when invalid)
// toolchain go/version.Compare("go"+a, "go"+b) (a leading "go" is kept, not
//           doubled) when both are valid Go versions (version.IsValid), else
//           "invalid"
package main

import (
	"bufio"
	"fmt"
	"go/version"
	"os"
	"strings"

	"golang.org/x/mod/semver"
)

func goName(v string) string {
	if strings.HasPrefix(v, "go") {
		return v
	}
	return "go" + v
}

func canon(v string) string {
	if !semver.IsValid(v) {
		return "-"
	}
	return strings.TrimPrefix(semver.Canonical(v)+semver.Build(v), "v")
}

func versions() {
	sc := bufio.NewScanner(os.Stdin)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	for sc.Scan() {
		a, b, ok := strings.Cut(sc.Text(), "\t")
		if !ok {
			continue
		}
		mod := "invalid"
		if semver.IsValid(a) && semver.IsValid(b) {
			mod = fmt.Sprint(semver.Compare(a, b))
		}
		tc := "invalid"
		if version.IsValid(goName(a)) && version.IsValid(goName(b)) {
			tc = fmt.Sprint(version.Compare(goName(a), goName(b)))
		}
		fmt.Fprintf(w, "%s\t%s\t%s\t%s\t%s\t%s\n", a, b, mod, canon(a), canon(b), tc)
	}
}
