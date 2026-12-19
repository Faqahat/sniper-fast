package core

import (
	"strings"
	"testing"
)

// dip83: the PATH0 lines appear only with dip83 data; the dip80 records alone render as before (TestD80Golden / TestD80Records)
func TestD83Lines(t *testing.T) {
	txt, _, _, _ := d80Text(t, d80Recs)
	if strings.Contains(txt, "PATH0") || strings.Contains(txt, "contested") {
		t.Fatalf("no dip83 data: no dip83 line:\n%s", txt)
	}
	recs := append([]string{}, d80Recs[:7]...)
	recs = append(recs,
		`{"dip83":{"rtwin_deadline_slack":0,"rtwin_cell_x":9},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797400000700000000,"was":{"dip83":{"rtwin_deadline_slack":null,"rtwin_cell_x":0}}}`,
		`{"dip83":{"lwr3_slip_mode":"gate"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797400000700000001,"was":{"dip83":{"lwr3_slip_mode":"guard"}}}`,
		`{"dip83":true,"err":"x","ev":"presend_live_ledger_mode","key":"rtwin_gate_buys","ok":false,"path":"/x/ctl.json","t":1797400000700000002}`,
		`{"cell":"X","ev":"rtwin_pair","landed_first":"B","pair":5,"round_trip":{"pnl":-1000000},"sides":[`+
			`{"lanes":["nozomi"],"landed":{"idx":50,"slot":1000},"result":"landed","side":"A","spill":false,"recipe":{"recipe":"A"},"pos_after_trigger_trades":{"trades":4,"buys":3,"partial":false,"contest":{"ok_buys":3,"ok_sells":1,"failed":null,"wallets":3,"contested":true}}},`+
			`{"lanes":["nozomi","direct"],"landed":{"idx":10,"slot":1000},"result":"landed_failed","err":"6002","side":"B","spill":false,"recipe":{"recipe":"B-x","slip_mode":"gate"},"pos_after_trigger_trades":{"trades":1,"buys":1,"partial":false,"contest":{"ok_buys":1,"ok_sells":0,"failed":null,"wallets":1,"contested":false}}}],"t":1797400002100000000}`,
		`{"cell":"X","ev":"rtwin_pair","landed_first":"A","pair":6,"round_trip":{"pnl":500000},"sides":[`+
			`{"lanes":["nozomi"],"landed":{"idx":5,"slot":1100},"result":"landed","side":"A","spill":false,"recipe":{"recipe":"A"},"pos_after_trigger_trades":{"trades":0,"buys":0,"partial":false,"contest":{"ok_buys":0,"ok_sells":0,"failed":null,"wallets":0,"contested":false}}},`+
			`{"lanes":["nozomi"],"landed":{"idx":9,"slot":1100},"result":"landed","side":"B","spill":false,"recipe":{"recipe":"B-x","slip_mode":"gate"},"pos_after_trigger_trades":{"trades":1,"buys":1,"partial":false,"contest":{"ok_buys":1,"ok_sells":0,"failed":null,"wallets":1,"contested":false}}}],"t":1797400003100000000}`,
	)
	txt, sec, _, _ := d80Text(t, recs)
	for _, w := range []string{
		"PATH0 keys (dip83): cell_x 9, deadline_slack 0",
		"X uncontested: pairs 1 · trades ahead A n 1 med 0 @0 100% <=1 100% · B n 1 med 1 @0 0% <=1 100% · round trip +0.0005",
		"X contested (>=3 rival txs): pairs 1 · trades ahead A n 1 med 4 @0 0% <=1 0% · B n 1 med 1 @0 0% <=1 100% · round trip -0.0010",
		"position gate twins: fills 1 · fails 1 · unseen 0 · fill rate (of landed) 50% · fail errors: 6002 1",
		"refused dip83 keys 1",
		"X (B-x dip83)",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if strings.Contains(txt, "lwr3_slip_mode") {
		t.Errorf("an LWR3 dip83 key is not the twin test's:\n%s", txt)
	}
	if !strings.Contains(JSONDumps(sec.JSON), `"pairs_contested": 1`) {
		t.Errorf("JSON:\n%s", JSONDumps(sec.JSON))
	}
}
