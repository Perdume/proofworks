// Go time.Format (the toolchain's standard library): render every go case of
// cases.tsv at every instant of instants.txt in the local zone (TZ).
// Usage: go run probe.go DIR
package main

import (
	"bufio"
	"fmt"
	"os"
	"path/filepath"
	"strings"
	"time"
)

func lines(name string) []string {
	f, err := os.Open(name)
	if err != nil {
		panic(err)
	}
	defer f.Close()
	var out []string
	s := bufio.NewScanner(f)
	for s.Scan() {
		if l := s.Text(); l != "" && !strings.HasPrefix(l, "#") {
			out = append(out, l)
		}
	}
	return out
}

func main() {
	dir := os.Args[1]
	zone := os.Getenv("TZ")
	instants := lines(filepath.Join(dir, "instants.txt"))
	for _, c := range lines(filepath.Join(dir, "cases.tsv")) {
		f := strings.SplitN(c, "\t", 3)
		if f[0] != "go" {
			continue
		}
		for _, s := range instants {
			t, err := time.Parse(time.RFC3339Nano, s)
			if err != nil {
				panic(err)
			}
			fmt.Printf("go\t%s\t%s\t%s\t%s\n", zone, s, f[1], t.Local().Format(f[1]))
		}
	}
}
