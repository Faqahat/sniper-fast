package core

import (
	"strings"
	"testing"
)

// dip67: synthetic records in the engine's own formats (gd67.rs, gd.rs): the keys, two passing triggers (one fired), a wait that
// expired, the papers, a copy's landing, the fill, the timer exit, the sell, the position, the status, run_end.dip67.
var d67Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip67":{"gd":"live"},"was":{"dip67":{"gd":"log"}},"path":"/x/ctl.json","t":1795012346100000000}`,
	`{"ev":"gd_feed","ok":true,"what":"started","feed":"kaldera-tx","t":1795012346200000000}`,
	`{"ev":"gd_grad","mint":"MintG67A","pool":"PoolA","slot":100,"idx":5,"bags":[9000,0],"curve_vsol":115.0,"t":1795012347000000000}`,
	`{"ev":"gd_trigger","id":1,"mint":"MintG67A","pool":"PoolA","who":"sssssDdM","slot":102,"idx":60,"ds":1,"slots_after_mig":2,"sell_sol":2.4,"pass":true,"why":"","mode":"live","would_fire":true,"fired":true,"copies":[{"copy":0,"lane":"speedlanding-ps"},{"copy":1,"lane":"helius-ps"}],"t":1795012348000000000}`,
	`{"ev":"gd_try_land","id":1,"kind":"buy","copy":0,"lane":"speedlanding-ps","res":"ok","slot":103,"idx":40,"his_slot":102,"his_idx":60,"slots_after":1,"same_slot":false,"t":1795012348300000000}`,
	`{"ev":"gd_try_land","id":1,"kind":"buy","copy":1,"lane":"helius-ps","res":"ata_exists","slot":103,"idx":90,"t":1795012348300000000}`,
	`{"ev":"gd_fill","id":1,"mint":"MintG67A","slot":103,"idx":40,"his_slot":102,"his_idx":60,"same_slot":false,"tx_behind":null,"tokens":1000,"sol_in":100000000,"t":1795012348300000000}`,
	`{"ev":"gd_exit","id":1,"mint":"MintG67A","why":"timer","slot":201}`,
	`{"ev":"gd_sell_land","id":1,"slot":202,"idx":3,"sol_out":106000000}`,
	`{"ev":"gd_position","id":1,"mint":"MintG67A","result":"sold","filled":true,"sol_in":100000000,"sol_out":106000000,"costs":200000,"failed_fees":5000,"net":5800000,"sell_fail":0}`,
	`{"ev":"gd_trigger","id":2,"mint":"MintG67B","pool":"PoolB","who":"ssssswdk","slot":300,"idx":9,"ds":2,"slots_after_mig":5,"sell_sol":2.0,"pass":true,"why":"","mode":"live","would_fire":false,"fired":false,"not_sent":"max_open","t":1795019548000000000}`,
	`{"ev":"gd_trigger","id":null,"mint":"MintG67C","who":"sssssDdM","slot":400,"idx":1,"pass":false,"why":"wait_expired","t":1795019549000000000}`,
	`{"ev":"gd_paper","id":1,"mint":"MintG67A","slot":102,"idx":60,"rows":[{"row":"pre","fill":true,"pnl1":{"x100":0.08},"pnl":{"x100":0.008}},{"row":"n0","fill":true,"pnl1":{"x100":0.05},"pnl":{"x100":0.005}},{"row":"n100","fill":true,"pnl1":{"x100":0.04},"pnl":{"x100":0.004}},{"row":"n250","fill":false,"pnl1":{"x100":0.03},"pnl":{"x100":0.003}}],"t":1795012400000000000}`,
	`{"ev":"gd_status","mode":"live","held":false,"feed":{"up":true,"rx":12000,"fwd":340,"drop":0,"last_s":0.2},"core":{"grads":2,"fleet_sells":3},"t":1795019600000000000}`,
	`{"ev":"run_end","presend_live":{"dip67":{"mode":"live","fills":1,"realized":5800000}}}`,
}

func TestD67Records(t *testing.T) {
	M := d52Model(t, d67Recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d67")
	if sec == nil {
		t.Fatalf("no d67 section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{"GD LIVE", "feed up (last 0.2 s) rx 12,000 fwd 340", "graduations followed 2, fleet pool sells 3", "triggers 3 pass 2", "wait_expired 1",
		"his sell <= 3 slots after the migration 50%", "n0 1 fills mean +5.0%", "n100 1 fills mean +4.0% (pass >= +3%)", "n250 -", "pre 1 fills mean +8.0%",
		"fired 1 fills 1", "same slot 0%", "next-slot block index median 40", "not sent max_open 1", "buy:ata_exists 1 buy:ok 1", "REALIZED +0.0058",
		"paper n0 of the same fills +0.0050", "exits timer 1", "sells landed 1", "engine's run_end dip67:"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
}

// no gd record / key: no block
func TestD67Absent(t *testing.T) {
	M := d52Model(t, d62lRecs)
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d67") != nil {
		t.Fatalf("a d67 section without gd records")
	}
}
