// Go rs/cors probe for research/corsguard/frameworks.
//
//	go run . ../cases.json
//
// Prints JSON lines (see ../run.py). Each config wraps a net/http mux in
// cors.New(...).Handler and serves it on a real loopback listener
// (httptest.NewServer), so the response is what a Go server sends.
package main

import (
	"encoding/json"
	"fmt"
	"io"
	"log"
	"net/http"
	"net/http/httptest"
	"os"
	"regexp"
	"runtime/debug"
	"sort"
	"strings"

	"github.com/rs/cors"
)

type config struct {
	ID             string          `json:"id"`
	Origins        json.RawMessage `json:"origins"`
	Credentials    bool            `json:"credentials"`
	Methods        json.RawMessage `json:"methods"`
	Headers        json.RawMessage `json:"headers"`
	Expose         json.RawMessage `json:"expose"`
	MaxAge         *int            `json:"max_age"`
	PrivateNetwork bool            `json:"private_network"`
}

type request struct {
	ID      string            `json:"id"`
	Method  string            `json:"method"`
	Path    string            `json:"path"`
	Headers map[string]string `json:"headers"`
	Body    string            `json:"body"`
}

type cases struct {
	Configs  []config  `json:"configs"`
	Requests []request `json:"requests"`
}

var out = json.NewEncoder(os.Stdout)

func emit(v map[string]any) {
	out.SetEscapeHTML(false)
	if err := out.Encode(v); err != nil {
		panic(err)
	}
}

// list decodes a "*" | [..] | null field into a string list (nil when absent).
func list(raw json.RawMessage) []string {
	if len(raw) == 0 || string(raw) == "null" {
		return nil
	}
	var s string
	if json.Unmarshal(raw, &s) == nil {
		return []string{s}
	}
	var l []string
	if err := json.Unmarshal(raw, &l); err != nil {
		panic(err)
	}
	return l
}

func quoteList(l []string) string {
	q := make([]string, len(l))
	for i, s := range l {
		q[i] = fmt.Sprintf("%q", s)
	}
	return "[]string{" + strings.Join(q, ", ") + "}"
}

// options maps an abstract config to cors.Options plus the Go source it stands for.
func options(c config) (*cors.Options, string) {
	var o cors.Options
	var src []string
	var origins any
	if err := json.Unmarshal(c.Origins, &origins); err != nil {
		panic(err)
	}
	switch v := origins.(type) {
	case string:
		if v == "default" {
			return nil, "cors.Default().Handler(mux)"
		}
		o.AllowedOrigins = []string{v}
		src = append(src, "AllowedOrigins: "+quoteList(o.AllowedOrigins))
	case []any:
		for _, s := range v {
			o.AllowedOrigins = append(o.AllowedOrigins, s.(string))
		}
		src = append(src, "AllowedOrigins: "+quoteList(o.AllowedOrigins))
	case map[string]any:
		if p, ok := v["pattern"].(string); ok {
			o.AllowedOrigins = []string{p}
			src = append(src, "AllowedOrigins: "+quoteList(o.AllowedOrigins))
		} else {
			// rs/cors has no regex option; the idiom is AllowOriginFunc with regexp.
			re := regexp.MustCompile(v["regex"].(string))
			o.AllowOriginFunc = re.MatchString
			src = append(src, fmt.Sprintf("AllowOriginFunc: regexp.MustCompile(%q).MatchString", v["regex"]))
		}
	}
	if c.Credentials {
		o.AllowCredentials = true
		src = append(src, "AllowCredentials: true")
	}
	if l := list(c.Methods); l != nil {
		o.AllowedMethods = l
		src = append(src, "AllowedMethods: "+quoteList(l))
	}
	if l := list(c.Headers); l != nil {
		o.AllowedHeaders = l
		src = append(src, "AllowedHeaders: "+quoteList(l))
	}
	if l := list(c.Expose); l != nil {
		o.ExposedHeaders = l
		src = append(src, "ExposedHeaders: "+quoteList(l))
	}
	if c.MaxAge != nil {
		o.MaxAge = *c.MaxAge
		src = append(src, fmt.Sprintf("MaxAge: %d", *c.MaxAge))
	}
	if c.PrivateNetwork {
		o.AllowPrivateNetwork = true
		src = append(src, "AllowPrivateNetwork: true")
	}
	return &o, "cors.New(cors.Options{" + strings.Join(src, ", ") + "}).Handler(mux)"
}

func mux() http.Handler {
	m := http.NewServeMux()
	m.HandleFunc("/r", func(w http.ResponseWriter, r *http.Request) {
		switch r.Method {
		case "GET", "HEAD", "POST", "PUT", "DELETE", "PATCH":
			w.Header().Set("X-Handler", "hit")
			w.Header().Set("X-Total-Count", "5")
			w.Header().Set("Content-Type", "text/plain")
			io.WriteString(w, "ok")
		default:
			http.Error(w, "method not allowed", http.StatusMethodNotAllowed)
		}
	})
	m.HandleFunc("GET /boom", func(w http.ResponseWriter, r *http.Request) {
		panic("boom")
	})
	return m
}

func main() {
	data, err := os.ReadFile(os.Args[1])
	if err != nil {
		panic(err)
	}
	var cs cases
	if err := json.Unmarshal(data, &cs); err != nil {
		panic(err)
	}
	version := "unknown"
	if bi, ok := debug.ReadBuildInfo(); ok {
		for _, d := range bi.Deps {
			if d.Path == "github.com/rs/cors" {
				version = d.Version
			}
		}
	}
	emit(map[string]any{"type": "meta", "framework": "go-rs-cors", "versions": map[string]string{"github.com/rs/cors": version}})
	client := &http.Client{
		Transport:     &http.Transport{DisableKeepAlives: true, Proxy: nil},
		CheckRedirect: func(*http.Request, []*http.Request) error { return http.ErrUseLastResponse },
	}
	for _, c := range cs.Configs {
		o, src := options(c)
		var h http.Handler
		if o == nil {
			h = cors.Default().Handler(mux())
		} else {
			h = cors.New(*o).Handler(mux())
		}
		emit(map[string]any{"type": "config", "config": c.ID, "native": src})
		srv := httptest.NewUnstartedServer(h)
		srv.Config.ErrorLog = log.New(io.Discard, "", 0)
		srv.Start()
		for _, rq := range cs.Requests {
			req, err := http.NewRequest(rq.Method, srv.URL+rq.Path, strings.NewReader(rq.Body))
			if err != nil {
				panic(err)
			}
			req.Host = "api.example"
			for k, v := range rq.Headers {
				req.Header.Set(k, v)
			}
			resp, err := client.Do(req)
			if err != nil {
				msg := err.Error()
				if strings.HasSuffix(msg, "EOF") {
					msg = "EOF"
				}
				emit(map[string]any{"type": "row", "config": c.ID, "request": rq.ID, "status": "error: " + msg, "headers": [][2]string{}})
				continue
			}
			io.Copy(io.Discard, resp.Body)
			resp.Body.Close()
			names := make([]string, 0, len(resp.Header))
			for k := range resp.Header {
				names = append(names, k)
			}
			sort.Strings(names)
			pairs := [][2]string{}
			for _, k := range names {
				for _, v := range resp.Header[k] {
					pairs = append(pairs, [2]string{k, v})
				}
			}
			emit(map[string]any{"type": "row", "config": c.ID, "request": rq.ID, "status": resp.StatusCode, "headers": pairs})
		}
		srv.Close()
	}
}
