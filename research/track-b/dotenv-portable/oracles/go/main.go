// dotenv oracles (Go): for each path on stdin, print two JSON objects: godotenv then compose-go/dotenv.
package main
import ("bufio";"encoding/json";"os";"strings";"github.com/joho/godotenv";cg "github.com/compose-spec/compose-go/v2/dotenv")
func j(m map[string]string, err error) string { if err != nil { return "\"!ERR\"" }; b,_ := json.Marshal(m); return string(b) }
func main(){ sc:=bufio.NewScanner(os.Stdin); w:=bufio.NewWriter(os.Stdout); defer w.Flush()
 for sc.Scan(){ p:=sc.Text(); b,e:=os.ReadFile(p); if e!=nil{ w.WriteString("\"!ERR\"\n\"!ERR\"\n"); continue }
  m1,e1:=godotenv.Parse(strings.NewReader(string(b))); w.WriteString(j(m1,e1)+"\n")
  m2,e2:=cg.Parse(strings.NewReader(string(b))); w.WriteString(j(m2,e2)+"\n") } }
