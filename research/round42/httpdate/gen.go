// Generate the HTTP-date oracle from Go net/http.ParseTime (RFC 9110 §5.6.7)
// and http.TimeFormat. Emits TSV: input \t ("unix|canonical" | "ERR").
// Valid inputs are built in all three formats with a GMT zone; invalids are
// structural mutations and junk. RFC 850 non-GMT zones (a net/http leniency
// outside RFC 9110) are not generated.
//
// Run:  go run gen.go > cases.tsv
package main

import (
	"fmt"
	"math/rand"
	"net/http"
	"strings"
	"time"
)

func verdict(s string) string {
	t, err := http.ParseTime(s)
	if err != nil {
		return "ERR"
	}
	return fmt.Sprintf("%d|%s", t.Unix(), t.UTC().Format(http.TimeFormat))
}

var seen = map[string]bool{}

func emit(s string) {
	if seen[s] {
		return
	}
	seen[s] = true
	fmt.Printf("%s\t%s\n", s, verdict(s))
}

func main() {
	rng := rand.New(rand.NewSource(0x9110_0042))
	lo := time.Date(0, 1, 1, 0, 0, 0, 0, time.UTC).Unix()
	hi := time.Date(9999, 12, 31, 23, 59, 59, 0, time.UTC).Unix()

	for i := 0; i < 15000; i++ {
		u := lo + rng.Int63n(hi-lo)
		t := time.Unix(u, 0).UTC()
		imf := t.Format("Mon, 02 Jan 2006 15:04:05") + " GMT"
		rfc850 := t.Format("Monday, 02-Jan-06 15:04:05") + " GMT"
		asc := t.Format("Mon Jan _2 15:04:05 2006")
		emit(imf)
		emit(rfc850)
		emit(asc)
		// a one-space single-digit asctime variant ("Nov 6" vs "Nov  6").
		if t.Day() < 10 {
			emit(strings.Replace(asc, "  ", " ", 1))
		}
	}

	// structural invalids built from a fixed valid IMF date.
	base := "Sun, 06 Nov 1994 08:49:37 GMT"
	muts := []string{
		"Sun, 06 Nov 1994 08:49:37 UTC",   // non-GMT (IMF literal)
		"Sun, 06 Nov 1994 08:49:37",       // no zone
		"Sun, 6 Nov 1994 08:49:37 GMT",    // 1-digit day
		"Sun, 06 Nov 94 08:49:37 GMT",     // 2-digit year in IMF
		"Sun, 06 Nov 1994 24:00:00 GMT",   // hour 24
		"Sun, 06 Nov 1994 08:60:00 GMT",   // min 60
		"Sun, 06 Nov 1994 08:49:60 GMT",   // leap second
		"Sun, 30 Feb 1994 08:49:37 GMT",   // Feb 30
		"Sun, 29 Feb 1995 08:49:37 GMT",   // non-leap Feb 29
		"Xyz, 06 Nov 1994 08:49:37 GMT",   // bad weekday
		"Sun, 06 Xxx 1994 08:49:37 GMT",   // bad month
		"Sun, 00 Nov 1994 08:49:37 GMT",   // day 0
		"Sun, 32 Nov 1994 08:49:37 GMT",   // day 32
		"Sun, 06 Nov 10000 08:49:37 GMT",  // 5-digit year
		"Sunday, 06-Nov-94 08:49:37",      // RFC850 no zone
		"Sunday, 6-Nov-94 08:49:37 GMT",   // RFC850 1-digit day
		"Sun, 06-Nov-94 08:49:37 GMT",     // RFC850 short weekday
		"Mon Xxx  6 08:49:37 1994",        // asctime bad month
		"Mon Nov 6 08:49:37 94",           // asctime 2-digit year
		base + " ",                        // trailing space
		" " + base,                        // leading space
		"",
		"not a date",
	}
	for _, m := range muts {
		emit(m)
	}

	// random junk
	alpha := "abcdefABCDEF0123456789 ,:-GMTSunMonJanFeb"
	for i := 0; i < 8000; i++ {
		n := rng.Intn(32)
		var b strings.Builder
		for j := 0; j < n; j++ {
			b.WriteByte(alpha[rng.Intn(len(alpha))])
		}
		emit(b.String())
	}
}
