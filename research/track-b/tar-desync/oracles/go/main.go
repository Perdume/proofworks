// Go archive/tar oracle: reads archive paths on stdin, prints one JSON array of member names per archive.
package main

import ("archive/tar"; "bufio"; "encoding/json"; "io"; "os"; "strings")

func list(p string) []string {
	out := []string{}
	f, err := os.Open(p)
	if err != nil { return append(out, "!ERR") }
	defer f.Close()
	tr := tar.NewReader(f)
	for {
		h, err := tr.Next()
		if err == io.EOF { return out }
		if err != nil { return append(out, "!ERR") }
		out = append(out, strings.TrimRight(h.Name, "/"))
		if _, err := io.Copy(io.Discard, tr); err != nil { return append(out, "!ERR") }
	}
}

func main() {
	sc := bufio.NewScanner(os.Stdin); w := bufio.NewWriter(os.Stdout); enc := json.NewEncoder(w)
	for sc.Scan() { enc.Encode(list(sc.Text())) }
	w.Flush()
}
