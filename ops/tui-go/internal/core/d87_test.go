package core

import (
	"strings"
	"testing"
)

// dipmon-go-87: dip85's twin cell T (its row in the cells table; the tips on the spend line) and dip87's LC1 catch keep / last valid + 1.
// Without them the blocks are 74b's (TestD80Golden / TestD81Golden unchanged).
func TestD87TwinCellT(t *testing.T) {
	recs := append([]string{}, d80Recs[:len(d80Recs)-1]...)
	recs = append(recs,
		`{"dip80":{"rtwin":"live","rtwin_cells":{"L":0,"F":0,"P":0,"T":100},"rtwin_tip_a":1000000,"rtwin_tip_b":5000000},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797400006000000000,"was":{"dip80":{"rtwin":"log"}}}`,
		`{"cell":"T","ev":"rtwin_plan","mint":"MintP9","mode":"live","pair":9,"t":1797400007000000000,"why_not":null,"would_fire":true,"written_first":"A"}`,
		`{"budget":{"pairs":4,"spent":6300000,"start_bal":450000000,"last_bal":443700000,"wallet":"TwinWa11etAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},"cell":"T","ev":"rtwin_pair","landed_first":"B","pair":9,"round_trip":{"pnl":-1000000},`+
			`"sides":[{"lanes":["nozomi"],"landed":{"idx":30,"slot":3000},"result":"landed","side":"A","spill":false,"winning_lanes":["nozomi"]},`+
			`{"lanes":["nozomi"],"landed":{"idx":10,"slot":3000},"result":"landed","side":"B","spill":false,"winning_lanes":["nozomi"]}],"t":1797400007500000000}`)
	txt, sec, _, _ := d80Text(t, recs)
	if !strings.Contains(txt, "  T (B-tip)") || !strings.Contains(txt, "cell T tips A 1000000 / B 5000000 lamports") {
		t.Errorf("cell T:\n%s", txt)
	}
	if js := JSONDumps(sec.JSON); !strings.Contains(js, `"T": {`) {
		t.Errorf("JSON lacks cell T:\n%s", js)
	}
	txt, _, _, _ = d80Text(t, d80Recs)
	if strings.Contains(txt, "T (B-tip)") || strings.Contains(txt, "cell T tips") {
		t.Errorf("no T: 74b's block:\n%s", txt)
	}
}

func TestD87LC1CatchKeep(t *testing.T) {
	recs := append([]string{}, d81Recs[:9]...)
	recs = append(recs,
		`{"dip81":{"lc1":{"lc1_catch_keep":true,"lc1_last_valid_next":true}},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797500001500000000,"was":{"dip81":{"lc1":{"lc1_catch_keep":false,"lc1_last_valid_next":false}}}}`,
		`{"armed_by":12,"ev":"lc1_catch_kept","mint":"MintA","sent":4,"slot":1009,"t":1797500001600000000,"w":4398046511105}`,
		`{"armed":true,"caught":true,"ev":"lc1_event","held":false,"index":10,"leader":"LeadA","mint":"MintA","mode":"catch","slot":1010,"t":1797500003000000000,"w":4398046511105}`,
		`{"catch":true,"ev":"lc1_window_end","kept_after_supersede":true,"mint":"MintA","sent":10,"sent_after_keep":6,"slot":1081,"t":1797500004000000000,"w":4398046511105,"why":"expired"}`)
	txt, sec, _, _ := d81Text(t, recs)
	for _, w := range []string{"last valid = target slot + 1", "CATCH KEEP (lc1_catch_keep true): windows kept past a take-over 1, ended 1, tries sent after the keep 6", "leader buys on them after the keep 1, caught 1"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if js := JSONDumps(sec.JSON); !strings.Contains(js, `"catch_keep": {`) {
		t.Errorf("JSON:\n%s", js)
	}
	txt, _, _, _ = d81Text(t, d81Recs)
	if strings.Contains(txt, "CATCH KEEP") || strings.Contains(txt, "target slot + 1") {
		t.Errorf("keys absent: 74b's block:\n%s", txt)
	}
}
