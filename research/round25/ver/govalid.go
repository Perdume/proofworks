package main
import ("bufio";"fmt";"os";"golang.org/x/mod/semver")
func main(){
  sc:=bufio.NewScanner(os.Stdin)
  for sc.Scan(){
    s:=sc.Text()
    v:="v"+s
    fmt.Printf("%s\t%v\t%s\n", s, semver.IsValid(v), semver.Canonical(v))
  }
}
