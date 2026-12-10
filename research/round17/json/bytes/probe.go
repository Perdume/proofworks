package main

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"os"
	"strconv"
)

func main() {
	raw, _ := os.ReadFile(os.Args[1])
	var cases [][2]string
	if err := json.Unmarshal(raw, &cases); err != nil {
		panic(err)
	}
	for _, c := range cases {
		doc, _ := hex.DecodeString(c[1])
		var v interface{}
		a := "ok "
		if err := json.Unmarshal(doc, &v); err != nil {
			a = "ERR " + err.Error()
		} else {
			b, _ := json.Marshal(v)
			a += strconv.QuoteToASCII(string(b))
		}
		var w interface{}
		d := json.NewDecoder(bytes.NewReader(doc))
		s := "ok "
		if err := d.Decode(&w); err != nil {
			s = "ERR " + err.Error()
		} else {
			b, _ := json.Marshal(w)
			s += strconv.QuoteToASCII(string(b))
			if d.More() {
				s += " (more input follows)"
			}
		}
		fmt.Printf("%s\t%s\t%s\n", c[0], a, s)
	}
}
