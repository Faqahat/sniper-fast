package mon2

import (
	"encoding/json"
	"strconv"

	"dipmon/internal/core"
)

// sec: a dipmon v1 section's JSON by its key (nil = the run has none).
func sec(v *core.View, key string) *core.JObj {
	if v == nil || v.D52 == nil {
		return nil
	}
	for _, s := range v.D52.Sections {
		if s.Key == key {
			return s.JSON
		}
	}
	return nil
}

// secKeys: the section keys with a prefix, in order.
func secKeys(v *core.View, pre string) []string {
	var out []string
	if v == nil || v.D52 == nil {
		return nil
	}
	for _, s := range v.D52.Sections {
		if len(s.Key) >= len(pre) && s.Key[:len(pre)] == pre && s.JSON != nil {
			out = append(out, s.Key)
		}
	}
	return out
}

// jget walks a path of object keys / list indexes ("3") through JObj / map / list values.
func jget(x any, path ...string) any {
	for _, p := range path {
		switch o := x.(type) {
		case *core.JObj:
			if o == nil {
				return nil
			}
			v, ok := o.Get(p)
			if !ok {
				return nil
			}
			x = v
		case map[string]any:
			x = o[p]
		case []any:
			i, err := strconv.Atoi(p)
			if err != nil || i < 0 || i >= len(o) {
				return nil
			}
			x = o[i]
		default:
			return nil
		}
	}
	return x
}

// jnum: a number of any of the encodings the sections use.
func jnum(x any) (float64, bool) {
	switch v := x.(type) {
	case int:
		return float64(v), true
	case int64:
		return float64(v), true
	case int32:
		return float64(v), true
	case uint64:
		return float64(v), true
	case float64:
		return v, true
	case float32:
		return float64(v), true
	case core.PyFloat:
		return float64(v), true
	case core.Num:
		if !v.Ok() {
			return 0, false
		}
		return v.Float(), true
	case json.Number:
		f, err := v.Float64()
		return f, err == nil
	case string:
		f, err := strconv.ParseFloat(v, 64)
		return f, err == nil
	}
	return 0, false
}

func jf(x any, path ...string) float64 {
	f, _ := jnum(jget(x, path...))
	return f
}

func jstr(x any, path ...string) string {
	switch v := jget(x, path...).(type) {
	case string:
		return v
	case nil:
		return ""
	default:
		if f, ok := jnum(v); ok {
			return strconv.FormatFloat(f, 'g', -1, 64)
		}
	}
	return ""
}

// jlist: a list value ([]any).
func jlist(x any, path ...string) []any {
	if l, ok := jget(x, path...).([]any); ok {
		return l
	}
	return nil
}

// jkeys: an object's keys in order.
func jkeys(x any) []string {
	switch o := x.(type) {
	case *core.JObj:
		if o == nil {
			return nil
		}
		return append([]string(nil), o.Keys...)
	case map[string]any:
		return sortedKeys(o)
	}
	return nil
}
