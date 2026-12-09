// gronx adapter for the cronspec stdin protocol (see ../croniter_adapter.py).
package main

import (
	"bufio"
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/adhocore/gronx"
)

func main() {
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	g := gronx.New()
	for in.Scan() {
		f := strings.Split(in.Text(), "\t")
		loc, err := time.LoadLocation(f[0])
		if err != nil {
			fmt.Fprintln(w, "!error")
			continue
		}
		start, _ := strconv.ParseInt(f[2], 10, 64)
		n, _ := strconv.Atoi(f[3])
		if !g.IsValid(f[1]) {
			msg := "IsValid=false"
			if _, err := g.IsDue(f[1], time.Unix(start, 0)); err != nil {
				msg = err.Error()
			}
			fmt.Fprintln(w, "!error", msg)
			continue
		}
		t := time.Unix(start, 0).In(loc)
		var runs []string
		for i := 0; i < n; i++ {
			next, err := gronx.NextTickAfter(f[1], t, false)
			if err != nil {
				runs = append(runs, "!stop")
				break
			}
			runs = append(runs, strconv.FormatInt(next.Unix(), 10))
			t = next
		}
		fmt.Fprintln(w, strings.Join(runs, " "))
	}
}
