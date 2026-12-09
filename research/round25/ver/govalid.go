package main

// Go acceptance oracle for verdiff: a string that already starts with "v" is
// checked as a Go version tag as-is; a bare one is checked as "v"+s.
import (
	"bufio"
	"fmt"
	"os"
	"strings"

	"golang.org/x/mod/semver"
)

func main() {
	sc := bufio.NewScanner(os.Stdin)
	for sc.Scan() {
		s := sc.Text()
		v := s
		if !strings.HasPrefix(s, "v") {
			v = "v" + s
		}
		fmt.Printf("%s\t%v\t%s\n", s, semver.IsValid(v), semver.Canonical(v))
	}
}
