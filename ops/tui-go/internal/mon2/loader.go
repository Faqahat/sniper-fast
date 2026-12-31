package mon2

import (
	"os"
	"path/filepath"
	"runtime"
	"strconv"
	"strings"
	"time"

	"dipmon/internal/core"
)

// Chunk: the journal bytes read per load step (v1 reads 512 KB; the v2 screens do not depend on the chunking).
const Chunk = 4 << 20

// Options: how a run is loaded.
type Options struct {
	Full     bool   // feed every record to every accumulator (dipmon v1's load; tests)
	CacheDir string // the checkpoint directory ("" = next to the journal, else the user's cache; "off" = no checkpoint)
	LogKeep  int    // the log lines kept for the LOG tab (v1: 3000)
}

// Loader: one run's source, the v1 model it feeds, v2's own accumulator and the checkpoint.
type Loader struct {
	Ctx    *core.Ctx
	Acc    *Acc
	Opt    Options
	Lean   bool
	resets int

	ck       *Checkpoint
	Resumed  bool    // the load started from a checkpoint
	ResumeAt int64   // its journal offset
	LoadSecs float64 // the initial load's wall time
	t0       time.Time
	done     bool
}

// NewCtx: the context of a run file (the v1 accounting's inputs: source, engine probe, budget file, system probe).
func NewCtx(path, logp, budget string, price *core.Price, assume bool, logKeep int) *core.Ctx {
	eng := core.NewEngine(path, true)
	eng.Scan(true)
	var fee int64
	if eng.Alive() {
		e := eng.Snapshot()
		a, e1 := strconv.ParseInt(e.Flags["--cu-limit"], 10, 64)
		b, e2 := strconv.ParseInt(e.Flags["--cu-price-micro"], 10, 64)
		if e1 == nil && e2 == nil {
			fee = 5_000 + a*b/1_000_000
		}
	}
	if logKeep <= 0 {
		logKeep = 3000
	}
	src := core.NewSource(path, logp, fee, logKeep)
	reg := strings.ToLower(src.Region)
	bpath := budget
	if bpath == "" {
		abs, _ := filepath.Abs(path)
		name := "dip_budget.json"
		if reg == "ams" {
			name = "dip_budget_ams.json"
		}
		bpath = core.PyJoin(filepath.Dir(abs), "..", name)
	}
	if _, err := os.Stat(bpath); err != nil {
		bpath = ""
	}
	abs, _ := filepath.Abs(path)
	sysi := core.NewSysInfo(filepath.Dir(abs), runtime.NumCPU())
	return &core.Ctx{Src: src, Engine: eng, Price: price, Sys: sysi, BudgetPath: bpath, AssumeRunning: assume}
}

// NewLoader wires the lean feed into ctx's source (call before the first read).
func NewLoader(ctx *core.Ctx, o Options) *Loader {
	L := &Loader{Ctx: ctx, Acc: NewAcc(), Opt: o, Lean: !o.Full, t0: time.Now()}
	src := ctx.Src
	if L.Lean {
		src.Model.Lean = leanMask
	}
	src.Filter = L.filter
	src.TJ.DropCache, src.TL.DropCache = true, true // what is read is handed back: the cache is the engine's (core/dropcache.go)
	ctx.SideNet = func() int64 { return L.Acc.SideNet() }
	L.resets = src.Resets
	if o.CacheDir != "off" && !o.Full {
		L.ck = OpenCheckpoint(src.JSONL, src.Log, o.CacheDir)
	}
	return L
}

func (L *Loader) filter(lines [][]byte) [][]byte {
	out := lines[:0]
	for _, l := range lines {
		ev := EvOf(l)
		if ev != nil && L.Lean {
			if dropEv[string(ev)] {
				continue
			}
			l = Reduce(ev, l)
		}
		if ev != nil {
			L.Acc.Feed(ev, l)
		}
		out = append(out, l)
	}
	return out
}

// checkReset: the journal was replaced / truncated (Source starts over with a new model): v2's accumulator too.
func (L *Loader) checkReset() {
	if L.Ctx.Src.Resets != L.resets {
		L.resets = L.Ctx.Src.Resets
		L.Acc = NewAcc()
		if L.Lean {
			L.Ctx.Src.Model.Lean = leanMask
		}
		L.done = false
	}
}

// Begin: resume from the checkpoint when one matches the files (the model, v2's accumulator and both offsets).
func (L *Loader) Begin() {
	if L.ck == nil || L.Resumed {
		return
	}
	if st, ok := L.ck.Load(); ok {
		src := L.Ctx.Src
		fee, feeSrc := src.Model.FailBuyFee, src.Model.FailBuyFeeSrc
		st.Apply(src)
		if feeSrc == "cmdline" { // (a snapshot made on another machine: the running engine's fee, not that one's default)
			src.Model.FailBuyFee, src.Model.FailBuyFeeSrc = fee, feeSrc
		}
		L.Acc = st.Acc
		if L.Lean {
			src.Model.Lean = leanMask
		}
		L.Resumed, L.ResumeAt = true, src.TJ.Off
	}
}

// LoadStep reads one chunk of the initial load; true when the files are read to their end.
func (L *Loader) LoadStep(chunk int64) bool {
	src := L.Ctx.Src
	n := src.Step(chunk)
	L.checkReset()
	if n == 0 && !src.Pending() {
		src.Loaded = true
		if !L.done {
			L.done = true
			L.LoadSecs = time.Since(L.t0).Seconds()
			if L.ck != nil {
				L.ck.MaybeSave(L, false)
			}
		}
		return true
	}
	return false
}

// LoadAll: the whole initial load; duty > 0 sleeps that multiple of each chunk's work (yields the CPU to the engine).
func (L *Loader) LoadAll(chunk int64, duty float64) {
	L.Begin()
	for {
		t0 := time.Now()
		if L.LoadStep(chunk) {
			return
		}
		if duty > 0 {
			time.Sleep(time.Duration(float64(time.Since(t0)) * duty))
		}
	}
}

// Tick: live, what the engine wrote since the last tick (at most a few chunks), then a checkpoint when it is due.
func (L *Loader) Tick() {
	src := L.Ctx.Src
	src.Step(core.TickBytes)
	L.checkReset()
	if !src.Loaded {
		return
	}
	if L.ck != nil {
		L.ck.MaybeSave(L, false)
	}
}

// Close: the final checkpoint (a quit keeps the restart fast).
func (L *Loader) Close() {
	if L.ck != nil && L.Ctx.Src.Loaded {
		L.ck.MaybeSave(L, true)
	}
}

// Progress: bytes read and the files' total.
func (L *Loader) Progress() (int64, int64) {
	src := L.Ctx.Src
	return src.DoneBytes(), max(1, src.DoneBytes()+src.TJ.Pending()+src.TL.Pending())
}

// Checkpoint: the loader's checkpoint (nil = off).
func (L *Loader) Checkpoint() *Checkpoint { return L.ck }
