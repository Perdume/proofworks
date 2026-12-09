// Go validators over the ipresolve corpus: net.ParseIP and netip.ParseAddr.
package main

import (
	"bufio"
	"encoding/hex"
	"encoding/json"
	"fmt"
	"net"
	"net/netip"
	"os"
	"strings"
)

func main() {
	f, _ := os.Open(os.Args[1])
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<20)
	for sc.Scan() {
		cols := strings.Split(sc.Text(), "\t")
		b, _ := hex.DecodeString(cols[0])
		s := string(b)
		r := map[string]any{"hex": cols[0]}
		if ip := net.ParseIP(s); ip != nil {
			r["go"] = ip.String()
			r["go_loopback"] = ip.IsLoopback()
			r["go_private"] = ip.IsPrivate()
			r["go_global"] = ip.IsGlobalUnicast() && !ip.IsPrivate()
		} else {
			r["go"] = nil
		}
		if a, err := netip.ParseAddr(s); err == nil {
			r["netip"] = a.String()
		} else {
			r["netip"] = nil
		}
		o, _ := json.Marshal(r)
		fmt.Println(string(o))
	}
}
