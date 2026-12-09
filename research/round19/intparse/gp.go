package main
import ("bufio";"fmt";"os";"strconv")
func main(){f,_:=os.Open("cases.txt");s:=bufio.NewScanner(f)
for s.Scan(){l:=s.Text()
a,ea:=strconv.Atoi(l)
p,ep:=strconv.ParseInt(l,0,64)
af:="ERR"; if ea==nil {af=fmt.Sprint(a)}
pf:="ERR"; if ep==nil {pf=fmt.Sprint(p)}
fmt.Printf("GO\t%q\tAtoi=%s\tParseInt0=%s\n",l,af,pf)}}
