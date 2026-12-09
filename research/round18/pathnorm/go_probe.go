package main
import ("bufio";"fmt";"os";"path")
func main(){f,_:=os.Open("cases.txt");s:=bufio.NewScanner(f);for s.Scan(){l:=s.Text();if l==""{continue};fmt.Printf("%q -> %q\n",l,path.Clean(l))}}
