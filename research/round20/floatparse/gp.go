package main
import ("bufio";"fmt";"os";"strconv")
func main(){f,_:=os.Open("cases.txt");s:=bufio.NewScanner(f)
for s.Scan(){l:=s.Text();v,e:=strconv.ParseFloat(l,64);if e!=nil{fmt.Printf("GO\t%q\tERR(%v)\n",l,v)}else{fmt.Printf("GO\t%q\t%v\n",l,v)}}}
