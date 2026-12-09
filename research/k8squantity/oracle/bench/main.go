// Same workload as crates/k8squantity/examples/bench.rs, on apimachinery.
//
//	cd research/k8squantity/oracle && go run ./bench ../corpus/realistic.txt
package main

import (
	"fmt"
	"os"
	"strings"
	"time"

	"k8s.io/apimachinery/pkg/api/resource"
)

func main() {
	b, _ := os.ReadFile(os.Args[1])
	inputs := strings.Split(strings.TrimRight(string(b), "\n"), "\n")
	rounds := 2000
	sink := 0
	t := time.Now()
	for r := 0; r < rounds; r++ {
		for _, s := range inputs {
			if q, err := resource.ParseQuantity(s); err == nil {
				sink += len(q.String()) + int(q.Value())
			}
		}
	}
	n := rounds * len(inputs)
	el := time.Since(t)
	fmt.Printf("apimachinery: %d parse+String+Value in %v: %.0f ns/op (%d)\n", n, el, float64(el.Nanoseconds())/float64(n), sink)
}
