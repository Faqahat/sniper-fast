package core

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// dip64: the MH2 block. testdata/dip64/sample_mh2_records.ndjson + sample_mh2_lines.txt = the records and lines of the engine's own
// scripted run (src/bin/snipe_engine/dip64_mh2_tests.rs dip64_monitor_sample, written with DIP64_SAMPLE_OUT=<stem> as <stem>.jsonl and
// <stem>.log, then renamed: ops/**/*.jsonl and *.log are gitignored): a fire that fills and takes profit on the agent's buy, a fire
// that does not fill, a graduated bag, mh2_max_fills back to log, a lane probe.

func d64Lines(t *testing.T, name string) []string {
	b, err := os.ReadFile(filepath.Join("testdata", "dip64", name))
	if err != nil {
		t.Fatalf("%v", err)
	}
	var out []string
	for _, l := range strings.Split(string(b), "\n") {
		if strings.TrimSpace(l) != "" {
			out = append(out, l)
		}
	}
	return out
}

func TestD64MH2(t *testing.T) {
	M := d63Model(t, append(append([]string{}, r36Start...), d64Lines(t, "sample_mh2_lines.txt")...), d64Lines(t, "sample_mh2_records.ndjson"))
	v, _ := d52View(M)
	if v.D52 == nil || !v.D52.Any52 {
		t.Fatalf("no report: an MH2 run has one")
	}
	sec := d52Sec(v.D52, "mh2")
	if sec == nil {
		t.Fatalf("no MH2 block")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{
		"mode LOG (probe/live HELD: write \"log\", then \"probe\" / \"live\")", "BUDGET REACHED: max_fills", "send profile mh2_r3",
		"send: profile mh2_r3: 3 copies on helius-swqos (tip 100,000) + astralane (tip 10,000) + staked-rpc, CU 90,000 x 350,000",
		"triggers 4", "would-fire 4", "triggers NOT seen before execution 0",
		"fires 4", "copies 12", "landed 12", "fills 3",
		"landing (copies landed): same slot 92%", "tx behind median 71", "<=30 25%, <=60 33%, <=110 58%", "next slot 8%",
		"  copies  <=5 1  <=10 2  <=30 0  <=60 1  <=110 3  >110 4  next_slot 1", "  fills   <=5 1  <=10 0  <=30 0  <=60 0  <=110 1  >110 1  next_slot 0",
		"lane astralane: landed 4, fills 1, failed 3, not seen 0", "lane helius-swqos: landed 4, fills 1, failed 3", "lane staked-rpc: landed 4, fills 1",
		"paper (", "REAL NET (wallet deltas): day ", "positions ", "open cost ",
		"budgets: fills 3/3", "3 failed sells per position", "trips 1", "BUDGET REACHED max_fills: 3 fills >= 3",
		"open positions 1/12", "reserve guard 0.30: skips 0, exits 0", "graduated 1", "unsold 0", "GRADUATED/UNSOLD graduated ",
		"exits: graduated 1 tp 1",
		"LANE PROBE", "helius @ 1,000: sent 1, landed 1", "helius @ 400,000: sent 1, landed 1",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	// the block's JSON: the engine's own counters
	j := sec.JSON
	get := func(k string) any {
		for i, x := range j.Keys {
			if x == k {
				return j.Vals[i]
			}
		}
		return nil
	}
	if get("fires") != int64(4) || get("fills") != int64(3) || get("graduated") != int64(1) || get("mode") != "log" {
		t.Errorf("json: fires %v fills %v graduated %v mode %v", get("fires"), get("fills"), get("graduated"), get("mode"))
	}
	// the dip64 keys reach the control state (the generic ledger-mode reader): mh2's changes are there
	if c, ok := M.D52.ctl["mh2"]; !ok || c.Val != "log" || c.Src != "dip64" {
		t.Errorf("ctl mh2 = %+v", M.D52.ctl["mh2"])
	}
}

// before the first status record: the start, the recipe, the engine's own line
func TestD64Early(t *testing.T) {
	recs := []string{
		`{"ev":"run_start","t":1795012346000000000,"mh2_only":true}`,
		`{"ev":"mh2_start","kind":"mh2","mode":"log","keys":{"mh2":"log"},"can_send":true,"guard":true,"mh2_only":true,"t":1795012346100000000}`,
		`{"ev":"mh2_recipe","kind":"mh2","ok":false,"err":"no_profile","mh2_send":null,"t":1795012346200000000}`,
	}
	M := d63Model(t, []string{`  MH2 SEND RECIPE: NONE (no_profile; "mh2_send": absent): the paper uses the lean default costs`}, recs)
	v, _ := d52View(M)
	sec := d52Sec(v.D52, "mh2")
	if sec == nil {
		t.Fatalf("no MH2 block")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{"mode LOG", "no status yet", "send: NONE (no_profile)"} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
}

// a dip63 run (no MH2 line, no mh2_* record): no block; the other dip63 blocks as they were
func TestD64Absent(t *testing.T) {
	M := d63Model(t, append(append([]string{}, r36Start...), d63SendLines...), d63SendRecs)
	v, _ := d52View(M)
	if M.D52.d64 != nil || M.D52.any64() {
		t.Fatalf("an MH2 accumulator without MH2 lines / records")
	}
	if d52Sec(v.D52, "mh2") != nil {
		t.Fatalf("an MH2 block in a dip63 run")
	}
	if d52Sec(v.D52, "send63") == nil {
		t.Fatalf("the dip63 SEND PROFILES block is gone")
	}
}
