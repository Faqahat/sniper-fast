package core

import (
	"strings"
	"testing"
)

// dip93 BOTH: the block of the engine's own records; the live records count under SEER's kind; no record of the part = no block
func TestD93Both(t *testing.T) {
	txt, sec, _, _ := d90Text(t, d93Recs, "d93both")
	t.Log(sec.Title + "\n" + txt)
	for _, w := range []string{"BOTH LIVE", "windows 1 (open 0)", "BOTH: slots 5, used 3", "tries 2, failed 1 (0.000090", "fills 1", "REALIZED -0.0600", "SEER only: slots 1", "record only: slots 0",
		"blocked_position 1", "cooldown 1", "filled 1", "data to 0.0 h ago (dated by \"made\", at most 36.0 h)", "not approved 4, window ended 0", "us per slot end"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q", w)
		}
	}
	if len(sec.Tones) != 0 {
		t.Errorf("a warning without a reason: %v", sec.Tones)
	}
	if s2, _, _, _ := d90Text(t, d93Recs, "d90sr1"); !strings.Contains(s2, "\"kind\": \"sr1\" records (whole file, to the newest record): arms 1") {
		t.Errorf("SEER's live lines:\n%s", s2)
	}
	// run_end over it; the paper row of kind "both"
	txt, _, _, _ = d90Text(t, append(append([]string{}, d93Recs...),
		`{"ev":"paper_status","t":1798100065000000000,"arms":[{"kind":"both","name":"BOTH","mode":"log","windows":9,"would_fills":2.5,"fills":0,"paper_fills":0.0,"paper_sol":0.125,"sigma_sol":0.02,"live_sol":null}]}`, d93End), "d93both")
	for _, w := range []string{"source: run_end", "EXPECTED FILLS 2.5", "0.1250"} {
		if !strings.Contains(txt, w) {
			t.Errorf("run_end's block misses %q:\n%s", w, txt)
		}
	}
	// held back by an old model, one rule alone, a refused new file: said as warnings
	r := strings.NewReplacer(`"hold":null`, `"hold":"model_old"`, `"need":"both"`, `"need":"seer"`, `"swap_errs":0`, `"swap_errs":2`)
	old := append([]string{}, d93Recs...)
	old[len(old)-1] = r.Replace(old[len(old)-1])
	txt, sec, _, _ = d90Text(t, old, "d93both")
	for _, w := range []string{"HELD BACK (model_old): acts as LOG", "ONE RULE ALONE: seer", "new files REFUSED 2"} {
		if !strings.Contains(txt, w) {
			t.Errorf("the block misses %q:\n%s", w, txt)
		}
	}
	if sec.Tones[0] != "warn" || sec.Tones[1] != "warn" {
		t.Errorf("tones %v", sec.Tones)
	}
	// a journal without the part: no block
	M := d52Model(t, d92Recs)
	v, _ := d52View(M)
	if d52Sec(M.D52.Report(v, M), "d93both") != nil {
		t.Error("a block without a record of the part")
	}
}
