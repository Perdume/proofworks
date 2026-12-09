// typedump: the Go types `docker compose config` marshals (compose-go's
// types.Project and everything it reaches), as JSON, for
// research/composespec/gentypes.py which writes crates/composespec/src/gotypes.rs.
//
// For each struct: its fields in declaration order with their Go type, `yaml`
// tag, whether the field is embedded, and which of the methods compose-go
// relies on (MarshalYAML, DecodeMapstructure, IsZero) the field type has.
package main

import (
	"encoding/json"
	"os"
	"reflect"
	"strings"

	"github.com/compose-spec/compose-go/v2/types"
)

type field struct {
	Name     string `json:"name"`
	Type     string `json:"type"`
	Kind     string `json:"kind"`
	YAML     string `json:"yaml"`
	Embedded bool   `json:"embedded"`
	Exported bool   `json:"exported"`
	Methods  string `json:"methods"`
}

type strct struct {
	Name    string  `json:"name"`
	Methods string  `json:"methods"`
	Fields  []field `json:"fields"`
}

var seen = map[reflect.Type]bool{}
var queue []reflect.Type

func enqueue(t reflect.Type) {
	for t.Kind() == reflect.Ptr || t.Kind() == reflect.Slice || t.Kind() == reflect.Map || t.Kind() == reflect.Array {
		if t.Kind() == reflect.Map {
			enqueue(t.Key())
		}
		t = t.Elem()
	}
	if t.Kind() == reflect.Struct && !seen[t] && strings.Contains(t.PkgPath(), "compose") {
		seen[t] = true
		queue = append(queue, t)
	}
}

func methods(t reflect.Type) string {
	var m []string
	for _, n := range []string{"MarshalYAML", "DecodeMapstructure", "IsZero"} {
		if _, ok := t.MethodByName(n); ok {
			m = append(m, n)
		} else if _, ok := reflect.PointerTo(t).MethodByName(n); ok {
			m = append(m, "*"+n)
		}
	}
	return strings.Join(m, ",")
}

func main() {
	enqueue(reflect.TypeOf(types.Project{}))
	var out []strct
	for len(queue) > 0 {
		t := queue[0]
		queue = queue[1:]
		s := strct{Name: t.String(), Methods: methods(t)}
		for i := 0; i < t.NumField(); i++ {
			f := t.Field(i)
			s.Fields = append(s.Fields, field{
				Name: f.Name, Type: f.Type.String(), Kind: f.Type.Kind().String(), YAML: f.Tag.Get("yaml"),
				Embedded: f.Anonymous, Exported: f.IsExported(), Methods: methods(f.Type),
			})
			enqueue(f.Type)
		}
		out = append(out, s)
	}
	enc := json.NewEncoder(os.Stdout)
	enc.SetIndent("", " ")
	enc.Encode(out)
}
