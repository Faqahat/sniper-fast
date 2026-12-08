package mon2

import (
	"bufio"
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"dipmon/internal/core"
)

// the dip70 PAPER fixtures (ui2/testdata/make_paper_fixture.py: SYNTHETIC, the engine's record shapes, PAPER_RECORDS.md)
const (
	paperLiveFx = "../ui2/testdata/paper_live.jsonl"
	paperLogFx  = "../ui2/testdata/paper_log.jsonl"
)

// paperRecs: an independent pass over a fixture's paper records (the newest status's arms, the windows, pairs, drifts)
type paperRecs struct {
	status  map[string]map[string]any // kind -> the newest paper_status entry
	model   map[string]any            // the newest paper_model
	dropped float64
	windows int
	pairs   map[string]map[string]any // "w|mint" -> pair
	drifts  []map[string]any
	nstat   int
}

func paperScan(t *testing.T, path string) paperRecs {
	t.Helper()
	f, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	r := paperRecs{status: map[string]map[string]any{}, pairs: map[string]map[string]any{}}
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<24)
	for sc.Scan() {
		var o map[string]any
		if json.Unmarshal(sc.Bytes(), &o) != nil {
			continue
		}
		switch o["ev"] {
		case "paper_status":
			r.nstat++
			r.dropped, _ = o["dropped"].(float64)
			for _, x := range o["arms"].([]any) {
				a := x.(map[string]any)
				r.status[a["kind"].(string)] = a
			}
		case "paper_model":
			r.model = o
		case "paper_window":
			r.windows++
		case "paper_pair":
			r.pairs[jsonKey(o["w"])+"|"+o["mint"].(string)] = o
		case "paper_drift":
			r.drifts = append(r.drifts, o)
		}
	}
	return r
}

func jsonKey(x any) string {
	b, _ := json.Marshal(x)
	return string(b)
}

func num(m map[string]any, k string) float64 {
	x, _ := m[k].(float64)
	return x
}

func close6(a, b float64) bool { return math.Abs(a-b) < 1e-9 }

// stripPaper: a copy of a fixture without its paper records (and without run_end's dip70_paper part)
func stripPaper(t *testing.T, src, dir, run string) string {
	t.Helper()
	b, err := os.ReadFile(src)
	if err != nil {
		t.Fatal(err)
	}
	var keep []string
	for _, l := range strings.Split(strings.TrimRight(string(b), "\n"), "\n") {
		if strings.Contains(l, `"ev":"paper_`) {
			continue
		}
		keep = append(keep, l)
	}
	p := filepath.Join(dir, "dip_ams_r"+run+".jsonl")
	if err := os.WriteFile(p, []byte(strings.Join(keep, "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

// the live fixture: T2 / RA's new paper = the newest paper_status entry (the common shape), the bar, the drift alarm that
// went on and off, every live fill's window paper (paper_pair), the model / sha
func TestPaper70Live(t *testing.T) {
	p := schCopy(t, paperLiveFx, t.TempDir(), "130", "")
	r := paperScan(t, p)
	_, b, A := schBoard(t, p)
	x := b.P70
	if x == nil || x.Model != "v2" || x.Sha != "e3b351de2cad" || !x.HasStatus || x.Dropped != 0 || x.Windows != int64(r.windows) || x.Refused != "" || x.Stale ||
		len(x.Drift) != 0 || x.Arms != 2 {
		t.Fatalf("board paper: %+v", x)
	}
	for _, k := range []string{"t2", "rearm"} {
		av, s := armView(b, k), r.status[k]
		if av == nil || av.P70 == nil || av.P70.Only {
			t.Fatalf("%s: no new paper on its row: %+v", k, av)
		}
		v := av.P70
		if v.Name != s["name"] || v.Mode != "live" || !close6(v.Paper, num(s, "paper_sol")) || !close6(v.Sigma, num(s, "sigma_sol")) ||
			!close6(v.Live, num(s, "live_sol")) || v.Fills != int64(num(s, "fills")) || !close6(v.PFills, num(s, "paper_fills")) ||
			v.Windows != int64(num(s, "windows")) || v.Trust != "ok" || v.Landing != "own" || v.Counted || len(v.Pts) != r.nstat {
			t.Fatalf("%s: view %+v != status %v (pts %d)", k, v.P70Arm, s, len(v.Pts))
		}
		bar := s["bar"].(map[string]any)
		if v.Bar == nil || v.Bar.N != int64(num(bar, "n")) || v.Bar.Owner != P70OK || v.Bar.Total != P70OK || v.Bar.Sign != P70OK || v.Bar.Agree != P70OK ||
			v.Bar.Rate != P70OK || !close6(v.Bar.Z, num(bar, "z")) || !close6(v.Bar.SameSign, num(bar, "same_sign")) || !close6(v.Bar.SignIdeal, num(bar, "sign_ideal")) ||
			!close6(v.Bar.AgreeC, num(bar, "agree")) || !close6(v.Bar.AgreeIdeal, num(bar, "agree_ideal")) || !close6(v.Bar.RateRel, num(bar, "rate_rel")) {
			t.Fatalf("%s: bar %+v != %v", k, v.Bar, bar)
		}
	}
	// the drift alarm: raised once, off again (the newest record)
	t2 := armView(b, "t2").P70
	if len(r.drifts) != 2 || t2.DriftOn || t2.DriftRec == nil || t2.DriftRec.Alarm || t2.Alarms != 1 || t2.DriftRec.Scope != "run" ||
		!close6(t2.DriftRec.Z, num(r.drifts[1], "z")) {
		t.Fatalf("drift: on %v rec %+v alarms %d", t2.DriftOn, t2.DriftRec, t2.Alarms)
	}
	if strings.Contains(needsText(b), "paper") {
		t.Fatalf("NEEDS YOU with the alarm off: %s", needsText(b))
	}
	// every live fill carries its window's paper (paper_pair, matched on session / w / mint)
	n := 0
	for _, tr := range b.Trades {
		if !tr.HasPaperE {
			t.Fatalf("trade %s has no paper", tr.Mint)
		}
		n++
		var hit map[string]any
		for k, pr := range r.pairs {
			if strings.HasSuffix(k, "|"+tr.Mint) {
				hit = pr
			}
		}
		pp := hit["paper"].(map[string]any)
		if !close6(tr.PaperE, num(pp, "e_net")/1e9) || !close6(tr.PaperF, num(pp, "f")) {
			t.Fatalf("trade %s paper %v / %v != pair %v", tr.Mint, tr.PaperE, tr.PaperF, pp)
		}
		if !strings.Contains(detailText(tr), "model ") {
			t.Fatalf("trade %s: no paper line in its detail: %v", tr.Mint, tr.Detail)
		}
	}
	if n == 0 || len(A.P70.Pairs) != len(r.pairs) {
		t.Fatalf("pairs: trades %d, acc %d, records %d", n, len(A.P70.Pairs), len(r.pairs))
	}
	// OTHER: the PAPER line
	found := false
	for _, s := range b.Side {
		if s.Name == "PAPER" && strings.Contains(s.Text, "model v2 (e3b351de2cad)") && strings.Contains(s.Text, "fit on 10 runs r117..r126") && s.Sev == "" {
			found = true
		}
	}
	if !found {
		t.Fatalf("no PAPER line on OTHER: %+v", b.Side)
	}
}

func detailText(tr TradeRow) string {
	var ls []string
	for _, d := range tr.Detail {
		ls = append(ls, d.Label+" "+d.Text)
	}
	return strings.Join(ls, "\n")
}

// the drift alarm on (the fixture cut before the record that turns it off): trust drift, NEEDS YOU, the board's list
func TestPaper70DriftOn(t *testing.T) {
	p := schCopy(t, paperLiveFx, t.TempDir(), "132", `"alarm":false`)
	_, b, _ := schBoard(t, p)
	v := armView(b, "t2").P70
	if !v.DriftOn || v.Trust != "drift" || !v.Drift || v.Bar == nil || v.Bar.Owner != P70Fail || v.Bar.Total != P70Fail || v.DriftRec == nil || !v.DriftRec.Alarm {
		t.Fatalf("drift on: %+v bar %+v rec %+v", v.P70Arm, v.Bar, v.DriftRec)
	}
	if len(b.P70.Drift) != 1 || b.P70.Drift[0] != "T2" || !strings.Contains(needsText(b), "paper drift on T2: propose a model refresh") {
		t.Fatalf("drift: board %v needs %q", b.P70.Drift, needsText(b))
	}
	if strings.Contains(needsText(b), "paper drift on RA") {
		t.Fatal("RA is inside its bar")
	}
	// a paper_drift newer than the status wins (the alarm is off before the next status says so)
	off := `{"ev":"paper_drift","arm":"t2","name":"T2","scope":"last_200","alarm":false,"n":200,"fills":40,"live_sol":0.5,"paper_sol":0.55,"diff_sol":0.05,"sigma_sol":0.1,"z":0.5,"t":1796725200000000000}`
	p2 := schCopy(t, paperLiveFx, t.TempDir(), "133", `"alarm":false`, off)
	_, b2, _ := schBoard(t, p2)
	if v := armView(b2, "t2").P70; v.DriftOn || v.DriftRec.Scope != "last_200" || len(b2.P70.Drift) != 0 || strings.Contains(needsText(b2), "paper drift") {
		t.Fatalf("a newer drift record (off): on %v rec %+v needs %q", v.DriftOn, v.DriftRec, needsText(b2))
	}
}

// the log fixture: the log arms from the common shape (ZZ9: a kind with no code here, GD: no other record), LR1 / GD
// unsupported (never a number), the order by the new paper, dropped, the refused model (NEEDS YOU), T2's bar not judged
func TestPaper70LogArms(t *testing.T) {
	p := schCopy(t, paperLogFx, t.TempDir(), "131", "")
	r := paperScan(t, p)
	_, b, _ := schBoard(t, p)
	x := b.P70
	if x.Dropped != 2 || x.Model != "v2" || x.Refused == "" || x.InUse != "v2" || !strings.HasSuffix(x.RefusedPath, "paper_model_v3.json") {
		t.Fatalf("board paper: %+v", x)
	}
	nt := needsText(b)
	if !strings.Contains(nt, "paper model refused, v2 stays in use: paper_model_v3.json: sha256 mismatch") {
		t.Fatalf("NEEDS YOU: %q", nt)
	}
	var keys []string
	for _, av := range b.ArmViews {
		keys = append(keys, av.Key)
	}
	// live first, then the log arms by their new paper (high first), then the unsupported
	if got := strings.Join(keys, ","); got != "t2,hm1,zz9,mh1,lr1,gd" {
		t.Fatalf("arm order %s", got)
	}
	for _, k := range []string{"mh1", "hm1", "zz9"} {
		av, s := armView(b, k), r.status[k]
		v := av.P70
		if v == nil || v.Mode != "log" || av.Mode != "LOG" || !close6(v.Paper, num(s, "paper_sol")) || !close6(v.Sigma, num(s, "sigma_sol")) ||
			!close6(v.Would, num(s, "would_fills")) || v.Windows != int64(num(s, "windows")) || v.Trust != s["trust"] || v.HasLive || v.Bar != nil ||
			len(v.Recent) == 0 || v.PerH == 0 {
			t.Fatalf("%s: %+v (status %v)", k, v, s)
		}
	}
	zz := armView(b, "zz9")
	if !zz.P70.Only || zz.Name != "ZZ9" || zz.HasLive || zz.HasPaper || !strings.Contains(zz.Line, "no code for") || zz.Count != "3.9 would" {
		t.Fatalf("ZZ9 from the common shape: %+v", zz)
	}
	if hm := armView(b, "hm1").P70; hm.Blocked != 3 || !hm.HasSaved || !close6(hm.Saved, 0.0042) {
		t.Fatalf("HM1 blocked / saved: %+v", hm.P70Arm)
	}
	if armView(b, "mh1").P70.Only || !armView(b, "mh1").HasPaper { // MH1 has its own (old) paper records: its own row, both papers
		t.Fatal("MH1: not its own row")
	}
	for _, k := range []string{"lr1", "gd"} {
		v := armView(b, k).P70
		if v == nil || !v.Unsupported() || v.HasPaper || v.HasSigma || v.HasWould || v.Why == "" || len(v.Pts) != 0 || len(v.Recent) != 0 {
			t.Fatalf("%s: unsupported with a number: %+v", k, v)
		}
	}
	if !armView(b, "gd").P70.Only || armView(b, "lr1").P70.Only || !armView(b, "lr1").HasPaper { // LR1 keeps its old paper row
		t.Fatal("GD / LR1 rows")
	}
	if v := armView(b, "t2").P70; v.Bar != nil || v.Trust != "ok" || v.Windows != 6 {
		t.Fatalf("T2 (6 windows): %+v", v)
	}
}

// paper records change no NET number: NET, every trade's P&L, the split and the arm kinds' rows equal the same journal without
// them, and v1's RUN P&L; the lean board = the full board
func TestPaper70NETUnchanged(t *testing.T) {
	for i, fx := range []string{paperLiveFx, paperLogFx, paperSwitchFx} {
		dir := t.TempDir()
		with := schCopy(t, fx, dir, "13"+string(rune('0'+i)), "")
		without := stripPaper(t, fx, dir, "14"+string(rune('0'+i)))
		parity(t, with)
		parity(t, without)
		cw, _ := loadV2(with, Options{CacheDir: "off"})
		co, _ := loadV2(without, Options{CacheDir: "off"})
		vw, vo := core.BuildView(cw, -1), core.BuildView(co, -1)
		if vw.Total != vo.Total || vw.PS.Net != vo.PS.Net || vw.T2.Net != vo.T2.Net || vw.RA.Net != vo.RA.Net || len(vw.Trades) != len(vo.Trades) || vw.Total == 0 {
			t.Fatalf("%s: NET with paper %d != without %d", fx, vw.Total, vo.Total)
		}
		for j := range vw.Trades {
			if vw.Trades[j].Pnl != vo.Trades[j].Pnl || vw.Trades[j].Mint != vo.Trades[j].Mint {
				t.Fatalf("%s: trade %d differs", fx, j)
			}
		}
		kw, _ := vw.KindRows()
		ko, _ := vo.KindRows()
		if jsonKey(kw) != jsonKey(ko) {
			t.Fatalf("%s: kind rows differ:\n%s\n%s", fx, jsonKey(kw), jsonKey(ko))
		}
		// and the fixture's own money: realized + rent back - the failed tries' fees
		if own := ownMoney(t, with); own != vw.Total {
			t.Fatalf("%s: NET %d != the fixture's own sum %d", fx, vw.Total, own)
		}
	}
}

func ownMoney(t *testing.T, path string) int64 {
	b, _ := os.ReadFile(path)
	var sum int64
	for _, l := range strings.Split(string(b), "\n") {
		var o struct {
			Ev    string `json:"ev"`
			Res   string `json:"res"`
			Fee   int64  `json:"fee"`
			Pnl   int64  `json:"pnl"`
			Delta int64  `json:"delta"`
			OK    bool   `json:"ok"`
		}
		if json.Unmarshal([]byte(l), &o) != nil {
			continue
		}
		switch o.Ev {
		case "presend_attempt_land":
			if o.Res != "ok" {
				sum -= o.Fee
			}
		case "presend_live_realized":
			sum += o.Pnl
		case "presend_live_ata_close":
			if o.OK {
				sum += o.Delta
			}
		}
	}
	return sum
}

// before the first paper_status (its first comes 60 s in): the arms counted from their windows and pairs
func TestPaper70Counted(t *testing.T) {
	p := schCopy(t, paperLogFx, t.TempDir(), "131", `"ev":"paper_status"`)
	_, b, A := schBoard(t, p)
	if b.P70 == nil || b.P70.HasStatus {
		t.Fatalf("board: %+v", b.P70)
	}
	mh := armView(b, "mh1").P70
	W := A.P70.Wins["mh1"]
	if mh == nil || !mh.Counted || mh.Mode != "log" || mh.Windows != W.N || !close6(mh.Paper, W.ENet) || !close6(mh.Would, W.LogF) || !mh.HasSigma {
		t.Fatalf("MH1 counted: %+v (windows %+v)", mh, W)
	}
	if hm := armView(b, "hm1"); hm == nil || !hm.P70.Counted || !hm.P70.Only || hm.P70.Windows != A.P70.Wins["hm1"].N { // no row of its own: from the windows
		t.Fatalf("HM1 counted: %+v", hm)
	}
	if armView(b, "zz9") != nil { // no window of it yet: no row
		t.Fatal("ZZ9 before its first window")
	}
	if lr := armView(b, "lr1"); lr != nil && lr.P70 != nil { // no window, no status: no new paper
		t.Fatalf("LR1 before any status: %+v", lr)
	}
}

// run_end.dip70_paper: the final shape is shown (its numbers, not the last minute's status)
func TestPaper70RunEnd(t *testing.T) {
	end := `{"ev":"run_end","t":1796727700000000000,"fired":0,"closed":0,"dip70_paper":{"model":"v2","sha":"e3b351de2cad","windows":96,"settled":96,"dropped":1,"cpu_ms":1234,` +
		`"arms":[{"name":"T2","kind":"t2","mode":"live","windows":72,"would_fills":0,"fills":36,"paper_sol":0.9,"sigma_sol":0.1,"live_sol":0.91,"paper_fills":35.0,` +
		`"trust":"ok","landing":"own","bar":{"n":72,"total_ok":true,"sign_ok":true,"agree_ok":true,"rate_ok":null,"owner_ok":true,"z":-0.1},"drift":false}]}}`
	p := schCopy(t, paperLiveFx, t.TempDir(), "130", "", end)
	_, b, A := schBoard(t, p)
	v := armView(b, "t2").P70
	if !b.P70.End || b.P70.Dropped != 1 || A.P70.EndWindows != 96 || v.Paper != 0.9 || v.Bar.Rate != P70Wait || v.Bar.Owner != P70OK {
		t.Fatalf("run_end: board %+v t2 %+v bar %+v", b.P70, v.P70Arm, v.Bar)
	}
	if armView(b, "rearm").P70 != nil { // run_end lists T2 only: RA has windows, so it is counted from them
		if !armView(b, "rearm").P70.Counted {
			t.Fatal("RA after run_end: not counted")
		}
	}
}

// the status's bar under the engine's own Bar names (sign2 / agree_c / agree_impl / owner_total / live / paper / diff / tol / sigma;
// "agree" a bool there): read, and a number where a bool is expected (or the reverse) is never taken for the other
func TestPaper70BarNames(t *testing.T) {
	st := `{"ev":"paper_status","model":"v2","sha":"e3b351de2cad4f0e","queue":1,"dropped":0,"arms":[{"name":"T2","kind":"t2","mode":"live","windows":40,` +
		`"fills":20,"paper_sol":0.3,"sigma_sol":0.05,"live_sol":0.1,"paper_fills":19.0,"trust":"drift","landing":"own","drift":true,` +
		`"bar":{"n":40,"owner_total":false,"sign2":true,"agree":false,"agree_c":0.7,"agree_impl":0.8,"agree2":false,"rate":true,"owner_ok":false,"z":4.0,` +
		`"same_sign":0.9,"sign_impl":0.88,"rate_rel":0.05,"live":0.1,"paper":0.3,"diff":0.2,"tol":0.15,"sigma":0.05}},` +
		`{"name":"WEIRD","kind":"weird","mode":"dry","windows":"x","paper_sol":"0.5","trust":"rough"}],"t":1796720470000000000}`
	p := schCopy(t, paperLiveFx, t.TempDir(), "130", `"ev":"paper_status"`, st)
	_, b, _ := schBoard(t, p)
	v := armView(b, "t2").P70
	B := v.Bar
	if B.Total != P70Fail || B.Sign != P70OK || B.Agree != P70Fail || B.Rate != P70OK || B.Owner != P70Fail || B.AgreeC != 0.7 || B.AgreeIdeal != 0.8 ||
		B.SignIdeal != 0.88 || !B.HasLive || B.Diff != 0.2 || B.Tol != 0.15 || B.Sigma != 0.05 || !v.DriftOn || b.P70.Sha != "e3b351de2cad" {
		t.Fatalf("bar: %+v", B)
	}
	w := armView(b, "weird")
	if w == nil || !w.P70.Only || w.Mode != "DRY" || w.P70.HasPaper || w.P70.Windows != 0 {
		t.Fatalf("a malformed arm: %+v", w)
	}
}

// a restart: the status of the session before is stale (no NEEDS YOU from it); the next status starts the series again
func TestPaper70Restart(t *testing.T) {
	p := schCopy(t, paperLiveFx, t.TempDir(), "132", `"alarm":false`, `{"ev":"run_start","t":1796726000000000000}`)
	_, b, _ := schBoard(t, p)
	if !b.P70.Stale || len(b.P70.Drift) != 0 || strings.Contains(needsText(b), "paper drift") || !armView(b, "t2").P70.Stale {
		t.Fatalf("after a restart: %+v needs %q", b.P70, needsText(b))
	}
	st := `{"ev":"paper_status","model":"v2","sha":"e3b351de2cad","queue":0,"dropped":0,"arms":[{"name":"T2","kind":"t2","mode":"live","windows":1,"fills":0,` +
		`"paper_sol":0.01,"sigma_sol":0.01,"live_sol":0,"paper_fills":0.5,"trust":"ok","bar":null,"drift":false}],"t":1796726060000000000}`
	p2 := schCopy(t, paperLiveFx, t.TempDir(), "133", `"alarm":false`, `{"ev":"run_start","t":1796726000000000000}`, st)
	_, b2, _ := schBoard(t, p2)
	v := armView(b2, "t2").P70
	if b2.P70.Stale || v.Stale || len(v.Pts) != 1 || v.Paper != 0.01 || v.DriftOn {
		t.Fatalf("the new session's status: %+v pts %d", v.P70Arm, len(v.Pts))
	}
}

// the checkpoint keeps the paper accumulator: a resumed load = a straight one (board and v1 snapshot)
func TestPaper70CheckpointResume(t *testing.T) {
	resume(t, schCopy(t, paperLiveFx, t.TempDir(), "130", ""), []float64{0.4, 0.85})
	resume(t, schCopy(t, paperLogFx, t.TempDir(), "131", ""), []float64{0.5})
}

// a run without paper records: no paper anywhere on the board (every older screen unchanged)
func TestPaper70Absent(t *testing.T) {
	_, b, A := schBoard(t, schCopy(t, schLiveFx, t.TempDir(), "128", ""))
	if b.P70 != nil || A.P70 != nil || strings.Contains(b.JSON(), "paper70") || strings.Contains(b.JSON(), "paper_e") {
		t.Fatal("paper on a run without its records")
	}
}
