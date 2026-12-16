package core

import (
	"flag"
	"os"
	"path/filepath"
	"strings"
	"testing"
)

var update80 = flag.Bool("update80", false, "rewrite the dip80 golden block (testdata/golden80)")

// dip80: synthetic records in the engine's own formats (rtwin.rs / rtwinctl.rs and their tests): "live" at the first read HELD at log; the
// wallet and its budget file; a plan in log; "log" then "live"; three pairs (L: A first, B spilled; F: B first in the same slot; P: both
// unseen = dropped); a refused key; the hard stop; run_end.
var d80Recs = []string{
	`{"ev":"run_start","t":1797400000000000000}`,
	`{"dip80":true,"err":"held","ev":"presend_live_ledger_mode","key":"rtwin","kept":"log","ok":false,"path":"/x/ctl.json","t":1797400000100000000}`,
	`{"dip80":{"rtwin":"log"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797400000200000000,"was":{"dip80":{"rtwin":"off"}}}`,
	`{"bal":450000000,"checked_slot":900,"ev":"rtwin_wallet","fast":true,"nonce_file":"/root/dip/rtwin_nonces.txt","nonces":6,"ok":true,"slot_guard":true,"t":1797400000300000000,"wallet":"TwinWa11etAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA","wallet_file":"/root/dip/rtwin_wallet.json"}`,
	`{"budget":{"buys":0,"created":1797400,"fees":0,"landed":0,"last_bal":450000000,"pairs":0,"rtwin_budget":1,"sells":0,"spent":0,"start_bal":450000000,"stop":null,"tips":0,"twins":0,"updated":1797400,"wallet":"TwinWa11etAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},"ev":"rtwin_budget","ok":true,"path":"/root/dip/rtwin_budget.json","t":1797400000400000000}`,
	`{"cell":"L","ev":"rtwin_plan","lanes":{"A":["nozomi","staked-rpc"],"B":["nozomi","staked-rpc","astralane-tt"]},"lwr3_id":1099511627777,"mint":"MintP0","mode":"log","pair":null,"t":1797400000500000000,"why_not":null,"would_fire":true,"written_first":"A"}`,
	`{"dip80":{"rtwin":"live"},"ev":"presend_live_ledger_mode","ok":true,"path":"/x/ctl.json","t":1797400000600000000,"was":{"dip80":{"rtwin":"log"}}}`,
	// pair 1 (L): A in the trigger slot at index 50, B (B-lanes) one slot later (spill)
	`{"cell":"L","ev":"rtwin_plan","mint":"MintP1","mode":"live","pair":1,"t":1797400001000000000,"why_not":null,"would_fire":true,"written_first":"B"}`,
	`{"ev":"rtwin_land","idx":50,"ok":true,"pair":1,"side":"A","slot":1000,"t":1797400001100000000,"via":"exec"}`,
	`{"ev":"rtwin_land","idx":12,"ok":true,"pair":1,"side":"B","slot":1001,"t":1797400001200000000,"via":"exec"}`,
	`{"ev":"rtwin_sell","pair":1,"sold":true,"t":1797400002000000000}`,
	`{"budget":{"pairs":1,"spent":2100000,"start_bal":450000000,"last_bal":450000000,"wallet":"TwinWa11etAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},"cell":"L","ev":"rtwin_pair","landed_first":"A","pair":1,"round_trip":{"pnl":-2100000},` +
		`"sides":[{"lanes":["nozomi","staked-rpc"],"landed":{"idx":50,"slot":1000},"result":"landed","side":"A","spill":false,"winning_lanes":["nozomi"]},` +
		`{"lanes":["nozomi","staked-rpc","astralane-tt","speedlanding-tt"],"landed":{"idx":12,"slot":1001},"result":"landed","side":"B","spill":true,"winning_lanes":["speedlanding-tt"]}],"t":1797400002100000000}`,
	// pair 2 (F): both in slot 2000, B-fee at a lower index
	`{"cell":"F","ev":"rtwin_plan","mint":"MintP2","mode":"live","pair":2,"t":1797400003000000000,"why_not":null,"would_fire":true,"written_first":"A"}`,
	`{"budget":{"pairs":2,"spent":5300000,"start_bal":450000000,"last_bal":444700000,"wallet":"TwinWa11etAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},"cell":"F","ev":"rtwin_pair","landed_first":"B","pair":2,"round_trip":{"pnl":-3200000},` +
		`"sides":[{"lanes":["nozomi","staked-rpc"],"landed":{"idx":90,"slot":2000},"result":"landed","side":"A","spill":false,"winning_lanes":["staked-rpc"]},` +
		`{"lanes":["nozomi","staked-rpc"],"landed":{"idx":40,"slot":2000},"result":"landed","side":"B","spill":false,"winning_lanes":["nozomi"]}],"t":1797400003500000000}`,
	// pair 3 (P): both unseen -> dropped
	`{"cell":"P","ev":"rtwin_plan","mint":"MintP3","mode":"live","pair":3,"t":1797400004000000000,"why_not":null,"would_fire":true,"written_first":"B"}`,
	`{"ev":"rtwin_unseen","pair":3,"side":"A","t":1797400004100000000}`,
	`{"ev":"rtwin_unseen","pair":3,"side":"B","t":1797400004100000001}`,
	`{"budget":{"pairs":3,"spent":5300000,"start_bal":450000000,"last_bal":444700000,"wallet":"TwinWa11etAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"},"cell":"P","ev":"rtwin_pair","landed_first":null,"pair":3,"round_trip":{"pnl":0},` +
		`"sides":[{"lanes":["nozomi","staked-rpc"],"landed":null,"result":"unseen","side":"A","spill":null,"winning_lanes":null},` +
		`{"lanes":["nozomi","staked-rpc"],"landed":null,"result":"unseen","side":"B","spill":null,"winning_lanes":null}],"t":1797400004500000000}`,
	// a plan the gate stopped; a refused key; the balance; the hard stop
	`{"cell":"L","ev":"rtwin_plan","mint":"MintP4","mode":"live","pair":null,"t":1797400005000000000,"why_not":"max_per_hour","would_fire":false,"written_first":"A"}`,
	`{"dip80":true,"err":"\"rtwin_lanes\": {\"JitoLabs\":[\"astralane-ps\"]} (never a -ps lane)","ev":"presend_live_ledger_mode","key":"rtwin_lanes","ok":false,"path":"/x/ctl.json","t":1797400005100000000}`,
	`{"bal":44000000,"drop":406000000,"ev":"rtwin_balance","t":1797400005200000000}`,
	`{"ev":"rtwin_stop","mode":"live","state":{},"stop":"loss_cap_balance","t":1797400005300000000,"what":"wallet balance down 0.4060 SOL >= 0.4000"}`,
	`{"dip80":{"rtwin":"log"},"ev":"presend_live_ledger_mode","ok":true,"path":null,"stop":"loss_cap_balance","t":1797400005300000001,"was":{"dip80":{"rtwin":"live"}}}`,
	`{"dip80_rtwin":{"mode":"log","held":true,"fired":3,"closed":3,"keys":{"rtwin_loss_cap":0.4,"rtwin_stop_pairs":60}},"ev":"run_end"}`,
}

func d80Text(t *testing.T, recs []string) (string, *D43Section, *D52Report, *Model) {
	t.Helper()
	M := d52Model(t, recs)
	v, _ := d52View(M)
	R := M.D52.Report(v, M)
	sec := d52Sec(R, "d80")
	if sec == nil {
		t.Fatalf("no d80 section")
	}
	return strings.Join(sec.Lines, "\n"), sec, R, M
}

func TestD80Records(t *testing.T) {
	txt, sec, R, _ := d80Text(t, d80Recs)
	for _, w := range []string{
		"TWIN TEST LOG (live HELD at log: write \"log\", then \"live\") · STOPPED: loss_cap_balance (wallet balance down 0.4060 SOL >= 0.4000) · wallet TwinWa11.., 6 nonce accounts · balance +0.0440",
		"pairs 3 of the stop-and-read 60",
		"picks planned 5 · would fire 4 · fired 3 · not fired: log (plan only) 1 max_per_hour 1 · twins landed 2, landed failed 0, unseen 2 · sells 1",
		"lanes (twin copies sent / in the landed variant / in an unseen twin): astralane-tt 1/0/0, nozomi 6/2/2, speedlanding-tt 1/1/0, staked-rpc 6/1/2",
		"refused dip80 keys 1 (last rtwin_lanes:",
		"engine's run_end dip80_rtwin: ",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	rows := map[string]string{}
	for _, l := range sec.Lines {
		f := strings.Join(strings.Fields(l), " ")
		for _, c := range []string{"L (B-lanes)", "F (B-fee)", "P (placebo)"} {
			if strings.HasPrefix(f, c) {
				rows[c] = f
			}
		}
	}
	if rows["L (B-lanes)"] != "L (B-lanes) 1 1/0 1/0 0/1 0% 0 0 0/1 -0.0021" || rows["F (B-fee)"] != "F (B-fee) 1 1/0 1/0 1/1 100% 1 0 0/0 -0.0032" ||
		rows["P (placebo)"] != "P (placebo) 1 0/1 0/1 0/0 - 0 1 0/0 +0.0000" {
		t.Errorf("the cell rows: %q\n%s", rows, txt)
	}
	js := JSONDumps(sec.JSON)
	for _, w := range []string{`"mode": "log"`, `"held": true`, `"spent": 5300000`, `"balance_drop": 406000000`, `"dropped": 1`, `"b_first": 1`, `"fired": 3`} {
		if !strings.Contains(js, w) {
			t.Errorf("JSON lacks %s:\n%s", w, js)
		}
	}
	ctl := strings.Join(d52Sec(R, "control").Lines, "\n")
	if !strings.Contains(ctl, `(key "rtwin"): LOG`) {
		t.Errorf("CONTROL lacks the rtwin key:\n%s", ctl)
	}
}

// the stages: held at the first read; live after "log"; no STOPPED before the stop
func TestD80Stages(t *testing.T) {
	txt, _, _, _ := d80Text(t, d80Recs[:6])
	if !strings.Contains(txt, "TWIN TEST LOG (live HELD at log") || strings.Contains(txt, "STOPPED") {
		t.Errorf("held:\n%s", txt)
	}
	txt, _, _, _ = d80Text(t, d80Recs[:12])
	if !strings.HasPrefix(txt, "TWIN TEST LIVE · wallet") || strings.Contains(txt, "HELD") {
		t.Errorf("live:\n%s", txt)
	}
}

func TestD80Golden(t *testing.T) {
	_, sec, R, _ := d80Text(t, d80Recs)
	var ctl []string
	for _, l := range d52Sec(R, "control").Lines {
		if strings.Contains(l, "rtwin") {
			ctl = append(ctl, l)
		}
	}
	for _, g := range []struct{ name, got string }{
		{"d80_block.txt", sec.Title + "\n" + strings.Join(sec.Lines, "\n") + "\n"},
		{"d80_block.json", JSONDumps(sec.JSON) + "\n"},
		{"d80_control.txt", strings.Join(ctl, "\n") + "\n"},
	} {
		fp := filepath.Join("testdata", "golden80", g.name)
		if *update80 {
			os.MkdirAll(filepath.Dir(fp), 0o755)
			if err := os.WriteFile(fp, []byte(g.got), 0o644); err != nil {
				t.Fatal(err)
			}
			continue
		}
		want, err := os.ReadFile(fp)
		if err != nil {
			t.Errorf("%s: no golden (run with -update80)", g.name)
			continue
		}
		if string(want) != g.got {
			t.Errorf("%s differs from the golden:\n%s", g.name, firstDiffLine(string(want), g.got))
		}
	}
}

// no rtwin record / key: no block, CONTROL without an rtwin key (every older journal)
func TestD80Absent(t *testing.T) {
	for _, recs := range [][]string{d62lRecs, d65Recs, d67Recs, d68Recs, d68cxRecs, d79Recs} {
		M := d52Model(t, recs)
		v, _ := d52View(M)
		R := M.D52.Report(v, M)
		if d52Sec(R, "d80") != nil {
			t.Fatalf("a d80 section without its records")
		}
		if c := d52Sec(R, "control"); c != nil {
			if js := JSONDumps(c.JSON); strings.Contains(js, "rtwin") {
				t.Fatalf("CONTROL with an rtwin key: %s", js)
			}
		}
	}
}
