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

// the SCH fixtures (ui2/testdata/make_sch_fixture.py: SYNTHETIC, the engine's record shapes)
const (
	schLogFx  = "../ui2/testdata/sch_log.jsonl"
	schLiveFx = "../ui2/testdata/sch_live.jsonl"
)

// schCopy: a fixture (or its first lines up to and without the first line containing cutAt; extra lines appended) as
// dip_ams_r<run>.jsonl in dir.
func schCopy(t testing.TB, src, dir, run, cutAt string, extra ...string) string {
	t.Helper()
	b, err := os.ReadFile(src)
	if err != nil {
		t.Fatal(err)
	}
	ls := strings.Split(strings.TrimRight(string(b), "\n"), "\n")
	if cutAt != "" {
		for i, l := range ls {
			if strings.Contains(l, cutAt) {
				ls = ls[:i]
				break
			}
		}
	}
	ls = append(ls, extra...)
	p := filepath.Join(dir, "dip_ams_r"+run+".jsonl")
	if err := os.WriteFile(p, []byte(strings.Join(ls, "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

func schBoard(t *testing.T, path string) (*core.View, *Board, *Acc) {
	t.Helper()
	c, L := loadV2(path, Options{CacheDir: "off"})
	v := core.BuildView(c, -1)
	return v, Build(c, v, L.Acc, Extras{}), L.Acc
}

func armRow(b *Board, key string) *ArmRow {
	for i := range b.Arms {
		if b.Arms[i].Key == key {
			return &b.Arms[i]
		}
	}
	return nil
}

// schRecs: an independent pass over a fixture's SCH records (the card's counts and paper sums)
type schRecs struct {
	would, ended, fills, d50 int64
	paper, paperT2           float64
	nT2                      int64
	status                   map[string]any
}

func schScan(t *testing.T, path string) schRecs {
	f, err := os.Open(path)
	if err != nil {
		t.Fatal(err)
	}
	defer f.Close()
	var r schRecs
	sc := bufio.NewScanner(f)
	sc.Buffer(make([]byte, 1<<20), 1<<24)
	for sc.Scan() {
		var o map[string]any
		if json.Unmarshal(sc.Bytes(), &o) != nil {
			continue
		}
		switch o["ev"] {
		case "presend_sch_would_arm":
			r.would++
		case "presend_sch_window_end":
			r.ended++
			if o["would_fill"] != nil {
				r.fills++
			}
			if o["w_d50_in_window"] == true {
				r.d50++
			}
			if n, ok := o["paper"].(map[string]any)["net"].(float64); ok {
				r.paper += n
			}
			if n, ok := o["paper_t2"].(map[string]any)["net"].(float64); ok {
				r.paperT2 += n
				if o["would_fill"] != nil {
					r.nT2++
				}
			}
		case "sch_status":
			r.status = o
		}
	}
	return r
}

func stageText(av *ArmView) string {
	var ls []string
	for _, s := range av.Stages {
		ls = append(ls, s.Text)
	}
	for _, n := range av.Notes {
		ls = append(ls, n.Text)
	}
	return strings.Join(ls, "\n")
}

// LOG: the card's counts and paper = the records', the stage-0 lines = the engine's newest status, the ledger line; no live part
func TestSchLog(t *testing.T) {
	p := schCopy(t, schLogFx, t.TempDir(), "127", "")
	v, b, A := schBoard(t, p)
	want := schScan(t, p)
	r := armRow(b, "sch")
	av := armView(b, "sch")
	if r == nil || av == nil || av.Sch == nil {
		t.Fatalf("no SCH arm: %+v", b.Arms)
	}
	if r.Mode != "LOG" || r.Name != "SCH" || r.Desc != "scheduled dumper" || r.HasLive || r.Would != want.fills || !r.HasPaper || math.Abs(r.Paper-want.paper) > 1e-9 {
		t.Fatalf("row %+v, want would %d paper %.6f", r, want.fills, want.paper)
	}
	s := av.Sch
	if s.WouldArms != want.would || s.Ended != want.ended || s.WouldFills != want.fills || math.Abs(s.PaperT2-want.paperT2) > 1e-9 || s.PaperNT2 != want.nT2 ||
		s.Size != 0.1 || s.SizeT2 != 0.85 || s.Mode != "log" {
		t.Fatalf("card %+v, want %+v", s, want)
	}
	if av.PFills != want.fills || av.PaperN != want.ended || len(av.PaperPts) != int(want.ended) || av.Empty != "" || av.Held || len(av.Budgets) != 0 {
		t.Fatalf("view: fills %d windows %d pts %d empty %q held %v budgets %v", av.PFills, av.PaperN, len(av.PaperPts), av.Empty, av.Held, av.Budgets)
	}
	// stage 0 from the engine's status (its own numbers, never recounted)
	st := want.status["stage0"].(map[string]any)
	if len(av.Stages) != 3 || av.Stages[0].Pass != st["arms_ok"].(bool) || av.Stages[1].Pass != st["w_in_ok"].(bool) || av.Stages[2].Pass != st["paper_ok"].(bool) ||
		math.Abs(av.Stages[0].Value-st["arms_per_day"].(float64)) > 1e-9 || math.Abs(av.Stages[2].Value-st["paper_msol_per_fill_t2"].(float64)) > 1e-9 {
		t.Fatalf("stage 0 %+v vs status %v", av.Stages, st)
	}
	if !av.Stages[2].Wait || strings.Contains(stageText(av), "(counted)") || !strings.Contains(stageText(av), "ledger 812 wallets · 640 pass · days 12-04..12-06 · built 12-07") {
		t.Fatalf("stage lines:\n%s", stageText(av))
	}
	if A.Sch.Held || A.Sch.Budget != "" || A.Sch.Led.Wallets != 812 || A.Sch.Keys["sch_max_fills"] != 150 {
		t.Fatalf("acc %+v", A.Sch)
	}
	if v.Total != 0 || len(v.Kinds) != 0 {
		t.Fatalf("a log-only run has no live money: NET %d kinds %v", v.Total, v.Kinds)
	}
	for _, n := range b.Needs {
		if strings.Contains(n.Text, "SCH") {
			t.Fatalf("needs: %v", b.Needs)
		}
	}
}

// stage 0 without the engine's status: counted from its records over the session (the engine's formula)
func TestSchStageCounted(t *testing.T) {
	b0, err := os.ReadFile(schLogFx)
	if err != nil {
		t.Fatal(err)
	}
	var keep []string
	var t0, t1 int64
	var would, ended, d50, nT2 int64
	var netT2 float64
	for _, l := range strings.Split(strings.TrimRight(string(b0), "\n"), "\n") {
		if strings.Contains(l, `"ev":"sch_status"`) {
			continue
		}
		keep = append(keep, l)
		var o struct {
			Ev   string          `json:"ev"`
			T    int64           `json:"t"`
			Fill json.RawMessage `json:"would_fill"`
			D50  bool            `json:"w_d50_in_window"`
			P2   struct {
				Net *float64 `json:"net"`
			} `json:"paper_t2"`
		}
		json.Unmarshal([]byte(l), &o)
		if o.Ev == "run_start" || o.Ev == "dump" || o.T == 0 {
			continue
		}
		if t0 == 0 {
			t0 = o.T
		}
		t1 = max(t1, o.T)
		switch o.Ev {
		case "presend_sch_would_arm":
			would++
		case "presend_sch_window_end":
			ended++
			if o.D50 {
				d50++
			}
			if o.P2.Net != nil {
				netT2 += *o.P2.Net
				if string(o.Fill) != "null" {
					nT2++
				}
			}
		}
	}
	dir := t.TempDir()
	p := filepath.Join(dir, "dip_ams_r127.jsonl")
	os.WriteFile(p, []byte(strings.Join(keep, "\n")+"\n"), 0o644)
	_, b, _ := schBoard(t, p)
	av := armView(b, "sch")
	perDay := float64(would) / (float64(t1-t0) / 3.6e12) * 24
	if av == nil || len(av.Stages) != 3 || math.Abs(av.Stages[0].Value-perDay) > 1e-9 || math.Abs(av.Stages[1].Value-float64(d50)/float64(ended)*100) > 1e-9 ||
		math.Abs(av.Stages[2].Value-netT2/float64(nT2)*1e3) > 1e-9 || !strings.Contains(av.Stages[0].Text, "(counted)") {
		t.Fatalf("counted stage 0 %+v, want %.4f/day %d/%d %.4f mSOL", av.Stages, perDay, d50, ended, netT2/float64(nT2)*1e3)
	}
	if av.Stages[0].Pass != (perDay >= 300 && perDay <= 400) || av.Stages[2].Pass || !av.Stages[2].Wait {
		t.Fatalf("pass marks %+v", av.Stages)
	}
}

// LIVE: the "kind":"sch" records count in NET like every other pre-send kind, as SCH (never T2); the card's live part = v1's
// P&L BY ARM KIND row; the budgets against the keys from the engine's status; the stops first, then stage 0
func TestSchLive(t *testing.T) {
	dir := t.TempDir()
	p := schCopy(t, schLiveFx, dir, "128", "")
	parity(t, p) // v2's NET = v1's RUN P&L, the lean board = the full board
	v, b, A := schBoard(t, p)
	const (
		schReal = 7_412_000 - 15_088_000 + 21_904_000
		schRent = 3 * 2_039_280
		schFee  = 50 * 5110
		t2Net   = 19_204_000 + 2_039_280
	)
	if v.Total != schReal+schRent-schFee+t2Net || v.PS.Net != v.Total {
		t.Fatalf("NET %d (pre-send %d), want %d", v.Total, v.PS.Net, schReal+schRent-schFee+t2Net)
	}
	kr, _ := v.KindRows()
	var sch, t2 *core.ArmKindAgg
	for i := range kr {
		switch kr[i].Kind {
		case "sch":
			sch = &kr[i]
		case "t2":
			t2 = &kr[i]
		}
	}
	if sch == nil || sch.Name != "SCH" || sch.Fills != 3 || sch.Wins != 2 || sch.Real != schReal || sch.Rent != schRent || sch.Fees != schFee || sch.Net != schReal+schRent-schFee || sch.Arms != 4 {
		t.Fatalf("SCH row %+v", sch)
	}
	if t2 == nil || t2.Fills != 1 || t2.Net != t2Net || t2.Fees != 0 {
		t.Fatalf("T2 row %+v (SCH's fills / fees must not be T2's)", t2)
	}
	nSch := 0
	for _, tr := range b.Trades {
		switch tr.Arm {
		case "sch":
			nSch++
			if tr.Kind != "SCH" || tr.Spend != 100_000_000 {
				t.Fatalf("SCH trade %+v", tr)
			}
		case "t2":
			if tr.Kind != "T2" {
				t.Fatalf("T2 trade %+v", tr)
			}
		default:
			t.Fatalf("trade of arm %q", tr.Arm)
		}
	}
	if nSch != 3 || len(b.Trades) != 4 {
		t.Fatalf("trades %d (SCH %d)", len(b.Trades), nSch)
	}
	r, av := armRow(b, "sch"), armView(b, "sch")
	if r.Mode != "LIVE" || r.Fills != 3 || r.Live != sch.Net || !r.HasLive || av.Held || r.Status != "" || av.LiveN != 3 || av.LiveW != 2 {
		t.Fatalf("row %+v view n %d w %d", r, av.LiveN, av.LiveW)
	}
	s := av.Sch
	if s.Real != schReal || s.Rent != schRent || s.Fees != schFee || s.FeeN != 50 || s.WouldLive != 4 || s.NotArmed != "1 blocked position, 1 breaker" || s.Mode != "live" {
		t.Fatalf("card %+v", s)
	}
	// the budgets: the engine's own counters (its status) against its keys
	st := schScan(t, p).status["live"].(map[string]any)
	if len(av.Budgets) != 3 || av.Budgets[0].Used != st["fills"].(float64) || av.Budgets[0].Cap != 150 || av.Budgets[1].Name != "failed-try fees today" ||
		math.Abs(av.Budgets[1].Used-st["fee_today"].(float64)/1e9) > 1e-12 || av.Budgets[1].Cap != 0.3 || av.Budgets[2].Used != 0 || av.Budgets[2].Cap != 0.15 {
		t.Fatalf("budgets %+v status %v", av.Budgets, st)
	}
	// live: the stops first (mean, landing), then stage 0's three lines
	if len(av.Stages) != 5 || !strings.HasPrefix(av.Stages[0].Text, "stop: (realized − fees)/fill") || !strings.HasPrefix(av.Stages[1].Text, "stop: median tx_behind 44 · 3 fills") ||
		!av.Stages[0].Wait || !av.Stages[0].NoBar || !strings.HasPrefix(av.Stages[2].Text, "stage 0: would-arms") {
		t.Fatalf("stages:\n%s", stageText(av))
	}
	mean := (st["realized"].(float64) - st["fee_failed"].(float64)) / 3 / 1e6
	if math.Abs(av.Stages[0].Value-mean) > 1e-9 {
		t.Fatalf("mean %v want %v", av.Stages[0].Value, mean)
	}
	if A.Sch.Held {
		t.Fatal("still held after log -> live")
	}
	// T2's paper (the shadow) never takes an SCH arm as T2's
	for _, a := range A.Arms {
		if a.Kind == "sch" && a.Sig != "" {
			t.Fatalf("an SCH arm with a trigger sig: %+v", a)
		}
	}
}

// HELD (the first read said live), a budget back to log, a stage-1 stop, a ledger that did not load
func TestSchHeldBudgetStop(t *testing.T) {
	dir := t.TempDir()
	// HELD: the live fixture before its log -> live change
	p := schCopy(t, schLiveFx, dir, "128", `"dip69":{"sch":{"sch":"live"`)
	_, b, _ := schBoard(t, p)
	r, av := armRow(b, "sch"), armView(b, "sch")
	if r.Mode != "LOG" || !strings.HasPrefix(r.Status, "HELD") || !av.Held || len(av.Notes) < 1 || !av.Notes[0].Warn || !strings.Contains(av.Notes[0].Text, "HELD") {
		t.Fatalf("held: row %+v notes %+v", r, av.Notes)
	}
	if !strings.Contains(needsText(b), "SCH HELD at log") {
		t.Fatalf("needs: %v", b.Needs)
	}
	// a budget: back to LOG with its why and what (sch_budget + the ledger-mode record), then the engine's status says so too
	tb := int64(1796714520000000000)
	bud := []string{
		`{"ev":"sch_budget","name":"SCH","why":"sch_fee_cap","what":"failed-try fees today (12-08) 0.3012 >= 0.3000 SOL","stage1_stop":false,"fills":3,"t":1796714520000000000}`,
		`{"ev":"presend_live_ledger_mode","ok":true,"dip69":{"sch":{"sch":"log"}},"was":{"dip69":{"sch":{"sch":"live"}}},"budget":"sch_fee_cap","t":1796714520000000000}`,
	}
	p = schCopy(t, schLiveFx, dir, "129", "", bud...)
	_, b, A := schBoard(t, p)
	r, av = armRow(b, "sch"), armView(b, "sch")
	if r.Mode != "LOG" || r.Status != "back to log: budget fee_cap" || !av.Held || A.Sch.BudgetT != tb || r.Fills != 3 || !r.HasLive {
		t.Fatalf("budget: row %+v", r)
	}
	if av.Notes[0].Text != "BUDGET REACHED: sch_fee_cap · failed-try fees today (12-08) 0.3012 >= 0.3000 SOL → back to LOG (write log, then live)" || !av.Notes[0].Warn {
		t.Fatalf("budget note %+v", av.Notes)
	}
	if !strings.Contains(needsText(b), "SCH back to log: budget fee_cap") {
		t.Fatalf("needs: %v", b.Needs)
	}
	// a stage-1 stop from the engine's status
	stop := `{"ev":"sch_status","name":"SCH","mode":"log","held":false,"budget":"sch_stop_mean","budget_what":"(realized - failed-try fees) / fill -2.40 mSOL < -2 after 60 fills","t":1796714580000000000}`
	p = schCopy(t, schLiveFx, dir, "130", "", stop)
	_, b, A = schBoard(t, p)
	r, av = armRow(b, "sch"), armView(b, "sch")
	if r.Mode != "LOG" || r.Status != "back to log: stage-1 stop stop_mean" || !A.Sch.Stage1 || !strings.HasPrefix(av.Notes[0].Text, "STAGE-1 STOP: sch_stop_mean · (realized") {
		t.Fatalf("stop: row %+v notes %+v", r, av.Notes)
	}
	// "log" then "live" again (the engine clears the budget): live, no hold
	again := []string{bud[0], bud[1],
		`{"ev":"presend_live_ledger_mode","ok":true,"dip69":{"sch":{"sch":"live"}},"was":{"dip69":{"sch":{"sch":"log"}}},"t":1796714600000000000}`}
	p = schCopy(t, schLiveFx, dir, "131", "", again...)
	_, b, _ = schBoard(t, p)
	if r = armRow(b, "sch"); r.Mode != "LIVE" || r.Status != "" {
		t.Fatalf("live again: %+v", r)
	}
	// the ledger did not load: nothing arms (NEEDS YOU)
	nl := `{"ev":"sch_ledger","ok":false,"err":"/root/dip/sch_ledger.json: No such file or directory (os error 2)","in_use":false,"t":1796700006000000000}`
	p = schCopy(t, schLogFx, dir, "132", `"ev":"sch_ledger"`, nl)
	_, b, _ = schBoard(t, p)
	r, av = armRow(b, "sch"), armView(b, "sch")
	if r.Status != "ledger NOT loaded: nothing arms" || !strings.Contains(needsText(b), "SCH ledger NOT loaded") || !strings.Contains(stageText(av), "ledger NOT loaded (/root/dip/sch_ledger.json") {
		t.Fatalf("no ledger: row %+v\n%s", r, stageText(av))
	}
	// a refused value
	rf := `{"ev":"presend_live_ledger_mode","ok":false,"key":"sch_k","err":"\"sch_k\": 0 (an integer 1..64)","dip69":true,"path":"/x","t":1796700100000000000}`
	p = schCopy(t, schLogFx, dir, "133", "", rf)
	_, b, _ = schBoard(t, p)
	if av = armView(b, "sch"); !strings.Contains(stageText(av), "refused sch_k:") {
		t.Fatalf("refusal:\n%s", stageText(av))
	}
}

func needsText(b *Board) string {
	var ls []string
	for _, n := range b.Needs {
		ls = append(ls, n.Text)
	}
	return strings.Join(ls, "\n")
}

// the control section's dip69 value is SCH's whole state: its mode is read from it
func TestCtlModesObject(t *testing.T) {
	p := schCopy(t, schLogFx, t.TempDir(), "127", "")
	c, _ := loadV2(p, Options{CacheDir: "off"})
	if got := ctlModes(core.BuildView(c, -1))["sch"]; got != "log" {
		t.Fatalf("ctlModes sch = %q", got)
	}
}

// the checkpoint keeps SCH's accumulator: a resumed load = a straight one (board and v1 snapshot)
func TestSchCheckpointResume(t *testing.T) {
	resume(t, schCopy(t, schLiveFx, t.TempDir(), "128", ""), []float64{0.3, 0.8})
}

// a restart without SCH (the key off / absent): the new session shows it off, its paper over the run stays
func TestSchRestartOff(t *testing.T) {
	p := schCopy(t, schLogFx, t.TempDir(), "127", "", `{"ev":"run_start","t":1796712000000000000}`, `{"ev":"dump","mint":"X","slot":1,"t":1796712060000000000}`)
	_, b, A := schBoard(t, p)
	r, av := armRow(b, "sch"), armView(b, "sch")
	if r == nil || r.Mode != "OFF" || !r.HasPaper || av.Sch.WouldArms != 42 || len(av.Stages) != 0 || A.Sch.Mode != "log" {
		t.Fatalf("after a restart without SCH: row %+v stages %+v acc mode %q", r, av.Stages, A.Sch.Mode)
	}
}
