package mon2

import (
	"bytes"
	"compress/gzip"
	"io"
	"os"
	"path/filepath"
	"reflect"
	"strings"
	"testing"
	"time"

	"dipmon/internal/core"
)

const fixtureGz = "../ui2/testdata/r126s.jsonl.gz"

// fixture: the r126 thinned journal unpacked into dir (as dip_ams_r126.jsonl).
func fixture(t testing.TB, dir string) string {
	t.Helper()
	f, err := os.Open(fixtureGz)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	zr, err := gzip.NewReader(f)
	if err != nil {
		t.Fatal(err)
	}
	data, err := io.ReadAll(zr)
	if err != nil {
		t.Fatal(err)
	}
	p := filepath.Join(dir, "dip_ams_r126.jsonl")
	if err := os.WriteFile(p, data, 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

// localRuns: the local AMS copies the heavy tests read (DIPMON2_RUNS = comma list; default r124 r125 r126 when present).
func localRuns(t *testing.T) []string {
	if testing.Short() {
		t.Skip("short")
	}
	var out []string
	if s := os.Getenv("DIPMON2_RUNS"); s != "" {
		out = strings.Split(s, ",")
	} else {
		for _, r := range []string{"124", "125", "126"} {
			p := "/home/it/sniper-data/runs/ams_r" + r + "/dip_ams_r" + r + ".jsonl"
			if _, err := os.Stat(p); err == nil {
				out = append(out, p)
			}
		}
	}
	if len(out) == 0 {
		t.Skip("no local run copies")
	}
	return out
}

var fixedNow = 1.9e9

// loadV1: dipmon v1's load (main.go buildCtx + --snapshot: every record, 512 KB chunks).
func loadV1(path string) *core.Ctx {
	src := core.NewSource(path, "", 0, 3000)
	ctx := &core.Ctx{Src: src, Engine: core.NewEngine(path, false), Price: core.NewPrice(60, false), FixedNow: fixedNow}
	src.LoadAll(core.LoadChunk, 0, nil)
	return ctx
}

func loadV2(path string, o Options) (*core.Ctx, *Loader) {
	ctx := NewCtx(path, "", "", core.NewPrice(60, false), false, 3000)
	ctx.FixedNow = fixedNow
	L := NewLoader(ctx, o)
	L.LoadAll(Chunk, 0)
	return ctx, L
}

// parity: v2's NET (lean load) is v1's RUN P&L, and so is every trade's P&L; the board from the lean load equals the
// board from a load that feeds every record (the lean feed changes nothing a v2 screen shows).
func parity(t *testing.T, path string) {
	c1 := loadV1(path)
	v1 := core.BuildView(c1, -1)
	c2, L2 := loadV2(path, Options{CacheDir: "off"})
	v2 := core.BuildView(c2, -1)
	if v1.Total != v2.Total {
		t.Fatalf("%s: NET v2 %d != v1 RUN P&L %d", path, v2.Total, v1.Total)
	}
	if v1.PS.Net != v2.PS.Net || v1.T2.Net != v2.T2.Net || v1.RA.Net != v2.RA.Net || v1.Reg.Total != v2.Reg.Total {
		t.Fatalf("%s: split differs: PS %d/%d T2 %d/%d RA %d/%d REG %d/%d", path, v1.PS.Net, v2.PS.Net, v1.T2.Net, v2.T2.Net, v1.RA.Net, v2.RA.Net, v1.Reg.Total, v2.Reg.Total)
	}
	if len(v1.Trades) != len(v2.Trades) {
		t.Fatalf("%s: trades %d != %d", path, len(v1.Trades), len(v2.Trades))
	}
	for i := range v1.Trades {
		a, b := v1.Trades[i], v2.Trades[i]
		if a.Mint != b.Mint || a.Pnl != b.Pnl || a.HasPnl != b.HasPnl {
			t.Fatalf("%s: trade %d differs: %s %d / %s %d", path, i, a.Mint, a.Pnl, b.Mint, b.Pnl)
		}
	}
	b2 := Build(c2, v2, L2.Acc, Extras{})
	c3, L3 := loadV2(path, Options{Full: true})
	v3 := core.BuildView(c3, -1)
	b3 := Build(c3, v3, L3.Acc, Extras{})
	if b2.JSON() != b3.JSON() {
		os.WriteFile(filepath.Join(os.TempDir(), "board_lean.json"), []byte(b2.JSON()), 0o644)
		os.WriteFile(filepath.Join(os.TempDir(), "board_full.json"), []byte(b3.JSON()), 0o644)
		t.Fatalf("%s: the lean board differs from the full board (see $TMPDIR/board_*.json)", path)
	}
	t.Logf("%s: NET %s SOL = v1 RUN P&L; %d trades; lean board = full board", filepath.Base(path), core.SolS(v2.Total), len(v2.Trades))
}

func TestNETParityFixture(t *testing.T) { parity(t, fixture(t, t.TempDir())) }

func TestNETParityLocal(t *testing.T) {
	for _, p := range localRuns(t) {
		parity(t, p)
	}
}

// resume: a checkpoint written at frac of the journal, the rest appended, a new loader resumes from it; every number
// (v1's whole snapshot JSON and the v2 board) equals a straight load of the whole file.
func resume(t *testing.T, path string, fracs []float64) {
	old := CkMinBytes
	CkMinBytes = 1
	defer func() { CkMinBytes = old }()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	for _, frac := range fracs {
		dir := t.TempDir()
		cp := filepath.Join(dir, filepath.Base(path))
		cut := int(float64(len(data)) * frac)
		if i := bytes.IndexByte(data[cut:], '\n'); i >= 0 && frac < 1 && i < 200 {
			cut += i / 2 // a cut inside a record: the partial line is part of the state too
		}
		if err := os.WriteFile(cp, data[:cut], 0o644); err != nil {
			t.Fatal(err)
		}
		ck := filepath.Join(dir, "ck")
		_, L1 := loadV2(cp, Options{CacheDir: ck})
		if L1.Checkpoint() == nil || L1.Checkpoint().Saved != 1 {
			t.Fatalf("no checkpoint saved: %+v", L1.Checkpoint())
		}
		f, _ := os.OpenFile(cp, os.O_APPEND|os.O_WRONLY, 0o644)
		f.Write(data[cut:])
		f.Close()
		c2, L2 := loadV2(cp, Options{CacheDir: ck})
		if !L2.Resumed {
			t.Fatalf("frac %.2f: not resumed: %s", frac, L2.Checkpoint().Err)
		}
		c3, L3 := loadV2(cp, Options{CacheDir: "off"})
		v2, v3 := core.BuildView(c2, -1), core.BuildView(c3, -1)
		if a, b := core.SnapshotJSON(v2, c2, nil), core.SnapshotJSON(v3, c3, nil); a != b {
			t.Fatalf("frac %.2f: the resumed snapshot JSON differs from a straight load", frac)
		}
		if a, b := Build(c2, v2, L2.Acc, Extras{}).JSON(), Build(c3, v3, L3.Acc, Extras{}).JSON(); a != b {
			t.Fatalf("frac %.2f: the resumed board differs from a straight load", frac)
		}
		t.Logf("%s at %.0f%%: resumed at %d (%d bytes, decode %d ms), equal", filepath.Base(path), frac*100, L2.ResumeAt, L2.Checkpoint().Bytes, L2.Checkpoint().LoadMs)
	}
}

func TestCheckpointResumeFixture(t *testing.T) {
	resume(t, fixture(t, t.TempDir()), []float64{0.1, 0.5, 0.9})
}

func TestCheckpointResumeLocal(t *testing.T) {
	for _, p := range localRuns(t) {
		if fi, _ := os.Stat(p); fi != nil && fi.Size() > 200<<20 {
			if os.Getenv("DIPMON2_HEAVY") == "" {
				continue // r124 (1.2 GB): with DIPMON2_HEAVY=1 only (one cut: ~1.2 GB written to $TMPDIR)
			}
			resume(t, p, []float64{0.6})
			continue
		}
		resume(t, p, []float64{0.3, 0.7})
	}
}

// a checkpoint is refused when the journal is another file / changed before the offset / the schema differs
func TestCheckpointRefused(t *testing.T) {
	old := CkMinBytes
	CkMinBytes = 1
	defer func() { CkMinBytes = old }()
	dir := t.TempDir()
	p := fixture(t, dir)
	ck := filepath.Join(dir, "ck")
	loadV2(p, Options{CacheDir: ck})
	data, _ := os.ReadFile(p)
	data[100] ^= 1 // a byte in the first 64 KB
	os.WriteFile(p+".x", data, 0o644)
	os.Rename(p+".x", p) // a new inode, other bytes
	_, L := loadV2(p, Options{CacheDir: ck})
	if L.Resumed {
		t.Fatal("resumed from a checkpoint of another file")
	}
	if !strings.Contains(L.Checkpoint().Err, "not used") && L.Checkpoint().Saved == 0 {
		t.Fatalf("no refusal recorded: %q", L.Checkpoint().Err)
	}
}

func TestCutTopKey(t *testing.T) {
	cases := [][3]string{
		{`{"a":1,"after":[{"x":"]"},{"y":2}],"b":2}`, `"after":`, `{"a":1,"b":2}`},
		{`{"a":1,"b":{"after":[1]},"after":[3]}`, `"after":`, `{"a":1,"b":{"after":[1]}}`},
		{`{"after":[1],"z":0}`, `"after":`, `{"z":0}`},
		{`{"a":"\"after\":[1]","c":3}`, `"after":`, `{"a":"\"after\":[1]","c":3}`},
		{`{"a":1}`, `"after":`, `{"a":1}`},
	}
	for _, c := range cases {
		if got := string(cutTopKey([]byte(c[0]), []byte(c[1]))); got != c[2] {
			t.Errorf("cut %s: got %s want %s", c[0], got, c[2])
		}
	}
	line := []byte(`{"a":1,"after":[{"t":5}],"between":[{"t":6}],"ev":"presend_attempt_land","res":"6042","t":7}`)
	if got := string(Reduce([]byte("presend_attempt_land"), line)); got != `{"a":1,"ev":"presend_attempt_land","res":"6042","t":7}` {
		t.Errorf("reduce: %s", got)
	}
}

type snapLeaf struct {
	N  int64
	at time.Time
}

type snapT struct {
	A, B   *snapLeaf
	M      map[string]*snapLeaf
	M2     map[string]*snapLeaf
	I      any
	J      []any
	priv   string
	F      func()
	Arr    [3]int32
	Bytes  []byte
	nested map[int64][]float64
}

func TestSnapCodec(t *testing.T) {
	leaf := &snapLeaf{N: 7, at: time.Unix(1700000000, 5).UTC()}
	m := map[string]*snapLeaf{"x": leaf}
	in := &snapT{A: leaf, B: leaf, M: m, M2: m, I: map[string]any{"k": []any{1.5, "s", true, nil}}, J: []any{core.Num{K: 1, I: 3}},
		priv: "p", F: func() {}, Arr: [3]int32{1, -2, 3}, Bytes: []byte("ab"), nested: map[int64][]float64{4: {0.5}}}
	var buf bytes.Buffer
	if _, err := Encode(&buf, in); err != nil {
		t.Fatal(err)
	}
	out := &snapT{}
	if err := Decode(&buf, out); err != nil {
		t.Fatal(err)
	}
	if out.A != out.B || out.M["x"] != out.A || reflect.ValueOf(out.M).Pointer() != reflect.ValueOf(out.M2).Pointer() {
		t.Fatal("pointer / map identity lost")
	}
	if out.A.N != 7 || !out.A.at.Equal(leaf.at) || out.priv != "p" || out.F != nil || out.Arr != in.Arr || string(out.Bytes) != "ab" || out.nested[4][0] != 0.5 {
		t.Fatalf("values differ: %+v", out)
	}
	if !reflect.DeepEqual(out.I, in.I) || !reflect.DeepEqual(out.J, in.J) {
		t.Fatalf("interfaces differ: %#v %#v", out.I, out.J)
	}
	// an interface holding a type the codec does not know is refused (the checkpoint is then skipped)
	if _, err := Encode(io.Discard, &struct{ X any }{X: struct{ Y int }{1}}); err == nil {
		t.Fatal("unknown interface type accepted")
	}
}
