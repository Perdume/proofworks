// Go: github.com/rivo/uniseg Graphemes.
package main

import (
	"bufio"
	"fmt"
	"os"
	"strconv"
	"strings"

	"github.com/rivo/uniseg"
)

func main() {
	sc := bufio.NewScanner(os.Stdin)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	for sc.Scan() {
		line := strings.TrimSpace(sc.Text())
		if line == "" {
			continue
		}
		var b strings.Builder
		for _, h := range strings.Fields(line) {
			v, _ := strconv.ParseUint(h, 16, 32)
			b.WriteRune(rune(v))
		}
		g := uniseg.NewGraphemes(b.String())
		var o []string
		for g.Next() {
			o = append(o, strconv.Itoa(len(g.Runes())))
		}
		fmt.Fprintln(w, strings.Join(o, " "))
	}
}
