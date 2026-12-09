package main

import (
	"fmt"
	"os"

	cdref "github.com/containerd/containerd/reference/docker"
	dref "github.com/distribution/reference"
	gcrname "github.com/google/go-containerregistry/pkg/name"
)

func dist(s string) string {
	n, err := dref.ParseNormalizedNamed(s)
	if err != nil {
		return "ERR"
	}
	n = dref.TagNameOnly(n)
	return n.String()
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
	return r.Name()
}

func main() {
	inputs := []string{
		"nginx", "nginx:1.25", "library/nginx", "myreg/nginx", "myreg.io/nginx",
		"localhost/nginx", "localhost:5000/nginx", "host:5000/nginx",
		"docker.io/library/nginx", "index.docker.io/library/nginx",
		"registry-1.docker.io/library/nginx",
		"nginx@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
		"nginx:1.25@sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
		"UPPER/nginx", "Nginx", "nginx:", "a/b/c/nginx",
		"sub.reg.io:5000/a/b/nginx:tag", "192.168.0.1:5000/nginx",
		"gcr.io/project/img", "nginx@sha256:short", "foo:5000", "busybox:latest",
		"", "nginx:LATEST", "a..b/nginx",
		"MyReg/nginx", "example.com/UPPER/path", "example.com:8080/a_b/c.d/img:v1.0",
		"ubuntu", "ubuntu:20.04", "quay.io/prometheus/node-exporter",
		"ghcr.io/owner/repo:main", "registry.k8s.io/pause:3.9",
		"docker.io/nginx", "nginx:tag@sha256:bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
		"a/b", "a", "1.2.3.4/x", "reg.io/", "/nginx", "nginx/",
		"reg.io/a//b", "x:y:z", "reg.io:5000:6000/x", "foo.bar/baz:tag:tag",
		"CAPS.EXAMPLE.COM/img", "xn--d1acufc.xn--p1ai/img",
		"localhost:5000/MyApp", "no_underscore_ok/img", "a-/img", "-a/img",
	}
	w := os.Stdout
	for _, s := range inputs {
		fmt.Fprintf(w, "%q\t%s\t%s\t%s\n", s, dist(s), containerd(s), gcr(s))
	}
}
