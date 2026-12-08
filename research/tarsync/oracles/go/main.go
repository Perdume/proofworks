// Go archive/tar oracle (see ../README.md for the output format).
package main

import (
	"archive/tar"
	"bufio"
	"crypto/sha256"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"io"
	"os"
	"strings"
)

func latin1(s string) string {
	r := make([]rune, len(s))
	for i := 0; i < len(s); i++ {
		r[i] = rune(s[i])
	}
	return string(r)
}

func kind(t byte) string {
	switch t {
	case tar.TypeReg, tar.TypeRegA, tar.TypeCont, tar.TypeGNUSparse:
		return "F"
	case tar.TypeDir:
		return "D"
	case tar.TypeSymlink:
		return "S"
	case tar.TypeLink:
		return "H"
	case tar.TypeChar:
		return "C"
	case tar.TypeBlock:
		return "B"
	case tar.TypeFifo:
		return "P"
	}
	return "?" + latin1(string([]byte{t}))
}

type result struct {
	M   [][]any `json:"m"`
	Err string  `json:"err,omitempty"`
}

func list(p string) (res result) {
	res.M = [][]any{}
	f, err := os.Open(p)
	if err != nil {
		res.Err = err.Error()
		return
	}
	defer f.Close()
	tr := tar.NewReader(f)
	for {
		h, err := tr.Next()
		if err == io.EOF {
			return
		}
		if err != nil {
			res.Err = err.Error()
			return
		}
		if h.Typeflag == tar.TypeXGlobalHeader {
			continue
		}
		k := kind(h.Typeflag)
		var size int64
		sha := ""
		if k == "F" {
			hs := sha256.New()
			n, err := io.Copy(hs, tr)
			if err != nil {
				res.Err = err.Error()
				return
			}
			size = n
			sha = hex.EncodeToString(hs.Sum(nil))[:16]
		}
		dev := ""
		if k == "C" || k == "B" {
			dev = fmt.Sprintf("%d,%d", h.Devmajor, h.Devminor)
		}
		res.M = append(res.M, []any{k, latin1(strings.TrimRight(h.Name, "/")), latin1(h.Linkname), size, h.Mode & 0o7777, sha,
			h.Uid, h.Gid, h.ModTime.Unix(), dev})
	}
}

func main() {
	sc := bufio.NewScanner(os.Stdin)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	w := bufio.NewWriter(os.Stdout)
	enc := json.NewEncoder(w)
	for sc.Scan() {
		enc.Encode(list(sc.Text()))
	}
	w.Flush()
}
