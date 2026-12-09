// Go producer: mime/multipart.Writer (WriteField / CreateFormFile), as Go clients send forms.
//   go run go_producer.go BASE_URL
package main

import (
	"bytes"
	"encoding/json"
	"fmt"
	"mime/multipart"
	"net/http"
	"os"
	"strings"
)

func content(s string) []byte {
	switch s {
	case "png":
		return []byte{0x89, 'P', 'N', 'G', '\r', '\n', 0x1a, '\n'}
	case "bytes:0-255":
		b := make([]byte, 256)
		for i := range b {
			b[i] = byte(i)
		}
		return b
	}
	return []byte(s)
}

func main() {
	raw, _ := os.ReadFile("forms.json")
	var forms map[string]json.RawMessage
	json.Unmarshal(raw, &forms)
	for name, r := range forms {
		if strings.HasPrefix(name, "_") {
			continue
		}
		var f struct {
			Fields [][2]string
			Files  [][4]string
		}
		json.Unmarshal(r, &f)
		var buf bytes.Buffer
		w := multipart.NewWriter(&buf)
		for _, kv := range f.Fields {
			w.WriteField(kv[0], kv[1])
		}
		for _, x := range f.Files {
			// CreateFormFile: Go 1.24 escapes \ and " with a backslash and always
			// sends Content-Type: application/octet-stream.
			pw, _ := w.CreateFormFile(x[0], x[1])
			pw.Write(content(x[3]))
		}
		w.Close()
		resp, err := http.Post(os.Args[1]+"/go/"+name, w.FormDataContentType(), &buf)
		if err != nil {
			fmt.Println(err)
			os.Exit(1)
		}
		resp.Body.Close()
	}
}
