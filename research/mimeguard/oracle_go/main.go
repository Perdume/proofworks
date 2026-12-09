// Go oracle for mimeguard: mime.ParseMediaType on every corpus value.
// stdin: one escaped value per line (\xHH escapes); stdout: one result line,
// `ok <mediatype>[ <k>=<v>]*` (keys sorted) or `err:<code>[ <mediatype>]`.
package main

import (
	"bufio"
	"fmt"
	"mime"
	"os"
	"sort"
	"strconv"
	"strings"
)

func unesc(s string) []byte {
	out := []byte{}
	for i := 0; i < len(s); {
		if s[i] == '\\' {
			b, err := strconv.ParseUint(s[i+2:i+4], 16, 8)
			if err != nil || s[i+1] != 'x' {
				panic("bad escape: " + s)
			}
			out = append(out, byte(b))
			i += 4
		} else {
			out = append(out, s[i])
			i++
		}
	}
	return out
}

func esc(b string) string {
	var sb strings.Builder
	for i := 0; i < len(b); i++ {
		c := b[i]
		if c >= 0x21 && c <= 0x7e && c != '\\' {
			sb.WriteByte(c)
		} else {
			fmt.Fprintf(&sb, "\\x%02x", c)
		}
	}
	return sb.String()
}

var codes = map[string]string{
	"mime: no media type":                          "notype",
	"mime: expected slash after first token":       "slash",
	"mime: expected token after slash":             "subtype",
	"mime: unexpected content after media subtype": "trailing",
	"mime: invalid media parameter":                "param",
	"mime: duplicate parameter name":               "dup",
}

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for in.Scan() {
		v := string(unesc(in.Text()))
		mt, params, err := mime.ParseMediaType(v)
		if err != nil {
			code, ok := codes[err.Error()]
			if !ok {
				code = "other(" + esc(err.Error()) + ")"
			}
			line := "err:" + code
			if mt != "" {
				line += " " + esc(mt)
			}
			fmt.Fprintln(out, line)
			continue
		}
		keys := make([]string, 0, len(params))
		for k := range params {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		line := "ok " + esc(mt)
		for _, k := range keys {
			line += " " + esc(k) + "=" + esc(params[k])
		}
		fmt.Fprintln(out, line)
	}
}
