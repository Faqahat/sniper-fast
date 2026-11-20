package core

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// dip55: MH1 LIVE and the sell arms. testdata/dip55/sample_mh1_live_records.ndjson = the records of the engine's own test
// `dip55_sell_tip_arms_and_landing_stats` (DIP55_DUMP): two live MH1 windows that filled (positions 1 and 4), both sold by the
// timer, a budget reached (max_fills), the sell-tip A/B (position 1 base, position 4 low, one slot late with a retry), the
// realized records (+0.002 / -0.003 SOL), the run_end totals. The test feed's clock is not the wall clock: the sample's "ms" from
// a timer exit (decided on the wall clock) to its landing (the feed's time) are meaningless numbers; only their presence is checked.

func d55Lines(t *testing.T) [][]byte {
	b, err := os.ReadFile(filepath.Join("testdata", "dip55", "sample_mh1_live_records.ndjson"))
	if err != nil {
		t.Fatal(err)
	}
	return bytes.Split(bytes.TrimSpace(b), []byte("\n"))
}

func TestD55MH1LiveAndSellArms(t *testing.T) {
	M := NewModel(0, 100)
	M.FeedJSONL(d55Lines(t))
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	D := M.D52
	m := D.mh1L
	if m == nil || !m.hasStart || m.arms != 2 || m.cmpN != 2 || m.cmpFill != 2 || len(m.trips) != 1 || m.trips[0].Budget != "max_fills" {
		t.Fatalf("mh1 live: %+v", m)
	}
	if m.failFee != 5120 || m.exits.Get("time-limit") != 2 {
		t.Errorf("fail fee %v exits %v", m.failFee, m.exits.JSON())
	}
	// the generic paper blocks never take the dip55 records for a paper kind
	for _, k := range D.paperOrd {
		if strings.HasPrefix(k, "mh1") || k == "sell_tip" {
			t.Errorf("paper kind %q from a dip55 record", k)
		}
	}
	// the control keys: the mode is back at log (the budget), the fills budget at 2, the sell tip at ab
	if D.ctl["mh1"].Val != "log" || D.ctl["mh1_max_fills"].Val != "2" || D.ctl["sell_tip"].Val != "off" { // the engine test's last sell_tip change: back to off
		t.Errorf("ctl %+v", D.ctl)
	}
	// the sell arms: position 1 base (same slot), position 4 low (+1, a retry); their realized results joined on pid
	s := D.sell
	if s == nil || !s.hasStart || s.tip != 10000 {
		t.Fatalf("sell %+v", s)
	}
	b, l := s.arms["sell_tip:base"], s.arms["sell_tip:low"]
	if b == nil || l == nil || b.N != 1 || b.Same != 1 || b.Retry != 0 || b.Pnl != 2_000_000 || b.PnlN != 1 || l.N != 1 || l.Plus1 != 1 || l.Retry != 1 || l.Pnl != -3_000_000 {
		t.Fatalf("arms base %+v low %+v", b, l)
	}
	// the view: the MH1 kind row is REAL money (2 fills, +0.002 - 0.003 realized), the trades are typed MH1, the sections render
	v, _ := d52View(M)
	var row *ArmKindAgg
	for i := range v.Kinds {
		if v.Kinds[i].Kind == "mh1" {
			row = &v.Kinds[i]
		}
	}
	if row == nil || row.Name != "MH1" || row.Fills != 2 || row.Real != -1_000_000 || row.NReal != 2 || row.Wins != 1 {
		t.Fatalf("kind row %+v (kinds %+v)", row, v.Kinds)
	}
	n := 0
	for _, tr := range v.Trades {
		if tr.Kind == "PS" && KindTag(tr) == "MH1" {
			n++
		}
	}
	if n != 2 {
		t.Errorf("MH1 trades in the table: %d", n)
	}
	R := D.Report(v, M)
	var live, sell *D43Section
	for _, x := range R.Sections {
		switch x.Key {
		case "mh1_live":
			live = x
		case "sell_arms":
			sell = x
		}
	}
	if live == nil || sell == nil {
		t.Fatalf("sections %v", R.Sections)
	}
	txt := strings.Join(live.Lines, "\n")
	for _, want := range []string{"mode LOG", "size 0.057 SOL", "3 tries per armed slot", "fills 2 / 2", "/ 0.3 SOL", "vs loss cap 0.5 SOL", "no time limit", "BUDGET REACHED", "max_fills", "live windows armed 2",
		"filled 2", "exits: time-limit 2", "LIVE vs PAPER on the same windows: realized -0.0010", "engine's run_end: plans"} {
		if !strings.Contains(txt, want) {
			t.Errorf("MH1 LIVE block lacks %q:\n%s", want, txt)
		}
	}
	st := strings.Join(sell.Lines, "\n")
	for _, want := range []string{"low sell tip 10,000 lamports", "mode OFF", "sell_tip:base", "sell_tip:low", "100%", "+0.0020", "-0.0030", "which lane landed a sell cannot be known"} {
		if !strings.Contains(st, want) {
			t.Errorf("SELL ARMS block lacks %q:\n%s", want, st)
		}
	}
	// the run P&L: MH1's realized is part of it (the kinds add up to the pre-send total)
	rows, tot := v.KindRows()
	var sum int64
	for _, a := range rows {
		sum += a.Real
	}
	if sum != tot.Real || tot.Real != -1_000_000 {
		t.Errorf("kind rows %d vs total %d", sum, tot.Real)
	}
	t.Log("\n" + txt + "\n\n" + st)
}

// a run without the dip55 records: no dip55 section, nothing else moved (the dip53 sample)
func TestD55AbsentWithoutItsRecords(t *testing.T) {
	M := mh1Model(t, mh1Lines(t, nil))
	if M.D52.mh1L != nil || M.D52.sell != nil {
		t.Fatal("dip55 state from dip53 records")
	}
	vv, _ := d52View(M)
	R := M.D52.Report(vv, M)
	for _, x := range R.Sections {
		if x.Key == "mh1_live" || x.Key == "sell_arms" {
			t.Errorf("section %s", x.Key)
		}
	}
}
