// Shortest float printing oracle: reads "<width> <bits hex>" lines on stdin,
// prints strconv.FormatFloat(x, 'e', -1, width) and the Go version.
// The toolchain is chosen by GOTOOLCHAIN (see ../run.sh).
package main

import (
	"bufio"
	"fmt"
	"math"
	"os"
	"runtime"
	"strconv"
	"strings"
)

func main() {
	in := bufio.NewScanner(os.Stdin)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	fmt.Fprintf(out, "# %s\n", runtime.Version())
	for in.Scan() {
		f := strings.Fields(in.Text())
		bits, err := strconv.ParseUint(f[1], 16, 64)
		if err != nil {
			panic(err)
		}
		var s string
		if f[0] == "f32" {
			s = strconv.FormatFloat(float64(math.Float32frombits(uint32(bits))), 'e', -1, 32)
		} else {
			s = strconv.FormatFloat(math.Float64frombits(bits), 'e', -1, 64)
		}
		fmt.Fprintln(out, s)
	}
}
