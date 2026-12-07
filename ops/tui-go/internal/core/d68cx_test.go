package core

import (
	"strings"
	"testing"
)

// dip68 CROWDEXIT: synthetic records in the engine's own formats (ps68_cx.rs, dip68_cx_tests.rs): a "live" at the first read HELD at log,
// HOLDFLOOR (rule B small_floor) on too; four T2 / re-arm fills (both abort / CROWDEXIT only / HOLDFLOOR only / neither) with their
// realized results, two later tries' landings (ata_exists), then live: a failed guard check, a key change, a passed check, three tries
// that carried the guard (8 floors / 6 with 2 dropped / deadline only), a guard abort, a refused key, run_end.dip68_crowdexit.
var d68cxRecs = []string{
	`{"ev":"run_start","t":1795012346000000000}`,
	`{"dip68":true,"err":"held","ev":"presend_live_ledger_mode","key":"crowdexit","kept":"log","ok":false,"path":"/x/ctl.json","t":1795012346100000000}`,
	`{"dip68":{"crowdexit":"log"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012346200000000,"was":{"dip68":{"crowdexit":"off"}}}`,
	`{"ev":"presend_live_ledger_mode","ok":true,"dip65":{"small_floor":"log"},"was":{"dip65":{"small_floor":"off"}},"path":"/x/ctl.json","t":1795012346300000000}`,
	// T2 w21: both abort, loses 0.2
	`{"ev":"presend_live_fill","w":21,"mint":"MintCX1","sol_in":850000000,"small_floor":{"n":5,"below":2,"would_abort":true,"mode":"log"},` +
		`"crowdexit":{"name":"CROWDEXIT","mode":"log","n":8,"below":3,"would_abort":true,"k":3,"set":[["W1",1.2,0.8],["W2",0.9,0.5],["W3",0.7,0.0]]},"t":1795012350000000000}`,
	`{"ev":"presend_live_realized","w":21,"mint":"MintCX1","pnl":-200000000,"t":1795012351000000000}`,
	// re-arm w22: CROWDEXIT only, wins 0.05
	`{"ev":"presend_live_fill","w":22,"kind":"rearm","mint":"MintCX2","sol_in":750000000,"small_floor":{"n":4,"below":1,"would_abort":false,"mode":"log"},` +
		`"crowdexit":{"name":"CROWDEXIT","mode":"log","n":6,"below":4,"would_abort":true,"k":3,"set":[]},"t":1795012352000000000}`,
	`{"ev":"presend_live_realized","w":22,"kind":"rearm","mint":"MintCX2","pnl":50000000,"t":1795012353000000000}`,
	// T2 w23: HOLDFLOOR only, a set too small to fail, loses 0.1
	`{"ev":"presend_live_fill","w":23,"mint":"MintCX3","sol_in":850000000,"small_floor":{"n":3,"below":2,"would_abort":true,"mode":"log"},` +
		`"crowdexit":{"name":"CROWDEXIT","mode":"log","n":2,"below":0,"would_abort":false,"k":3,"set":[]},"t":1795012354000000000}`,
	`{"ev":"presend_live_realized","w":23,"mint":"MintCX3","pnl":-100000000,"t":1795012355000000000}`,
	// T2 w24: CROWDEXIT pass, no HOLDFLOOR verdict, wins 0.03
	`{"ev":"presend_live_fill","w":24,"mint":"MintCX4","sol_in":850000000,"crowdexit":{"name":"CROWDEXIT","mode":"log","n":8,"below":1,"would_abort":false,"k":3,"set":[]},"t":1795012356000000000}`,
	`{"ev":"presend_live_realized","w":24,"mint":"MintCX4","pnl":30000000,"t":1795012357000000000}`,
	// a fill without a verdict (another kind): not judged, its realized not counted here
	`{"ev":"presend_live_fill","w":30,"kind":"pf1","mint":"MintCX9","sol_in":100000000,"t":1795012357100000000}`,
	`{"ev":"presend_live_realized","w":30,"kind":"pf1","mint":"MintCX9","pnl":-5000000,"t":1795012357200000000}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"path":"lane-a","res":"ata_exists","sig":"C1","w":21,"crowdexit":{"name":"CROWDEXIT","mode":"log","n":8,"below":4,"would_abort":true,"k":3,"set":[]},"t":1795012358000000000}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"path":"lane-a","res":"ata_exists","sig":"C2","w":24,"crowdexit":{"name":"CROWDEXIT","mode":"log","n":8,"below":1,"would_abort":false,"k":3,"set":[]},"t":1795012358100000000}`,
	// live: log -> live (k 2), the guard check fails, a key change, the check passes
	`{"dip68":{"crowdexit":"live","crowdexit_k":2},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012360000000000,"was":{"dip68":{"crowdexit":"log","crowdexit_k":3}}}`,
	`{"err":"a deadline 50 slots ahead FAILED in simulation (auth)","ev":"crowdexit_live","name":"CROWDEXIT","ok":false,"program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","t":1795012361000000000}`,
	`{"dip68":{"crowdexit_allowlist":"GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1795012362000000000,"was":{"dip68":{"crowdexit_allowlist":null}}}`,
	`{"ev":"crowdexit_live","k":2,"n":8,"name":"CROWDEXIT","ok":true,"program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","t":1795012363000000000,"what":"snipe-guard CYBER.. answers our wallet"}`,
	`{"ev":"presend_attempt","w":25,"n":1,"mint":"MintCX5","sig":"S1","path":"lane-a","slot":500,"crowdexit":{"name":"CROWDEXIT","n_floors":8,"max_viol":1,"set":8},"t":1795012364000000000}`,
	`{"ev":"presend_attempt","w":25,"n":2,"mint":"MintCX5","sig":"S2","path":"lane-a","slot":500,"crowdexit":{"name":"CROWDEXIT","n_floors":6,"max_viol":1,"set":8,"dropped":2},"t":1795012364100000000}`,
	`{"ev":"presend_attempt","w":26,"n":1,"mint":"MintCX6","sig":"S3","path":"lane-a","slot":501,"crowdexit":{"name":"CROWDEXIT","n_floors":0,"max_viol":1,"set":8,"reason":"size"},"t":1795012364200000000}`,
	`{"ack":200,"ev":"presend_attempt_land","fee":5000,"path":"lane-a","res":"guard_abort","guard_abort":{"kind":"floors","cnt":2},"sig":"S1","w":25,` +
		`"crowdexit":{"name":"CROWDEXIT","mode":"live","n":8,"below":2,"would_abort":true,"k":2,"set":[]},"t":1795012365000000000}`,
	`{"dip68":true,"err":"\"crowdexit_k\": 9 (an integer 1..8)","ev":"presend_live_ledger_mode","key":"crowdexit_k","ok":false,"path":"/x/ctl.json","t":1795012366000000000}`,
	`{"ev":"run_end","presend_live":{"dip68_crowdexit":{"name":"CROWDEXIT","mode":"live","want_live":true,"live":"live","held":false,"keys":{"crowdexit":"live","crowdexit_k":2,"crowdexit_n":8,` +
		`"crowdexit_floor":0.9,"crowdexit_band":[0.5,3.0],"crowdexit_program":"CYBERjpcrxMLkZyuvP3D3aEKpvuTKHiwwU8cvT5TudiZ","crowdexit_allowlist":"GCvd3m9sBRXyceWQAC3nJSgViHcYFXCXMwjvsDch2zxp"},` +
		`"fills":4,"fills_would_abort":2,"lands":3,"lands_would_abort":2,"no_set":1,"tries":3,"tries_with_floors":2,"floors_avg":7.0,"dropped":1,"guard_aborts":1,"verifies":2,"ctl_changes":3,"ctl_errors":1}}}`,
}

func d68cxText(t *testing.T, recs []string) (string, *D43Section, *D52Report) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d68cx")
	if sec == nil {
		t.Fatalf("no d68cx section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R
}

func TestD68CXRecords(t *testing.T) {
	txt, sec, R := d68cxText(t, d68cxRecs)
	for _, w := range []string{
		"CROWDEXIT LIVE ON CHAIN · k 2 of the top 8 holders with 0.5..3.0% (ours and the trigger out), floor 0.9 x the signing bag · guard CYBERjpc.. allowlist GCvd3m9s..",
		"refused 1 (last crowdexit_k: \"crowdexit_k\": 9 (an integer 1..8))",
		"fills judged 4 (RA 1 T2 3): would_abort 2 = 50% realized -0.1500 (2) · pass 2 realized -0.0700 (2) · set members avg 6.0, sets that can fail (>= k) 3, fills without a set 1",
		"if aborted: losers saved 1 +0.2000 · winners given up 1 +0.0500 · NET of the aborts +0.1500",
		"vs HOLDFLOOR (rule B small_floor) on the same 3 fills: both abort 1 -0.2000 (1) · CROWDEXIT only 1 +0.0500 (1) · HOLDFLOOR only 1 -0.1000 (1) · neither 0 +0.0000 (0)",
		"landings judged 3 (ata_exists 2 guard_abort 1): would_abort 2 = 67%",
		"LIVE: tries with our guard 3, with floors 2 = 67%, floors per try 7.0, floors dropped for size 1, deadline only (size) 1 (max_viol 1) · guard aborts 1 (floors 1) · guard checks passed 1, failed 1",
		"engine's run_end dip68_crowdexit: ",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	if strings.Contains(txt, "HELD") {
		t.Errorf("the hold ended with \"live\":\n%s", txt)
	}
	if !strings.HasPrefix(sec.Title, "CROWDEXIT (dip68") {
		t.Errorf("title %q", sec.Title)
	}
	// the JSON
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "live"`, `"live": "ON CHAIN"`, `"realized": -150000000`, `"loss": -200000000`, `"win": 50000000`, `"lands_would_abort": 2`, `"tries_with_floors": 2`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	// HOLDFLOOR's own block still counts its fills (nothing consumed), and CONTROL names the keys
	hf := strings.Join(d52Sec(R, "d65").Lines, "\n")
	if !strings.Contains(hf, "HOLDFLOOR LOG") || !strings.Contains(hf, "fills would_abort 2 realized -0.3000 (2) · pass 1 realized +0.0500 (1)") {
		t.Errorf("HOLDFLOOR block:\n%s", hf)
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	for _, w := range []string{`CROWDEXIT (key "crowdexit"): LIVE`, `CROWDEXIT_K (key "crowdexit_k"): 2`, `HOLDFLOOR (key "small_floor"): LOG`, "REFUSED (held), stays log"} {
		if !strings.Contains(ctl, w) {
			t.Errorf("CONTROL lacks %q:\n%s", w, ctl)
		}
	}
}

// the stages before live: a "live" at the first read held at log; the guard check pending / failed
func TestD68CXHeldVerifyRefused(t *testing.T) {
	txt, _, _ := d68cxText(t, d68cxRecs[:4])
	if !strings.Contains(txt, "CROWDEXIT LOG (live HELD at log") || !strings.Contains(txt, "fills judged 0") {
		t.Errorf("held:\n%s", txt)
	}
	txt, _, _ = d68cxText(t, d68cxRecs[:17])
	if !strings.Contains(txt, "CROWDEXIT LIVE verifying the guard") {
		t.Errorf("verifying:\n%s", txt)
	}
	txt, sec, _ := d68cxText(t, d68cxRecs[:18])
	if !strings.Contains(txt, "CROWDEXIT LIVE REFUSED (a deadline 50 slots ahead FAILED in simulation (auth)): stays LOG") || sec.Tones[0] != "warn" {
		t.Errorf("refused:\n%s", txt)
	}
	txt, _, _ = d68cxText(t, d68cxRecs[:19])
	if !strings.Contains(txt, "CROWDEXIT LIVE verifying the guard") {
		t.Errorf("a key changed after the failed check: verifying again:\n%s", txt)
	}
}

// no crowdexit field / record / key: no block (every older journal; the other dip65 / dip67 / dip68 blocks' test journals)
func TestD68CXAbsent(t *testing.T) {
	for _, recs := range [][]string{d62lRecs, d65Recs, d67Recs, d68Recs} {
		M := d52Model(t, recs)
		v, _ := d52View(M)
		R := M.D52.Report(v, M)
		if d52Sec(R, "d68cx") != nil || d52Sec(R, "d68mc1") != nil {
			t.Fatalf("a d68cx / d68mc1 section without their records")
		}
		if c := d52Sec(R, "control"); c != nil {
			if js := JSONDumps(c.JSON); strings.Contains(js, "crowdexit") || strings.Contains(js, "mc1") {
				t.Fatalf("CONTROL with a dip68 key: %s", js)
			}
		}
	}
}
