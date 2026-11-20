package core

import (
	"bytes"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// dip57: the BT LOG and BT LIVE blocks. testdata/dip57/sample_bt_records.ndjson = the records of the engine's own test
// `dip57_fill_timer_exit_and_accounting` (DIP57_DUMP): both kinds live, one token whose close arms both rules, a failed try before
// the dump, our fill 4 positions behind it (kind bt2), the 6-slot timer exit, the sell landing in the fill's slot + 6, the realized
// result, the comparison record next to the paper cells, the fills budget lowered to 1 (BT2 back to LOG), run_end.

func d57Lines(t *testing.T) [][]byte {
	b, err := os.ReadFile(filepath.Join("testdata", "dip57", "sample_bt_records.ndjson"))
	if err != nil {
		t.Fatal(err)
	}
	return bytes.Split(bytes.TrimSpace(b), []byte("\n"))
}

func d57Sec(t *testing.T, M *Model, key string) (*D43Section, *View) {
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	for _, x := range R.Sections {
		if x.Key == key {
			return x, v
		}
	}
	return nil, v
}

func TestD57BTLogAndLive(t *testing.T) {
	lines := d57Lines(t)
	M := NewModel(0, 100)
	M.FeedJSONL(lines)
	if M.Bad != 0 {
		t.Fatalf("bad %d", M.Bad)
	}
	D := M.D52
	b := D.bt
	if b == nil || !b.hasStart || b.wins == 0 || b.papers < 1 {
		t.Fatalf("bt %+v", b)
	}
	// the three sequences from the window and paper records: the filled state is in all three
	for q := 0; q < 3; q++ {
		s := b.seq[q]
		if s.Dumps != 1 || s.Fills[1][0] != 1 || s.Gap[0] != 1 {
			t.Errorf("seq %s: %+v", btSeq[q], s)
		}
		if got, want := s.net(1, 0), s.Pnl[1][0]-0.0036-s.Cost; got != want {
			t.Errorf("seq %s net %v want %v", btSeq[q], got, want)
		}
	}
	if b.seq[2].Windows < b.seq[1].Windows || b.seq[2].Windows < b.seq[0].Windows {
		t.Errorf("both together has every window: %v %v %v", b.seq[0].Windows, b.seq[1].Windows, b.seq[2].Windows)
	}
	// BT is never a generic paper kind
	for _, k := range D.paperOrd {
		if strings.HasPrefix(k, "bt") {
			t.Errorf("paper kind %q from a BT record", k)
		}
	}
	// LIVE: one window armed (bt2), one compared state: crossed, filled in the dump's slot 4 positions behind, sold on the timer's slot
	lv := b.live[1]
	if lv.Arms != 1 || lv.CmpN != 1 || lv.CmpCross != 1 || lv.CmpFill != 1 || lv.Same != 1 || lv.Later != 0 || len(lv.Pos) != 1 || lv.Pos[0] != 4 || lv.SellOn != 1 || lv.SellEarly != 0 || lv.LiveN != 1 ||
		lv.LiveReal != -12345678 || lv.PaperNearN != 1 || lv.Paper20N != 1 || lv.Exits.Get("time-limit") != 1 {
		t.Fatalf("bt2 live %+v", lv)
	}
	if b.live[0].Arms != 0 || b.live[0].CmpN != 0 {
		t.Errorf("bt1 live %+v", b.live[0])
	}
	if len(b.trips) != 1 || b.tripKind[0] != "bt2" || b.trips[0].Budget != "max_fills" {
		t.Errorf("trips %+v %v", b.trips, b.tripKind)
	}
	// the control keys: BT2 back at log (the budget), BT1 live, the fills budget at 1
	if D.ctl["bt2"].Val != "log" || D.ctl["bt1"].Val != "live" || D.ctl["bt_max_fills"].Val != "1" {
		t.Errorf("ctl bt1 %+v bt2 %+v max_fills %+v", D.ctl["bt1"], D.ctl["bt2"], D.ctl["bt_max_fills"])
	}
	// the money is in the generic places: a bt2 arm-kind row with the fill, the failed tries' fees and the realized result
	sec, v := d57Sec(t, M, "paper_bt")
	var row *ArmKindAgg
	for i := range v.Kinds {
		if v.Kinds[i].Kind == "bt2" {
			row = &v.Kinds[i]
		}
		if v.Kinds[i].Kind == "bt" || v.Kinds[i].Kind == "bt1" {
			t.Errorf("an arm-kind row %q", v.Kinds[i].Kind)
		}
	}
	if row == nil || row.Fills != 1 || row.Real != -12345678 || row.Fees != 10220 {
		t.Fatalf("bt2 kind row %+v", row)
	}
	if sec == nil {
		t.Fatal("no BT LOG section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, want := range []string{"PAPER", "BT1 LIVE", "BT2 LOG (cut 0.01)", "size 0.35 SOL", "5 tries per armed slot", "exit 6 slots", "preload OK: 1 trees, fit days 2", "BT1 alone", "BT2 alone", "both together",
		"NET = the cells' sum - 0.0036 SOL per paper fill - the tries' bill", "overlap: another kind of ours on the token at the arm 0 of", "dump in the 1st / 2nd armed slot 1 / 0", "arm timing: windows with a late trade 0 of",
		"dump windows armed on time (no late trade) 100.0%", "engine's run_end: BT1 alone"} {
		if !strings.Contains(txt, want) {
			t.Errorf("BT LOG block lacks %q:\n%s", want, txt)
		}
	}
	live, _ := d57Sec(t, M, "bt_live")
	if live == nil {
		t.Fatal("no BT LIVE section")
	}
	lt := strings.Join(live.Lines, "\n")
	for _, want := range []string{"BT1 LIVE", "BT2 LOG", "windows <= 3", "positions <= 1", "pause window respected", "a failed try ~5,120 lamports", "BT2 LOG: budgets used / limit: fills 1 / 1", "failed tries' fees 0.000010 / 0.5 SOL",
		"realized -0.0123 vs loss cap 0.5 SOL", "windows armed 1", "crossed while live 1", "filled 1", "CATCH RATE 100.0% of the 1 paper +20 fills of the same states", "LANDING ROW: in the dump's slot 1 of 1",
		"positions behind the dump p50 4", "SELL: landed in the fill's slot + the timer 1", "earlier 0", "exits: time-limit 1", "LIVE vs PAPER on the same states: realized -0.0123 over 1 fills", "the paper cell at the row we really landed on 1 of them", "PRICE CHECK tokens bought / the paper's formula at the level we landed on: p50 1.0000",
		"BUDGET REACHED", "BT2 max_fills (1 fills >= 1) -> back to LOG", "engine's run_end BT2: plans", "fills 1", "blocked_position"} {
		if !strings.Contains(lt, want) {
			t.Errorf("BT LIVE block lacks %q:\n%s", want, lt)
		}
	}
	t.Log("\n" + txt + "\n\n" + lt)
}

// LOG only (the same records without the interlock's ones): the LOG block alone, no LIVE block, the run total untouched
func TestD57LogOnly(t *testing.T) {
	var keep [][]byte
	for _, l := range d57Lines(t) {
		if bytes.Contains(l, []byte(`"ev":"presend_live_bt_win"`)) || bytes.Contains(l, []byte(`"ev":"presend_live_bt_paper"`)) || bytes.Contains(l, []byte(`"ev":"presend_live_bt_hour"`)) {
			l = bytes.ReplaceAll(l, []byte(`"live_skip":"blocked_position"`), []byte(`"live_skip":null`))
			keep = append(keep, l)
		}
	}
	M := NewModel(0, 100)
	M.FeedJSONL(keep)
	if M.Bad != 0 || M.D52.bt == nil {
		t.Fatalf("bad %d bt %v", M.Bad, M.D52.bt)
	}
	sec, v := d57Sec(t, M, "paper_bt")
	if sec == nil {
		t.Fatal("no BT LOG section")
	}
	if live, _ := d57Sec(t, M, "bt_live"); live != nil {
		t.Errorf("a BT LIVE section from log records:\n%s", strings.Join(live.Lines, "\n"))
	}
	if v.Total != 0 || len(v.Trades) != 0 || len(v.Kinds) != 0 {
		t.Errorf("BT paper leaked into the run: total %d trades %d kinds %d", v.Total, len(v.Trades), len(v.Kinds))
	}
}

// a run without BT records: no BT section (the dip56 sample)
func TestD57AbsentWithoutItsRecords(t *testing.T) {
	M := NewModel(0, 100)
	M.FeedJSONL(d56Lines(t))
	if M.D52.bt != nil || M.D52.secBT() != nil {
		t.Fatal("BT state from dip56 records")
	}
	v, _ := d52View(M)
	if M.D52.secBTLive(v) != nil {
		t.Fatal("a BT LIVE section from dip56 records")
	}
}
