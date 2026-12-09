package main

import (
	"encoding/json"
	"net/url"
	"os"
	"sort"
)

func main() {
	raw, _ := os.ReadFile("/tmp/probe_r16/qs/cases.json")
	var data struct {
		Cases map[string]string `json:"cases"`
	}
	json.Unmarshal(raw, &data)
	out := map[string]interface{}{}
	for name, q := range data.Cases {
		v, err := url.ParseQuery(q)
		if err != nil {
			// ParseQuery may return partial values plus an error; record both.
			norm := map[string][]string{}
			for k, vals := range v {
				norm[k] = vals
			}
			out[name] = map[string]interface{}{"err": err.Error(), "partial": norm}
			continue
		}
		norm := map[string][]string{}
		keys := make([]string, 0, len(v))
		for k := range v {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		for _, k := range keys {
			norm[k] = v[k]
		}
		out[name] = norm
	}
	res := map[string]interface{}{"go net/url ParseQuery": out}
	b, _ := json.Marshal(res)
	os.WriteFile("/tmp/probe_r16/qs/o_go.json", b, 0644)
	println("go done")
}
