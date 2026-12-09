package main

import (
	"encoding/json"
	"io"
	"mime/multipart"
	"os"
	"strings"
)

func main() {
	b, _ := os.ReadFile("/tmp/probe_r15/mp/cases.json")
	var data struct {
		Boundary string            `json:"boundary"`
		Cases    map[string]string `json:"cases"`
	}
	json.Unmarshal(b, &data)
	out := map[string]any{}
	for name, raw := range data.Cases {
		r := multipart.NewReader(strings.NewReader(raw), data.Boundary)
		parts := []map[string]string{}
		var perr string
		for {
			p, err := r.NextPart()
			if err == io.EOF {
				break
			}
			if err != nil {
				perr = "ERR:" + err.Error()
				break
			}
			buf, _ := io.ReadAll(p)
			v := string(buf)
			if len(v) > 60 {
				v = v[:60]
			}
			parts = append(parts, map[string]string{
				"name": p.FormName(), "filename": p.FileName(), "value": v})
		}
		if perr != "" && len(parts) == 0 {
			out[name] = perr
		} else {
			out[name] = parts
		}
	}
	o, _ := json.Marshal(map[string]any{"go mime/multipart": out})
	os.WriteFile("/tmp/probe_r15/mp/o_go.json", o, 0644)
}
