package mon2

// The state snapshot: a reflective binary encoder / decoder for the loaded model (core.Model with every accumulator,
// unexported fields included) and v2's accumulator. Pointers and maps keep their identity (a trade shared by the
// model's lists stays one trade), func fields are left out (Lean is set again; V5's flagFn is set by every view), and a
// schema hash of the types refuses a snapshot written by another build. Interior pointers (a pointer into a slice or
// a struct field) would be copied apart; the tests resume r124 / r125 / r126 at several offsets and compare every
// number with a straight load, so such a use would show.

import (
	"bufio"
	"crypto/sha256"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"math"
	"reflect"
	"sort"
	"time"
	"unsafe"

	"dipmon/internal/core"
)

var errUnsupported = errors.New("snapshot: unsupported value")

var timeType = reflect.TypeOf(time.Time{})

// the dynamic types an interface may hold (JSON decoding's, the run_start's skip_clients)
var ifaceTypes = []reflect.Type{
	reflect.TypeOf(""), reflect.TypeOf(false), reflect.TypeOf(float64(0)), reflect.TypeOf(int(0)), reflect.TypeOf(int64(0)),
	reflect.TypeOf(json.Number("")), reflect.TypeOf([]any(nil)), reflect.TypeOf(map[string]any(nil)), reflect.TypeOf(uint64(0)),
	reflect.TypeOf(int32(0)), reflect.TypeOf(float32(0)), reflect.TypeOf([]string(nil)), reflect.TypeOf(map[string]string(nil)),
	reflect.TypeOf([]float64(nil)), reflect.TypeOf([]int64(nil)), reflect.TypeOf(core.Num{}), reflect.TypeOf(core.Obj(nil)),
	reflect.TypeOf((*core.JObj)(nil)), reflect.TypeOf([]map[string]any(nil)),
}

func ifaceIndex(t reflect.Type) int {
	for i, x := range ifaceTypes {
		if x == t {
			return i
		}
	}
	return -1
}

// SchemaHash: a hash of the type tree under t (field names, kinds, element types), so a snapshot is only read by the
// build that wrote it (or one with the same layout).
func SchemaHash(ts ...reflect.Type) string {
	h := sha256.New()
	seen := map[reflect.Type]bool{}
	var walk func(t reflect.Type)
	walk = func(t reflect.Type) {
		fmt.Fprintf(h, "%s|%s;", t.Kind(), t.String())
		if seen[t] {
			return
		}
		seen[t] = true
		switch t.Kind() {
		case reflect.Ptr, reflect.Slice, reflect.Array:
			if t.Kind() == reflect.Array {
				fmt.Fprintf(h, "%d;", t.Len())
			}
			walk(t.Elem())
		case reflect.Map:
			walk(t.Key())
			walk(t.Elem())
		case reflect.Struct:
			if t == timeType {
				return
			}
			for i := 0; i < t.NumField(); i++ {
				f := t.Field(i)
				fmt.Fprintf(h, "%s:", f.Name)
				walk(f.Type)
			}
		}
	}
	for _, t := range ts {
		walk(t)
	}
	return hex.EncodeToString(h.Sum(nil))[:16]
}

type ptrKey struct {
	p uintptr
	t reflect.Type
}

type encoder struct {
	w    *bufio.Writer
	ptrs map[ptrKey]uint64
	maps map[uintptr]uint64
	next uint64
	buf  [binary.MaxVarintLen64]byte
	n    int64
}

func (e *encoder) uv(x uint64) {
	k := binary.PutUvarint(e.buf[:], x)
	e.w.Write(e.buf[:k])
	e.n += int64(k)
}

func (e *encoder) iv(x int64) {
	k := binary.PutVarint(e.buf[:], x)
	e.w.Write(e.buf[:k])
	e.n += int64(k)
}

func (e *encoder) byte1(b byte) {
	e.w.WriteByte(b)
	e.n++
}

func (e *encoder) bytes(b []byte) {
	e.uv(uint64(len(b)))
	e.w.Write(b)
	e.n += int64(len(b))
}

// readable: a copy of v that may be read with Interface() (unexported fields: through its address).
func readable(v reflect.Value) (reflect.Value, bool) {
	if v.CanInterface() {
		return v, true
	}
	if v.CanAddr() {
		return reflect.NewAt(v.Type(), unsafe.Pointer(v.UnsafeAddr())).Elem(), true
	}
	return v, false
}

func (e *encoder) value(v reflect.Value) error {
	switch v.Kind() {
	case reflect.Bool:
		if v.Bool() {
			e.byte1(1)
		} else {
			e.byte1(0)
		}
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		e.iv(v.Int())
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		e.uv(v.Uint())
	case reflect.Float32, reflect.Float64:
		var b [8]byte
		binary.LittleEndian.PutUint64(b[:], math.Float64bits(v.Float()))
		e.w.Write(b[:])
		e.n += 8
	case reflect.String:
		s := v.String()
		e.uv(uint64(len(s)))
		e.w.WriteString(s)
		e.n += int64(len(s))
	case reflect.Slice:
		if v.IsNil() {
			e.byte1(0)
			return nil
		}
		e.byte1(1)
		if v.Type().Elem().Kind() == reflect.Uint8 {
			e.bytes(v.Bytes())
			return nil
		}
		n := v.Len()
		e.uv(uint64(n))
		for i := 0; i < n; i++ {
			if err := e.value(v.Index(i)); err != nil {
				return err
			}
		}
	case reflect.Array:
		for i := 0; i < v.Len(); i++ {
			if err := e.value(v.Index(i)); err != nil {
				return err
			}
		}
	case reflect.Map:
		if v.IsNil() {
			e.byte1(0)
			return nil
		}
		if id, ok := e.maps[v.Pointer()]; ok {
			e.byte1(2)
			e.uv(id)
			return nil
		}
		e.next++
		e.maps[v.Pointer()] = e.next
		e.byte1(1)
		e.uv(e.next)
		e.uv(uint64(v.Len()))
		it := v.MapRange()
		for it.Next() {
			if err := e.value(it.Key()); err != nil {
				return err
			}
			if err := e.value(it.Value()); err != nil {
				return err
			}
		}
	case reflect.Ptr:
		if v.IsNil() {
			e.byte1(0)
			return nil
		}
		k := ptrKey{v.Pointer(), v.Type()}
		if id, ok := e.ptrs[k]; ok {
			e.byte1(2)
			e.uv(id)
			return nil
		}
		e.next++
		e.ptrs[k] = e.next
		e.byte1(1)
		e.uv(e.next)
		return e.value(v.Elem())
	case reflect.Struct:
		if v.Type() == timeType {
			r, ok := readable(v)
			if !ok {
				return fmt.Errorf("%w: time.Time not addressable", errUnsupported)
			}
			b, err := r.Interface().(time.Time).MarshalBinary()
			if err != nil {
				b = nil
			}
			e.bytes(b)
			return nil
		}
		for i := 0; i < v.NumField(); i++ {
			f := v.Field(i)
			if f.Kind() == reflect.Func {
				continue
			}
			if err := e.value(f); err != nil {
				return fmt.Errorf("%s.%s: %w", v.Type().String(), v.Type().Field(i).Name, err)
			}
		}
	case reflect.Interface:
		if v.IsNil() {
			e.byte1(0)
			return nil
		}
		x := v.Elem()
		i := ifaceIndex(x.Type())
		if i < 0 {
			return fmt.Errorf("%w: interface holding %s", errUnsupported, x.Type())
		}
		e.byte1(1)
		e.uv(uint64(i))
		return e.value(x)
	case reflect.Func:
		e.byte1(0)
	default:
		return fmt.Errorf("%w: kind %s", errUnsupported, v.Kind())
	}
	return nil
}

// Encode writes v (a pointer) to w; it returns the bytes written.
func Encode(w io.Writer, v any) (int64, error) {
	bw := bufio.NewWriterSize(w, 1<<20)
	e := &encoder{w: bw, ptrs: map[ptrKey]uint64{}, maps: map[uintptr]uint64{}}
	rv := reflect.ValueOf(v)
	if rv.Kind() != reflect.Ptr || rv.IsNil() {
		return 0, errors.New("snapshot: Encode needs a non-nil pointer")
	}
	e.next = 1 // the root object: id 1
	e.ptrs[ptrKey{rv.Pointer(), rv.Type()}] = 1
	if err := e.value(rv.Elem()); err != nil {
		return e.n, err
	}
	return e.n, bw.Flush()
}

type decoder struct {
	r    *bufio.Reader
	objs []reflect.Value
}

func (d *decoder) uv() (uint64, error) { return binary.ReadUvarint(d.r) }
func (d *decoder) iv() (int64, error)  { return binary.ReadVarint(d.r) }

func (d *decoder) reg(id uint64, v reflect.Value) error {
	if id != uint64(len(d.objs)+1) {
		// ids are handed out in encoding order: the decoder meets them in the same order
		for uint64(len(d.objs)+1) < id {
			d.objs = append(d.objs, reflect.Value{})
		}
		if id != uint64(len(d.objs)+1) {
			return errors.New("snapshot: object id out of order")
		}
	}
	d.objs = append(d.objs, v)
	return nil
}

func (d *decoder) ref(id uint64) (reflect.Value, error) {
	if id == 0 || id > uint64(len(d.objs)) || !d.objs[id-1].IsValid() {
		return reflect.Value{}, errors.New("snapshot: bad reference")
	}
	return d.objs[id-1], nil
}

// settable: v itself, or (an unexported field) the same memory through its address.
func settable(v reflect.Value) reflect.Value {
	if v.CanSet() {
		return v
	}
	return reflect.NewAt(v.Type(), unsafe.Pointer(v.UnsafeAddr())).Elem()
}

func (d *decoder) value(v reflect.Value) error {
	v = settable(v)
	switch v.Kind() {
	case reflect.Bool:
		b, err := d.r.ReadByte()
		if err != nil {
			return err
		}
		v.SetBool(b == 1)
	case reflect.Int, reflect.Int8, reflect.Int16, reflect.Int32, reflect.Int64:
		x, err := d.iv()
		if err != nil {
			return err
		}
		v.SetInt(x)
	case reflect.Uint, reflect.Uint8, reflect.Uint16, reflect.Uint32, reflect.Uint64, reflect.Uintptr:
		x, err := d.uv()
		if err != nil {
			return err
		}
		v.SetUint(x)
	case reflect.Float32, reflect.Float64:
		var b [8]byte
		if _, err := io.ReadFull(d.r, b[:]); err != nil {
			return err
		}
		v.SetFloat(math.Float64frombits(binary.LittleEndian.Uint64(b[:])))
	case reflect.String:
		n, err := d.uv()
		if err != nil {
			return err
		}
		b := make([]byte, n)
		if _, err := io.ReadFull(d.r, b); err != nil {
			return err
		}
		v.SetString(string(b))
	case reflect.Slice:
		f, err := d.r.ReadByte()
		if err != nil {
			return err
		}
		if f == 0 {
			v.SetZero()
			return nil
		}
		n, err := d.uv()
		if err != nil {
			return err
		}
		if n > 1<<31 {
			return errors.New("snapshot: slice too long")
		}
		if v.Type().Elem().Kind() == reflect.Uint8 {
			b := make([]byte, n)
			if _, err := io.ReadFull(d.r, b); err != nil {
				return err
			}
			v.SetBytes(b)
			return nil
		}
		s := reflect.MakeSlice(v.Type(), int(n), int(n))
		for i := 0; i < int(n); i++ {
			if err := d.value(s.Index(i)); err != nil {
				return err
			}
		}
		v.Set(s)
	case reflect.Array:
		for i := 0; i < v.Len(); i++ {
			if err := d.value(v.Index(i)); err != nil {
				return err
			}
		}
	case reflect.Map:
		f, err := d.r.ReadByte()
		if err != nil {
			return err
		}
		switch f {
		case 0:
			v.SetZero()
			return nil
		case 2:
			id, err := d.uv()
			if err != nil {
				return err
			}
			m, err := d.ref(id)
			if err != nil {
				return err
			}
			if m.Type() != v.Type() {
				return errors.New("snapshot: map type mismatch")
			}
			v.Set(m)
			return nil
		}
		id, err := d.uv()
		if err != nil {
			return err
		}
		n, err := d.uv()
		if err != nil {
			return err
		}
		m := reflect.MakeMapWithSize(v.Type(), int(min(n, 1<<20)))
		if err := d.reg(id, m); err != nil {
			return err
		}
		kt, et := v.Type().Key(), v.Type().Elem()
		for i := uint64(0); i < n; i++ {
			k := reflect.New(kt).Elem()
			if err := d.value(k); err != nil {
				return err
			}
			x := reflect.New(et).Elem()
			if err := d.value(x); err != nil {
				return err
			}
			m.SetMapIndex(k, x)
		}
		v.Set(m)
	case reflect.Ptr:
		f, err := d.r.ReadByte()
		if err != nil {
			return err
		}
		switch f {
		case 0:
			v.SetZero()
			return nil
		case 2:
			id, err := d.uv()
			if err != nil {
				return err
			}
			p, err := d.ref(id)
			if err != nil {
				return err
			}
			if p.Type() != v.Type() {
				return errors.New("snapshot: pointer type mismatch")
			}
			v.Set(p)
			return nil
		}
		id, err := d.uv()
		if err != nil {
			return err
		}
		p := reflect.New(v.Type().Elem())
		if err := d.reg(id, p); err != nil {
			return err
		}
		v.Set(p)
		return d.value(p.Elem())
	case reflect.Struct:
		if v.Type() == timeType {
			n, err := d.uv()
			if err != nil {
				return err
			}
			b := make([]byte, n)
			if _, err := io.ReadFull(d.r, b); err != nil {
				return err
			}
			var t time.Time
			if n > 0 {
				_ = t.UnmarshalBinary(b)
			}
			v.Set(reflect.ValueOf(t))
			return nil
		}
		for i := 0; i < v.NumField(); i++ {
			f := v.Field(i)
			if f.Kind() == reflect.Func {
				continue
			}
			if err := d.value(f); err != nil {
				return err
			}
		}
	case reflect.Interface:
		f, err := d.r.ReadByte()
		if err != nil {
			return err
		}
		if f == 0 {
			v.SetZero()
			return nil
		}
		i, err := d.uv()
		if err != nil {
			return err
		}
		if i >= uint64(len(ifaceTypes)) {
			return errors.New("snapshot: bad interface type")
		}
		x := reflect.New(ifaceTypes[i]).Elem()
		if err := d.value(x); err != nil {
			return err
		}
		v.Set(x)
	case reflect.Func:
		if _, err := d.r.ReadByte(); err != nil {
			return err
		}
	default:
		return fmt.Errorf("%w: kind %s", errUnsupported, v.Kind())
	}
	return nil
}

// Decode reads into v (a non-nil pointer).
func Decode(r io.Reader, v any) error {
	d := &decoder{r: bufio.NewReaderSize(r, 1<<20)}
	rv := reflect.ValueOf(v)
	if rv.Kind() != reflect.Ptr || rv.IsNil() {
		return errors.New("snapshot: Decode needs a non-nil pointer")
	}
	if err := d.reg(1, rv); err != nil {
		return err
	}
	return d.value(rv.Elem())
}

// sortedKeys is used by tests (stable dumps).
func sortedKeys[M ~map[string]V, V any](m M) []string {
	ks := make([]string, 0, len(m))
	for k := range m {
		ks = append(ks, k)
	}
	sort.Strings(ks)
	return ks
}
