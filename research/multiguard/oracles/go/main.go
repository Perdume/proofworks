// Go oracle for multiguard: net/http's multipart path, two views.
//
//	go-reader  mime.ParseMediaType(Content-Type) + multipart.NewReader + NextPart,
//	           in order (what streaming handlers and proxies see)
//	go-form    http.Request.ParseMultipartForm (multipart.Reader.ReadForm): the
//	           Value / File maps a Go handler sees through FormValue / FormFile
//
// Input lines: id \t content-type hex \t body hex. Output: id \t view (see run.py).
package main

import (
	"bufio"
	"bytes"
	"encoding/hex"
	"fmt"
	"io"
	"mime"
	"mime/multipart"
	"net/http"
	"os"
	"sort"
	"strings"
)

func h(s string) string { return hex.EncodeToString([]byte(s)) }

func short(err error) string {
	s := err.Error()
	if len(s) > 40 {
		s = s[:40]
	}
	return strings.Map(func(r rune) rune {
		if r < 0x20 || r == '\t' || r == '|' || r == ';' || r > 0x7e {
			return '_'
		}
		return r
	}, s)
}

func reqFor(ct string, body []byte) *http.Request {
	r, _ := http.NewRequest("POST", "http://x/", bytes.NewReader(body))
	r.Header["Content-Type"] = []string{ct}
	return r
}

func reader(ct string, body []byte) string {
	r := reqFor(ct, body)
	mr, err := r.MultipartReader()
	if err != nil {
		return "E:" + short(err)
	}
	var parts []string
	for {
		p, err := mr.NextPart()
		if err == io.EOF {
			break
		}
		if err != nil {
			return "E:" + short(err)
		}
		data, err := io.ReadAll(p)
		if err != nil {
			return "E:" + short(err)
		}
		n, f, t := "-", "-", "-"
		n = h(p.FormName())
		if hasParam(p, "filename") {
			f = h(p.FileName())
		}
		if v, ok := p.Header["Content-Type"]; ok && len(v) > 0 {
			t = h(v[0])
		}
		parts = append(parts, "n="+n+";f="+f+";t="+t+";d="+hex.EncodeToString(data))
	}
	return "L:" + strings.Join(parts, "|")
}

// hasParam reports whether Content-Disposition carried the parameter at all,
// parsed exactly as Part.FormName / Part.FileName parse it.
func hasParam(p *multipart.Part, key string) bool {
	_, params, err := mime.ParseMediaType(p.Header.Get("Content-Disposition"))
	if err != nil {
		return false
	}
	_, ok := params[key]
	return ok
}

func form(ct string, body []byte) string {
	r := reqFor(ct, body)
	if err := r.ParseMultipartForm(32 << 20); err != nil {
		return "E:" + short(err)
	}
	var ents []string
	keys := []string{}
	for k := range r.MultipartForm.Value {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		for _, v := range r.MultipartForm.Value[k] {
			ents = append(ents, "n="+h(k)+";f=-;t=-;d="+h(v))
		}
	}
	keys = keys[:0]
	for k := range r.MultipartForm.File {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		for _, fh := range r.MultipartForm.File[k] {
			f, err := fh.Open()
			if err != nil {
				return "E:" + short(err)
			}
			data, _ := io.ReadAll(f)
			f.Close()
			t := "-"
			if v, ok := fh.Header["Content-Type"]; ok && len(v) > 0 {
				t = h(v[0])
			}
			ents = append(ents, "n="+h(k)+";f="+h(fh.Filename)+";t="+t+";d="+hex.EncodeToString(data))
		}
	}
	r.MultipartForm.RemoveAll()
	return "M:" + strings.Join(ents, "|")
}

func main() {
	which := os.Args[1]
	in := bufio.NewReaderSize(os.Stdin, 1<<20)
	out := bufio.NewWriterSize(os.Stdout, 1<<20)
	defer out.Flush()
	for {
		line, err := in.ReadString('\n')
		if len(line) == 0 && err != nil {
			break
		}
		f := strings.Split(strings.TrimRight(line, "\n"), "\t")
		ct, _ := hex.DecodeString(f[1])
		body, _ := hex.DecodeString(f[2])
		var v string
		func() {
			defer func() {
				if e := recover(); e != nil {
					v = "E:panic"
				}
			}()
			if which == "reader" {
				v = reader(string(ct), body)
			} else {
				v = form(string(ct), body)
			}
		}()
		fmt.Fprintf(out, "%s\t%s\n", f[0], v)
	}
}
