package main

import (
	"encoding/base32"
	"encoding/hex"
	"fmt"
)

func dtry(enc *base32.Encoding, s string) string {
	b, err := enc.DecodeString(s)
	if err != nil {
		return "ERR:" + err.Error()
	}
	return "OK:" + hex.EncodeToString(b)
}

func main() {
	std := base32.StdEncoding
	for _, s := range []string{"MY======", "MZ======", "MA======", "M======="} {
		fmt.Printf("  Go std.DecodeString %-12q -> %s\n", s, dtry(std, s))
	}
	// re-encode check for a non-canonical input
	b, _ := std.DecodeString("MZ======")
	fmt.Printf("  Go decode(MZ======)=%x re-encode=%q\n", b, std.EncodeToString(b))
}
