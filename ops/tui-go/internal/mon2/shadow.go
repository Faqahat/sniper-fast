package mon2

// The paper of the two live arms, per window, for the ARMS tab:
//   T2: the engine's shadow on the T2 triggers (presend_arm / presend_fill / presend_exit / presend_disarm in the journal).
//       A window's paper = its row c (+10 ms) exit after the tip + 2 tx (net_cheap) minus its failed tries (row c's armed
//       slots x 20 a slot x the shadow's cheap try), the engine's own formula (core/paper.go, dipmon v1's paper partition).
//   RA: the observatory's re-arm shadow (rearm_window in <run>.obs.jsonl, a separate file): row c's "live" exit at the
//       paper size nearest the live re-arm size, gross in the record (mSOL, no tx costs); the same costs as T2's shadow are
//       taken off (the tip + 2 tx of the run's T2 shadow exits, the window's would-be tries x the cheap try).
// Each window is matched to the live arm on the same trigger (T2: the whale's sell sig; RA: the dump sig) and that arm's
// fill: "armed live" and "live filled".

import (
	"bytes"
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"

	"dipmon/internal/core"
)

const (
	shK       = 20     // the shadow's tries a slot (presend.rs K_ABC)
	shFeeLams = 5060   // its cheap failed try: 5,000 + 60,000 CU x 1,000 micro-lamports (presend.rs FEE_CHEAP)
	shCost0   = 0.0010 // the tip + 2 tx when the run has no T2 shadow exit to measure it on (SOL; r48: 0.00101)
)

// ShWin: one T2 shadow window.
type ShWin struct {
	Sig      string
	Mint     string
	T        int64
	Exit     float64 // row c: net_cheap (else pnl)
	HasExit  bool
	Slots    int64 // row c's armed slots
	HasSlots bool
}

// Value: the window's paper (SOL) and whether row c filled.
func (s ShWin) Value() (float64, bool) {
	v, n := 0.0, int64(0)
	if s.HasExit {
		v, n = s.Exit, 1
	}
	if s.HasSlots {
		v -= float64(max(shK*s.Slots-n, 0)) * shFeeLams / 1e9
	}
	return v, s.HasExit
}

// Shadow: the T2 shadow's windows over the run.
type Shadow struct {
	Wins    []ShWin
	Cur     map[string]int // "sess|w" -> its latest window (an engine restart reuses the ids)
	Size    float64        // row c's first fill (SOL)
	CostSum float64        // row c exits' pnl - net_cheap (the tip + 2 tx), summed
	CostN   int64
}

// Cost: the tip + 2 tx of a paper fill, measured on the run's T2 shadow exits.
func (s *Shadow) Cost() float64 {
	if s == nil || s.CostN == 0 {
		return shCost0
	}
	return s.CostSum / float64(s.CostN)
}

func (A *Acc) shadowFeed(e string, line []byte) bool {
	switch e {
	case "presend_arm", "presend_exit", "presend_fill", "presend_disarm":
	default:
		return false
	}
	var o struct {
		W        *int64          `json:"w"`
		T        int64           `json:"t"`
		Mint     string          `json:"mint"`
		Sig      string          `json:"sig"`
		Row      string          `json:"row"`
		NetCheap json.RawMessage `json:"net_cheap"`
		Pnl      json.RawMessage `json:"pnl"`
		Entry    *struct {
			SolIn float64 `json:"sol_in"`
		} `json:"entry"`
		Rows map[string]json.RawMessage `json:"rows"`
	}
	if json.Unmarshal(line, &o) != nil || o.W == nil {
		return true
	}
	S := &A.Sh
	if S.Cur == nil {
		S.Cur = map[string]int{}
	}
	key := sk(A.Sess, *o.W)
	i, ok := S.Cur[key]
	switch e {
	case "presend_arm":
		A.seeT(o.T)
		S.Cur[key] = len(S.Wins)
		S.Wins = append(S.Wins, ShWin{Sig: o.Sig, Mint: o.Mint, T: o.T})
	case "presend_exit":
		if o.Row != "c" || !ok {
			return true
		}
		num := func(r json.RawMessage) (float64, bool) {
			x, err := strconv.ParseFloat(string(bytes.TrimSpace(r)), 64)
			return x, err == nil
		}
		w := &S.Wins[i]
		nc, okN := num(o.NetCheap)
		p, okP := num(o.Pnl)
		switch {
		case len(o.NetCheap) > 0: // Python d.get("net_cheap", d.get("pnl", 0.0)): a key present as null is None
			w.Exit, w.HasExit = nc, okN
		case okP:
			w.Exit, w.HasExit = p, true
		case len(o.Pnl) == 0:
			w.Exit, w.HasExit = 0, true
		}
		if okN && okP {
			S.CostSum += p - nc
			S.CostN++
		}
	case "presend_fill":
		if (o.Row == "" || o.Row == "c") && o.Entry != nil && S.Size == 0 {
			S.Size = o.Entry.SolIn / 1e9
		}
	case "presend_disarm":
		var c struct {
			Armed bool    `json:"armed"`
			Slots float64 `json:"slots"`
		}
		if ok && o.Rows["c"] != nil && json.Unmarshal(o.Rows["c"], &c) == nil && c.Armed {
			S.Wins[i].Slots, S.Wins[i].HasSlots = int64(c.Slots), true
		}
	}
	return true
}

// ------------------------------------------------------------------------------------------------ the re-arm shadow

// RAWin: one observatory re-arm window (row c).
type RAWin struct {
	DumpSig string
	Mint    string
	T       int64              // the arm (unix ns)
	Px      map[string]float64 // row c's "live" exit by size ("0.65" -> mSOL gross); nil = no fill
	Tries   int64              // the would-be tries sent (not refused by the shared cap)
}

// RAShadow: the observatory file's re-arm windows.
type RAShadow struct {
	Path  string
	Name  string
	Wins  []RAWin
	Found bool // the file exists
	tail  *core.Tail
}

var evRearmWin = []byte(`"ev":"rearm_window"`)

// ObsPath: the observatory file of a run journal (<stem>.obs.jsonl next to it).
func ObsPath(journal string) string {
	return strings.TrimSuffix(journal, ".jsonl") + ".obs.jsonl"
}

// NewRAShadow follows an observatory file (it may appear later).
func NewRAShadow(path string) *RAShadow {
	return &RAShadow{Path: path, Name: filepath.Base(path), tail: raTail(path)}
}

func raTail(path string) *core.Tail {
	t := core.NewTail(path)
	t.DropCache = true
	return t
}

// Step reads what the file wrote since the last step (at most max bytes; <= 0 = all of it).
func (r *RAShadow) Step(maxBytes int64) {
	if r == nil || r.tail == nil {
		return
	}
	read := int64(0)
	for maxBytes <= 0 || read < maxBytes {
		lines := r.tail.Read(8 << 20)
		if r.tail.Reset {
			r.tail = raTail(r.Path)
			r.Wins = nil
			continue
		}
		r.Found = r.tail.Exists
		for _, l := range lines {
			read += int64(len(l)) + 1
			if bytes.Contains(l, evRearmWin) {
				r.feed(l)
			}
		}
		if r.tail.Pending() == 0 || len(lines) == 0 {
			return
		}
	}
}

func fileThere(p string) bool { _, err := os.Stat(p); return err == nil }

func (r *RAShadow) feed(line []byte) {
	var o struct {
		Mint string `json:"mint"`
		Arm  struct {
			T int64 `json:"t"`
		} `json:"arm"`
		Dump struct {
			Sig string `json:"sig"`
			T   int64  `json:"t"`
		} `json:"dump"`
		Rows struct {
			C struct {
				Fill *struct {
					Px map[string]map[string]float64 `json:"px"`
				} `json:"fill"`
			} `json:"c"`
		} `json:"rows"`
		Tries struct {
			N  int64  `json:"n"`
			Ok *int64 `json:"ok"`
		} `json:"tries"`
	}
	if json.Unmarshal(line, &o) != nil {
		return
	}
	w := RAWin{DumpSig: o.Dump.Sig, Mint: o.Mint, T: o.Arm.T, Tries: o.Tries.N}
	if w.T == 0 {
		w.T = o.Dump.T
	}
	if o.Tries.Ok != nil {
		w.Tries = *o.Tries.Ok
	}
	if f := o.Rows.C.Fill; f != nil {
		w.Px = map[string]float64{}
		for sz, pol := range f.Px {
			if v, ok := pol["live"]; ok {
				w.Px[sz] = v
			}
		}
	}
	r.Wins = append(r.Wins, w)
}

// raSize: the paper size nearest the live size ("0.65" for 0.75 SOL); "" = none.
func (r *RAShadow) raSize(live float64) string {
	best, bd := "", math.Inf(1)
	seen := map[string]bool{}
	for _, w := range r.Wins {
		for sz := range w.Px {
			seen[sz] = true
		}
	}
	keys := make([]string, 0, len(seen))
	for k := range seen {
		keys = append(keys, k)
	}
	sort.Strings(keys)
	for _, k := range keys {
		x, err := strconv.ParseFloat(k, 64)
		if err != nil {
			continue
		}
		if d := math.Abs(x - live); d < bd {
			best, bd = k, d
		}
	}
	return best
}

// ------------------------------------------------------------------------------------------------ the arms' paper

// shPaper: one window's paper as the ARMS tab counts it.
type shPaper struct {
	t        int64
	mint     string
	v        float64
	fill     bool
	armed    bool // a live arm on the same trigger
	liveFill bool // and it filled
}

// liveTrig: the live arms by their trigger (T2: the whale's sell sig; RA: the dump sig) -> armed, filled.
func (A *Acc) liveTrig(kind string) map[string]bool {
	out := map[string]bool{}
	for k, a := range A.Arms {
		if a.Sig == "" {
			continue
		}
		ra := a.Kind == "rearm"
		if (kind == "rearm") != ra || (kind == "t2" && a.Kind != "" && a.Kind != "t2") {
			continue
		}
		filled := A.Fills[k+"|"+a.Mint] != nil
		out[a.Sig] = out[a.Sig] || filled
	}
	return out
}

// shadowPapers: the T2 or RA windows' paper in time order (nil: no shadow), the paper size and the rule line.
func shadowPapers(key string, A *Acc, X Extras, liveSize float64) ([]shPaper, float64, string, string) {
	live := A.liveTrig(key)
	var out []shPaper
	switch key {
	case "t2":
		S := &A.Sh
		if len(S.Wins) == 0 {
			return nil, 0, "", ""
		}
		for _, w := range S.Wins {
			v, f := w.Value()
			lf, armed := live[w.Sig]
			out = append(out, shPaper{t: w.T, mint: w.Mint, v: v, fill: f, armed: armed, liveFill: lf})
		}
		return out, S.Size, "paper = row c, after tip + 2 tx + failed tries", ""
	case "rearm":
		R := X.RA
		if R == nil {
			return nil, 0, "", ""
		}
		if !R.Found && R.tail != nil && R.tail.Off == 0 && fileThere(R.Path) {
			return nil, 0, "", "its old paper is in " + R.Name + ", read only when the old paper is shown (p)"
		}
		if !R.Found {
			return nil, 0, "", "no observatory file (" + R.Name + "): the re-arm paper is in it"
		}
		sz := R.raSize(liveSize)
		if sz == "" && len(R.Wins) == 0 {
			return nil, 0, "", "no re-arm windows in " + R.Name + " yet"
		}
		size, _ := strconv.ParseFloat(sz, 64)
		cost := A.Sh.Cost()
		for _, w := range R.Wins {
			v, f := -float64(w.Tries)*shFeeLams/1e9, false
			if g, ok := w.Px[sz]; ok {
				v, f = g/1000-cost-float64(max(w.Tries-1, 0))*shFeeLams/1e9, true
			}
			lf, armed := live[w.DumpSig]
			out = append(out, shPaper{t: w.T, mint: w.Mint, v: v, fill: f, armed: armed, liveFill: lf})
		}
		sort.SliceStable(out, func(i, j int) bool { return out[i].t < out[j].t })
		return out, size, "paper = row c, " + sz + " ◎, live exit, after tip + 2 tx + tries", ""
	}
	return nil, 0, "", ""
}
