package core

import (
	"os"
	"path/filepath"
	"strings"
	"testing"
)

// dip66: the MH3 block. testdata/dip66/sample_mh3_records.ndjson + sample_mh3_lines.txt = the records and lines of the engine's own
// scripted run (src/bin/snipe_engine/dip66_mh3_tests.rs dip66_monitor_sample, written with DIP66_SAMPLE_OUT=<stem> as <stem>.jsonl
// and <stem>.log, then renamed): a fill sold on the agent's buy, a 6042 (someone bought first), a graduated bag, mh3_max_fills back
// to log, MH2 in log beside it.

func d66Lines(t *testing.T, name string) []string {
	b, err := os.ReadFile(filepath.Join("testdata", "dip66", name))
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

func TestD66MH3(t *testing.T) {
	M := d63Model(t, append(append([]string{}, r36Start...), d66Lines(t, "sample_mh3_lines.txt")...), d66Lines(t, "sample_mh3_records.ndjson"))
	v, _ := d52View(M)
	if v.D52 == nil || !v.D52.Any52 {
		t.Fatalf("no report: an MH3 run has one")
	}
	sec := d52Sec(v.D52, "mh3")
	if sec == nil {
		t.Fatalf("no MH3 block")
	}
	txt := strings.Join(sec.Lines, "\n")
	for _, w := range []string{
		"mode LOG (probe/live HELD: write \"log\", then \"probe\" / \"live\")", "BUDGET REACHED: max_fills", "send profile mh3_one",
		"send: profile mh3_one: 1 copy(ies) on staked-rpc, CU 100,000 x 1,000, deadline dump + 2",
		"triggers (drop >= mh3_drop) 4", "would-fire 4",
		"fires 4", "copies 4", "landed 4", "fills 3 (75% of fires)", "6042 (someone bought first) 1",
		"landing behind the DUMP (copies landed): same slot 100%", "a buy by another wallet before ours 50%",
		"exits: graduated 1 timer 1 tp 1", "sells landing > 2 slots after the decision 0% of 1", "REAL NET (MH3 wallet deltas, run): ", "per fill ", "fees per settled position (buy + sells + the failed copies): ",
		"paper (", "expected at the probe's landing (CU 1k): fills ", "at OUR ACTUAL landing (",
		"budgets (run): fills 3/3", "3 failed sells per position", "trips 1", "BUDGET REACHED max_fills: 3 fills >= 3",
		"open positions 1/12", "graduated 1", "GRADUATED/UNSOLD graduated ",
	} {
		if !strings.Contains(txt, w) {
			t.Errorf("lacks %q:\n%s", w, txt)
		}
	}
	j := sec.JSON
	get := func(k string) any {
		for i, x := range j.Keys {
			if x == k {
				return j.Vals[i]
			}
		}
		return nil
	}
	if get("fires") != int64(4) || get("fills") != int64(3) || get("graduated") != int64(1) || get("mode") != "log" || get("copy_6042") != int64(1) {
		t.Errorf("json: fires %v fills %v graduated %v mode %v 6042 %v", get("fires"), get("fills"), get("graduated"), get("mode"), get("copy_6042"))
	}
	// the dip66 keys reach the control state (the generic ledger-mode reader)
	if c, ok := M.D52.ctl["mh3"]; !ok || c.Val != "log" || c.Src != "dip66" {
		t.Errorf("ctl mh3 = %+v", M.D52.ctl["mh3"])
	}
	// MH2 (log) beside it keeps its own block
	if d52Sec(v.D52, "mh2") == nil {
		t.Errorf("the MH2 block is gone")
	}
}

// a dip64 run (no MH3 line, no mh3_* record): no block; the MH2 block as it was
func TestD66Absent(t *testing.T) {
	M := d63Model(t, append(append([]string{}, r36Start...), d64Lines(t, "sample_mh2_lines.txt")...), d64Lines(t, "sample_mh2_records.ndjson"))
	v, _ := d52View(M)
	if M.D52.d66 != nil || M.D52.any66() {
		t.Fatalf("an MH3 accumulator without MH3 lines / records")
	}
	if d52Sec(v.D52, "mh3") != nil {
		t.Fatalf("an MH3 block in a dip64 run")
	}
	if d52Sec(v.D52, "mh2") == nil {
		t.Fatalf("the MH2 block is gone")
	}
}
