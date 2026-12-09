// csvguard oracle: Go encoding/csv with a default csv.NewReader.
//
//	csv-go < STREAM
//
// STREAM is a sequence of documents, each `<byte length>\n<bytes>`. One JSON line per
// document: {"rows": [...], "err": null | "kind"}; rows read by Read() before the first
// error are kept (ReadAll would drop them).
package main

import (
	"bufio"
	"bytes"
	"encoding/csv"
	"encoding/json"
	"errors"
	"io"
	"os"
	"strconv"
)

func main() {
	data, _ := io.ReadAll(os.Stdin)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	enc := json.NewEncoder(w)
	enc.SetEscapeHTML(false)
	for len(data) > 0 {
		nl := bytes.IndexByte(data, '\n')
		n, _ := strconv.Atoi(string(data[:nl]))
		doc := data[nl+1 : nl+1+n]
		data = data[nl+1+n:]
		r := csv.NewReader(bytes.NewReader(doc))
		rows := [][]string{}
		var kind any
		for {
			rec, err := r.Read()
			if err == io.EOF {
				break
			}
			if err != nil {
				switch {
				case errors.Is(err, csv.ErrBareQuote):
					kind = "bare-quote"
				case errors.Is(err, csv.ErrQuote):
					kind = "quote"
				case errors.Is(err, csv.ErrFieldCount):
					kind = "field-count"
				default:
					kind = err.Error()
				}
				break
			}
			rows = append(rows, rec)
		}
		enc.Encode(map[string]any{"rows": rows, "err": kind})
	}
}
