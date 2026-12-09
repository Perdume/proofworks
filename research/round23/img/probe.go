package main

import (
	"fmt"

	dref "github.com/distribution/reference"
	cdref "github.com/containerd/containerd/reference/docker"
	gcrname "github.com/google/go-containerregistry/pkg/name"
)

func dist(s string) string {
	n, err := dref.ParseNormalizedNamed(s)
	if err != nil {
		return "ERR"
	}
	// add default tag the way docker CLI does
	n = dref.TagNameOnly(n)
	return n.String()
}

func distStrict(s string) string {
	_, err := dref.Parse(s)
	if err != nil {
		return "ERR"
	}
	return "ok"
}

func containerd(s string) string {
	n, err := cdref.ParseDockerRef(s)
	if err != nil {
		return "ERR"
	}
	return n.String()
}

func gcr(s string) string {
	r, err := gcrname.ParseReference(s)
	if err != nil {
		return "ERR"
	}
	return r.Name() // fully-qualified
}

func gcrStrict(s string) string {
	_, err := gcrname.ParseReference(s, gcrname.StrictValidation)
	if err != nil {
		return "ERR"
	}
	return "ok"
}

func main() {
	inputs := []string{
		"nginx",
		"nginx:1.25",
		"library/nginx",
		"myreg/nginx",               // footgun: dotless first component
		"myreg.io/nginx",            // real private registry
		"localhost/nginx",           // localhost special-case
		"localhost:5000/nginx",
		"host:5000/nginx",           // host with port, no dot
		"docker.io/library/nginx",
		"index.docker.io/library/nginx",
		"registry-1.docker.io/library/nginx",
		"nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
		"nginx:1.25@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
		"UPPER/nginx",               // uppercase namespace
		"Nginx",                     // uppercase repo
		"nginx:",                    // empty tag
		"a/b/c/nginx",               // deep path
		"sub.reg.io:5000/a/b/nginx:tag",
		"192.168.0.1:5000/nginx",    // ip registry
		"gcr.io/project/img",
		"nginx@sha256:short",        // bad digest
		"foo:5000",                  // ambiguous: repo:tag or host:port?
		"busybox:latest",
		"",                          // empty
		"nginx:LATEST",              // uppercase tag (allowed)
		"a..b/nginx",                // double dot in path
	}
	fmt.Printf("%-42s | %-34s | %-34s | %-6s | %-6s\n", "INPUT", "distribution", "containerd", "dStrct", "gcrStr")
	for _, s := range inputs {
		d := dist(s)
		c := containerd(s)
		g := gcr(s)
		div := ""
		if d != c || (g != "ERR" && d != "ERR" && g != d) {
			div = "  <-- DIVERGE"
		}
		fmt.Printf("%-42q | %-34s | %-34s | %-6s | %-6s | gcr=%s%s\n",
			s, d, c, distStrict(s), gcrStrict(s), g, div)
	}
}
