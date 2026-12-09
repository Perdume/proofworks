// Generate the RFC 3986 reference-resolution oracle from Go net/url (which
// matches all RFC 3986 section 5.4 examples). The corpus is restricted to the
// subset where net/url provably equals the pure section 5.2 algorithm:
//
//   - bases are authority-ful with a non-empty absolute path and no fragment
//     (section 5.2.1: the base's fragment is irrelevant);
//   - references carry no scheme (net/url treats a scheme-ful relative ref as
//     an opaque URI and skips dot-segment removal);
//   - no empty path segments ("//"), empty authority, empty query or empty
//     fragment (net/url canonicalises those away, outside the pure algorithm).
//
// Those cases are exercised directly by the hardcoded section 5.4 table in the
// Rust test; here we want a large clean differential. Output: TSV to stdout.
//
// Run:  go run gen.go > cases.tsv
package main

import (
	"fmt"
	"math/rand"
	"net/url"
	"strings"
)

var bases = []string{
	"http://a/b/c/d;p?q",
	"http://h/p/x/",
	"https://ex.com/a/b",
	"ftp://u@srv/dir/file?k=v",
	"s://auth/p/q;m?r=1&t=2",
	"http://a/b/c/d;p",
}

// section 5.4 relative references that stay within the clean subset.
var rfc54 = []string{
	"g", "./g", "g/", "/g", "//g", "g?y", "g#s", "g?y#s", ";x", "g;x",
	"g;x?y#s", ".", "./", "..", "../", "../g", "../..", "../../", "../../g",
	"../../../g", "../../../../g", "/./g", "/../g", "g.", ".g", "g..", "..g",
	"./../g", "./g/.", "g/./h", "g/../h", "g;x=1/./y", "g;x=1/../y",
	"g?y/./x", "g?y/../x", "g#s/./x", "g#s/../x",
}

const segc = "abcdeABC0129-._~"

func randSeg(rng *rand.Rand) string {
	switch rng.Intn(6) {
	case 0:
		return "."
	case 1:
		return ".."
	default:
		n := 1 + rng.Intn(4)
		var b strings.Builder
		for i := 0; i < n; i++ {
			b.WriteByte(segc[rng.Intn(len(segc))])
		}
		return b.String()
	}
}

func randPath(rng *rand.Rand) string {
	n := 1 + rng.Intn(4)
	parts := make([]string, n)
	for i := range parts {
		parts[i] = randSeg(rng)
	}
	p := strings.Join(parts, "/")
	if rng.Intn(2) == 0 {
		p = "/" + p
	}
	return p
}

func randRef(rng *rand.Rand) string {
	var b strings.Builder
	if rng.Intn(5) == 0 {
		// authority reference with a non-empty host and an absolute path.
		b.WriteString("//")
		b.WriteString([]string{"g", "h.com", "u@h", "a.b.c"}[rng.Intn(4)])
		p := randPath(rng)
		if !strings.HasPrefix(p, "/") {
			p = "/" + p
		}
		b.WriteString(p)
	} else {
		b.WriteString(randPath(rng))
	}
	if rng.Intn(3) == 0 {
		b.WriteString("?k=")
		b.WriteString(randSeg(rng))
	}
	if rng.Intn(4) == 0 {
		b.WriteByte('#')
		b.WriteString(randSeg(rng))
	}
	return b.String()
}

// a reference is in the clean subset iff it has no empty segment, no empty
// query/fragment, and net/url does not treat it as opaque.
func clean(ref string) bool {
	if strings.ContainsAny(ref, "%") {
		return false
	}
	if strings.Contains(ref, "//") && !strings.HasPrefix(ref, "//") {
		return false // empty path segment
	}
	if strings.HasSuffix(ref, "?") || strings.HasSuffix(ref, "#") ||
		strings.Contains(ref, "?#") || strings.Contains(ref, "?&") {
		return false
	}
	r, err := url.Parse(ref)
	if err != nil || r.Opaque != "" {
		return false
	}
	// authority ref must have a non-empty host and no "//" in its path.
	if strings.HasPrefix(ref, "//") {
		if r.Host == "" {
			return false
		}
		rest := strings.TrimPrefix(ref, "//")
		slash := strings.IndexByte(rest, '/')
		if slash >= 0 && strings.Contains(rest[slash:], "//") {
			return false
		}
	}
	return true
}

func emit(base, ref string) {
	if !clean(ref) {
		return
	}
	b, e1 := url.Parse(base)
	r, e2 := url.Parse(ref)
	if e1 != nil || e2 != nil {
		return
	}
	got := b.ResolveReference(r).String()
	if strings.ContainsAny(got, "%") {
		return
	}
	// reject if resolution produced an empty path segment outside scheme://.
	if i := strings.Index(got, "://"); i >= 0 {
		after := got[i+3:]
		if j := strings.IndexByte(after, '/'); j >= 0 && strings.Contains(after[j:], "//") {
			return
		}
	}
	fmt.Printf("%s\t%s\t%s\n", base, ref, got)
}

func main() {
	rng := rand.New(rand.NewSource(0x3986_0041))
	for _, base := range bases {
		for _, ref := range rfc54 {
			emit(base, ref)
		}
	}
	for i := 0; i < 30000; i++ {
		base := bases[rng.Intn(len(bases))]
		emit(base, randRef(rng))
	}
}
