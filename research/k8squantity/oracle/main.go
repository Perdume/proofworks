// Oracle for crates/k8squantity: runs k8s.io/apimachinery/pkg/api/resource
// over escaped input lines and prints one escaped TSV result line per input.
//
//	go run . parse < inputs.txt     # ParseQuantity + every accessor
//	go run . pairs < pairs.tsv      # Cmp, Add, Sub on "a<TAB>b"
//	go run . mul   < mul.tsv        # Mul on "a<TAB>int64"
//	go run . json  < tokens.txt     # UnmarshalJSON on raw tokens
//
// Escaping (both directions): bytes 0x20..0x7e except '\' are verbatim,
// '\' is "\\", anything else is "\xHH".
package main

import (
	"bufio"
	"fmt"
	"math"
	"os"
	"reflect"
	"strconv"
	"strings"

	"k8s.io/apimachinery/pkg/api/resource"
)

func unesc(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		if s[i] == '\\' && i+1 < len(s) {
			if s[i+1] == '\\' {
				b.WriteByte('\\')
				i++
				continue
			}
			if s[i+1] == 'x' && i+3 < len(s) {
				v, _ := strconv.ParseUint(s[i+2:i+4], 16, 8)
				b.WriteByte(byte(v))
				i += 3
				continue
			}
		}
		b.WriteByte(s[i])
	}
	return b.String()
}

func esc(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		c := s[i]
		switch {
		case c == '\\':
			b.WriteString(`\\`)
		case c >= 0x20 && c <= 0x7e:
			b.WriteByte(c)
		default:
			fmt.Fprintf(&b, `\x%02x`, c)
		}
	}
	return b.String()
}

func errKind(err error) string {
	switch err {
	case resource.ErrFormatWrong:
		return "ERR\tformat"
	case resource.ErrNumeric:
		return "ERR\tnumeric"
	case resource.ErrSuffix:
		return "ERR\tsuffix"
	}
	return "ERR\t" + err.Error()
}

func repr(q resource.Quantity) string {
	d := reflect.ValueOf(q).FieldByName("d").Field(0)
	if d.IsNil() {
		return "I"
	}
	return "D"
}

func guard(f func() string) (out string) {
	defer func() {
		if r := recover(); r != nil {
			out = "PANIC"
		}
	}()
	return f()
}

func canon(q resource.Quantity) string {
	n, s := q.CanonicalizeBytes(nil)
	return string(n) + string(s)
}

func parseLine(in string) string {
	return guard(func() string {
		q, err := resource.ParseQuantity(in)
		if err != nil {
			return errKind(err)
		}
		// Order matters: AsDec converts the representation in place.
		str := q.String()
		c := canon(q)
		r := repr(q)
		i64 := "-"
		if v, ok := q.AsInt64(); ok {
			i64 = strconv.FormatInt(v, 10)
		}
		val := q.Value()
		milli := q.MilliValue()
		f := math.Float64bits(q.AsApproximateFloat64())
		d := q.AsDec()
		return fmt.Sprintf("OK\t%s\t%s\t%s\t%s\t%s\t%d\t%d\t%d\t%s\t%016x",
			esc(str), esc(c), q.Format, r, d.UnscaledBig().String(), d.Scale(), val, milli, i64, f)
	})
}

func cmpStr(c int) string {
	return strconv.Itoa(c)
}

func pairLine(a, b string) string {
	qa, err1 := resource.ParseQuantity(a)
	qb, err2 := resource.ParseQuantity(b)
	if err1 != nil || err2 != nil {
		return "SKIP"
	}
	c := guard(func() string { x, y := qa.DeepCopy(), qb.DeepCopy(); return cmpStr(x.Cmp(y)) })
	add := guard(func() string {
		x := qa.DeepCopy()
		x.Add(qb.DeepCopy())
		return esc(x.String()) + "\t" + string(x.Format)
	})
	sub := guard(func() string {
		x := qa.DeepCopy()
		x.Sub(qb.DeepCopy())
		return esc(x.String()) + "\t" + string(x.Format)
	})
	return c + "\t" + add + "\t" + sub
}

func mulLine(a, ys string) string {
	q, err := resource.ParseQuantity(a)
	y, err2 := strconv.ParseInt(ys, 10, 64)
	if err != nil || err2 != nil {
		return "SKIP"
	}
	return guard(func() string {
		ok := q.Mul(y)
		return fmt.Sprintf("%s\t%s\t%v", esc(q.String()), q.Format, ok)
	})
}

func jsonLine(raw string) string {
	return guard(func() string {
		var q resource.Quantity
		if err := q.UnmarshalJSON([]byte(raw)); err != nil {
			return errKind(err)
		}
		return fmt.Sprintf("OK\t%s\t%s", esc(q.String()), q.Format)
	})
}

func main() {
	mode := os.Args[1]
	sc := bufio.NewScanner(os.Stdin)
	sc.Buffer(make([]byte, 1<<20), 1<<26)
	w := bufio.NewWriter(os.Stdout)
	defer w.Flush()
	for sc.Scan() {
		line := sc.Text()
		var out string
		switch mode {
		case "parse":
			out = parseLine(unesc(line))
		case "pairs", "mul":
			parts := strings.SplitN(line, "\t", 2)
			if mode == "pairs" {
				out = pairLine(unesc(parts[0]), unesc(parts[1]))
			} else {
				out = mulLine(unesc(parts[0]), parts[1])
			}
		case "json":
			out = jsonLine(unesc(line))
		}
		fmt.Fprintf(w, "%s\t%s\n", line, out)
	}
}
