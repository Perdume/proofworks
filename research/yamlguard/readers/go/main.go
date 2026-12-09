// Batch driver: the Go YAML readers over hex-encoded YAML streams.
//
// usage: go run . goyaml-v2|goyaml-v3|k8s|compose < hexlines > canonical-lines
//
//	goyaml-v2  gopkg.in/yaml.v2 Decoder, each document into interface{}
//	goyaml-v3  gopkg.in/yaml.v3 Decoder, each document into interface{}
//	k8s        what kubectl sends: k8s.io/apimachinery YAMLReader splits the
//	           stream, sigs.k8s.io/yaml YAMLToJSON converts each document;
//	           the JSON is the value (numbers by their JSON token)
//	compose    compose-go LoadModelWithContext with validation,
//	           interpolation, normalization, include and extends skipped: the
//	           model Docker Compose builds before applying the schema
//
// Output: one canonical line per stream (see ../README.md).
package main

import (
	"bufio"
	"bytes"
	"context"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"os"
	"reflect"
	"sort"
	"strings"
	"time"
	"unicode/utf8"

	"github.com/compose-spec/compose-go/v2/loader"
	"github.com/compose-spec/compose-go/v2/types"
	yaml2 "gopkg.in/yaml.v2"
	yaml3 "gopkg.in/yaml.v3"
	utilyaml "k8s.io/apimachinery/pkg/util/yaml"
	k8syaml "sigs.k8s.io/yaml"
)

func jstr(s string) string {
	var b strings.Builder
	b.WriteByte('"')
	for _, r := range s {
		switch {
		case r == '"':
			b.WriteString(`\"`)
		case r == '\\':
			b.WriteString(`\\`)
		case r < 0x20 || r == 0x7f:
			fmt.Fprintf(&b, `\u%04x`, r)
		default:
			b.WriteRune(r)
		}
	}
	b.WriteByte('"')
	return b.String()
}

func fbits(f float64) string {
	if math.IsNaN(f) {
		return "nan"
	}
	return fmt.Sprintf("%016x", math.Float64bits(f))
}

func utc(t time.Time) string {
	t = t.UTC()
	s := t.Format("2006-01-02T15:04:05")
	if ns := t.Nanosecond(); ns != 0 {
		s += strings.TrimRight(fmt.Sprintf(".%09d", ns), "0")
	}
	return s + "Z"
}

func str(s string) string {
	if !utf8.ValidString(s) {
		return `{"binary":"` + hex.EncodeToString([]byte(s)) + `"}`
	}
	return jstr(s)
}

func sortedMap(entries []string) string {
	sort.Strings(entries)
	return `{"map":[` + strings.Join(entries, ",") + `]}`
}

func canon(v interface{}) string {
	switch x := v.(type) {
	case nil:
		return "null"
	case bool:
		if x {
			return "true"
		}
		return "false"
	case int:
		return fmt.Sprintf(`{"int":"%d"}`, x)
	case int64:
		return fmt.Sprintf(`{"int":"%d"}`, x)
	case uint64:
		return fmt.Sprintf(`{"int":"%d"}`, x)
	case uint:
		return fmt.Sprintf(`{"int":"%d"}`, x)
	case float64:
		return `{"float":"` + fbits(x) + `"}`
	case string:
		return str(x)
	case []byte:
		return `{"binary":"` + hex.EncodeToString(x) + `"}`
	case time.Time:
		return `{"time":"` + utc(x) + `"}`
	case []interface{}:
		parts := make([]string, len(x))
		for i, e := range x {
			parts[i] = canon(e)
		}
		return "[" + strings.Join(parts, ",") + "]"
	case map[interface{}]interface{}:
		var e []string
		for k, val := range x {
			e = append(e, "["+canon(k)+","+canon(val)+"]")
		}
		return sortedMap(e)
	case map[string]interface{}:
		var e []string
		for k, val := range x {
			e = append(e, "["+str(k)+","+canon(val)+"]")
		}
		return sortedMap(e)
	case yaml2.MapSlice:
		var e []string
		for _, it := range x {
			e = append(e, "["+canon(it.Key)+","+canon(it.Value)+"]")
		}
		return sortedMap(e)
	}
	return `{"other":` + jstr(reflect.TypeOf(v).String()) + `}`
}

// canonJSON: a JSON document decoded with UseNumber; a number is an int when
// its token has no '.', 'e' or 'E'.
func canonJSON(v interface{}) string {
	switch x := v.(type) {
	case json.Number:
		s := string(x)
		if strings.ContainsAny(s, ".eE") {
			f, _ := x.Float64()
			return `{"float":"` + fbits(f) + `"}`
		}
		return `{"int":"` + s + `"}`
	case []interface{}:
		parts := make([]string, len(x))
		for i, e := range x {
			parts[i] = canonJSON(e)
		}
		return "[" + strings.Join(parts, ",") + "]"
	case map[string]interface{}:
		var e []string
		for k, val := range x {
			e = append(e, "["+jstr(k)+","+canonJSON(val)+"]")
		}
		return sortedMap(e)
	}
	return canon(v)
}

func decodeAll(text []byte, v3 bool) ([]string, error) {
	var out []string
	if v3 {
		d := yaml3.NewDecoder(bytes.NewReader(text))
		for {
			var v interface{}
			err := d.Decode(&v)
			if errors.Is(err, io.EOF) {
				return out, nil
			}
			if err != nil {
				return nil, err
			}
			out = append(out, canon(v))
		}
	}
	d := yaml2.NewDecoder(bytes.NewReader(text))
	for {
		var v interface{}
		err := d.Decode(&v)
		if errors.Is(err, io.EOF) {
			return out, nil
		}
		if err != nil {
			return nil, err
		}
		out = append(out, canon(v))
	}
}

func k8sDoc(doc []byte) (string, error) {
	// YAMLToJSON walks Go maps, so keys that collide once converted to
	// strings make the result depend on map order: run it 256 times (16 runs
	// missed it on one case in ten).
	var first []byte
	for i := 0; i < 256; i++ {
		j, err := k8syaml.YAMLToJSON(doc)
		if err != nil {
			return "", err
		}
		if i == 0 {
			first = j
		} else if !bytes.Equal(first, j) {
			return "", errors.New("nondeterministic: keys collide once converted to strings")
		}
	}
	d := json.NewDecoder(bytes.NewReader(first))
	d.UseNumber()
	var v interface{}
	if err := d.Decode(&v); err != nil {
		return "", err
	}
	return canonJSON(v), nil
}

func k8sAll(text []byte) ([]string, error) {
	r := utilyaml.NewYAMLReader(bufio.NewReader(bytes.NewReader(text)))
	var out []string
	for {
		doc, err := r.Read()
		if errors.Is(err, io.EOF) {
			return out, nil
		}
		if err != nil {
			return nil, err
		}
		c, err := k8sDoc(doc)
		if err != nil {
			return nil, err
		}
		out = append(out, c)
	}
}

func composeAll(text []byte) ([]string, error) {
	cd := types.ConfigDetails{
		WorkingDir:  "/nonexistent",
		ConfigFiles: []types.ConfigFile{{Filename: "compose.yaml", Content: text}},
		Environment: map[string]string{},
	}
	m, err := loader.LoadModelWithContext(context.Background(), cd, func(o *loader.Options) {
		o.SkipValidation = true
		o.SkipInterpolation = true
		o.SkipNormalization = true
		o.SkipResolveEnvironment = true
		o.SkipInclude = true
		o.SkipExtends = true
		o.SkipConsistencyCheck = true
		o.SetProjectName("p", true)
	})
	if err != nil {
		return nil, err
	}
	delete(m, "name") // the project name the loader adds
	return []string{canon(map[string]interface{}(m))}, nil
}

func main() {
	if len(os.Args) != 2 {
		fmt.Fprintln(os.Stderr, "usage: readers goyaml-v2|goyaml-v3|k8s|compose < hexlines")
		os.Exit(2)
	}
	var read func([]byte) ([]string, error)
	switch os.Args[1] {
	case "goyaml-v2":
		read = func(t []byte) ([]string, error) { return decodeAll(t, false) }
	case "goyaml-v3":
		read = func(t []byte) ([]string, error) { return decodeAll(t, true) }
	case "k8s":
		read = k8sAll
	case "compose":
		read = composeAll
	default:
		fmt.Fprintln(os.Stderr, "unknown reader", os.Args[1])
		os.Exit(2)
	}
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<26)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for in.Scan() {
		text, err := hex.DecodeString(strings.TrimSpace(in.Text()))
		if err != nil {
			fmt.Fprintln(os.Stderr, "bad hex line")
			os.Exit(2)
		}
		res := func() (res string) {
			defer func() {
				if r := recover(); r != nil {
					res = `{"error":` + jstr(fmt.Sprintf("panic: %v", r)) + `}`
				}
			}()
			docs, err := read(text)
			if err != nil {
				msg := strings.ReplaceAll(err.Error(), "\n", " ")
				if len(msg) > 300 {
					msg = msg[:300]
				}
				return `{"error":` + jstr(fmt.Sprintf("%T: %s", err, msg)) + `}`
			}
			return "[" + strings.Join(docs, ",") + "]"
		}()
		out.WriteString(res + "\n")
	}
}
