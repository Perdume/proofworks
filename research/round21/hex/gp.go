package main
import ("bufio";"encoding/hex";"fmt";"os";"strings")
func main(){f,_:=os.Open("cases.txt");s:=bufio.NewScanner(f)
for s.Scan(){l:=strings.ReplaceAll(s.Text(),"\\t","\t")
b,e:=hex.DecodeString(l)
if e!=nil{fmt.Printf("GO\t%q\tERR\n",l)}else{fmt.Printf("GO\t%q\t%x\n",l,b)}}}
