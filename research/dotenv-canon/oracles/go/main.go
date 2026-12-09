// Go oracles. os.Args[1] selects the implementation:
//
//	godotenv  github.com/joho/godotenv v1.5.1: godotenv.Read(path), the map Load() applies
//	compose   github.com/compose-spec/compose-go/v2 v2.17.0 dotenv.ParseWithLookup with no
//	          outside lookup: what Docker Compose reads from an env_file / .env in a clean env
//
// For each .env path on stdin print one JSON line {"ok": {...}} or {"err": "..."}.
package main

import (
	"bufio"
	"encoding/json"
	"io"
	"os"

	cg "github.com/compose-spec/compose-go/v2/dotenv"
	"github.com/joho/godotenv"
	"github.com/sirupsen/logrus"
)

type result struct {
	Ok  map[string]string `json:"ok,omitempty"`
	Err string            `json:"err,omitempty"`
}

func main() {
	logrus.SetOutput(io.Discard) // compose-go warns about unset variables
	var load func(p string) (map[string]string, error)
	switch os.Args[1] {
	case "godotenv":
		load = func(p string) (map[string]string, error) { return godotenv.Read(p) }
	case "compose":
		load = func(p string) (map[string]string, error) {
			f, err := os.Open(p)
			if err != nil {
				return nil, err
			}
			defer f.Close()
			return cg.ParseWithLookup(f, nil)
		}
	default:
		panic("usage: env-go godotenv|compose")
	}
	sc := bufio.NewScanner(os.Stdin)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	for sc.Scan() {
		m, err := load(sc.Text())
		var r result
		if err != nil {
			r.Err = "error"
		} else {
			r.Ok = m
			if r.Ok == nil {
				r.Ok = map[string]string{}
			}
		}
		b, _ := json.Marshal(r)
		if r.Err == "" && len(r.Ok) == 0 {
			b = []byte(`{"ok":{}}`)
		}
		w.Write(b)
		w.WriteByte('\n')
	}
}
