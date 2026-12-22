// Resolve every case in cases.jsonl with Go net/url:
// url.Parse(base), url.Parse(ref), base.ResolveReference(ref).String().
// Writes go.jsonl: {"ok": result} or {"err": "base:<kind>" | "ref:<kind>"}.
// Run with: go run oracle.go [DIR]   (DIR holds cases.jsonl; default .)
package main

import (
	"bufio"
	"encoding/json"
	"errors"
	"fmt"
	"net/url"
	"os"
	"path/filepath"
	"runtime"
	"strings"
)

func kind(err error) string {
	var ue *url.Error
	if errors.As(err, &ue) {
		err = ue.Err
	}
	m := err.Error()
	switch {
	case m == "net/url: invalid control character in URL":
		return "control_character"
	case m == "missing protocol scheme":
		return "missing_scheme"
	case m == "first path segment in URL cannot contain colon":
		return "colon_in_first_segment"
	case strings.HasPrefix(m, "invalid URL escape"):
		return "invalid_escape"
	case strings.HasPrefix(m, "invalid character") && strings.HasSuffix(m, "in host name"):
		return "invalid_host_character"
	case m == "missing ']' in host":
		return "missing_bracket"
	case strings.HasPrefix(m, "invalid host: ParseAddr("):
		return "invalid_host"
	case m == "invalid IP-literal":
		return "invalid_ip_literal"
	case strings.HasPrefix(m, "invalid port"):
		return "invalid_port"
	case m == "net/url: invalid userinfo":
		return "invalid_userinfo"
	}
	return "other:" + m
}

func main() {
	dir := "."
	if len(os.Args) > 1 {
		dir = os.Args[1]
	}
	in, err := os.Open(filepath.Join(dir, "cases.jsonl"))
	if err != nil {
		panic(err)
	}
	defer in.Close()
	out, err := os.Create(filepath.Join(dir, "go.jsonl"))
	if err != nil {
		panic(err)
	}
	defer out.Close()
	w := bufio.NewWriter(out)
	defer w.Flush()
	sc := bufio.NewScanner(in)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	n := 0
	for sc.Scan() {
		var c [2]string
		if err := json.Unmarshal(sc.Bytes(), &c); err != nil {
			panic(err)
		}
		var rec map[string]string
		if b, err := url.Parse(c[0]); err != nil {
			rec = map[string]string{"err": "base:" + kind(err)}
		} else if r, err := url.Parse(c[1]); err != nil {
			rec = map[string]string{"err": "ref:" + kind(err)}
		} else {
			rec = map[string]string{"ok": b.ResolveReference(r).String()}
		}
		line, _ := json.Marshal(rec)
		w.Write(line)
		w.WriteByte('\n')
		n++
	}
	if err := sc.Err(); err != nil {
		panic(err)
	}
	fmt.Printf("%s: %d ResolveReference results\n", runtime.Version(), n)
}
