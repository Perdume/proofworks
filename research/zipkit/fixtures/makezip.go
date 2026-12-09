// Go's archive/zip writer: bit 11 for non-ASCII UTF-8 names, data
// descriptors with signature, extended timestamp extra.
package main

import (
	"archive/zip"
	"os"
	"strings"
	"time"
)

func main() {
	f, _ := os.Create(os.Args[1])
	w := zip.NewWriter(f)
	for _, n := range []string{"사진/", "사진/가족 여행 🍊.jpg", "notes.md"} {
		h := &zip.FileHeader{Name: n, Method: zip.Deflate, Modified: time.Date(2026, 1, 1, 0, 0, 0, 0, time.UTC)}
		if strings.HasSuffix(n, "/") {
			h.Method = zip.Store
		}
		e, _ := w.CreateHeader(h)
		if !strings.HasSuffix(n, "/") {
			e.Write([]byte(strings.Repeat("data "+n, 30)))
		}
	}
	w.SetComment("go")
	w.Close()
	f.Close()
}
