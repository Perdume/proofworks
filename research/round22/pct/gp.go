package main
import ("bufio";"fmt";"net/url";"os")
func main(){f,_:=os.Open("cases.txt");s:=bufio.NewScanner(f)
for s.Scan(){l:=s.Text()
q,eq:=url.QueryUnescape(l)
p,ep:=url.PathUnescape(l)
qf:="ERR"; if eq==nil{qf=fmt.Sprintf("%q",q)}
pf:="ERR"; if ep==nil{pf=fmt.Sprintf("%q",p)}
fmt.Printf("GO\t%q\tQuery=%s\tPath=%s\n",l,qf,pf)}}
