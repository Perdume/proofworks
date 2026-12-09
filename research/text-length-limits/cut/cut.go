package main

import (
	"bufio"
	"fmt"
	"os"
	"strconv"
	"strings"
	"unicode/utf16"
	"unicode/utf8"

	"github.com/rivo/uniseg" // go get github.com/rivo/uniseg (Unicode 15.0)
)

// cut returns the longest start of text at most max long, cut between grapheme
// clusters. unitLength measures one cluster: func(s string) int { return len(s) }
// for UTF-8 bytes, utf8.RuneCountInString for code points,
// func(s string) int { return len(utf16.Encode([]rune(s))) } for UTF-16 units.
func cut(text string, max int, unitLength func(string) int) string {
	used, end := 0, 0
	state := -1
	rest := text
	for len(rest) > 0 {
		var cluster string
		cluster, rest, _, state = uniseg.FirstGraphemeClusterInString(rest, state)
		n := unitLength(cluster)
		if used+n > max {
			break
		}
		used += n
		end += len(cluster)
	}
	return text[:end]
}

func main() { // cut.sh: lines "UNIT MAX HEX..." in, the cut as hex out
	units := map[string]func(string) int{
		"utf8":        func(s string) int { return len(s) },
		"code_points": utf8.RuneCountInString,
		"utf16":       func(s string) int { return len(utf16.Encode([]rune(s))) },
		"graphemes":   func(string) int { return 1 },
	}
	sc := bufio.NewScanner(os.Stdin)
	for sc.Scan() {
		f := strings.Fields(sc.Text())
		if len(f) < 2 {
			continue
		}
		var b strings.Builder
		for _, h := range f[2:] {
			v, _ := strconv.ParseUint(h, 16, 32)
			b.WriteRune(rune(v))
		}
		max, _ := strconv.Atoi(f[1])
		var o []string
		for _, r := range cut(b.String(), max, units[f[0]]) {
			o = append(o, fmt.Sprintf("%04X", r))
		}
		fmt.Println(strings.Join(o, " "))
	}
}
