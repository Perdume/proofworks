// Go archive/zip oracle: reads zip paths on stdin, prints JSON array of member names (central-directory view).
package main
import ("archive/zip";"bufio";"encoding/json";"os")
func list(p string) []string {
	out := []string{}
	r, err := zip.OpenReader(p); if err != nil { return append(out, "!ERR") }
	defer r.Close()
	for _, f := range r.File { out = append(out, f.Name) }
	return out
}
func main(){ sc:=bufio.NewScanner(os.Stdin); sc.Buffer(make([]byte,1<<20),1<<20); w:=bufio.NewWriter(os.Stdout); e:=json.NewEncoder(w); for sc.Scan(){ e.Encode(list(sc.Text())) }; w.Flush() }
