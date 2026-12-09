// lockdiff's Go oracles (research/lockdiff/README.md).
//
//	go run . inventory OUT_DIR < list
//	go run . versions < pairs > versions.tsv
package main

import (
	"fmt"
	"os"
)

func main() {
	switch {
	case len(os.Args) == 3 && os.Args[1] == "inventory":
		inventory(os.Args[2])
	case len(os.Args) == 2 && os.Args[1] == "versions":
		versions()
	default:
		fmt.Fprintln(os.Stderr, "usage: go run . inventory OUT_DIR < list | go run . versions < pairs")
		os.Exit(2)
	}
}
