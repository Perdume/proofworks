// Go oracle for the protocanon differential: google.golang.org/protobuf.
//
//	oracle-go gen          generated code (protoc-gen-go, fast-path codec)
//	oracle-go dyn SET.pb   dynamicpb from the descriptor set (reflective codec)
//
// Reads lines "TYPE HEX" on stdin, writes "OK <dump>" or "ERR <reason>" per
// line, where <dump> is the neutral JSON of crates/protocanon/src/dump.rs.
package main

import (
	"bufio"
	"encoding/hex"
	"fmt"
	"math"
	"os"
	"sort"
	"strings"

	"google.golang.org/protobuf/proto"
	"google.golang.org/protobuf/reflect/protodesc"
	"google.golang.org/protobuf/reflect/protoreflect"
	"google.golang.org/protobuf/reflect/protoregistry"
	"google.golang.org/protobuf/types/descriptorpb"
	"google.golang.org/protobuf/types/dynamicpb"

	_ "protocanon/oracle/gen/pc2"
	_ "protocanon/oracle/gen/pc3"
	_ "protocanon/oracle/gen/pce"
)

func scalar(sb *strings.Builder, fd protoreflect.FieldDescriptor, v protoreflect.Value) {
	switch fd.Kind() {
	case protoreflect.Int32Kind, protoreflect.Sint32Kind, protoreflect.Sfixed32Kind,
		protoreflect.Int64Kind, protoreflect.Sint64Kind, protoreflect.Sfixed64Kind:
		fmt.Fprintf(sb, "\"i:%d\"", v.Int())
	case protoreflect.Uint32Kind, protoreflect.Fixed32Kind, protoreflect.Uint64Kind, protoreflect.Fixed64Kind:
		fmt.Fprintf(sb, "\"i:%d\"", v.Uint())
	case protoreflect.BoolKind:
		if v.Bool() {
			sb.WriteString("\"b:1\"")
		} else {
			sb.WriteString("\"b:0\"")
		}
	case protoreflect.EnumKind:
		fmt.Fprintf(sb, "\"e:%d\"", int32(v.Enum()))
	case protoreflect.FloatKind:
		fmt.Fprintf(sb, "\"f:%08x\"", math.Float32bits(float32(v.Float())))
	case protoreflect.DoubleKind:
		fmt.Fprintf(sb, "\"d:%016x\"", math.Float64bits(v.Float()))
	case protoreflect.StringKind:
		sb.WriteString("\"s:" + hex.EncodeToString([]byte(v.String())) + "\"")
	case protoreflect.BytesKind:
		sb.WriteString("\"y:" + hex.EncodeToString(v.Bytes()) + "\"")
	case protoreflect.MessageKind, protoreflect.GroupKind:
		message(sb, v.Message())
	}
}

func message(sb *strings.Builder, m protoreflect.Message) {
	type fv struct {
		fd protoreflect.FieldDescriptor
		v  protoreflect.Value
	}
	var fs []fv
	m.Range(func(fd protoreflect.FieldDescriptor, v protoreflect.Value) bool {
		fs = append(fs, fv{fd, v})
		return true
	})
	sort.Slice(fs, func(i, j int) bool { return fs[i].fd.Number() < fs[j].fd.Number() })
	sb.WriteString("{\"f\":[")
	for i, x := range fs {
		if i > 0 {
			sb.WriteString(",")
		}
		fmt.Fprintf(sb, "[%d,", x.fd.Number())
		switch {
		case x.fd.IsMap():
			sb.WriteString("{\"m\":[")
			first := true
			x.v.Map().Range(func(k protoreflect.MapKey, v protoreflect.Value) bool {
				if !first {
					sb.WriteString(",")
				}
				first = false
				sb.WriteString("[")
				scalar(sb, x.fd.MapKey(), k.Value())
				sb.WriteString(",")
				scalar(sb, x.fd.MapValue(), v)
				sb.WriteString("]")
				return true
			})
			sb.WriteString("]}")
		case x.fd.IsList():
			sb.WriteString("{\"r\":[")
			l := x.v.List()
			for j := 0; j < l.Len(); j++ {
				if j > 0 {
					sb.WriteString(",")
				}
				scalar(sb, x.fd, l.Get(j))
			}
			sb.WriteString("]}")
		default:
			scalar(sb, x.fd, x.v)
		}
		sb.WriteString("]")
	}
	sb.WriteString("]")
	if u := m.GetUnknown(); len(u) > 0 {
		sb.WriteString(",\"u\":\"" + hex.EncodeToString(u) + "\"")
	}
	sb.WriteString("}")
}

func main() {
	mode := "gen"
	if len(os.Args) > 1 {
		mode = os.Args[1]
	}
	var files *protoregistry.Files
	if mode == "dyn" {
		raw, err := os.ReadFile(os.Args[2])
		if err != nil {
			panic(err)
		}
		var set descriptorpb.FileDescriptorSet
		if err := proto.Unmarshal(raw, &set); err != nil {
			panic(err)
		}
		files, err = protodesc.NewFiles(&set)
		if err != nil {
			panic(err)
		}
	}
	in := bufio.NewScanner(os.Stdin)
	in.Buffer(make([]byte, 1<<20), 1<<28)
	out := bufio.NewWriter(os.Stdout)
	defer out.Flush()
	for in.Scan() {
		line := strings.TrimSpace(in.Text())
		if line == "" {
			continue
		}
		name, hx, _ := strings.Cut(line, " ")
		b, err := hex.DecodeString(hx)
		if err != nil {
			panic(err)
		}
		var m proto.Message
		if mode == "dyn" {
			d, err := files.FindDescriptorByName(protoreflect.FullName(name))
			if err != nil {
				panic(err)
			}
			m = dynamicpb.NewMessage(d.(protoreflect.MessageDescriptor))
		} else {
			mt, err := protoregistry.GlobalTypes.FindMessageByName(protoreflect.FullName(name))
			if err != nil {
				panic(err)
			}
			m = mt.New().Interface()
		}
		if err := proto.Unmarshal(b, m); err != nil {
			fmt.Fprintf(out, "ERR %s\n", strings.ReplaceAll(err.Error(), "\n", " "))
			continue
		}
		var sb strings.Builder
		message(&sb, m.ProtoReflect())
		fmt.Fprintf(out, "OK %s\n", sb.String())
	}
}
