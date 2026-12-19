package core

import (
	"strings"
	"testing"
)

// dip83 (dipmon-go-75): the PATH0 block: the keys (dip83 ledger-mode records), the rtwin_contest records (pair P&L split contested / not,
// pos_after_trigger and rival txs per twin), cell X plans, LWR3 decisions under the keys. A journal without them: no block.
var d83Recs = []string{
	`{"ev":"presend_live_ledger_mode","ok":true,"dip83":{"rtwin_deadline_slack":0,"rtwin_slip_mode":"none","rtwin_lane_map":"fpnm","rtwin_parallel_writes":true,"rtwin_cell_x":1000},"was":{"dip83":{"rtwin_deadline_slack":null,"rtwin_slip_mode":"pct","rtwin_lane_map":null,"rtwin_parallel_writes":false,"rtwin_cell_x":0}},"path":"/root/dip/ctl.json","t":1797500000000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":false,"key":"rtwin_deadline_slack","err":"\"rtwin_deadline_slack\": 9 (slots)","dip83":true,"t":1797500000500000000}`,
	`{"ev":"rtwin_plan","pair":1,"cell":"X","would_fire":true,"dip83":{"direct_b":true},"t":1797500001000000000}`,
	`{"ev":"rtwin_contest","pair":1,"cell":"X","contested":true,"pnl":-120000,"sides":[{"side":"A","result":"landed","slots_after":0,"pos_after_trigger":4,"contest":{"rival_txs":4}},{"side":"B","result":"landed","slots_after":0,"pos_after_trigger":1,"contest":{"rival_txs":1}}],"t":1797500002000000000}`,
	`{"ev":"rtwin_contest","pair":2,"cell":"X","contested":false,"pnl":30000,"sides":[{"side":"A","result":"landed","slots_after":1,"pos_after_trigger":null,"contest":{"rival_txs":2}},{"side":"B","result":"unseen","slots_after":null,"pos_after_trigger":null,"contest":null}],"t":1797500003000000000}`,
	`{"ev":"rtwin_contest","pair":3,"cell":"P","contested":false,"pnl":-10000,"sides":[{"side":"A","result":"landed","slots_after":0,"pos_after_trigger":2,"contest":{"rival_txs":1}},{"side":"B","result":"landed","slots_after":0,"pos_after_trigger":3,"contest":{"rival_txs":2}}],"t":1797500004000000000}`,
	`{"ev":"lwr3_decision","id":1099511627777,"mode":"probe","would_fire":true,"sent":"probe","dip83":{"applied":true,"not_applied":null},"t":1797500005000000000}`,
	`{"ev":"lwr3_decision","id":1099511627778,"mode":"probe","would_fire":true,"sent":"probe","dip83":{"applied":false,"not_applied":"send_profile"},"t":1797500006000000000}`,
}

func TestD83Block(t *testing.T) {
	M := d52Model(t, d83Recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d83")
	if sec == nil {
		t.Fatalf("no d83 section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{"rtwin_deadline_slack 0", "rtwin_lane_map fpnm", "rtwin_parallel_writes true", "cell X plans 1", "with the direct copy 1",
		"LWR3 decisions under PATH0 keys 2", "applied 1", "send_profile 1", "refused dip83 keys 1"} {
		if !strings.Contains(txt, w) {
			t.Errorf("missing %q:\n%s", w, txt)
		}
	}
	// X: 2 pairs, 1 contested (-0.00012), uncontested +0.00003; pos A med 4, B med 1
	var x string
	for _, l := range sec.Lines {
		if strings.HasPrefix(l, "  X ") {
			x = l
		}
	}
	if !strings.Contains(x, "-0.0001") || !strings.Contains(x, "4/1") || !strings.Contains(x, "1 50%") {
		t.Errorf("cell X row: %q\n%s", x, txt)
	}
	js := JSONDumps(sec.JSON)
	if !strings.Contains(js, `"pnl_contested": -120000`) || !strings.Contains(js, `"pnl_uncontested": 30000`) {
		t.Errorf("JSON:\n%s", js)
	}
	// no dip83 record / key: no block
	M2 := d52Model(t, []string{`{"ev":"rtwin_plan","pair":1,"cell":"L","would_fire":true,"t":1797500001000000000}`})
	v2, _ := d52View(M2)
	if d52Sec(M2.D52.Report(v2, M2), "d83") != nil {
		t.Errorf("a d83 block without PATH0")
	}
}
