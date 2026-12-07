package core

import (
	"strings"
	"testing"
)

// dip65: synthetic records in the engine's own formats (ps65_rg.rs, dip65_tests.rs): the keys, the tip map, a re-arm arm flagged by
// A1 + A2 in log that fills and loses, an unflagged one that wins, a LIVE skip by A2, rule B on a T2 fill (would_abort) and a failed
// try, rule C on an arm, run_end.dip65.
const mR65 = "MintR65AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"

var d65Recs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip65":{"rearm_fleetra":"log","small_floor":"log","rearm_nohist":"log"},"was":{"dip65":{"rearm_fleetra":"off","small_floor":"off","rearm_nohist":"off"}},"path":"/x/ctl.json","t":1795012346100000000}`,
	`{"ev":"rearm_fleetra_tipmap","ok":true,"path":"/root/dip/tipmap_collect.json","accounts":300,"families":29,"t":1795012346200000000}`,
	`{"ev":"presend_live_arm","kind":"rearm","w":11,"mint":"` + mR65 + `","fleetra":{"fgn":14,"fgp":15.69,"key":[50000,"astralane",1000000],"dumper_launch":true,"known_n":0,"would_skip":true,"mode":"log","a1":true,"a2":true,"cov":true},"nohist":{"would_skip":true},"r5":{"wh_dumps":0},"t":1795012350000000000}`,
	`{"ev":"presend_live_fill","w":11,"kind":"rearm","mint":"` + mR65 + `","fleetra":{"fgn":14,"would_skip":true,"a1":true,"a2":true,"cov":true,"mode":"log"},"small_floor":{"n":5,"below":0,"would_abort":false,"mode":"log"},"cascade":{"set":[]},"sol_in":700000000,"spend":700000000,"t":1795012350400000000}`,
	`{"ev":"presend_live_realized","w":11,"kind":"rearm","mint":"` + mR65 + `","pnl":-361000000}`,
	`{"ev":"presend_live_arm","kind":"rearm","w":12,"mint":"MintR65B","fleetra":{"fgn":1,"fgp":0.45,"key":[10000,"helius",5000],"dumper_launch":false,"known_n":0,"would_skip":false,"mode":"log","a1":false,"a2":false,"cov":true},"nohist":{"would_skip":false},"t":1795012351000000000}`,
	`{"ev":"presend_live_fill","w":12,"kind":"rearm","mint":"MintR65B","fleetra":{"fgn":1,"would_skip":false,"a1":false,"a2":false,"cov":true,"mode":"log"},"small_floor":{"n":3,"below":0,"would_abort":false,"mode":"log"},"sol_in":700000000,"spend":700000000,"t":1795012351400000000}`,
	`{"ev":"presend_live_realized","w":12,"kind":"rearm","mint":"MintR65B","pnl":65000000}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip65":{"rearm_fleetra":"live"},"was":{"dip65":{"rearm_fleetra":"log"}},"path":"/x/ctl.json","t":1795012352000000000}`,
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_fleet_fp","mint":"MintR65C","fleetra":{"fgn":7,"would_skip":true,"a1":false,"a2":true,"cov":true,"mode":"live"},"t":1795012353000000000}`,
	`{"ev":"presend_live_skip","kind":"rearm","why":"rearm_no_holder","mint":"MintR65D","fleetra":{"fgn":2,"would_skip":false,"a1":false,"a2":false,"cov":true,"mode":"live"},"t":1795012353100000000}`,
	`{"ev":"presend_live_fill","w":20,"mint":"MintT65","small_floor":{"n":4,"below":2,"would_abort":true,"mode":"log"},"cascade":{"set":[]},"sol_in":850000000,"t":1795012354000000000}`,
	`{"ev":"presend_live_realized","w":20,"mint":"MintT65","pnl":-160000000}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"path":"lane-a","res":"ata_exists","sig":"V9","w":20,"small_floor":{"n":4,"below":3,"would_abort":true,"mode":"log"},"t":1795012354100000000}`,
	`{"ev":"presend_live_ledger_mode","ok":false,"key":"small_floor","err":"\"small_floor\": \"live\" (live needs the on-chain guard: not built)","path":"/x/ctl.json","dip65":true,"t":1795012355000000000}`,
	`{"ev":"run_end","presend_live":{"dip65":{"rearm_fleetra":"live","small_floor":"log","rearm_nohist":"log","held":false,"a":{"arms":2,"skipped":{"a1":0,"a2":1,"both":0}}}}}`,
}

func TestD65Records(t *testing.T) {
	M := d52Model(t, d65Recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d65")
	if sec == nil {
		t.Fatalf("no d65 section")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{"FLEETSHIELD LIVE (FGN >= 10 or launch-wallet dumper)", "re-arm arms judged 2, would skip A1 0 / A2 0 / both 1", "SKIPPED LIVE A1 0 / A2 1 / both 0",
		"re-arm fills: flagged 1 realized -0.3610 (1)", "not flagged 1 realized +0.0650 (1)", "tip map 300 accounts / 29 families",
		"HOLDFLOOR LOG", "fills would_abort 1 realized -0.1600 (1)", "pass 2 realized -0.2960 (2)", "failed tries with a verdict 1, would_abort 1",
		"FRESHWHALE LOG", "arms 2, would skip 1 (no r5: 0)", "fills on them 1 realized -0.3610 (1)", "engine's run_end dip65:"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	// the arms / fills / realized are still the generic ones (nothing consumed): the re-arm row and the T2 row
	rows, _ := v.KindRows()
	var ra *ArmKindAgg
	for i := range rows {
		if rows[i].Kind == "rearm" {
			ra = &rows[i]
		}
	}
	if ra == nil || ra.Fills != 2 || ra.Real != -361000000+65000000 {
		t.Fatalf("rearm row %+v", ra)
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{`FLEETSHIELD (key "rearm_fleetra")`, `HOLDFLOOR (key "small_floor")`, `FRESHWHALE (key "rearm_nohist")`} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
}

// no dip65 field / record / key: no block
func TestD65Absent(t *testing.T) {
	M := d52Model(t, d62lRecs)
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d65") != nil {
		t.Fatalf("a d65 section without dip65 records")
	}
}
