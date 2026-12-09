// Go TOML parsers for tomlguard's oracle record.
// usage: driver PARSER DOCS.json > OUT.json   (see ../py/driver.py)
// PARSER: burntsushi (github.com/BurntSushi/toml) | gotoml (github.com/pelletier/go-toml/v2)
package main

import (
	"encoding/hex"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"math"
	"os"
	"strings"
	"time"

	bs "github.com/BurntSushi/toml"
	gt "github.com/pelletier/go-toml/v2"
)

func bits(f float64) string {
	if math.IsNaN(f) {
		return "nan"
	}
	var b [8]byte
	binary.BigEndian.PutUint64(b[:], math.Float64bits(f))
	return hex.EncodeToString(b[:])
}

func tag(v any) any {
	switch x := v.(type) {
	case bool:
		return []any{"b", x}
	case int64:
		return []any{"i", fmt.Sprint(x)}
	case uint64:
		return []any{"i", fmt.Sprint(x)}
	case float64:
		return []any{"f", bits(x)}
	case string:
		return []any{"s", x}
	case time.Time:
		// BurntSushi marks local types with special locations.
		switch x.Location().String() {
		case "datetime-local":
			return []any{"dt", x.Format("2006-01-02T15:04:05.999999999")}
		case "date-local":
			return []any{"dt", x.Format("2006-01-02")}
		case "time-local":
			return []any{"dt", x.Format("15:04:05.999999999")}
		}
		return []any{"dt", x.Format(time.RFC3339Nano)}
	case gt.LocalDateTime:
		return []any{"dt", x.String()}
	case gt.LocalDate:
		return []any{"dt", x.String()}
	case gt.LocalTime:
		return []any{"dt", x.String()}
	case map[string]any:
		m := map[string]any{}
		for k, e := range x {
			m[k] = tag(e)
		}
		return []any{"t", m}
	case []map[string]any:
		a := []any{}
		for _, e := range x {
			a = append(a, tag(e))
		}
		return []any{"a", a}
	case []any:
		a := []any{}
		for _, e := range x {
			a = append(a, tag(e))
		}
		return []any{"a", a}
	}
	return []any{"?", fmt.Sprintf("%T %v", v, v)}
}

func main() {
	parser := os.Args[1]
	raw, err := os.ReadFile(os.Args[2])
	if err != nil {
		panic(err)
	}
	var docs [][2]string
	if err := json.Unmarshal(raw, &docs); err != nil {
		panic(err)
	}
	out := map[string]any{}
	for _, d := range docs {
		name, text := d[0], d[1]
		var m map[string]any
		func() {
			defer func() {
				if r := recover(); r != nil {
					err = fmt.Errorf("panic: %v", r)
				}
			}()
			m = nil
			switch parser {
			case "burntsushi":
				_, err = bs.Decode(text, &m)
			case "gotoml":
				err = gt.Unmarshal([]byte(text), &m)
			default:
				panic("unknown parser")
			}
		}()
		if err != nil {
			msg := strings.SplitN(err.Error(), "\n", 2)[0]
			if len(msg) > 200 {
				msg = msg[:200]
			}
			out[name] = map[string]any{"ok": false, "e": msg}
		} else {
			if m == nil {
				m = map[string]any{}
			}
			out[name] = map[string]any{"ok": true, "v": tag(m)}
		}
	}
	enc := json.NewEncoder(os.Stdout)
	enc.SetEscapeHTML(false)
	enc.Encode(out)
}
