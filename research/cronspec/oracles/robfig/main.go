// robfig/cron v3.0.1 oracle (the parser and Next used by Kubernetes CronJob).
//
// stdin:  zone <TAB> expr <TAB> start <TAB> n     (start in Unix seconds)
// stdout: "!error" | "!panic" | runs in Unix seconds, space separated
//
// Also: gronx v1.20.15 (Go) with mode "gronx" as argv[1], for the library
// survey (UTC only).
package main

import (
	"bufio"
	"fmt"
	"os"
	"strconv"
	"strings"
	"time"

	"github.com/adhocore/gronx"
	"github.com/robfig/cron/v3"
)

func robfig(zone, expr string, start int64, n int) (out string) {
	defer func() {
		if r := recover(); r != nil {
			out = "!panic"
		}
	}()
	loc, err := time.LoadLocation(zone)
	if err != nil {
		return "!zone"
	}
	s, err := cron.ParseStandard(expr)
	if err != nil {
		return "!error"
	}
	t := time.Unix(start, 0).In(loc)
	var r []string
	for i := 0; i < n; i++ {
		t = s.Next(t)
		if t.IsZero() {
			break
		}
		r = append(r, strconv.FormatInt(t.Unix(), 10))
	}
	return strings.Join(r, " ")
}

func gron(zone, expr string, start int64, n int) (out string) {
	defer func() {
		if r := recover(); r != nil {
			out = "!panic"
		}
	}()
	loc, err := time.LoadLocation(zone)
	if err != nil {
		return "!zone"
	}
	if !gronx.New().IsValid(expr) {
		return "!error"
	}
	t := time.Unix(start, 0).In(loc)
	var r []string
	for i := 0; i < n; i++ {
		nt, err := gronx.NextTickAfter(expr, t, false)
		if err != nil {
			break
		}
		t = nt
		r = append(r, strconv.FormatInt(t.Unix(), 10))
	}
	return strings.Join(r, " ")
}

func main() {
	mode := "robfig"
	if len(os.Args) > 1 {
		mode = os.Args[1]
	}
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<20)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	for in.Scan() {
		f := strings.Split(in.Text(), "\t")
		if len(f) != 4 {
			fmt.Fprintln(w, "!input")
			continue
		}
		start, _ := strconv.ParseInt(f[2], 10, 64)
		n, _ := strconv.Atoi(f[3])
		if mode == "gronx" {
			fmt.Fprintln(w, gron(f[0], f[1], start, n))
		} else {
			fmt.Fprintln(w, robfig(f[0], f[1], start, n))
		}
	}
}
