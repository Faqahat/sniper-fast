package mon2

import (
	"bufio"
	"encoding/json"
	"math"
	"os"
	"strings"
	"testing"

	"dipmon/internal/core"
)

// the SYNTHETIC fixture of arms switched from log to live mid-run (make_paper_fixture.py paper_switch.jsonl): MC1 log 0-40 min then
// live; PF1 log / PF2 live / PF1 log / PF2 live (one arm, two live segments); T2 live all along
const paperSwitchFx = "../ui2/testdata/paper_switch.jsonl"

// switchRecs: an independent pass: each row's (pf1 -> pf2) live windows up to the newest status, its log windows, the newest
// status's entries by the engine's kind, the live records' realized results by kind
type switchRecs struct {
	statusT  int64
	status   map[string]map[string]any
	n, unsup map[string]int64
	f, enet  map[string]float64
	sig2     map[string]float64
	t0       map[string]int64
	logN     map[string]int64
	logT     map[string][2]int64
	pts      map[string]int64 // live windows up to the status (the chart's points)
	real     map[string]int64 // presend_live_realized records by kind
}

func switchScan(t *testing.T, path string) switchRecs {
	t.Helper()
	f, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	r := switchRecs{status: map[string]map[string]any{}, n: map[string]int64{}, unsup: map[string]int64{}, f: map[string]float64{}, enet: map[string]float64{},
		sig2: map[string]float64{}, t0: map[string]int64{}, logN: map[string]int64{}, logT: map[string][2]int64{}, pts: map[string]int64{}, real: map[string]int64{}}
	type win struct {
		k, mode   string
		t         int64
		f, e, sig float64
	}
	var wins []win
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<24)
	for sc.Scan() {
		var o map[string]any
		if json.Unmarshal(sc.Bytes(), &o) != nil {
			continue
		}
		switch o["ev"] {
		case "paper_status":
			r.statusT = int64(num(o, "t"))
			r.status = map[string]map[string]any{}
			for _, x := range o["arms"].([]any) {
				a := x.(map[string]any)
				r.status[a["kind"].(string)] = a
			}
		case "paper_window":
			k := o["arm"].(string)
			if k == "pf1" {
				k = "pf2"
			}
			wins = append(wins, win{k, o["mode"].(string), int64(num(o, "t")), num(o, "f"), num(o, "e_net") / 1e9, num(o, "sigma") / 1e9})
		case "presend_live_realized":
			k, _ := o["kind"].(string)
			r.real[k]++
		}
	}
	for _, w := range wins {
		if w.mode == "log" {
			r.logN[w.k]++
			lt := r.logT[w.k]
			if lt[0] == 0 {
				lt[0] = w.t
			}
			lt[1] = w.t
			r.logT[w.k] = lt
			continue
		}
		if r.t0[w.k] == 0 {
			r.t0[w.k] = w.t
		}
		if w.t > r.statusT {
			continue
		}
		r.n[w.k]++
		r.f[w.k] += w.f
		r.enet[w.k] += w.e
		r.sig2[w.k] += w.sig * w.sig
		r.pts[w.k]++
	}
	return r
}

// the owner's total rule (src/paper_win.rs bar(): |paper - live| <= max(0.15, 20 % of |live|) or <= 2 sigma)
func totalOK(paper, live, sigma float64) bool {
	d := math.Abs(paper - live)
	return d <= math.Max(0.15, 0.2*math.Abs(live)) || d <= 2*sigma
}

// a live arm that was in log first: its paper on ARMS is its live period's (the live windows, at the status's instant), judged
// against live on that period; the engine's whole-run paper (log windows too) stays on the view; an arm with live windows only
// keeps the engine's numbers; PF1 + PF2 are one row (two live segments, one log windows count)
func TestPaper70LivePeriod(t *testing.T) {
	p := schCopy(t, paperSwitchFx, t.TempDir(), "134", "")
	r := switchScan(t, p)
	_, b, _ := schBoard(t, p)
	// MC1: log 0-40 min, live since
	av := armView(b, "mc1")
	if av == nil || av.P70 == nil || av.Mode != "LIVE" {
		t.Fatalf("MC1: %+v", av)
	}
	v, s := av.P70, r.status["mc1"]
	if !v.LivePer || !v.Mixed || v.Mode != "live" || v.Windows != r.n["mc1"] || !close6(v.Paper, r.enet["mc1"]) || !close6(v.Sigma, math.Sqrt(r.sig2["mc1"])) ||
		!close6(v.PFills, r.f["mc1"]) || v.HasWould || !v.HasPaper {
		t.Fatalf("MC1 live period: %+v (windows %d paper %.6f f %.4f)", v.P70Arm, r.n["mc1"], r.enet["mc1"], r.f["mc1"])
	}
	if !v.HasWhole || !close6(v.Whole, num(s, "paper_sol")) || !close6(v.WholeSig, num(s, "sigma_sol")) || v.WholeWin != int64(num(s, "windows")) ||
		!close6(v.Live, num(s, "live_sol")) || v.Trust != "ok" || v.Bar == nil || v.Bar.Owner != P70OK {
		t.Fatalf("MC1 whole run / live / bar: %+v bar %+v (status %v)", v, v.Bar, s)
	}
	if v.LogN != r.logN["mc1"] || v.LogT0 != r.logT["mc1"][0] || v.LogT1 != r.logT["mc1"][1] || v.LiveT0 != r.t0["mc1"] || v.LogN != 80 {
		t.Fatalf("MC1 periods: log %d %d..%d live from %d (want %d %v %d)", v.LogN, v.LogT0, v.LogT1, v.LiveT0, r.logN["mc1"], r.logT["mc1"], r.t0["mc1"])
	}
	if int64(len(v.Pts)) != r.pts["mc1"] || !close6(v.Pts[len(v.Pts)-1].V, v.Paper) {
		t.Fatalf("MC1 chart points: %d (want %d), last %v", len(v.Pts), r.pts["mc1"], v.Pts[len(v.Pts)-1])
	}
	// the point of it: the whole run against live is outside the owner's total, the live period inside
	if totalOK(v.Whole, v.Live, v.WholeSig) || !totalOK(v.Paper, v.Live, v.Sigma) {
		t.Fatalf("the fixture's MC1: whole %+.4f / live period %+.4f vs live %+.4f", v.Whole, v.Paper, v.Live)
	}
	// T2: live windows only: the engine's numbers (its live period already)
	t2, s2 := armView(b, "t2").P70, r.status["t2"]
	if !t2.LivePer || t2.Mixed || t2.HasWhole || !close6(t2.Paper, num(s2, "paper_sol")) || t2.Windows != int64(num(s2, "windows")) || t2.LogN != 0 {
		t.Fatalf("T2: %+v", t2)
	}
	// PF1 + PF2: one row, PF2
	if armView(b, "pf1") != nil || armRow(b, "pf1") != nil {
		t.Fatal("a PF1 row next to PF2")
	}
	pf := armView(b, "pf2")
	if pf == nil || pf.Name != "PF2" || pf.Type != "P" || pf.Mode != "LIVE" || pf.P70 == nil {
		t.Fatalf("PF2 row: %+v", pf)
	}
	v, s1, s2 := pf.P70, r.status["pf1"], r.status["pf2"]
	if v.Name != "PF2" || strings.Join(v.From, ",") != "PF1,PF2" || !v.Mixed || v.Windows != r.n["pf2"] || !close6(v.Paper, r.enet["pf2"]) ||
		!close6(v.PFills, r.f["pf2"]) || !close6(v.Whole, num(s1, "paper_sol")+num(s2, "paper_sol")) ||
		v.WholeWin != int64(num(s1, "windows")+num(s2, "windows")) || v.Trust != "unverified" || !close6(v.Live, num(s2, "live_sol")) ||
		v.Bar == nil || v.Bar.N != int64(num(s2["bar"].(map[string]any), "n")) {
		t.Fatalf("PF2 merged: %+v bar %+v (PF1 %v PF2 %v)", v.P70Arm, v.Bar, s1, s2)
	}
	if v.LogN != r.logN["pf2"] || v.LogT0 != r.logT["pf2"][0] || v.LogT1 != r.logT["pf2"][1] || v.LiveT0 != r.t0["pf2"] {
		t.Fatalf("PF2 periods: log %d %d..%d live from %d", v.LogN, v.LogT0, v.LogT1, v.LiveT0)
	}
	// its live money (the records' kind "pf1") and its trades: PF2's
	kr, _ := core.BuildView(mustCtx(t, p), -1).KindRows()
	var pfNet int64
	for _, k := range kr {
		if k.Kind == "pf1" {
			pfNet = k.Net
		}
	}
	n := 0
	for _, tr := range b.Trades {
		if tr.Arm == "pf1" || tr.Kind == "PF1" {
			t.Fatalf("a trade still PF1: %+v", tr)
		}
		if tr.Arm == "pf2" {
			n++
			if tr.Kind != "PF2" {
				t.Fatalf("PF2's trade tagged %s", tr.Kind)
			}
		}
	}
	if pf.Live != pfNet || pfNet == 0 || int64(n) != r.real["pf1"] || pf.Fills != r.real["pf1"] || pf.LiveN != n {
		t.Fatalf("PF2 live: %d (kind pf1 %d), trades %d fills %d (records %d)", pf.Live, pfNet, n, pf.Fills, r.real["pf1"])
	}
	// TOTAL paper: the log arms only (every arm here is live)
	for _, a := range b.ArmViews {
		if a.P70 != nil && a.P70.Mode != "live" {
			t.Fatalf("%s: not live: %+v", a.Key, a.P70)
		}
	}
}

func mustCtx(t *testing.T, p string) *core.Ctx {
	c, _ := loadV2(p, Options{CacheDir: "off"})
	return c
}

// the minutes after the switch, before the first live window settles: the row is live (its first tries), the engine's status
// still says log: no live-period number yet ("—", trust wait), the whole run kept; not in TOTAL paper (a live arm)
func TestPaper70LivePeriodFirstWindow(t *testing.T) {
	p := schCopy(t, paperSwitchFx, t.TempDir(), "134", `"arm":"mc1","name":"MC1","mode":"live"`)
	r := switchScan(t, p)
	_, b, _ := schBoard(t, p)
	av := armView(b, "mc1")
	if av == nil || av.Mode != "LIVE" || av.P70 == nil || r.status["mc1"]["mode"] != "log" {
		t.Fatalf("MC1 at the switch: %+v (status %v)", av, r.status["mc1"])
	}
	v := av.P70
	if !v.LivePer || !v.Mixed || v.Mode != "live" || v.HasPaper || v.Windows != 0 || v.Trust != "wait" || v.Bar != nil || !v.HasWhole ||
		!close6(v.Whole, num(r.status["mc1"], "paper_sol")) || v.LogN != 80 || len(v.Pts) != 0 {
		t.Fatalf("MC1 before its first live window: %+v", v)
	}
}

// a restart: the new session's live period starts again (no log window in it: the engine's numbers)
func TestPaper70LivePeriodRestart(t *testing.T) {
	ts := int64(1796726460000000000) // after the fixture's end
	w := `{"ev":"paper_window","arm":"mc1","name":"MC1","mode":"live","w":5000,"mint":"RESTARTmint","paper":"ok","f":0.6,"e_net":2000000.0,"sigma":1000000.0,"t":1796726490000000000}`
	st := `{"ev":"paper_status","model":"v2","sha":"e3b351de2cad","queue":0,"dropped":0,"arms":[{"name":"MC1","kind":"mc1","mode":"live","windows":1,"fills":0,` +
		`"paper_sol":0.002,"sigma_sol":0.001,"live_sol":0,"paper_fills":0.6,"trust":"wait","bar":null,"drift":false}],"t":1796726520000000000}`
	p := schCopy(t, paperSwitchFx, t.TempDir(), "135", "", `{"ev":"run_start","t":`+jsonKey(ts)+`}`, w, st)
	_, b, A := schBoard(t, p)
	v := armView(b, "mc1").P70
	if v == nil || v.Stale || !v.LivePer || v.Mixed || v.HasWhole || v.Paper != 0.002 || v.LogN != 0 || v.Windows != 1 || A.P70.Seg["mc1"].N != 1 {
		t.Fatalf("MC1 after a restart: %+v seg %+v", v, A.P70.Seg["mc1"])
	}
}

// the checkpoint keeps the live-period sums: a resumed load = a straight one
func TestPaper70LivePeriodResume(t *testing.T) {
	resume(t, schCopy(t, paperSwitchFx, t.TempDir(), "134", ""), []float64{0.35, 0.7})
}

// PF2's send profile on its card: the pf1 entry of the send assignments
func TestPFAssign(t *testing.T) {
	for in, want := range map[string]string{"pf1 pf1e20, t2 lean12": "send pf1e20", "t2 lean12, pf1 A/B [pf1_base, lean12], rearm x": "send A/B [pf1_base, lean12]",
		"t2 lean12": "send base", "": "send base", "pf1 pf1e20": "send pf1e20"} {
		if got := pfAssign(in); got != want {
			t.Errorf("pfAssign(%q) = %q, want %q", in, got, want)
		}
	}
}
