package main

import (
	"encoding/json"
	"fmt"
	"os"
	"sort"
	"strconv"
	"strings"
)

func render(v interface{}) string {
	switch x := v.(type) {
	case map[string]interface{}:
		keys := make([]string, 0, len(x))
		for k := range x {
			keys = append(keys, k)
		}
		sort.Strings(keys)
		parts := make([]string, 0, len(x))
		for _, k := range keys {
			parts = append(parts, k+":"+render(x[k]))
		}
		return "{" + strings.Join(parts, ",") + "}"
	case float64:
		s := strconv.FormatFloat(x, 'g', -1, 64)
		if x == float64(int64(x)) && !strings.ContainsAny(s, ".eE") {
			return "i:" + s
		}
		return "f:" + s
	case string:
		return "s:" + strings.Trim(strconv.QuoteToASCII(x), "\"")
	case nil:
		return "null"
	default:
		return fmt.Sprintf("%v", x)
	}
}

func main() {
	raw, _ := os.ReadFile("/tmp/probe_r17/js/cases.json")
	var data struct {
		Cases map[string]string `json:"cases"`
	}
	json.Unmarshal(raw, &data)
	out := map[string]string{}
	for name, doc := range data.Cases {
		var v interface{}
		err := json.Unmarshal([]byte(doc), &v) // default: numbers -> float64
		if err != nil {
			out[name] = "ERR:" + err.Error()
			continue
		}
		out[name] = render(v)
	}
	res := map[string]interface{}{"go encoding/json": out}
	b, _ := json.Marshal(res)
	os.WriteFile("/tmp/probe_r17/js/o_go.json", b, 0644)
	println("go done")
}
