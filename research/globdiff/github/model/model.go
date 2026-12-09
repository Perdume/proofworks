// The model of GitHub's Actions filter matching that the recorded oracle
// (../collect.py, crates/globdiff/tests/corpus/github.txt) supports: GitHub
// checks the pattern with its own rules, turns it into a Go regular
// expression and asks Go's regexp package. Which backslash escapes GitHub
// accepts is exactly the set Go's regexp/syntax accepts, which is how the
// engine was identified (FINDINGS.md).
//
// Input: one query per line, "PATTERN\tPATH" with \\, \t, \n, \u{HEX}
// escapes as in the corpus. Output per line: 1 match, 0 no match, E refused,
// followed by a tab and the regular expression (or the refusal reason) as a
// Go string literal.
package main

import (
	"bufio"
	"fmt"
	"os"
	"regexp"
	"strconv"
	"strings"
	"unicode"
)

func isAlnum(r rune) bool {
	return r < 0x80 && (unicode.IsLetter(r) || unicode.IsDigit(r))
}

func isDigit(r rune) bool { return r >= '0' && r <= '9' }

// convert checks a pattern (without its leading `!`) and returns the
// regular expression GitHub matches with.
func convert(p string) (string, error) {
	rs := []rune(p)
	var b strings.Builder
	b.WriteString("^")
	// What the previous token was, for `?` and `+`: 'q' a quantifier,
	// 's' a star token, 'x' anything else, 0 the start.
	var prev byte
	for i := 0; i < len(rs); {
		c := rs[i]
		switch {
		case c == '*':
			n := 0
			for i < len(rs) && rs[i] == '*' {
				n++
				i++
			}
			if n > 2 {
				return "", fmt.Errorf("more than two consecutive '*'")
			}
			if n == 1 {
				b.WriteString("[^/]*")
			} else if i < len(rs) && rs[i] == '/' {
				b.WriteString(".*/?")
				i++
			} else {
				b.WriteString(".*")
			}
			prev = 's'
		case c == '?' || c == '+':
			if prev == 'q' || prev == 's' {
				return "", fmt.Errorf("'%c' after a wildcard or a quantifier", c)
			}
			b.WriteRune(c)
			prev = 'q'
			i++
		case c == '[':
			j := i + 1
			var cls strings.Builder
			if j < len(rs) && rs[j] == '^' {
				cls.WriteRune('^')
				j++
			}
			items := 0
			for {
				if j >= len(rs) {
					return "", fmt.Errorf("missing ']'")
				}
				if rs[j] == ']' {
					break
				}
				lo := rs[j]
				if !isAlnum(lo) {
					return "", fmt.Errorf("%q in []", lo)
				}
				if j+2 < len(rs) && rs[j+1] == '-' && rs[j+2] != ']' {
					hi := rs[j+2]
					if !isAlnum(hi) || isDigit(lo) != isDigit(hi) || lo > hi {
						return "", fmt.Errorf("bad range %c-%c", lo, hi)
					}
					cls.WriteRune(lo)
					cls.WriteRune('-')
					cls.WriteRune(hi)
					j += 3
				} else {
					cls.WriteRune(lo)
					j++
				}
				items++
			}
			if items == 0 {
				return "", fmt.Errorf("empty []")
			}
			b.WriteString("[" + cls.String() + "]")
			i = j + 1
			prev = 'x'
		case c == '\\':
			if i+1 >= len(rs) {
				return "", fmt.Errorf("trailing '\\'")
			}
			if rs[i+1] == '\n' {
				// Go reads `\<newline>` as a newline; GitHub refuses it
				// (esc2-nl), as if the backslash ended a line.
				return "", fmt.Errorf("'\\' before a newline")
			}
			b.WriteRune('\\')
			b.WriteRune(rs[i+1])
			i += 2
			prev = 'x'
		default:
			b.WriteString(regexp.QuoteMeta(string(c)))
			i++
			prev = 'x'
		}
	}
	b.WriteString("$")
	return b.String(), nil
}

func compile(pattern string) (*regexp.Regexp, string, error) {
	if pattern == "" {
		return nil, "", fmt.Errorf("empty pattern")
	}
	p := strings.TrimPrefix(pattern, "!")
	src, err := convert(p)
	if err != nil {
		return nil, "", err
	}
	re, err := regexp.Compile(src)
	if err != nil {
		return nil, src, err
	}
	return re, src, nil
}

func unesc(s string) string {
	var o strings.Builder
	rs := []rune(s)
	for i := 0; i < len(rs); i++ {
		if rs[i] != '\\' {
			o.WriteRune(rs[i])
			continue
		}
		i++
		switch rs[i] {
		case '\\':
			o.WriteRune('\\')
		case 'u':
			j := i + 2
			k := j
			for rs[k] != '}' {
				k++
			}
			v, _ := strconv.ParseUint(string(rs[j:k]), 16, 32)
			o.WriteRune(rune(v))
			i = k
		default:
			panic("bad escape")
		}
	}
	return o.String()
}

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for in.Scan() {
		f := strings.SplitN(in.Text(), "\t", 2)
		pat, path := unesc(f[0]), unesc(f[1])
		re, src, err := compile(pat)
		if err != nil {
			fmt.Fprintf(out, "E\t%s\n", strconv.Quote(err.Error()))
			continue
		}
		if re.MatchString(path) {
			fmt.Fprintf(out, "1\t%s\n", strconv.Quote(src))
		} else {
			fmt.Fprintf(out, "0\t%s\n", strconv.Quote(src))
		}
	}
}
