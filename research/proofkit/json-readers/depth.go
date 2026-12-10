// How deep an array may nest before Go's encoding/json refuses it.
//
//	go run research/proofkit/json-readers/depth.go
package main

import (
	"encoding/json"
	"fmt"
	"runtime"
	"strings"
)

func read(levels int) error {
	var v any
	return json.Unmarshal([]byte(strings.Repeat("[", levels)+strings.Repeat("]", levels)), &v)
}

func main() {
	low, high := 1, 200000
	for low < high {
		middle := (low + high + 1) / 2
		if read(middle) == nil {
			low = middle
		} else {
			high = middle - 1
		}
	}
	fmt.Printf("%s json.Unmarshal: reads %d levels, refuses %d (%v)\n", runtime.Version(), low, low+1, read(low+1))
}
