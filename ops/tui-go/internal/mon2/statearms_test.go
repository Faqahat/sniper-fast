package mon2

import (
	"encoding/json"
	"fmt"
	"math"
	"os"
	"path/filepath"
	"strings"
	"testing"

	"dipmon/internal/core"
)

// REAL records, cut down (internal/ui2/testdata/make_state_fixture.py)
const (
	armsFx   = "../ui2/testdata/arms_r147.jsonl"   // r147's first 5 minutes: SELLER in log, BOTH log -> live, RECON / MC3 / BOUNCER in log
	bothFx   = "../ui2/testdata/both_r146.jsonl"   // r146: BOTH live with 4 fills, one T2 and one RA fill
	sellerFx = "../ui2/testdata/seller_live.jsonl" // SYNTHETIC: SELLER live, two of those four fills as kind "sl1"
)

// edit: a fixture with each line passed through f ("" = dropped), extra lines appended.
func edit(t testing.TB, src, run string, f func(string) string, extra ...string) string {
	t.Helper()
	b, err := os.ReadFile(src)
	if err != nil {
		t.Fatal(err)
	}
	var out []string
	for _, l := range strings.Split(strings.TrimRight(string(b), "\n"), "\n") {
		if l = f(l); l != "" {
			out = append(out, l)
		}
	}
	p := filepath.Join(t.TempDir(), "dip_ams_r"+run+".jsonl")
	if err := os.WriteFile(p, []byte(strings.Join(append(out, extra...), "\n")+"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	return p
}

func same(l string) string { return l }

// lastRec: the journal's newest record of a type, read on its own.
func lastRec(t testing.TB, path, ev string) map[string]any {
	t.Helper()
	b, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	var m map[string]any
	for _, l := range strings.Split(string(b), "\n") {
		if strings.Contains(l, `"ev":"`+ev+`"`) {
			m = nil
			if err := json.Unmarshal([]byte(l), &m); err != nil {
				t.Fatal(err)
			}
		}
	}
	return m
}

func sideOf(b *Board, name string) *SideLine {
	for i := range b.Side {
		if b.Side[i].Name == name {
			return &b.Side[i]
		}
	}
	return nil
}

func sideText(l *SideLine) string {
	if l == nil {
		return ""
	}
	s := l.Text
	for _, x := range l.More {
		s += "\n" + x.Sev + "|" + x.Text
	}
	return s
}

func noUnknown(t *testing.T, b *Board) {
	t.Helper()
	seen := map[string]bool{}
	for _, a := range b.ArmViews {
		if a.Type == "?" {
			t.Errorf("%s (%s) has the type ?", a.Name, a.Key)
		}
		if seen[a.Name] {
			t.Errorf("two rows named %s", a.Name)
		}
		seen[a.Name] = true
	}
}

// from the engine's first filter state on, before any window or fill: a row for each arm with the state it says
func TestStateRowsFromTheStart(t *testing.T) {
	p := schCopy(t, armsFx, t.TempDir(), "147", `"ev":"paper_window"`)
	v, b, A := schBoard(t, p)
	if v.Total != 0 || len(b.Trades) != 0 {
		t.Fatalf("not the start: NET %d, %d trades", v.Total, len(b.Trades))
	}
	for _, k := range []string{"both", "sl1", "rec1", "mc3", "bn1"} {
		av := armView(b, k)
		if av == nil || av.Mode != "LOG" || av.Type != "P" || av.Name != armName(k) || av.Line == "" || av.P70 != nil {
			t.Fatalf("%s at the start: %+v", k, av)
		}
		if av.Empty == "" || strings.Contains(av.Empty, "restart") {
			t.Fatalf("%s's card at the start: %q", k, av.Empty)
		}
		if strip := armRow(b, k) != nil; strip != (k == "both" || k == "sl1") {
			t.Fatalf("%s on the NOW strip: %v", k, strip)
		}
	}
	if av := armView(b, "sr1"); av != nil {
		t.Fatalf("a row of its own for the engine's sr1: %+v", av)
	}
	if av := armView(b, "sl1"); av.Line != "buys right behind a big holder's sale that two models see coming" || av.Setup != "0.25 ◎ · 8 tries/slot" {
		t.Fatalf("SELLER's panel: %q / %q", av.Line, av.Setup)
	}
	if s := sideText(sideOf(b, "SELLER")); !strings.HasPrefix(s, "LOG · paper only, never in NET\n") || !strings.Contains(s, sellerWait) {
		t.Fatalf("OTHER at the start:\n%s", s)
	}
	noUnknown(t, b)
	if A.hasBoth() != true {
		t.Fatal("sr1_need both not seen")
	}
}

// r146: the engine's kind sr1 and the paper of kind "both" are ONE row, BOTH; its money is v1's for the kind, the live rows add up to
// the pre-send NET; SEER's own paper is a line on its card, in no total
func TestBothOneRow(t *testing.T) {
	p := schCopy(t, bothFx, t.TempDir(), "146", "")
	v, b, A := schBoard(t, p)
	r, av := armRow(b, "both"), armView(b, "both")
	if r == nil || av == nil || armRow(b, "sr1") != nil || armView(b, "sr1") != nil {
		t.Fatalf("BOTH's rows: %+v / sr1 %+v", r, armView(b, "sr1"))
	}
	kr, _ := v.KindRows()
	var want, sum int64
	for _, a := range kr {
		if a.Kind == "sr1" {
			want = a.Net
		}
	}
	if want == 0 || r.Live != want || r.Mode != "LIVE" || r.Fills != 4 || r.Wins != 3 || r.Name != "BOTH" || av.Type != "P" {
		t.Fatalf("BOTH = %+v, want live %d of 4 fills 3 W", r, want)
	}
	for _, a := range b.ArmViews {
		if a.HasLive && a.Key != "reg" {
			sum += a.Live
		}
	}
	if sum != v.PS.Net {
		t.Fatalf("the live rows add up to %d, NET's pre-send is %d", sum, v.PS.Net)
	}
	// its paper: the live windows of kind "both" (the switch from log came mid-run)
	var live float64
	var n int
	raw, _ := os.ReadFile(p)
	for _, l := range strings.Split(string(raw), "\n") {
		var o struct {
			Ev, Arm, Mode string
			E             float64 `json:"e_net"`
		}
		if json.Unmarshal([]byte(l), &o) == nil && o.Ev == "paper_window" && o.Arm == "both" && o.Mode == "live" {
			live += o.E / 1e9
			n++
		}
	}
	if av.P70 == nil || !av.P70.Mixed || math.Abs(av.P70.Paper-live) > 1e-9 || int(av.P70.Windows) != n || n == 0 {
		t.Fatalf("BOTH's paper = %+v, want %+.6f over %d live windows", av.P70, live, n)
	}
	st := lastRec(t, p, "paper_status")
	seer := 0.0
	for _, a := range st["arms"].([]any) {
		if m := a.(map[string]any); m["kind"] == "sr1" {
			seer = m["paper_sol"].(float64)
		}
	}
	if len(av.Notes) != 1 || !strings.Contains(av.Notes[0].Text, fmt.Sprintf("%+.3f ◎", seer)) || seer == 0 {
		t.Fatalf("SEER's line: %+v (its paper %+.3f)", av.Notes, seer)
	}
	// the trades: named BOTH, opened by the row's enter
	nb := 0
	for _, x := range b.Trades {
		if x.Arm == "both" {
			nb++
			if x.Kind != "BOTH" {
				t.Fatalf("a BOTH trade is tagged %q", x.Kind)
			}
		}
	}
	if nb != 4 || b.Tags["SR1"] != "BOTH" {
		t.Fatalf("%d BOTH trades, tags %v", nb, b.Tags)
	}
	// its limits: the engine's own count against its keys
	s := lastRec(t, p, "sr1_both_status")
	lv, ks := s["live"].(map[string]any), s["keys"].(map[string]any)
	want3 := []Budget{{"fills", lv["fills"].(float64), ks["sr1_max_fills"].(float64), ""}, {"fees", lv["fee_failed"].(float64) / 1e9, ks["sr1_fee_cap"].(float64), "◎"},
		{"loss", 0, ks["sr1_loss_cap"].(float64), "◎"}}
	if fmt.Sprint(av.Budgets) != fmt.Sprint(want3) {
		t.Fatalf("limits %v, want %v", av.Budgets, want3)
	}
	if !A.hasBoth() || strings.Contains(needsText(b), "BOTH") {
		t.Fatalf("needs: %s", needsText(b))
	}
	noUnknown(t, b)
	parity(t, p)
	if own := ownMoney(t, p); own != v.Total {
		t.Fatalf("NET %d != the journal's own sum %d", v.Total, own)
	}
}

// BOTH back in log after live fills: marked, and said in NEEDS YOU, with the engine's reason when it gives one
func TestBothBackToLog(t *testing.T) {
	p := edit(t, bothFx, "146", same, `{"ev":"sr1_budget","name":"BOTH","why":"sr1_loss_cap","what":"realized -0.5100 SOL <= -0.5000","fills":4,"t":1798195190000000000}`)
	_, b, _ := schBoard(t, p)
	r, av := armRow(b, "both"), armView(b, "both")
	if r.Mode != "LOG" || r.Status != "back to log: its loss limit is reached" || !av.Held || r.Fills != 4 || r.Live == 0 {
		t.Fatalf("BOTH after its budget: %+v held %v", r, av.Held)
	}
	if !strings.Contains(needsText(b), "BOTH back to log: its loss limit is reached") {
		t.Fatalf("needs: %s", needsText(b))
	}
	// set to log by hand (the filter state alone says it): the same words as for every other arm, MC3 and SELLER too
	st := ""
	raw, _ := os.ReadFile(bothFx)
	for _, l := range strings.Split(string(raw), "\n") {
		if strings.Contains(l, `"ev":"presend_live_filter_state"`) {
			st = l
		}
	}
	_, b, _ = schBoard(t, edit(t, bothFx, "146", same, strings.ReplaceAll(st, `"sr1":"live"`, `"sr1":"log"`)))
	if r, av = armRow(b, "both"), armView(b, "both"); !strings.Contains(st, `"sr1":"live"`) || r.Mode != "LOG" || !av.Held || !strings.Contains(needsText(b), "BOTH back to log after 4 live fills") {
		t.Fatalf("BOTH set to log: %+v / %s", r, needsText(b))
	}
	p = edit(t, bothFx, "139", func(l string) string {
		if strings.Contains(l, `"ev":"sr1_`) || strings.Contains(l, `"arm":"both"`) {
			return ""
		}
		return strings.ReplaceAll(l, `"kind":"sr1"`, `"kind":"mc3"`)
	})
	_, b, _ = schBoard(t, p)
	if r := armRow(b, "mc3"); r == nil || r.Mode != "LOG" || r.Fills != 4 || !strings.Contains(needsText(b), "MC3 back to log after 4 live fills") {
		t.Fatalf("MC3 with live fills, now in log: %+v / %s", r, needsText(b))
	}
	// the model too old: live is asked, the arm acts as log
	p = edit(t, bothFx, "146", same, `{"ev":"sr1_model_state","name":"BOTH","mode":"live","hold":"model_old","t":1798195190000000000}`)
	_, b, _ = schBoard(t, p)
	if r := armRow(b, "both"); r.Mode != "LIVE" || r.Status != "HELD, it acts as log: its model is too old" || !strings.Contains(needsText(b), "BOTH HELD") {
		t.Fatalf("BOTH held: %+v / %s", r, needsText(b))
	}
}

// a run from before dip93: SEER alone, in log: its own row, no BOTH
func TestSeerAlone(t *testing.T) {
	p := edit(t, armsFx, "143", func(l string) string {
		if strings.Contains(l, `"ev":"sr1_both_status"`) || strings.Contains(l, `"ev":"sr1_model_state"`) || strings.Contains(l, `"arm":"both"`) {
			return ""
		}
		l = strings.ReplaceAll(strings.ReplaceAll(l, `"kind":"both"`, `"kind":"zz1"`), `"sr1_need":"both",`, "")
		return strings.ReplaceAll(l, `"sr1":"live"`, `"sr1":"log"`)
	})
	_, b, A := schBoard(t, p)
	av := armView(b, "sr1")
	if A.hasBoth() || armView(b, "both") != nil || av == nil || av.Name != "SEER" || av.Type != "P" || av.Mode != "LOG" || av.P70 == nil || !av.P70.HasPaper {
		t.Fatalf("SEER alone: %+v", av)
	}
	if armRow(b, "sr1") != nil || contains(b.ArmsOff, "BOTH") {
		t.Fatalf("SEER on the strip, or BOTH said off: %v", b.ArmsOff)
	}
}

// SELLER in log: its numbers are its newest status', its paper is its own (never the engine's paper status), in the paper total and
// never in NET
func TestSellerLog(t *testing.T) {
	p := schCopy(t, armsFx, t.TempDir(), "147", "")
	v, b, A := schBoard(t, p)
	st := lastRec(t, p, "sl1_status")
	pa, ar := st["paper"].(map[string]any), st["arms"].(map[string]any)
	coins := map[string]bool{}
	raw, _ := os.ReadFile(p)
	for _, l := range strings.Split(string(raw), "\n") {
		var o struct {
			Ev, Mint string
			Agree    bool
		}
		if json.Unmarshal([]byte(l), &o) == nil && o.Ev == "sl1_arm" && o.Agree {
			coins[o.Mint] = true
		}
	}
	r, av := armRow(b, "sl1"), armView(b, "sl1")
	if r == nil || r.Mode != "LOG" || r.HasLive || r.Would != int64(pa["fills"].(float64)) || r.Paper != pa["net"].(float64) || r.Paper == 0 {
		t.Fatalf("SELLER's row %+v, status %v", r, pa)
	}
	x := av.Seller
	if x == nil || x.Coins != len(coins) || len(coins) == 0 || x.Slots != int64(ar["agree"].(float64)) || x.Fills != 1 || x.Early != 1 || x.Wins != 0 ||
		x.Net != pa["net"].(float64) || x.Cautious != pa["net_cautious"].(float64) || len(x.Stop)+len(x.Note) != 0 {
		t.Fatalf("SELLER's card %+v, want %d coins, %v", x, len(coins), st)
	}
	if av.P70 == nil || !av.P70.Own || av.P70.Paper != r.Paper || av.P70.Mode != "log" || len(av.P70.Pts) == 0 || av.P70.Pts[len(av.P70.Pts)-1].V != r.Paper {
		t.Fatalf("SELLER's paper on ARMS: %+v", av.P70)
	}
	if len(av.Recent) != 1 || av.Recent[0].Live || !strings.Contains(av.Recent[0].Why, "early") {
		t.Fatalf("SELLER's recent paper: %+v", av.Recent)
	}
	want := fmt.Sprintf("LOG · paper only, never in NET\n|both models armed %d coins (48 slots)\n|paper buys 1, won 0, early 1\n|paper net %+.4f ◎ plain / %+.4f ◎ cautious", len(coins), x.Net, x.Cautious)
	if got := sideText(sideOf(b, "SELLER")); got != want {
		t.Fatalf("OTHER:\n%s\nwant\n%s", got, want)
	}
	if strings.Contains(needsText(b), "SELLER") {
		t.Fatalf("needs: %s", needsText(b))
	}
	noUnknown(t, b)
	// without its records: the same NET, the same trades, and no word of it
	p2 := edit(t, armsFx, "148", func(l string) string {
		if strings.Contains(l, `"ev":"sl1_`) {
			return ""
		}
		return strings.ReplaceAll(l, `"dip100_seller"`, `"zz_seller"`)
	})
	v2, b2, A2 := schBoard(t, p2)
	if v2.Total != v.Total || v2.PS.Net != v.PS.Net || len(v2.Trades) != len(v.Trades) || A2.state("sl1") != nil || strings.Contains(b2.JSON(), "SELLER") {
		t.Fatal("a journal without SELLER still shows it, or its NET differs")
	}
	if A.St.Sl == nil {
		t.Fatal("no records")
	}
}

// what is wrong is said in plain words: OTHER's block and the arm's card; a refused file and a dead thread in NEEDS YOU too
func TestSellerTrouble(t *testing.T) {
	const T = `"t":1798196060000000000}`
	run := func(extra ...string) (*Board, string) {
		_, b, _ := schBoard(t, edit(t, armsFx, "147", same, extra...))
		return b, sideText(sideOf(b, "SELLER"))
	}
	b, s := run(`{"ev":"sl1_file","what":"state","ok":false,"path":"/root/dip/sl1_young.sl1s","err":"30.2 h old (sl1_max_age_h 24)",` + T)
	if w := "start file refused, nothing is scored: sl1_young.sl1s (30.2 h old (sl1_max_age_h 24))"; !strings.Contains(s, "warn|"+w) || !strings.Contains(needsText(b), "SELLER "+w[:40]) {
		t.Fatalf("a refused start file:\n%s\nneeds: %s", s, needsText(b))
	}
	if av := armView(b, "sl1"); len(av.Notes) != 1 || !av.Notes[0].Warn {
		t.Fatalf("on its card: %+v", av.Notes)
	}
	_, s = run(`{"ev":"sl1_file","what":"model2","ok":false,"path":"/root/dip/sl1_n89.sl1m","err":"sha256 differs",`+T,
		`{"ev":"sl1_file","what":"n89","ok":true,"gap_h":0.2,`+T)
	if strings.Contains(s, "warn|") {
		t.Fatalf("loaded after a refusal, still warned:\n%s", s)
	}
	b, s = run(`{"ev":"sl1_file","ok":false,"what":"thread died",` + T)
	if !strings.Contains(s, "warn|its thread died: the arm is off for this run") || !strings.Contains(needsText(b), "SELLER its thread died") {
		t.Fatalf("a dead thread:\n%s\nneeds: %s", s, needsText(b))
	}
	b, s = run(`{"ev":"sl1_file","ok":false,"what":"hole","why":"silent","slot":485771040,`+T, `{"ev":"sl1_file","ok":false,"what":"hole","why":"silent","slot":485771090,`+T)
	if !strings.Contains(s, "warn|the stream had 2 holes (last: silent)") || strings.Contains(needsText(b), "SELLER") {
		t.Fatalf("holes:\n%s\nneeds: %s", s, needsText(b))
	}
	// from the status alone
	p := edit(t, armsFx, "147", func(l string) string {
		if strings.Contains(l, `"ev":"sl1_status"`) {
			l = strings.ReplaceAll(strings.Replace(l, `"tap_drop":0`, `"tap_drop":7`, 1), `"holes":0`, `"holes":1`)
			l = strings.Replace(strings.Replace(l, `"young":{`, `"young_":{`, 1), `"n89":{`, `"n89_":{`, 1)
		}
		return l
	})
	_, b, _ = schBoard(t, p)
	s = sideText(sideOf(b, "SELLER"))
	for _, w := range []string{"warn|start files not loaded: nothing is scored", "warn|the stream had 1 hole:", "warn|7 stream records dropped"} {
		if !strings.Contains(s, w) {
			t.Fatalf("no %q in\n%s", w, s)
		}
	}
}

// SELLER live (dip102's records of kind "sl1") next to BOTH: real money like the other arms, its paper apart from it
func TestSellerLive(t *testing.T) {
	p := schCopy(t, sellerFx, t.TempDir(), "149", "")
	v, b, _ := schBoard(t, p)
	r, bo, av := armRow(b, "sl1"), armRow(b, "both"), armView(b, "sl1")
	kr, _ := v.KindRows()
	want := map[string]int64{}
	for _, a := range kr {
		want[a.Kind] = a.Net
	}
	if want["sl1"] == 0 || r == nil || r.Mode != "LIVE" || !r.HasLive || r.Live != want["sl1"] || r.Fills != 2 || r.Wins != 1 {
		t.Fatalf("SELLER live: %+v, want %d", r, want["sl1"])
	}
	if bo == nil || bo.Live != want["sr1"] || bo.Fills != 2 || bo.Wins != 2 {
		t.Fatalf("BOTH next to it: %+v, want %d", bo, want["sr1"])
	}
	var sum int64
	for _, a := range b.ArmViews {
		if a.HasLive && a.Key != "reg" {
			sum += a.Live
		}
	}
	if sum != v.PS.Net {
		t.Fatalf("the live rows add up to %d, NET's pre-send is %d", sum, v.PS.Net)
	}
	// the real money of the journal's own records of the kind: realized - the failed tries' fees (+ rent back, by the mint)
	if own := ownMoney(t, p); own != v.Total {
		t.Fatalf("NET %d != the journal's own sum %d", v.Total, own)
	}
	if av.P70 == nil || av.P70.Mode != "live" || av.P70.Paper >= 0 || av.LiveN != 2 || len(av.Recent) != 2 || !av.Recent[0].Live {
		t.Fatalf("SELLER live on ARMS: P70 %+v, %d live, recent %+v", av.P70, av.LiveN, av.Recent)
	}
	if fmt.Sprint(av.Budgets) != fmt.Sprint([]Budget{{"fills", 2, 60, ""}, {"fees", 0.001428, 0.3, "◎"}, {"loss", 0, 0.5, "◎"}}) {
		t.Fatalf("limits: %v", av.Budgets)
	}
	n := 0
	for _, x := range b.Trades {
		if x.Arm == "sl1" && x.Kind == "SELLER" {
			n++
		}
	}
	if s := sideText(sideOf(b, "SELLER")); n != 2 || !strings.HasPrefix(s, fmt.Sprintf("LIVE · real buys 2, won 1, net %+.4f ◎ (in NET)\n", float64(want["sl1"])/1e9)) || !strings.Contains(s, "paper buys 1, won 0, early 1") {
		t.Fatalf("%d SELLER trades, OTHER:\n%s", n, s)
	}
	noUnknown(t, b)
	parity(t, p)
	resume(t, p, []float64{0.7})
	// a limit reached: back to log, said; the money made stays real money, the paper goes on
	_, b, _ = schBoard(t, edit(t, sellerFx, "149", same, `{"ev":"sl1_budget","why":"sl1_max_fills","what":"60 fills >= 60","fills":60,"t":1798196080000000000}`))
	r, av = armRow(b, "sl1"), armView(b, "sl1")
	if r.Mode != "LOG" || r.Live != want["sl1"] || !av.Held || av.P70.Mode != "log" || !strings.Contains(needsText(b), "SELLER back to log: its fill limit is reached") {
		t.Fatalf("SELLER after its limit: %+v, needs %s", r, needsText(b))
	}
}

// off is said too: a row on ARMS, a name in the strip's "off" list
func TestStateOff(t *testing.T) {
	p := edit(t, armsFx, "147", func(l string) string {
		if !strings.Contains(l, `"ev":"presend_live_filter_state"`) && !strings.Contains(l, `"ev":"run_start"`) {
			return ""
		}
		for _, k := range []string{"sr1", "sl1", "rec1", "mc3"} {
			l = strings.ReplaceAll(strings.ReplaceAll(l, `"`+k+`":"log"`, `"`+k+`":"off"`), `"`+k+`":"live"`, `"`+k+`":"off"`)
		}
		return l
	})
	_, b, _ := schBoard(t, p)
	for _, k := range []string{"both", "sl1", "rec1", "mc3"} {
		if av := armView(b, k); av == nil || av.Mode != "OFF" || av.Type != "P" || av.Empty != "off in this run" || armRow(b, k) != nil {
			t.Fatalf("%s off: %+v", k, av)
		}
	}
	if !contains(b.ArmsOff, "BOTH") || !contains(b.ArmsOff, "SELLER") || contains(b.ArmsOff, "MC3") || sideText(sideOf(b, "SELLER")) != "OFF" {
		t.Fatalf("off: %v / OTHER %q", b.ArmsOff, sideText(sideOf(b, "SELLER")))
	}
}

// a restart: SELLER counts from 0 again, the run's paper goes on; a restart without the arms: off, their numbers stay
func TestStateRestart(t *testing.T) {
	b0, _ := os.ReadFile(armsFx)
	p := edit(t, armsFx, "147", same, strings.TrimRight(string(b0), "\n"))
	_, b, _ := schBoard(t, p)
	_, one, _ := schBoard(t, schCopy(t, armsFx, t.TempDir(), "147", ""))
	x, y := armView(b, "sl1").Seller, armView(one, "sl1").Seller
	if x.Fills != 2*y.Fills || x.Slots != 2*y.Slots || math.Abs(x.Net-2*y.Net) > 1e-12 || x.Coins != y.Coins {
		t.Fatalf("two sessions: %+v, one: %+v", x, y)
	}
	_, b, _ = schBoard(t, edit(t, armsFx, "147", same, `{"ev":"run_start","t":1798197000000000000}`, `{"ev":"dump","mint":"X","slot":1,"t":1798197060000000000}`))
	r := armRow(b, "sl1")
	if r == nil || r.Mode != "OFF" || r.Paper != y.Net || armView(b, "rec1") == nil {
		t.Fatalf("after a restart without SELLER: %+v", r)
	}
}

func TestStateCheckpointResume(t *testing.T) {
	resume(t, schCopy(t, armsFx, t.TempDir(), "147", ""), []float64{0.3, 0.8})
	resume(t, schCopy(t, bothFx, t.TempDir(), "146", ""), []float64{0.5, 0.95})
}

// a journal without these records has no trace of them (its screens: the golden files, and ops: the base build's output)
func TestStateAbsent(t *testing.T) {
	dir := t.TempDir()
	for i, p := range []string{fixture(t, dir), schCopy(t, paperSwitchFx, dir, "134", ""), schCopy(t, schLiveFx, dir, "128", "")} {
		v, b, A := schBoard(t, p)
		if A.St != nil || len(b.Tags) != len(TagAlias) {
			t.Fatalf("%d: state records in a journal without them: %+v", i, A.St)
		}
		for _, k := range []string{"both", "sl1", "sr1", "rec1", "bn1"} {
			if armView(b, k) != nil || armRow(b, k) != nil {
				t.Fatalf("%d: a %s row", i, k)
			}
		}
		if s := b.JSON(); strings.Contains(s, "SELLER") || strings.Contains(s, "BOTH") || strings.Contains(s, `"more"`) || strings.Contains(s, `"own"`) || strings.Contains(s, "BOUNCER") {
			t.Fatalf("%d: the board names an arm the run does not have", i)
		}
		_ = v
	}
	_ = core.LAM
}
